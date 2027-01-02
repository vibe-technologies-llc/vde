use std::collections::HashMap;

use parking_lot::Mutex;
use vde_config::Glass;
use vde_core::{Rect, Size};
use wayland_protocols::ext::background_effect::v1::server::{
    ext_background_effect_manager_v1::{self, Capability, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::{self, ExtBackgroundEffectSurfaceV1},
};
use wayland_protocols_plasma::blur::server::{
    org_kde_kwin_blur::{self, OrgKdeKwinBlur},
    org_kde_kwin_blur_manager::{self, OrgKdeKwinBlurManager},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
};

use super::{
    Shell,
    offering::Audience,
    surface::{Region, Surface, SurfaceId},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blurred {
    pub area: Rect,
    pub around: Rect,
    pub corner: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Behind {
    pub size: Size,
    pub parts: Vec<Blurred>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blurring {
    Whole,
    Within(Region),
}

#[derive(Debug, Default)]
pub struct Panes {
    glass: Glass,
    managers: Vec<ExtBackgroundEffectManagerV1>,
    of_the_gone: HashMap<SurfaceId, Behind>,
}

#[derive(Debug)]
pub struct OfKde {
    surface: SurfaceId,
    asked: Mutex<Blurring>,
}

struct Band {
    top: i32,
    bottom: i32,
    spans: Vec<(i32, i32)>,
}

impl Blurred {
    const fn card(area: Rect, corner: i32) -> Self {
        Self {
            area,
            around: area,
            corner,
        }
    }
}

impl Blurring {
    pub fn parts(&self, size: Size) -> Vec<Blurred> {
        const MOST_STEPS: usize = 1024;
        const MOST_PARTS: usize = 512;
        const MOST_APART: usize = 8;

        let whole = Rect {
            size,
            ..Rect::default()
        };
        let Self::Within(region) = self else {
            return vec![Blurred::card(whole, 0)];
        };

        let all_of_it = || {
            region
                .steps
                .iter()
                .filter(|(is_added, _)| *is_added)
                .filter_map(|(_, area)| area.shared_with(&whole))
                .reduce(joined)
                .map(|around| Blurred::card(around, 0))
                .into_iter()
                .collect()
        };

        if region.steps.len() > MOST_STEPS {
            return all_of_it();
        }

        let shapes = shapes_in(&bands_of(region, whole));
        let are_many = shapes.len() > MOST_APART;

        let mut parts: Vec<Blurred> = shapes.into_iter().flat_map(parts_of_a_shape).collect();

        if parts.len() > MOST_PARTS {
            return all_of_it();
        }

        if are_many && let Some(around) = parts.iter().map(|part| part.area).reduce(joined) {
            parts.iter_mut().for_each(|part| part.around = around);
        }

        parts
    }
}

impl Band {
    fn within(region: &Region, whole: Rect, top: i32, bottom: i32) -> Self {
        let mut spans: Vec<(i32, i32)> = Vec::new();

        let steps = region
            .steps
            .iter()
            .filter_map(|(is_added, area)| Some((*is_added, area.shared_with(&whole)?)))
            .filter(|(_, area)| area.origin.y <= top && area.bottom() >= bottom);

        for (is_added, area) in steps {
            let (left, right) = (area.origin.x, area.right());

            spans = spans
                .into_iter()
                .flat_map(|(from, to)| [(from, to.min(left)), (from.max(right), to)])
                .filter(|(from, to)| from < to)
                .collect();

            if is_added {
                spans.push((left, right));
            }
        }

        spans.sort_unstable();
        spans.dedup_by(|next, before| {
            let is_joined = next.0 <= before.1;

            if is_joined {
                before.1 = before.1.max(next.1);
            }

            is_joined
        });
        Self { top, bottom, spans }
    }
}

impl Shell {
    pub fn blurred_behind(&self, id: SurfaceId) -> Option<&Behind> {
        self.surfaces
            .get(&id)
            .map_or_else(
                || self.panes.of_the_gone.get(&id),
                |surface| surface.behind.as_ref(),
            )
            .filter(|_| self.panes.glass.is_on)
    }

    pub(super) fn keeps_what_is_behind(&mut self, id: SurfaceId, gone: &mut Surface) {
        if let Some(behind) = gone.behind.take() {
            self.panes.of_the_gone.insert(id, behind);
        }
    }

    pub(super) fn forgets_what_was_behind(&mut self, gone: &[SurfaceId]) {
        for id in gone {
            self.panes.of_the_gone.remove(id);
        }
    }

    pub const fn glass(&self) -> &Glass {
        &self.panes.glass
    }

    pub fn is_of_glass(&mut self, glass: Glass) {
        if glass == self.panes.glass {
            return;
        }

        let turned = glass.is_on != self.panes.glass.is_on;

        self.panes.glass = glass;
        self.is_stale = true;
        self.panes.managers.retain(Resource::is_alive);

        if turned {
            for manager in &self.panes.managers {
                manager.capabilities(can(&glass));
            }
        }
    }

    fn blurs_behind(&mut self, id: SurfaceId, blurring: Option<Blurring>) -> bool {
        self.surfaces
            .get_mut(&id)
            .map(|surface| surface.pending.blurring = Some(blurring))
            .is_some()
    }
}

const fn can(glass: &Glass) -> Capability {
    if glass.is_on {
        Capability::Blur
    } else {
        Capability::empty()
    }
}

fn bands_of(region: &Region, whole: Rect) -> Vec<Band> {
    let mut edges: Vec<i32> = region
        .steps
        .iter()
        .filter_map(|(_, area)| area.shared_with(&whole))
        .flat_map(|area| [area.origin.y, area.bottom()])
        .collect();

    edges.sort_unstable();
    edges.dedup();

    let mut bands: Vec<Band> = Vec::new();

    for ends in edges.windows(2) {
        let band = Band::within(region, whole, ends[0], ends[1]);

        match bands.last_mut() {
            Some(before) if before.spans == band.spans => before.bottom = band.bottom,
            _ => bands.push(band),
        }
    }

    bands
}

fn shapes_in(bands: &[Band]) -> Vec<Vec<Rect>> {
    let mut shapes: Vec<Vec<Rect>> = Vec::new();
    let mut above: Vec<((i32, i32), usize)> = Vec::new();

    for band in bands {
        let mut here: Vec<((i32, i32), usize)> = Vec::new();

        for &(left, right) in &band.spans {
            let mut touched: Vec<usize> = above
                .iter()
                .filter(|((from, to), _)| *from < right && left < *to)
                .map(|(_, shape)| *shape)
                .collect();

            touched.sort_unstable();
            touched.dedup();

            let shape = touched.first().copied().unwrap_or_else(|| {
                shapes.push(Vec::new());
                shapes.len() - 1
            });

            for other in touched.into_iter().skip(1) {
                let taken = std::mem::take(&mut shapes[other]);

                shapes[shape].extend(taken);
                above
                    .iter_mut()
                    .chain(&mut here)
                    .filter(|(_, of)| *of == other)
                    .for_each(|(_, of)| *of = shape);
            }

            shapes[shape].push(Rect::new(
                left,
                band.top,
                right - left,
                band.bottom - band.top,
            ));
            here.push(((left, right), shape));
        }

        above = here;
    }

    shapes.retain(|shape| !shape.is_empty());
    shapes
}

fn parts_of_a_shape(shape: Vec<Rect>) -> Vec<Blurred> {
    let Some(around) = shape.iter().copied().reduce(joined) else {
        return Vec::new();
    };

    match corner_of(&shape, around) {
        Some(corner) => vec![Blurred::card(around, corner)],

        None => shape
            .into_iter()
            .map(|area| Blurred {
                area,
                around,
                corner: 0,
            })
            .collect(),
    }
}

fn corner_of(shape: &[Rect], around: Rect) -> Option<i32> {
    const MOST_ASTRAY: f64 = 1.5;

    let [first, .., last] = shape else {
        return Some(0);
    };

    let is_one_row_after_another = shape
        .windows(2)
        .all(|rows| rows[0].bottom() == rows[1].origin.y);

    if !is_one_row_after_another || first.origin.x == around.origin.x {
        return None;
    }

    let largest = around.size.width.min(around.size.height) / 2;
    let first_inset = first.origin.x - around.origin.x;
    let most = first_inset + (2.0 * f64::from(first_inset).sqrt()) as i32 + 4;

    let astray = |corner: i32| {
        let ends = |row: &Rect| {
            let down = row.origin.y - around.origin.y;
            let up = around.bottom() - row.bottom();

            [
                down,
                up,
                down + row.size.height - 1,
                up + row.size.height - 1,
            ]
        };
        let ideal = |from_the_end: i32| {
            let away = (f64::from(corner - from_the_end) - 0.5).max(0.0);
            let radius = f64::from(corner);

            radius - (radius * radius - away * away).max(0.0).sqrt()
        };

        shape
            .iter()
            .flat_map(|row| {
                let insets = [row.origin.x - around.origin.x, around.right() - row.right()];
                let [down, up, further_down, further_up] = ends(row);

                let wanted = [ideal(down.min(further_up)), ideal(up.min(further_down))];

                insets
                    .into_iter()
                    .flat_map(move |inset| wanted.map(|wanted| (f64::from(inset) - wanted).abs()))
            })
            .fold(0.0, f64::max)
    };

    let corners = first_inset..=most.min(largest);

    if let Some(corner) = corners
        .clone()
        .find(|corner| is_drawn_with(shape, around, *corner))
    {
        return Some(corner);
    }

    corners
        .map(|corner| (corner, astray(corner)))
        .min_by(|one, other| one.1.total_cmp(&other.1))
        .filter(|(_, astray)| *astray <= MOST_ASTRAY && last.origin.x > around.origin.x)
        .map(|(corner, _)| corner)
}

fn is_drawn_with(shape: &[Rect], around: Rect, corner: i32) -> bool {
    let radius = f64::from(corner);

    [f64::ceil, f64::floor, f64::round].iter().any(|rounded| {
        (0..corner).all(|line| {
            let away = radius - f64::from(line) - 0.5;
            let inset = rounded(radius - (radius * radius - away * away).sqrt()) as i32;

            [around.origin.y + line, around.bottom() - 1 - line]
                .into_iter()
                .all(|y| {
                    shape
                        .iter()
                        .find(|row| row.origin.y <= y && y < row.bottom())
                        .is_some_and(|row| {
                            row.origin.x - around.origin.x == inset
                                && around.right() - row.right() == inset
                        })
                })
        }) && shape
            .iter()
            .filter(|row| {
                row.origin.y <= around.origin.y + corner && row.bottom() > around.origin.y + corner
            })
            .all(|row| row.size.width == around.size.width)
    })
}

fn joined(one: Rect, other: Rect) -> Rect {
    let left = one.origin.x.min(other.origin.x);
    let top = one.origin.y.min(other.origin.y);

    Rect::new(
        left,
        top,
        one.right().max(other.right()) - left,
        one.bottom().max(other.bottom()) - top,
    )
}

impl GlobalDispatch<ExtBackgroundEffectManagerV1, Audience> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ExtBackgroundEffectManagerV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        let manager = data.init(new, ());

        manager.capabilities(can(&shell.panes.glass));
        shell.panes.managers.push(manager);
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ExtBackgroundEffectManagerV1,
        request: ext_background_effect_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let ext_background_effect_manager_v1::Request::GetBackgroundEffect { id, surface } =
            request
        else {
            return;
        };
        let Some(&known) = surface.data::<SurfaceId>() else {
            return;
        };

        let made = data.init(id, known);

        if let Some(surface) = shell.surfaces.get_mut(&known) {
            if surface.effect.is_some() {
                raw.post_error(
                    ext_background_effect_manager_v1::Error::BackgroundEffectExists,
                    "the surface has one already",
                );
            } else {
                surface.effect = Some(made);
            }
        }
    }
}

impl Dispatch<ExtBackgroundEffectSurfaceV1, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ExtBackgroundEffectSurfaceV1,
        request: ext_background_effect_surface_v1::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let ext_background_effect_surface_v1::Request::SetBlurRegion { region } = request else {
            return;
        };
        let within = region
            .map(|region| shell.regions.get(&region).cloned().unwrap_or_default())
            .filter(|region| !region.steps.is_empty())
            .map(Blurring::Within);

        if !shell.blurs_behind(*id, within) {
            raw.post_error(
                ext_background_effect_surface_v1::Error::SurfaceDestroyed,
                "the surface is gone",
            );
        }
    }

    fn destroyed(
        shell: &mut Self,
        _: ClientId,
        raw: &ExtBackgroundEffectSurfaceV1,
        id: &SurfaceId,
    ) {
        if let Some(surface) = shell.surfaces.get_mut(id)
            && surface.effect.take_if(|known| known == raw).is_some()
        {
            surface.pending.blurring = Some(None);
        }
    }
}

impl Dispatch<OrgKdeKwinBlurManager, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &OrgKdeKwinBlurManager,
        request: org_kde_kwin_blur_manager::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            org_kde_kwin_blur_manager::Request::Create { id, surface } => {
                if let Some(&known) = surface.data::<SurfaceId>() {
                    data.init(
                        id,
                        OfKde {
                            surface: known,
                            asked: Mutex::new(Blurring::Whole),
                        },
                    );
                    shell.blurs_behind(known, Some(Blurring::Whole));
                }
            }

            org_kde_kwin_blur_manager::Request::Unset { surface } => {
                if let Some(&known) = surface.data::<SurfaceId>() {
                    shell.blurs_behind(known, None);
                }
            }

            _ => {}
        }
    }
}

impl Dispatch<OrgKdeKwinBlur, OfKde> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &OrgKdeKwinBlur,
        request: org_kde_kwin_blur::Request,
        of_kde: &OfKde,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            org_kde_kwin_blur::Request::SetRegion { region } => {
                *of_kde.asked.lock() = region
                    .and_then(|region| shell.regions.get(&region).cloned())
                    .filter(|region| !region.steps.is_empty())
                    .map_or(Blurring::Whole, Blurring::Within);
            }

            org_kde_kwin_blur::Request::Commit => {
                let asked = of_kde.asked.lock().clone();

                shell.blurs_behind(of_kde.surface, Some(asked));
            }

            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Size};

    use super::{Blurred, Blurring};
    use crate::shell::surface::Region;

    const SIZE: Size = Size {
        width: 200,
        height: 100,
    };

    fn parts_by(steps: Vec<(bool, Rect)>) -> Vec<Blurred> {
        Blurring::Within(Region::from(steps)).parts(SIZE)
    }

    fn parts(areas: &[Rect]) -> Vec<Blurred> {
        parts_by(areas.iter().map(|area| (true, *area)).collect())
    }

    fn card(area: Rect, corner: i32, rounded: impl Fn(f64) -> f64) -> Vec<Rect> {
        let mut rows = vec![Rect::new(
            area.origin.x,
            area.origin.y + corner,
            area.size.width,
            area.size.height - 2 * corner,
        )];

        for row in 0..corner {
            let away = f64::from(corner - row) - 0.5;
            let radius = f64::from(corner);

            let aside = rounded(radius - (radius * radius - away * away).sqrt()) as i32;

            for y in [area.origin.y + row, area.bottom() - 1 - row] {
                rows.push(Rect::new(
                    area.origin.x + aside,
                    y,
                    area.size.width - 2 * aside,
                    1,
                ));
            }
        }

        rows
    }

    fn covers(parts: &[Blurred], x: i32, y: i32) -> bool {
        parts
            .iter()
            .any(|part| part.area.holds(vde_core::Point { x, y }))
    }

    #[test]
    fn a_card_told_row_by_row_is_one_card_with_its_corners() {
        let area = Rect::new(20, 20, 160, 60);

        for corner in [4, 9, 12, 20, 28] {
            for rounded in [f64::ceil, f64::floor, f64::round] {
                let told = parts(&card(area, corner, rounded));

                assert_eq!(told.len(), 1, "{corner}");
                assert_eq!((told[0].area, told[0].around), (area, area));
                assert_eq!(told[0].corner, corner, "{told:?}");
            }
        }
    }

    #[test]
    fn cards_that_lie_apart_keep_their_corners_and_their_blurs() {
        let areas = [Rect::new(0, 0, 90, 100), Rect::new(110, 10, 80, 60)];
        let rows: Vec<Rect> = areas
            .iter()
            .flat_map(|area| card(*area, 14, f64::ceil))
            .collect();

        let mut told = parts(&rows);

        told.sort_by_key(|part| part.area.origin.x);

        assert_eq!(told.len(), 2);

        for (part, area) in told.iter().zip(areas) {
            assert_eq!((part.area, part.around), (area, area));
            assert!((13..=15).contains(&part.corner));
        }
    }

    #[test]
    fn a_shape_that_is_no_card_is_blurred_where_it_is_and_nowhere_else() {
        let corner_piece = parts(&[Rect::new(0, 0, 200, 20), Rect::new(0, 20, 30, 80)]);

        assert!(covers(&corner_piece, 150, 10) && covers(&corner_piece, 10, 90));
        assert!(!covers(&corner_piece, 150, 60));
        assert!(
            corner_piece
                .iter()
                .all(|part| part.around == Rect::new(0, 0, 200, 100) && part.corner == 0)
        );

        let with_a_hole = parts_by(vec![
            (true, Rect::new(0, 0, 200, 100)),
            (false, Rect::new(50, 30, 100, 40)),
        ]);

        assert!(covers(&with_a_hole, 10, 50) && covers(&with_a_hole, 199, 50));
        assert!(!covers(&with_a_hole, 100, 50));
    }

    #[test]
    fn what_lies_apart_is_blurred_apart_and_nothing_beyond_the_surface() {
        let apart = [Rect::new(0, 0, 40, 100), Rect::new(160, 0, 90, 100)];

        assert_eq!(
            parts(&apart)
                .iter()
                .map(|part| part.area)
                .collect::<Vec<_>>(),
            [Rect::new(0, 0, 40, 100), Rect::new(160, 0, 40, 100)]
        );
        assert_eq!(parts(&[Rect::new(300, 0, 10, 10)]), []);
        assert_eq!(
            Blurring::Whole.parts(SIZE)[0].area,
            Rect::new(0, 0, 200, 100)
        );
    }

    #[test]
    fn many_shapes_share_one_blur_and_a_flood_of_them_is_one_box() {
        let dots: Vec<Rect> = (0..20).map(|at| Rect::new(at * 10, 0, 5, 5)).collect();
        let told = parts(&dots);

        assert_eq!(told.len(), 20);
        assert!(
            told.iter()
                .all(|part| part.around == Rect::new(0, 0, 195, 5))
        );

        let flood: Vec<Rect> = (0..5000)
            .map(|at| Rect::new(at % 200, at % 97, 1, 1))
            .collect();

        assert_eq!(parts(&flood).len(), 1);
    }
}

use std::{collections::HashMap, ops::Deref};

use vde_core::{Pixels, Rect, Size};
use vde_toolkit::wayland::{PointedOn, SeenPanel, SeenPiece, SeenWindow, Taken};

use crate::{
    alone::Alone,
    shape::{Covered, shapes_of},
};

const SHADED_AROUND: i32 = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lit {
    pub share: Share,
    pub program: String,
    pub identifier: String,
    pub is_active: bool,
    pub alone: Option<Alone>,
    pub panel: Option<Panel>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub of: Option<String>,
    pub edges: Vec<SeenPiece>,
}

impl Share {
    pub const WHOLE: Self = Self {
        left: 0.0,
        top: 0.0,
        right: 1.0,
        bottom: 1.0,
    };

    pub fn of(self, whole: Size) -> Rect {
        let along = |share: f32, length: i32| {
            ((f64::from(share) * f64::from(length)).round() as i32).clamp(0, length)
        };
        let (left, right) = (
            along(self.left, whole.width),
            along(self.right, whole.width),
        );
        let (top, bottom) = (
            along(self.top, whole.height),
            along(self.bottom, whole.height),
        );

        Rect::new(left, top, right - left, bottom - top)
    }
}

pub fn seen_on(
    taken: &Taken,
    (windows, panels): (&[SeenWindow], &[SeenPanel]),
    alone: &mut HashMap<String, Pixels>,
    pointed: Option<&PointedOn>,
) -> Vec<Lit> {
    let mut panels = panels.iter().peekable();
    let (mut seen, mut above) = (Vec::new(), Vec::new());

    for (place, window) in windows.iter().enumerate() {
        while let Some(panel) = panels.next_if(|panel| panel.windows_above <= place) {
            seen.extend(lit_of_a_panel(taken, panel, (alone, &mut above), pointed));
        }

        if window.screen == taken.name {
            above.push((window.identifier.as_str(), window.area));
            seen.push(lit_of_a_window(taken, window, alone, pointed));
        }
    }

    for panel in panels {
        seen.extend(lit_of_a_panel(taken, panel, (alone, &mut above), pointed));
    }

    seen.retain(|Lit { share, .. }| share.right > share.left && share.bottom > share.top);
    seen
}

fn lit_of_a_window(
    taken: &Taken,
    window: &SeenWindow,
    alone: &mut HashMap<String, Pixels>,
    pointed: Option<&PointedOn>,
) -> Lit {
    let pointer = pointed.map(|pointed| (&pointed.pixels, pointed.origin));

    Lit {
        share: share_of(window.area, taken.pixels.size),
        program: window.program.clone(),
        identifier: window.identifier.clone(),
        is_active: window.is_active,
        alone: alone
            .remove(&window.identifier)
            .map(|pixels| Alone::of(pixels, window.area.origin, pointer)),
        panel: None,
    }
}

fn lit_of_a_panel<'a>(
    taken: &Taken,
    panel: &'a SeenPanel,
    (alone, above): (&HashMap<String, Pixels>, &mut Vec<(&'a str, Rect)>),
    pointed: Option<&PointedOn>,
) -> Vec<Lit> {
    if panel.screen != taken.name {
        return Vec::new();
    }

    let pointer = pointed.map(|pointed| (&pointed.pixels, pointed.origin));

    let alone = alone.get(&panel.identifier);
    let shapes = shapes_of(panel, alone);
    let by: Vec<Rect> = above
        .iter()
        .filter(|(identifier, area)| {
            *identifier != panel.identifier && shapes.iter().any(|shape| area.meets(&shape.area))
        })
        .map(|(_, area)| area.inset(-SHADED_AROUND))
        .collect();

    above.extend(
        shapes
            .iter()
            .map(|shape| (panel.identifier.as_str(), shape.area)),
    );

    shapes
        .into_iter()
        .filter_map(|shape| {
            let covered = alone.filter(|_| !by.is_empty()).map(|alone| Covered {
                alone,
                origin: panel.area.origin,
                by: &by,
            });
            let (pixels, origin) = shape.cut_out_of(&taken.pixels, covered)?;

            let alone = Alone::of(pixels, origin, pointer);

            Some(Lit {
                share: share_of(alone.at, taken.pixels.size),
                program: panel.program.clone(),
                identifier: String::new(),
                is_active: false,
                alone: Some(alone),
                panel: Some(Panel {
                    of: panel.window.clone(),
                    edges: shape.edges,
                }),
            })
        })
        .collect()
}

fn share_of(area: Rect, size: Size) -> Share {
    let share = |at: i32, length: i32| (at as f32 / length.max(1) as f32).clamp(0.0, 1.0);

    Share {
        left: share(area.origin.x, size.width),
        top: share(area.origin.y, size.height),
        right: share(area.right(), size.width),
        bottom: share(area.bottom(), size.height),
    }
}

pub fn colour_at<Held: Deref<Target = [u8]>>(
    pixels: &Pixels<Held>,
    (x, y): (i32, i32),
) -> Option<[u8; 3]> {
    let Size { width, height } = pixels.size;

    if !(0..width).contains(&x) || !(0..height).contains(&y) {
        return None;
    }

    let at = (y as usize * width as usize + x as usize) * Pixels::BYTES_OF_ONE;
    let [blue, green, red] = pixels.bytes[at..at + 3] else {
        return None;
    };

    Some([red, green, blue])
}

pub fn mean_around<Held: Deref<Target = [u8]>>(
    pixels: &Pixels<Held>,
    (x, y): (i32, i32),
    reach: i32,
) -> Option<[u8; 3]> {
    let (sums, count) = (-reach..=reach)
        .flat_map(|down| (-reach..=reach).map(move |right| (x + right, y + down)))
        .filter_map(|at| colour_at(pixels, at))
        .fold(([0_u32; 3], 0_u32), |(mut sums, count), colour| {
            for (sum, part) in sums.iter_mut().zip(colour) {
                *sum += u32::from(part);
            }

            (sums, count + 1)
        });

    (count > 0).then(|| sums.map(|sum| ((sum + count / 2) / count) as u8))
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Rect, Size};

    use super::{Share, colour_at, mean_around};

    fn numbered(width: i32, height: i32) -> Pixels {
        Pixels {
            size: Size { width, height },
            bytes: (0..width * height)
                .flat_map(|at| [at as u8, 1, 2, 255])
                .collect(),
        }
    }

    #[test]
    fn the_mean_is_of_the_pixels_around_that_are_there() {
        let pixels = numbered(5, 4);

        assert_eq!(mean_around(&pixels, (2, 1), 0), Some([2, 1, 7]));
        assert_eq!(mean_around(&pixels, (2, 1), 1), Some([2, 1, 7]));
        assert_eq!(mean_around(&pixels, (0, 0), 1), Some([2, 1, 3]));
        assert_eq!(mean_around(&pixels, (20, 20), 1), None);
    }

    #[test]
    fn a_colour_is_read_where_there_is_one() {
        let pixels = numbered(5, 4);

        assert_eq!(colour_at(&pixels, (2, 1)), Some([2, 1, 7]));
        assert_eq!(colour_at(&pixels, (5, 0)), None);
        assert_eq!(colour_at(&pixels, (0, -1)), None);
    }

    #[test]
    fn a_share_of_a_screen_is_told_in_its_pixels() {
        let whole = Size {
            width: 200,
            height: 100,
        };
        let share = Share {
            left: 0.25,
            top: 0.2,
            right: 0.75,
            bottom: 0.8,
        };

        assert_eq!(share.of(whole), Rect::new(50, 20, 100, 60));
        assert_eq!(Share::WHOLE.of(whole), Rect::new(0, 0, 200, 100));
    }
}

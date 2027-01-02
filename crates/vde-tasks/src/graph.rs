use std::{rc::Rc, time::Duration};

use vde_core::{Picture, Rgb};
use vde_load::Moment;
use vde_toolkit::{
    Drawn, Element,
    soft_graph::{Curve, Kept, SoftGraph, draw, draw_in_a_grid},
    widgets::{Ink, Rect, Sketch},
};

use crate::{naming::Resource, parts::View};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    now: f64,
    long: f64,
    each: f64,
}

#[derive(Clone, Debug)]
pub struct User {
    pub name: String,
    pub picture: Option<Picture>,
    pub curve: Curve,
}

#[derive(Clone)]
pub struct Core {
    pub number: String,
    pub name: String,
    pub busy: String,
    pub curve: Curve,
    pub kept: Kept,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Graph {
    Small(Resource),
    Large,
    Of(Resource),
    Core(usize),
}

#[derive(Clone)]
pub struct Told {
    pub resource: Resource,
    pub used: &'static str,
    pub users: Rc<[User]>,
    pub pointed: Option<(f32, f32)>,
    pub time_at: Rc<dyn Fn(f32) -> String>,
}

impl Graph {
    pub const fn is_everywhere(self) -> bool {
        matches!(self, Self::Small(_))
    }
}

impl Stretch {
    pub const fn of_a_small_one(now: f64) -> Self {
        Self {
            now,
            long: 44.0,
            each: 2.0,
        }
    }

    pub fn of(now: f64, long: Duration) -> Self {
        const POINTS: f64 = 60.0;
        const LEAST: f64 = 2.0;

        let long = long.as_secs_f64().max(1.0);

        Self {
            now,
            long,
            each: (long / POINTS).max(LEAST),
        }
    }

    pub fn reaches(self) -> Duration {
        Duration::from_secs_f64(self.long + 3.0 * self.each)
    }

    fn across(self, at: f64) -> f32 {
        (1.0 - (self.now - at) / self.long) as f32
    }
}

pub fn curve_of(
    past: &[(Duration, Moment)],
    stretch: Stretch,
    amount: impl Fn(&Moment) -> f32,
) -> Curve {
    let mut gathered: Vec<(i64, f32, f32)> = Vec::new();

    for (ago, moment) in past {
        let amount = amount(moment);
        let at = ((stretch.now - ago.as_secs_f64()) / stretch.each).floor() as i64;

        if amount.is_nan() {
            continue;
        }

        match gathered.last_mut() {
            Some((known, sum, count)) if *known == at => {
                *sum += amount;
                *count += 1.0;
            }

            _ => gathered.push((at, amount, 1.0)),
        }
    }

    let still_gathers = (stretch.now / stretch.each).floor() as i64;
    let newest = past
        .iter()
        .rev()
        .map(|(_, moment)| amount(moment))
        .find(|amount| !amount.is_nan());

    let points = gathered
        .into_iter()
        .filter(|(at, ..)| *at < still_gathers)
        .map(|(at, sum, count)| {
            let middle = (at as f64 + 0.5) * stretch.each;

            (stretch.across(middle), sum / count)
        });

    Curve::through(points.chain(newest.map(|amount| (1.0, amount))))
}

pub fn rounded_up(amount: f32) -> f32 {
    const STEPS: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0];

    let ten = 10_f32.powf(amount.max(1.0).log10().floor());

    STEPS
        .into_iter()
        .map(|step| step * ten)
        .find(|step| *step >= amount)
        .unwrap_or(ten * 10.0)
}

pub fn large(graph: SoftGraph, tall: f32, told: Told, kept: Kept) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            draw_in_a_grid(&graph, rect, &kept, on);
            draw_the_moment(&graph.curve, graph.most, &told, rect, on);
        }),
    })
}

fn columns_for(cores: usize) -> usize {
    const WIDTHS: [usize; 8] = [1, 2, 3, 4, 6, 8, 12, 16];
    const MOST: usize = 16;

    let wide_enough = || {
        WIDTHS
            .into_iter()
            .filter(|columns| columns * columns >= cores)
    };

    wide_enough()
        .find(|columns| cores.is_multiple_of(*columns))
        .or_else(|| wide_enough().next())
        .unwrap_or(MOST)
}

pub fn cores(all: Vec<Core>, most_columns: usize) -> View {
    const TALL: f32 = 224.0;
    const LEAST: f32 = 26.0;
    const TALLEST: f32 = 100.0;
    const BETWEEN: f32 = 6.0;

    let columns = columns_for(all.len()).min(most_columns.max(1));
    let rows = all.len().div_ceil(columns).max(1);
    let gaps = BETWEEN * (rows - 1) as f32;

    let each = ((TALL - gaps) / rows as f32).clamp(LEAST, TALLEST).floor();

    let said = all
        .iter()
        .map(|core| format!("{} {}", core.name, core.busy))
        .collect::<Vec<_>>()
        .join(", ");

    Element::Drawn(Drawn {
        wide: None,
        tall: each * rows as f32 + gaps,
        draw: Rc::new(move |rect, on| {
            let between = on.of(BETWEEN);
            let wide = (rect.width + between) / columns as f32 - between;
            let tall = on.of(each);

            for (at, core) in all.iter().enumerate() {
                let (row, column) = (at / columns, at % columns);
                let left = rect.x + (wide + between) * column as f32;
                let top = rect.y + (tall + between) * row as f32;

                let place = Rect::new(
                    left.round(),
                    top.round(),
                    (left + wide).round() - left.round(),
                    tall.round(),
                );

                draw_a_core(core, place, on);
            }
        }),
    })
    .spoken(said)
}

fn draw_a_core(core: &Core, place: Rect, on: &mut Sketch<'_>) {
    const WORDS: f32 = 18.0;
    const BESIDE: f32 = 8.0;
    const ROOM_FOR_BOTH: f32 = 72.0;

    let (ground, line, faint, ink) = (on.wear.ground, on.wear.line, on.wear.faint, on.wear.text);
    let (words, beside) = (on.of(WORDS), on.of(BESIDE));

    on.fill(place, line, on.of(6.0));
    on.fill(place.inset(on.thin()), ground, on.of(5.0));

    let is_told_above = place.height >= 2.0 * words;
    let graph = Rect::new(
        place.x + on.of(4.0),
        place.y + if is_told_above { words } else { on.of(3.0) },
        place.width - on.of(8.0),
        place.height - if is_told_above { words } else { on.of(3.0) } - on.of(4.0),
    );

    draw(
        &SoftGraph {
            curve: core.curve.clone(),
            ..SoftGraph::default()
        },
        graph,
        &core.kept,
        on,
    );

    let told = Rect::new(
        place.x + beside,
        place.y + if is_told_above { on.of(2.0) } else { 0.0 },
        place.width - 2.0 * beside,
        if is_told_above { words } else { place.height },
    );

    on.right(told, &core.busy, Ink::of(ink, ground).small());

    if place.width >= on.of(ROOM_FOR_BOTH) {
        on.left(told, &core.number, Ink::of(faint, ground).small());
    }
}

fn draw_the_moment(curve: &Curve, most: f32, told: &Told, within: Rect, on: &mut Sketch<'_>) {
    const SHOWN: usize = 3;
    const WIDE: f32 = 196.0;
    const ROW: f32 = 22.0;
    const AWAY: f32 = 12.0;
    const DOT: f32 = 7.0;

    let Some((x, y)) = told.pointed.filter(|(x, y)| {
        (within.x..within.right()).contains(x) && (within.y..within.bottom()).contains(y)
    }) else {
        return;
    };
    let across = (x - within.x) / within.width.max(1.0);
    let Some(value) = curve.at(across) else {
        return;
    };

    let mut users: Vec<(&User, f32)> = told
        .users
        .iter()
        .filter_map(|user| Some((user, user.curve.at(across)?)))
        .filter(|(_, used)| !told.resource.told_if_any(*used).is_empty())
        .collect();

    users.sort_by(|(_, one), (_, other)| other.total_cmp(one));
    users.truncate(SHOWN);

    let (faint, text, accent, card, thin) = (
        on.wear.faint,
        on.wear.text,
        on.wear.accent,
        on.wear.raised,
        on.thin(),
    );
    let height = within.bottom() - (within.height * (value / most).clamp(0.0, 1.0));

    on.fill(
        Rect::new(x.round(), within.y, thin, within.height),
        faint,
        0.0,
    );
    on.dot(Rect::new(x.round(), height, thin, 0.0), DOT, accent);

    let row = on.of(ROW);
    let (wide, away) = (on.of(WIDE), on.of(AWAY));
    let tall = row * (users.len() + 2) as f32 + on.of(12.0);

    let fits_after = x + away + wide <= within.right();
    let left = if fits_after {
        x + away
    } else {
        (x - away - wide).max(within.x)
    };
    let top = (y - tall / 2.0).clamp(within.y, (within.bottom() - tall).max(within.y));

    let place = Rect::new(left.round(), top.round(), wide, tall);

    on.card(place, card, on.of(9.0));

    let line_at = |line: usize| {
        Rect::new(
            place.x + away,
            place.y + on.of(6.0) + row * line as f32,
            wide - 2.0 * away,
            row,
        )
    };
    let (first, second) = (line_at(0), line_at(1));
    let lines: Vec<Rect> = (0..users.len()).map(|at| line_at(at + 2)).collect();

    on.left(first, &(told.time_at)(across), Ink::of(faint, card).small());
    told_in_a_line(
        second,
        (told.used, None),
        &told.resource.told(value),
        text,
        card,
        on,
    );

    for ((user, used), line) in users.into_iter().zip(lines) {
        told_in_a_line(
            line,
            (&user.name, user.picture.as_ref()),
            &told.resource.told(used),
            text,
            card,
            on,
        );
    }
}

fn told_in_a_line(
    line: Rect,
    (name, picture): (&str, Option<&Picture>),
    value: &str,
    ink: Rgb,
    behind: Rgb,
    on: &mut Sketch<'_>,
) {
    let wide = on.right(line, value, Ink::of(ink, behind).small().bold());
    let side = on.of(14.0);
    let before = picture.map_or(0.0, |picture| {
        on.picture_amid(
            Rect {
                width: side,
                ..line
            },
            side,
            picture,
        );
        side + on.of(7.0)
    });

    on.left(
        Rect {
            x: line.x + before,
            width: (line.width - before - wide - on.of(8.0)).max(0.0),
            ..line
        },
        name,
        Ink::of(ink, behind).small(),
    );
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_load::Moment;
    use vde_toolkit::soft_graph::Curve;

    use super::{Stretch, columns_for, curve_of};

    fn seen_until(now: u32) -> Vec<(Duration, Moment)> {
        (0..=now)
            .map(|at| {
                let moment = Moment {
                    processor: (f64::from(at) * 0.7).sin().abs() as f32,
                    ..Moment::default()
                };

                (Duration::from_secs((now - at).into()), moment)
            })
            .collect()
    }

    fn small_at(now: u32) -> Curve {
        curve_of(
            &seen_until(now),
            Stretch::of_a_small_one(now.into()),
            |moment| moment.processor,
        )
    }

    #[test]
    fn a_small_curve_only_slides_once_it_is_five_seconds_old() {
        const MOVES_BY: f32 = 1.0 / 44.0;

        for now in 90..94 {
            let (before, after) = (small_at(now), small_at(now + 1));

            for place in 5..=88 {
                let place = place as f32 / 100.0;
                let was = before.at(place).unwrap();
                let is = after.at(place - MOVES_BY).unwrap();

                assert!((was - is).abs() < 0.001, "{now} {place}: {was} {is}");
            }
        }
    }

    #[test]
    fn a_jump_is_seen_in_a_small_curve_at_the_very_next_tick() {
        let told_at = |now: u32| {
            let past: Vec<(Duration, Moment)> = (0..=now)
                .map(|at| {
                    let moment = Moment {
                        processor: if at < 61 { 5.0 } else { 90.0 },
                        ..Moment::default()
                    };

                    (Duration::from_secs((now - at).into()), moment)
                })
                .collect();

            curve_of(&past, Stretch::of_a_small_one(now.into()), |moment| {
                moment.processor
            })
        };

        assert_eq!(told_at(60).at(1.0), Some(5.0));
        assert_eq!(told_at(61).at(1.0), Some(90.0));
        assert_eq!(told_at(62).at(1.0), Some(90.0));
        assert!((told_at(61).at(0.95).unwrap() - 5.0).abs() < 0.001);
    }

    #[test]
    fn what_was_not_looked_at_leaves_no_trace_in_a_curve() {
        let mut past = seen_until(60);

        for (_, moment) in &mut past[20..30] {
            *moment = Moment::UNKNOWN;
        }

        let curve = curve_of(
            &past,
            Stretch::of(60.0, Duration::from_secs(60)),
            |moment| moment.processor,
        );

        assert!(curve.points().iter().all(|(_, amount)| !amount.is_nan()));
        assert_eq!(curve.points().last().unwrap().0, 1.0);
    }

    #[test]
    fn cores_lie_in_even_rows_whatever_their_number() {
        let rows = |cores: usize| (columns_for(cores), cores.div_ceil(columns_for(cores)));

        assert_eq!(rows(1), (1, 1));
        assert_eq!(rows(4), (2, 2));
        assert_eq!(rows(8), (4, 2));
        assert_eq!(rows(10), (4, 3));
        assert_eq!(rows(16), (4, 4));
        assert_eq!(rows(24), (6, 4));
        assert_eq!(rows(128), (16, 8));
    }
}

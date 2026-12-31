use std::{rc::Rc, time::Duration};

use vde_core::{Picture, Rgb};
use vde_load::Moment;
use vde_toolkit::{
    Drawn, Element,
    widgets::{Ink, Rect, Sketch},
};

use crate::{naming::Resource, parts::View};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    points: Vec<(f32, f32)>,
}

#[derive(Clone, Debug)]
pub struct User {
    pub name: String,
    pub picture: Option<Picture>,
    pub curve: Curve,
}

#[derive(Clone, Debug)]
pub struct Core {
    pub name: String,
    pub number: String,
    pub busy: String,
    pub curve: Curve,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    top: i32,
    tall: i32,
    covered: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct Stroke {
    middle: f32,
    rows: Vec<Row>,
}

#[derive(Clone)]
pub struct Told {
    pub resource: Resource,
    pub used: &'static str,
    pub users: Rc<[User]>,
    pub pointed: Option<(f32, f32)>,
    pub time_at: Rc<dyn Fn(f32) -> String>,
}

impl Curve {
    pub fn of(past: &[(Duration, Moment)], resource: Resource, long: Duration) -> Self {
        let long = long.as_secs_f32().max(1.0);

        Self {
            points: past
                .iter()
                .map(|(ago, moment)| (1.0 - ago.as_secs_f32() / long, resource.of(moment)))
                .collect(),
        }
    }

    pub fn highest(&self) -> f32 {
        self.points
            .iter()
            .map(|(_, value)| *value)
            .fold(0.0, f32::max)
    }

    fn slope_at(&self, at: usize) -> f32 {
        let between = |one: usize, other: usize| {
            let ((from, low), (to, high)) = (self.points[one], self.points[other]);

            (high - low) / (to - from).max(f32::EPSILON)
        };

        if at == 0 || at + 1 >= self.points.len() {
            return 0.0;
        }

        let (before, after) = (between(at - 1, at), between(at, at + 1));

        if before * after <= 0.0 {
            0.0
        } else {
            2.0 * before * after / (before + after)
        }
    }

    pub fn at(&self, across: f32) -> Option<f32> {
        const HOLDS_FOR: f32 = 0.05;

        let next = self.points.partition_point(|(at, _)| *at < across);
        let after = self.points.get(next);
        let before = next.checked_sub(1).and_then(|at| self.points.get(at));

        match (before, after) {
            (Some((from, low)), Some((to, high))) => {
                let wide = (to - from).max(f32::EPSILON);
                let share = ((across - from) / wide).clamp(0.0, 1.0);
                let (leaves, arrives) = (self.slope_at(next - 1), self.slope_at(next));
                let rest = 1.0 - share;

                Some(
                    low * (1.0 + 2.0 * share) * rest * rest
                        + leaves * wide * share * rest * rest
                        + high * share * share * (3.0 - 2.0 * share)
                        - arrives * wide * share * share * rest,
                )
            }

            (Some((from, last)), None) => (across - from < HOLDS_FOR).then_some(*last),
            _ => None,
        }
    }
}

impl Stroke {
    fn through(column: f32, thick: f32, height_at: impl Fn(f32) -> Option<f32>) -> Option<Self> {
        const LOOKS: usize = 8;
        const STEEPEST: f32 = 12.0;
        const SHADES: f32 = 32.0;

        let middle = height_at(column + 0.5)?;
        let mut spans = [(0.0, 0.0); LOOKS];

        for (at, span) in spans.iter_mut().enumerate() {
            let (from, to) = (
                column + at as f32 / LOOKS as f32,
                column + (at + 1) as f32 / LOOKS as f32,
            );
            let before = height_at(from).unwrap_or(middle);
            let after = height_at(to).unwrap_or(middle);

            let steep = ((after - before) * LOOKS as f32).clamp(-STEEPEST, STEEPEST);
            let reach = thick / 2.0 * steep.hypot(1.0);

            let amid = (before + after) / 2.0;

            *span = (amid - reach, amid + reach);
        }

        let (top, bottom) = spans
            .iter()
            .fold((f32::MAX, f32::MIN), |(top, bottom), (from, to)| {
                (top.min(*from), bottom.max(*to))
            });
        let mut rows: Vec<Row> = Vec::new();

        for row in top.floor() as i32..bottom.ceil() as i32 {
            let (above, below) = (row as f32, row as f32 + 1.0);

            let covered: f32 = spans
                .iter()
                .map(|(from, to)| (to.min(below) - from.max(above)).max(0.0))
                .sum();
            let covered = (covered / LOOKS as f32 * SHADES).round() / SHADES;

            match rows.last_mut() {
                Some(last) if last.covered == covered => last.tall += 1,
                _ if covered == 0.0 => {}

                _ => rows.push(Row {
                    top: row,
                    tall: 1,
                    covered,
                }),
            }
        }

        Some(Self {
            middle: middle.round(),
            rows,
        })
    }
}

pub fn most_of(resource: Resource, curve: &Curve, whole: f32) -> f32 {
    const ROOM_ABOVE: f32 = 1.15;
    const LEAST: f32 = 1_000_000.0;

    match resource {
        Resource::Processor | Resource::Graphics => 1.0,
        Resource::Memory => whole.max(1.0),

        Resource::Disk | Resource::Network => rounded_up((curve.highest() * ROOM_ABOVE).max(LEAST)),
    }
}

fn rounded_up(amount: f32) -> f32 {
    const STEPS: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0];

    let ten = 10_f32.powf(amount.max(1.0).log10().floor());

    STEPS
        .into_iter()
        .map(|step| step * ten)
        .find(|step| *step >= amount)
        .unwrap_or(ten * 10.0)
}

pub fn small(curve: Curve, most: f32, tall: f32, is_ruled: bool) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            if is_ruled {
                let (line, thin) = (on.wear.line, on.thin());
                let middle = (rect.y + rect.height / 2.0).round();

                on.fill(Rect::new(rect.x, middle, rect.width, thin), line, 0.0);
            }

            draw(&curve, most, rect, on);
        }),
    })
}

pub fn large(curve: Curve, most: f32, told: Told) -> View {
    const TALL: f32 = 216.0;
    const LINES: u8 = 4;
    const BESIDE: f32 = 64.0;

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let (line, faint, behind, thin) =
                (on.wear.line, on.wear.faint, on.wear.raised, on.thin());
            let beside = on.of(BESIDE);
            let half = on.of(8.0);

            let within = Rect::new(
                rect.x + beside,
                rect.y + half,
                rect.width - beside,
                rect.height - 2.0 * half,
            );

            for at in 0..=LINES {
                let share = f32::from(at) / f32::from(LINES);
                let y = (within.bottom() - within.height * share).round();
                let words = Rect::new(rect.x, y - half, beside - on.of(8.0), 2.0 * half);

                on.fill(Rect::new(within.x, y, within.width, thin), line, 0.0);
                on.left(
                    words,
                    &told.resource.told(most * share),
                    Ink::of(faint, behind).small(),
                );
            }

            draw(&curve, most, within, on);
            draw_the_moment(&curve, most, &told, within, on);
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

    draw(&core.curve, 1.0, graph, on);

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

fn draw(curve: &Curve, most: f32, rect: Rect, on: &mut Sketch<'_>) {
    const THICK: f32 = 1.75;
    const BELOW: f32 = 0.05;

    let (accent, thick) = (on.wear.accent, on.of(THICK).max(1.0));
    let columns = rect.width.floor() as usize;
    let height_at = |across: f32| {
        let share = curve.at(across / rect.width.max(1.0))? / most.max(f32::EPSILON);

        Some(rect.bottom() - thick / 2.0 - (rect.height - thick) * share.clamp(0.0, 1.0))
    };
    let mut begun: Option<(usize, Stroke)> = None;

    for column in 0..=columns {
        let here = (column < columns)
            .then(|| Stroke::through(column as f32, thick, height_at))
            .flatten();
        let goes_on = matches!((&begun, &here), (Some((_, before)), Some(now)) if before == now);

        if goes_on {
            continue;
        }

        if let Some((from, stroke)) = begun {
            let (left, wide) = (rect.x.round() + from as f32, (column - from) as f32);

            let below = Rect::new(left, stroke.middle, wide, rect.bottom() - stroke.middle);

            on.faded(below, accent, BELOW, 0.0);

            for Row { top, tall, covered } in stroke.rows {
                on.faded(
                    Rect::new(left, top as f32, wide, tall as f32),
                    accent,
                    covered,
                    0.0,
                );
            }
        }

        begun = here.map(|stroke| (column, stroke));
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
    use super::{Curve, Row, Stroke, columns_for};

    fn covered(stroke: &Stroke) -> f32 {
        stroke
            .rows
            .iter()
            .map(|row| row.covered * row.tall as f32)
            .sum()
    }

    #[test]
    fn a_curve_bends_from_point_to_point_and_never_beyond_them() {
        let curve = Curve {
            points: vec![(0.0, 1.0), (0.25, 1.0), (0.5, 9.0), (0.75, 9.0), (1.0, 4.0)],
        };
        let all: Vec<f32> = (1..=100)
            .map(|at| curve.at(at as f32 / 100.0).unwrap())
            .collect();

        assert!(all.iter().all(|value| (0.999..=9.001).contains(value)));
        assert!(all[24..50].is_sorted());
        assert!((all[49] - 9.0).abs() < 0.001);
    }

    #[test]
    fn a_line_covers_as_much_of_each_pixel_as_it_lies_on() {
        let level = Stroke::through(4.0, 2.0, |_| Some(10.5)).unwrap();
        let part = |top, tall, covered| Row { top, tall, covered };

        assert_eq!(
            level.rows,
            [part(9, 1, 0.5), part(10, 1, 1.0), part(11, 1, 0.5)]
        );

        let slanted = Stroke::through(4.0, 2.0, Some).unwrap();

        assert!((covered(&slanted) - 2.0 * 2.0_f32.sqrt()).abs() < 0.2);
        assert!(slanted.rows.len() >= 3);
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

use std::rc::Rc;

use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use vde_drives::{Disk, Speed};
use vde_toolkit::{
    Drawn, Element, Tone,
    page_head::Quiet,
    soft_graph::{Curve, SoftGraph, draw_in_a_grid},
    widgets::{Icon, Ink, Rect, Size, Sketch},
};
use vde_words::{common, sized};

use super::{drive, head, inset, scrolled, strip};
use crate::{
    app::{Disks, Message},
    bench::Errand,
    draft::stretches_of,
    measured::Tested,
    naming::{name_of, speed_told},
    parts::{View, both_ends, colour_of, fill, in_two_lines, prose, small, text},
    values::rounded_up,
    words,
};

struct Hint {
    speed: String,
    at: String,
    of: String,
}

impl Hint {
    fn draw(&self, (x, y): (f32, f32), within: Rect, on: &mut Sketch<'_>) {
        const AWAY: f32 = 14.0;
        const WIDE: f32 = 190.0;
        const BESIDE: f32 = 11.0;
        const ABOVE: f32 = 8.0;
        const LINE: f32 = 18.0;

        let wear = *on.wear;
        let (away, beside, above) = (on.of(AWAY), on.of(BESIDE), on.of(ABOVE));
        let line = on.of(LINE).max(on.measure.letters(Size::Plain).height);
        let (wide, thin) = (on.of(WIDE).min(within.width), on.thin());

        on.fill(
            Rect {
                x: x.round(),
                width: thin,
                ..within
            },
            wear.faint,
            0.0,
        );

        let left = if x - away - wide >= within.x {
            x - away - wide
        } else {
            (x + away).min(within.right() - wide)
        };
        let tall = 2.0 * line + 2.0 * above;

        let card = Rect {
            x: left.round(),
            y: (y - tall - away)
                .max(within.y + thin)
                .min(within.bottom() - tall)
                .round(),
            width: wide,
            height: tall,
        };

        on.card(card, wear.raised, on.of(8.0));

        let first = Rect {
            x: card.x + beside,
            y: card.y + above,
            width: wide - 2.0 * beside,
            height: line,
        };
        let second = Rect {
            y: first.bottom(),
            ..first
        };
        let (ink, quiet) = (
            Ink::of(wear.text, wear.raised),
            Ink::of(wear.faint, wear.raised).small(),
        );

        on.left(first, &self.speed, ink.bold());
        on.right(first, &self.at, quiet);
        on.left(second, &self.of, quiet);
    }
}

pub fn curve_of(speed: &Speed, points: usize) -> Curve {
    let together = speed.reads.len().div_ceil(points).max(1);
    let all: Vec<(f32, f64)> = speed
        .reads
        .chunks(together)
        .map(|chunk| {
            let many = chunk.len() as f64;
            let sum: f64 = chunk.iter().map(|spot| spot.bytes_a_second).sum();

            (chunk[chunk.len() / 2].at, sum / many)
        })
        .collect();

    stretched_to_both_ends(all, speed)
}

fn stretched_to_both_ends(mut all: Vec<(f32, f64)>, speed: &Speed) -> Curve {
    if let (Some(first), Some(last)) = (speed.reads.first(), speed.reads.last()) {
        if let Some(begin) = all.first_mut() {
            begin.0 = first.at;
        }

        if let Some(end) = all.last_mut().filter(|_| speed.reads.len() > 1) {
            end.0 = last.at;
        }
    }

    Curve::through(all.into_iter().map(|(at, speed)| (at, speed as f32)))
}

pub fn page(app: &Disks, disk: &Disk) -> View {
    let goes = app.measures(disk);
    let has_words = !app.is_looked_at_narrowly();
    let press = match goes {
        Some(number) => Quiet::of(
            "stops",
            Icon::Close,
            common::stop(),
            Some(Message::Stops(number)),
        ),
        None => Quiet::of(
            "tests-the-speed",
            Icon::Play,
            words::measure_speed(),
            (!app.is_busy(disk))
                .then(|| Message::Begins(Box::new(Errand::Measures(Box::new(disk.clone()))))),
        ),
    };

    let press = Quiet { has_words, ..press }.element();

    let (now, before) = app.tests_of(disk);
    let speed = app.speed_of(disk);

    let mut all: Vec<View> = app.underway_on(disk).map(drive::goes_on).collect();

    all.push(inset(facts(app, speed, now)));

    if let Some(speed) = speed.filter(|speed| speed.reads.len() > 1) {
        all.push(Element::gap(16.0));
        all.push(inset(graph(app, disk, speed, (now, before))));
    }

    all.push(Element::gap(16.0));
    all.push(inset(Element::at_most(640.0, about(disk))));

    Element::stacked(vec![
        head::of_a_page_behind(disk, words::speed(), vec![press]),
        scrolled("speed", disk.id(), all),
    ])
}

fn about(disk: &Disk) -> View {
    let is_mounted = disk.parts().iter().any(|part| !part.at.is_empty());

    prose(
        if is_mounted {
            words::measure_about()
        } else {
            words::measure_unmounted()
        },
        Size::Plain,
        Tone::Faint,
    )
}

fn facts(app: &Disks, speed: Option<&Speed>, now: Option<&Tested>) -> View {
    let none = || "\u{2013}".to_owned();
    let milliseconds =
        |seconds: f64| words::milliseconds(vde_words::numbers().shortest(seconds * 1e3, 2));

    let all = [
        (
            words::reads_at(),
            speed.and_then(Speed::reads_at).map(speed_told),
        ),
        (
            words::writes_at(),
            speed.and_then(|speed| speed.writes_at).map(speed_told),
        ),
        (
            words::answers_after(),
            speed
                .and_then(|speed| speed.answers_after)
                .map(|time| milliseconds(time.as_secs_f64())),
        ),
        (words::tested(), now.map(|tested| moment(app, tested))),
    ]
    .map(|(name, told)| {
        fill(
            format!("fact:{name}"),
            in_two_lines(
                small(name, Tone::Faint),
                text(told.unwrap_or_else(none), Size::Plain, Tone::Plain, true),
                (16.0, 18.0),
            ),
        )
    });

    if app.is_looked_at_narrowly() {
        let [reads, writes, answers, tested] = all;

        Element::column(vec![
            Element::apart(12, vec![reads, writes]),
            Element::apart(12, vec![answers, tested]),
        ])
    } else {
        Element::apart(12, all.into())
    }
}

fn moment(app: &Disks, tested: &Tested) -> String {
    let Some(at) = local(tested) else {
        return String::new();
    };

    format!("{}, {}", day_of(app, tested), app.dates.time(at.time()))
}

fn day_of(app: &Disks, tested: &Tested) -> String {
    let Some(at) = local(tested) else {
        return String::new();
    };
    let today = TimeZone::system().to_datetime(Timestamp::now()).date();

    if at.date() == today {
        common::today().to_owned()
    } else if at.year() == today.year() {
        app.dates.day_and_month_in_short(at.date())
    } else {
        app.dates.date_in_short(at.date())
    }
}

fn local(tested: &Tested) -> Option<DateTime> {
    let at = Timestamp::from_second(i64::try_from(tested.at).ok()?).ok()?;

    Some(TimeZone::system().to_datetime(at))
}

fn graph(
    app: &Disks,
    disk: &Disk,
    speed: &Speed,
    (now, before): (Option<&Tested>, Option<&Tested>),
) -> View {
    const POINTS: usize = 40;
    const ABOVE_AND_BELOW: f32 = 300.0;
    const OF_THE_WORK: f32 = 62.0;
    const LEAST: f32 = 180.0;
    const MOST: f32 = 640.0;

    let curve = curve_of(speed, POINTS);
    let under = before
        .map(|before| curve_of(&before.speed, POINTS))
        .filter(|under| under.points().len() > 1);

    let highest = curve
        .highest()
        .max(under.as_ref().map_or(0.0, Curve::highest));
    let most = rounded_up(f64::from(highest));

    let legend = [
        Some(line_of(
            now.map_or_else(|| common::today().to_owned(), |now| day_of(app, now)),
            Tone::Accent,
        )),
        before
            .filter(|_| under.is_some())
            .map(|before| line_of(day_of(app, before), Tone::Faint)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let graph = SoftGraph {
        most: most as f32,
        curve,
        under,
        is_dashed_below: true,
        ..SoftGraph::default()
    };
    let kept = app.kept("speed");
    let pointed = app.pointed;
    let places = places_of(disk);
    let size = disk.size;
    let above_and_below = if app.is_busy(disk) {
        ABOVE_AND_BELOW + OF_THE_WORK
    } else {
        ABOVE_AND_BELOW
    };

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: (app.height - above_and_below).clamp(LEAST, MOST),
        draw: Rc::new(move |rect, on| {
            draw_in_a_grid(&graph, rect, &kept, on);

            let Some((share, down)) = pointed else {
                return;
            };
            let of = places
                .iter()
                .find(|(until, _)| share <= *until)
                .map_or_else(String::new, |(_, name)| name.clone());
            let at = size as f64 * f64::from(share);

            if let Some(speed) = graph.curve.at(share) {
                let hint = Hint {
                    speed: speed_told(f64::from(speed)),
                    at: words::at_place(sized(at as u64)),
                    of,
                };

                let at = (rect.x + rect.width * share, rect.y + rect.height * down);

                hint.draw(at, rect, on);
            }
        }),
    });
    let drawn = Element::LookedAt(
        Rc::new(Message::LooksAtTheCurve),
        Box::new(drawn.stroked(Message::PointsAtTheCurve)),
    );

    Element::stacked(vec![
        Element::row(vec![
            Element::apart(16, legend),
            Element::Spread,
            small(speed_told(most), Tone::Faint),
        ])
        .as_tall(16.0),
        Element::gap(4.0),
        drawn,
        Element::gap(6.0),
        strip::low(app, disk),
        Element::gap(5.0),
        both_ends(words::begin_of_the_drive(), words::end_of_the_drive()),
    ])
}

fn places_of(disk: &Disk) -> Vec<(f32, String)> {
    let whole = disk.size.max(1) as f64;

    stretches_of(disk, None)
        .iter()
        .map(|stretch| {
            let until = (stretch.start + stretch.size) as f64 / whole;

            (until as f32, name_of(stretch))
        })
        .collect()
}

fn line_of(told: String, tone: Tone) -> View {
    const LONG: f32 = 18.0;
    const THICK: f32 = 2.0;

    let drawn = Element::Drawn(Drawn {
        wide: Some(LONG),
        tall: THICK,
        draw: Rc::new(move |rect, on| {
            const DASH: f32 = 4.0;
            const STEP: f32 = 7.0;

            let ink = colour_of(tone, on.wear);

            if tone == Tone::Accent {
                on.fill(rect, ink, rect.height / 2.0);
                return;
            }

            let (dash, step) = (on.of(DASH), on.of(STEP));
            let mut left = rect.x;

            while left < rect.right() {
                on.fill(
                    Rect {
                        x: left,
                        width: dash.min(rect.right() - left),
                        ..rect
                    },
                    ink,
                    0.0,
                );
                left += step;
            }
        }),
    });

    Element::apart(6, vec![drawn, small(told, Tone::Faint)])
}

#[cfg(test)]
mod tests {
    use super::curve_of;
    use crate::tests::speed;

    #[test]
    fn a_curve_of_few_points_still_spans_the_whole_drive() {
        let curve = curve_of(&speed(), 20);
        let points = curve.points();

        assert!(points.len() <= 20);
        assert!(points.first().is_some_and(|(at, _)| *at < 0.001));
        assert!(points.last().is_some_and(|(at, _)| *at > 0.999));
    }
}

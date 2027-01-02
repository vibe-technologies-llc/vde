use std::{rc::Rc, time::Duration};

use vde_toolkit::{
    Drawn, Element, Tone,
    soft_graph::{self, Curve, SoftGraph},
    widgets::Rect,
};
use vde_words::{common, numbers, sized};
use vde_work::name_of;

use super::{
    pane::{Pane, told_in_the_foot},
    parts::{Fresh, fact, inset, rail, title, what_lies_there},
    small,
};
use crate::{
    app::{Archive, ArchiveApp, Message, WorkingState},
    words,
};

pub(super) fn pane(app: &ArchiveApp, archive: &Archive, working: &WorkingState) -> Pane {
    const GRAPH: f32 = 96.0;

    let (done, whole) = working.done_and_whole();
    let share = working.share();
    let mut body = vec![title(&working.title)];

    if working.into.is_some() {
        let coming = app.what_comes();
        let (names, others) = match &archive.making {
            Some(compress) => (vec![(compress.whole_name(), false)], 0),
            None => (coming.names, coming.others),
        };

        body.extend(what_lies_there(
            app,
            &Fresh {
                names,
                others,
                told: percent(share),
                share: Some(share),
            },
        ));
    } else {
        body.push(inset(rail(&working.title, share)));
    }

    body.push(Element::gap(12.0));

    let amount = if archive.making.is_none() && working.reach.is_some() {
        words::fact_extracted()
    } else {
        words::fact_done()
    };
    let speed = working
        .pace
        .speed()
        .map(|speed| words::each_second(sized(speed as u64)));
    let left = working.pace.left(done, whole).map(time_told);

    body.push(inset(graph(app, working, GRAPH)));
    body.push(Element::gap(8.0));

    if whole > 0 {
        body.push(inset(fact(amount, amount_of(done, whole))));
    }

    body.extend(speed.map(|speed| inset(fact(words::fact_speed(), speed))));
    body.extend(left.map(|left| inset(fact(words::fact_time_left(), left))));

    Pane {
        key: "working",
        body,
        foot: vec![
            told_in_the_foot("current", small(current(working), Tone::Faint)),
            Element::button(common::cancel(), Message::StopWork),
        ],
    }
}

fn amount_of(done: u64, whole: u64) -> String {
    let (done, whole) = (sized(done), sized(whole));

    let unit_of = |told: &str| {
        told.rfind(char::is_whitespace)
            .map(|at| told[at..].to_owned())
    };
    let is_same = unit_of(&done) == unit_of(&whole);

    let short = unit_of(&done)
        .filter(|_| is_same)
        .and_then(|unit| done.strip_suffix(&unit).map(str::to_owned));

    words::progress_of(short.unwrap_or(done), whole)
}

fn current(working: &WorkingState) -> String {
    working
        .progress
        .as_ref()
        .map(|progress| name_of(progress.current.as_ref()))
        .unwrap_or_default()
}

pub(super) fn percent(share: f32) -> String {
    words::share_done(numbers().whole((share * 100.0).floor() as u64))
}

pub(super) fn time_told(left: Duration) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 3_600;

    let seconds = left.as_secs_f64().ceil().max(1.0) as u64;

    if seconds < MINUTE {
        words::time_seconds(seconds)
    } else if seconds < HOUR {
        words::time_minutes(seconds.div_ceil(MINUTE))
    } else {
        words::time_hours(seconds.div_ceil(HOUR))
    }
}

fn curve_of(working: &WorkingState) -> (SoftGraph, Option<(f32, f32)>) {
    const ABOVE: f32 = 1.35;

    let points = working.pace.points(working.share());
    let most = points.iter().map(|(_, speed)| *speed).fold(0.0, f32::max) * ABOVE;

    let last = points
        .last()
        .filter(|_| points.len() > 1)
        .map(|(at, speed)| (*at, speed / most.max(1.0)));

    (
        SoftGraph {
            curve: Curve::through(points),
            most: most.max(1.0),
            ..SoftGraph::default()
        },
        last,
    )
}

fn graph(app: &ArchiveApp, working: &WorkingState, tall: f32) -> Element<Message> {
    const DOT: f32 = 8.0;

    let (graph, last) = curve_of(working);
    let kept = app.graph.clone();

    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            soft_graph::draw_in_a_grid(&graph, rect, &kept, on);

            if let Some(at) = last {
                draw_the_end(at, DOT, rect, on);
            }
        }),
    })
}

pub(super) fn spark(app: &ArchiveApp, working: &WorkingState) -> Element<Message> {
    const SIZE: (f32, f32) = (46.0, 28.0);
    const DOT: f32 = 5.0;

    let (graph, last) = curve_of(working);
    let kept = app.graph.clone();

    Element::Drawn(Drawn {
        wide: Some(SIZE.0),
        tall: SIZE.1,
        draw: Rc::new(move |rect, on| {
            soft_graph::draw(&graph, rect, &kept, on);

            if let Some(at) = last {
                draw_the_end(at, DOT, rect, on);
            }
        }),
    })
}

fn draw_the_end(
    (across, up): (f32, f32),
    side: f32,
    rect: Rect,
    on: &mut vde_toolkit::widgets::Sketch<'_>,
) {
    const INSIDE: f32 = 3.0;

    let inside = on.of(INSIDE);
    let within = rect.inset(inside);
    let side = on.of(side).round();
    let accent = on.wear.accent;

    let at = Rect::new(
        within.x + within.width * across.clamp(0.0, 1.0) - side / 2.0,
        within.bottom() - within.height * up.clamp(0.0, 1.0) - side / 2.0,
        side,
        side,
    );

    on.fill(at, accent, side / 2.0);
}

#[cfg(test)]
mod tests {
    use super::amount_of;

    #[test]
    fn a_unit_that_both_amounts_share_is_said_once() {
        vde_words::settle(Some(vde_words::Language::English));

        assert_eq!(amount_of(251_000_000, 348_000_000), "251 of 348 MB");
        assert_eq!(amount_of(900_000, 348_000_000), "900 kB of 348 MB");
    }
}

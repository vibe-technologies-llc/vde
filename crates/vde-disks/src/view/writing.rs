use std::rc::Rc;

use vde_drives::Disk;
use vde_toolkit::{
    Drawn, Element, Tone,
    soft_graph::{Curve, SoftGraph, draw_in_a_grid, looks_like},
    widgets::{Icon, Ink, Rect, Size, mixed},
};
use vde_words::sized;

use super::{
    head, inset, scrolled, spaced,
    strip::{lines_within, percent},
};
use crate::{
    app::Disks,
    bench::{Phase, Underway},
    naming::{speed_told, told_left},
    parts::{View, fill, icon, lined, prose, small, text},
    values::rounded_up,
    words,
};

fn smoothed(all: &[(f32, f64)]) -> Curve {
    const POINTS: usize = 24;

    let together = all.len().div_ceil(POINTS).max(1);

    Curve::through(all.chunks(together).map(|chunk| {
        let many = chunk.len() as f64;
        let at: f64 = chunk.iter().map(|(at, _)| f64::from(*at)).sum();
        let pace: f64 = chunk.iter().map(|(_, pace)| *pace).sum();

        ((at / many) as f32, (pace / many) as f32)
    }))
}

pub fn page(app: &Disks, disk: &Disk, underway: &Underway) -> View {
    let phase = underway.phase();

    Element::stacked(vec![
        head::of_what_is_written(app, disk, underway),
        scrolled(
            "writing",
            disk.id(),
            vec![
                spaced((2.0, 14.0), strip(disk, underway, &phase)),
                inset(pace(app, underway, &phase)),
                Element::gap(14.0),
                inset(steps(&phase)),
                Element::gap(12.0),
                inset(prose(words::writing_goes_on(), Size::Plain, Tone::Faint)),
            ],
        ),
    ])
}

fn strip(disk: &Disk, underway: &Underway, phase: &Phase) -> View {
    const TALL: f32 = 60.0;
    const ROUND: f32 = 8.0;
    const BESIDE: f32 = 10.0;
    const EDGE: f32 = 2.0;
    const DONE: f32 = 0.34;
    const GROUND: f32 = 0.17;

    let share = phase.share;
    let what = if phase.is_verifying {
        words::verifying_the(&disk.name)
    } else {
        underway.what.clone()
    };
    let done = percent(share);
    let bytes = phase
        .bytes
        .map(|(done, whole)| words::done_of(sized(done), sized(whole)))
        .unwrap_or_default();
    let left = underway.left.map(told_left).unwrap_or_default();
    let said = format!("{what}, {done}, {bytes}, {left}");

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let ground = mixed(wear.ground, wear.accent, GROUND);
            let (round, beside, edge) = (on.of(ROUND), on.of(BESIDE), on.of(EDGE));

            on.fill(rect, ground, round);

            let full = Rect {
                width: (rect.width * share).round(),
                ..rect
            };
            let outer = on.clip_within(full);

            on.faded(
                rect,
                wear.accent,
                looks_like(DONE, wear.accent, ground),
                round,
            );

            if share < 1.0 {
                on.fill(
                    Rect {
                        x: full.right() - edge,
                        width: edge,
                        ..rect
                    },
                    wear.accent,
                    0.0,
                );
            }

            on.clip_to(outer);

            let inner = Rect {
                x: rect.x + beside,
                width: (rect.width - 2.0 * beside).max(0.0),
                ..rect
            };
            let behind = mixed(ground, wear.accent, if share > 0.3 { DONE } else { 0.0 });
            let (first, second) = lines_within(inner, on.measure, false);
            let ink = Ink::of(wear.accent_ink, behind);

            let taken = on.right(first, &done, ink.bold());
            let named = Rect {
                width: (first.width - taken - beside).max(0.0),
                ..first
            };

            on.left(named, &what, ink.bold());

            if let Some(second) = second {
                on.left(second, &bytes, ink.small());
                on.right(second, &left, ink.small());
            }
        }),
    })
    .spoken(said)
}

fn pace(app: &Disks, underway: &Underway, phase: &Phase) -> View {
    const TALL: f32 = 250.0;
    const TALL_WHEN_NARROW: f32 = 180.0;

    let curve = smoothed(&underway.pace_of_the_phase());
    let now = underway.pace.last().map(|(_, pace)| speed_told(*pace));
    let most = rounded_up(f64::from(curve.highest()));

    let graph = SoftGraph {
        most: most as f32,
        curve,
        ..SoftGraph::default()
    };
    let has_begun = graph.curve.points().len() > 1;
    let kept = app.kept("pace");

    let name = if phase.is_verifying {
        words::reads_at()
    } else {
        words::writes_at()
    };
    let above = [
        Some(small(name, Tone::Faint)),
        now.map(|now| small(now, Tone::Plain)),
        Some(Element::Spread),
        has_begun.then(|| small(speed_told(most), Tone::Faint)),
    ]
    .into_iter()
    .flatten()
    .collect();

    Element::stacked(vec![
        Element::row(above).as_tall(16.0),
        Element::gap(4.0),
        Element::Drawn(Drawn {
            wide: None,
            tall: if app.is_looked_at_narrowly() {
                TALL_WHEN_NARROW
            } else {
                TALL
            },
            draw: Rc::new(move |rect, on| draw_in_a_grid(&graph, rect, &kept, on)),
        }),
        Element::gap(5.0),
        crate::parts::both_ends(words::begin_of_the_image(), words::end_of_the_image()),
    ])
}

fn steps(phase: &Phase) -> View {
    let writes = if phase.is_verifying {
        step(
            (Icon::Check, Tone::Accent),
            (words::writing(), ""),
            String::new(),
        )
    } else {
        step(
            (Icon::Fetch, Tone::Plain),
            (words::writing(), ""),
            percent(phase.share),
        )
    };
    let verifies = if phase.is_verifying {
        step(
            (Icon::Shield, Tone::Plain),
            (words::verifying(), ""),
            percent(phase.share),
        )
    } else {
        step(
            (Icon::Shield, Tone::Faint),
            (words::verifying(), words::verifying_about()),
            String::new(),
        )
    };

    Element::stacked(vec![writes, verifies])
}

fn step((sign, tone): (Icon, Tone), (name, about): (&str, &str), end: String) -> View {
    let words = if tone == Tone::Faint {
        Tone::Faint
    } else {
        Tone::Plain
    };

    lined(
        format!("line:{name}"),
        36.0,
        Element::apart(
            12,
            vec![
                icon(sign, 16.0, tone),
                text(name, Size::Plain, words, false),
                fill(format!("step:{name}"), small(about, Tone::Faint)),
                text(end, Size::Plain, words, false),
            ],
        ),
    )
}

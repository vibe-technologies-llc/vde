use std::rc::Rc;

use vde_toolkit::{
    Area, Drawn, Element, Ground, Setting, Steered, Tone, Way,
    widgets::{Ink, Number, Rect, Size, Sketch, mixed},
};

use super::parts::{Segment, View, fill, fixed, rail_of, segments, text};
use crate::{
    app::{FetchApp, Limited, Message},
    fetches::{DAYS, HOURS, Hour, Week},
    words,
};

const CELL: f32 = 20.0;
const BETWEEN: f32 = 3.0;
const NAMES: f32 = 43.0;
const MOST_MEGABYTES: f64 = 10_000.0;
const MEGABYTES: &str = "MB/s";

pub fn view(app: &FetchApp) -> View {
    const AROUND: (f32, f32) = (24.0, 16.0);
    const WIDEST: f32 = 1000.0;

    let limits = &app.prefs.limits;
    let downloads = |value| Message::Limits(Limited::Down(value));
    let uploads = |value| Message::Limits(Limited::Up(value));

    let mut all = vec![
        text(words::speed_limits(), Size::Large, Tone::Plain, true),
        Element::gap(12.0),
        row(
            (words::download_speed(), unless_limited(limits.down)),
            megabytes(limits.down),
            downloads,
        ),
        Element::gap(8.0),
        row(
            (words::upload_speed(), unless_limited(limits.up)),
            megabytes(limits.up),
            uploads,
        ),
        Element::gap(8.0),
        row(
            (words::at_once(), words::at_once_about()),
            Number {
                value: f64::from(limits.at_once),
                least: 1.0,
                most: 20.0,
                unit: "",
                ..megabytes(0)
            },
            |value| Message::Limits(Limited::AtOnce(value)),
        ),
        Element::gap(8.0),
        card(
            "schedule",
            Element::setting(
                words::schedule(),
                words::schedule_about(),
                Setting::Switch {
                    is_on: limits.has_schedule,
                    turned: Message::Limits(Limited::Schedule),
                },
                None,
            ),
        ),
    ];

    if limits.has_schedule {
        all.extend([
            Element::gap(16.0),
            brushes(app.brushing.with),
            Element::gap(12.0),
            hours(app),
            Element::gap(4.0),
            week(app),
        ]);
    }

    Element::scrolled(
        "speed limits",
        Element::around(
            AROUND.0,
            AROUND.1,
            Element::page_as_wide_as(WIDEST, Element::stacked(all)),
        ),
    )
}

pub(super) fn unless_limited(value: u32) -> &'static str {
    if value == 0 { words::unlimited() } else { "" }
}

pub(super) fn megabytes(value: u32) -> Number {
    Number {
        value: f64::from(value),
        least: 0.0,
        most: MOST_MEGABYTES,
        step: 1.0,
        unit: MEGABYTES,
        is_whole: true,
        is_slid: false,
        is_said_at_the_end: false,
    }
}

pub(super) fn row((name, about): (&str, &str), number: Number, means: fn(u32) -> Message) -> View {
    const TALL: (f32, f32) = (44.0, 50.0);

    let mut words = vec![Element::text(name)];

    if !about.is_empty() {
        words.push(super::parts::small(about, Tone::Faint));
    }

    let inner = Element::row(vec![
        fill(format!("words {name}"), Element::Several(Way::Flush, words)),
        Element::spinner(format!("number {name}"), name, number, move |value| {
            means(value as u32)
        }),
    ]);

    Area {
        ground: Ground::Card,
        around: (12.0, 4.0),
        least: if about.is_empty() { TALL.0 } else { TALL.1 },
        ..Area::of(format!("limit {name}"), inner)
    }
    .into()
}

fn card(key: &str, inner: View) -> View {
    Area {
        ground: Ground::Card,
        around: (12.0, 4.0),
        least: 50.0,
        ..Area::of(key, inner)
    }
    .into()
}

fn brushes(chosen: Hour) -> View {
    const SWATCH: f32 = 12.0;

    let all = [
        (Hour::Unlimited, words::unlimited()),
        (Hour::Limited, words::limited()),
        (Hour::Paused, words::paused()),
    ]
    .into_iter()
    .map(|(hour, name)| Segment {
        sign: Some(Element::Drawn(Drawn {
            wide: Some(SWATCH),
            tall: SWATCH,
            draw: Rc::new(move |rect, on| {
                let radius = on.of(3.0);

                draw_an_hour(hour, rect, radius, on);
            }),
        })),
        name: name.to_owned(),
        is_chosen: hour == chosen,
        means: Message::Brush(hour),
    })
    .collect();

    Element::row(vec![segments("brushes", all, false), Element::Spread])
}

fn names_wide(app: &FetchApp) -> f32 {
    (NAMES * app.grown()).round()
}

fn hours(app: &FetchApp) -> View {
    const TALL: f32 = 16.0;
    const EVERY: usize = 6;

    let told = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(|rect, on| {
            let ink = Ink::of(on.wear.faint, on.wear.ground).small();

            for hour in (0..HOURS).step_by(EVERY) {
                let cell = cell_of(rect, (0, hour), rect.height, on);

                on.left(
                    Rect {
                        width: on.of(60.0),
                        ..cell
                    },
                    &format!("{hour:02}:00"),
                    ink,
                );
            }
        }),
    });

    Element::joined(vec![
        Element::blank(names_wide(app), TALL),
        fill("hours", told),
    ])
}

fn week(app: &FetchApp) -> View {
    let tall = CELL * DAYS as f32 + BETWEEN * (DAYS - 1) as f32;
    let days = [
        words::monday(),
        words::tuesday(),
        words::wednesday(),
        words::thursday(),
        words::friday(),
        words::saturday(),
        words::sunday(),
    ];

    let names = Element::Drawn(Drawn {
        wide: Some(names_wide(app)),
        tall,
        draw: Rc::new(move |rect, on| {
            let ink = Ink::of(on.wear.faint, on.wear.ground).small();
            let (cell, step) = (on.of(CELL), on.of(CELL + BETWEEN));

            for (at, day) in days.iter().enumerate() {
                let line = Rect {
                    y: rect.y + at as f32 * step,
                    height: cell,
                    ..rect
                };

                on.left(line, day, ink);
            }
        }),
    });
    let (week, stands_at): (Week, _) = (app.prefs.limits.week.clone(), app.brushing.stands_at);

    let (day, hour) = stands_at;

    let told = format!(
        "{} {hour:02}:00, {}",
        days[day],
        name_of_an_hour(week.hour(day, hour))
    );
    let cells = Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            const ROUND: f32 = 4.0;

            let (tall, radius) = (on.of(CELL), on.of(ROUND));

            for at in (0..DAYS).flat_map(|day| (0..HOURS).map(move |hour| (day, hour))) {
                let cell = cell_of(rect, at, tall, on);

                draw_an_hour(week.hour(at.0, at.1), cell, radius, on);
            }
        }),
    })
    .stroked(Message::Paints)
    .steered(Steered {
        key: "week".to_owned(),
        name: words::schedule().to_owned(),
        told,
        is_holding: false,
        said: Rc::new(Message::Steers),
    });

    Element::joined(vec![
        fixed("days", names_wide(app), names),
        fill("week", cells),
    ])
}

fn cell_of(rect: Rect, (day, hour): (usize, usize), tall: f32, on: &Sketch<'_>) -> Rect {
    let between = on.of(BETWEEN);
    let step = (rect.width + between) / HOURS as f32;

    let (left, right) = (
        (rect.x + hour as f32 * step).round(),
        (rect.x + (hour + 1) as f32 * step - between).round(),
    );

    Rect::new(
        left,
        rect.y + day as f32 * (tall + between),
        right - left,
        tall,
    )
}

fn draw_an_hour(hour: Hour, cell: Rect, radius: f32, on: &mut Sketch<'_>) {
    const EDGE: f32 = 1.5;

    let rail = rail_of(on.wear);

    match hour {
        Hour::Unlimited => on.fill(cell, rail, radius),

        Hour::Limited => {
            let accent = mixed(on.wear.ground, on.wear.accent, 0.52);

            on.fill(cell, accent, radius);
        }

        Hour::Paused => {
            let edge = on.of(EDGE).max(1.0);

            on.border(cell, rail, radius, edge);
        }
    }
}

fn name_of_an_hour(hour: Hour) -> &'static str {
    match hour {
        Hour::Unlimited => words::unlimited(),
        Hour::Limited => words::limited(),
        Hour::Paused => words::paused(),
    }
}

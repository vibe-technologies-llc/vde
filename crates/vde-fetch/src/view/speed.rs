use std::rc::Rc;

use vde_toolkit::{
    Area, Drawn, Element, Room, Steered, Tone,
    page_head::{BESIDE_THE_WORDS, PageHead},
    widgets::{Ink, Number, Rect, Size, Sketch, mixed},
};
use vde_words::sized;

use super::{
    AROUND, graph, has_room,
    parts::{Lie, View, bold, choices, facts, fill, fixed, small, text},
};
use crate::{
    app::{FetchApp, Limited, Message, Stretch},
    fetches::{DAYS, HOURS, Hour, Week},
    words,
};

const CELL: f32 = 14.0;
const BETWEEN: f32 = 2.0;
const NAMES: f32 = 36.0;
const MOST_MEGABYTES: f64 = 10_000.0;
const MEGABYTES: &str = "MB/s";

pub fn view(app: &FetchApp) -> View {
    const WIDEST: f32 = 1200.0;

    let mut all = vec![
        past(app),
        Element::gap(10.0),
        limits(app),
        Element::gap(8.0),
        schedule(app),
    ];

    if app.prefs.limits.has_schedule {
        all.extend([hours(app), Element::gap(2.0), week(app)]);
    }

    all.push(Element::gap(AROUND));

    Element::stacked(vec![
        head(app),
        Element::scrolled(
            "speed",
            Element::around(
                AROUND,
                0.0,
                Element::page_as_wide_as(WIDEST, Element::stacked(all)),
            ),
        ),
    ])
}

fn head(app: &FetchApp) -> View {
    const WORDS: f32 = 98.0;
    const BETWEEN_THEM: f32 = 40.0;

    let stretches = Stretch::ALL
        .into_iter()
        .map(|stretch| {
            (
                name_of(stretch).to_owned(),
                app.stretch == stretch,
                Message::LooksBack(stretch),
            )
        })
        .collect();

    PageHead {
        name: text(words::speed(), Size::Large, Tone::Plain, true),
        ..PageHead::of(
            "",
            vec![fixed(
                "stretches",
                WORDS * app.grown() + BETWEEN_THEM + BESIDE_THE_WORDS,
                Element::with_room(
                    Room {
                        after: BESIDE_THE_WORDS,
                        ..Room::default()
                    },
                    choices(stretches),
                ),
            )],
        )
    }
    .element()
}

fn name_of(stretch: Stretch) -> &'static str {
    match stretch {
        Stretch::Minute => words::one_minute(),
        Stretch::FiveMinutes => words::five_minutes(),
        Stretch::Hour => words::one_hour(),
    }
}

fn past(app: &FetchApp) -> View {
    const TALL: f32 = 210.0;
    const LITTLE_ROOM: f32 = 560.0;
    const TALL_IN_LITTLE_ROOM: f32 = 120.0;

    let by_second = |speed| words::by_second(sized(speed));
    let highest = app.past.iter().map(|pace| pace.down).max();
    let ago = match app.stretch {
        Stretch::Minute => words::minute_ago(),
        Stretch::FiveMinutes => words::five_minutes_ago(),
        Stretch::Hour => words::hour_ago(),
    };

    let tall = if app.size.1 > 0.0 && app.size.1 < LITTLE_ROOM * app.grown() {
        TALL_IN_LITTLE_ROOM
    } else {
        TALL
    };
    let told = facts(
        "facts of the speed",
        (Lie::Together, app.grown()),
        vec![
            (words::download(), by_second(app.told.speed)),
            (words::upload(), by_second(app.told.up)),
            (words::highest(), by_second(highest.unwrap_or_default())),
        ],
    );

    Element::stacked(vec![
        told,
        Element::gap(12.0),
        graph::of(
            &app.past,
            (tall, 4, app.grown()),
            (ago, app.graphs.of_all.clone()),
        ),
    ])
}

fn limits(app: &FetchApp) -> View {
    const ROOM_FOR_BOTH: f32 = 560.0;
    const BETWEEN_BOTH: u16 = 48;

    let limits = &app.prefs.limits;
    let count = |value: u32, most: f64| Number {
        value: f64::from(value),
        least: 1.0,
        most,
        unit: "",
        ..megabytes(0)
    };

    let speeds = vec![
        row(words::download_limit(), megabytes(limits.down), |value| {
            Message::Limits(Limited::Down(value))
        }),
        row(words::upload_limit(), megabytes(limits.up), |value| {
            Message::Limits(Limited::Up(value))
        }),
    ];
    let counts = vec![
        row(words::at_once(), count(limits.at_once, 20.0), |value| {
            Message::Limits(Limited::AtOnce(value))
        }),
        row(
            words::connections_by_server(),
            count(limits.by_server, 16.0),
            |value| Message::Limits(Limited::ByServer(value)),
        ),
    ];

    if !has_room(app, ROOM_FOR_BOTH) {
        return Element::stacked(speeds.into_iter().chain(counts).collect());
    }

    Element::apart(
        BETWEEN_BOTH,
        vec![
            fill("limits of the speed", Element::stacked(speeds)),
            fill("limits of the count", Element::stacked(counts)),
        ],
    )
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

pub(super) fn row(name: &str, number: Number, means: fn(u32) -> Message) -> View {
    const TALL: f32 = 38.0;

    let is_unlimited = number.unit == MEGABYTES && number.value == 0.0;
    let mut inner = vec![fill(format!("words {name}"), Element::text(name))];

    if is_unlimited {
        inner.push(small(words::unlimited(), Tone::Faint));
    }

    inner.push(Element::spinner(
        format!("number {name}"),
        name,
        number,
        move |value| means(value as u32),
    ));

    Area {
        least: TALL,
        ..Area::of(format!("limit {name}"), Element::row(inner))
    }
    .into()
}

fn schedule(app: &FetchApp) -> View {
    const TALL: f32 = 44.0;
    const SWITCH: f32 = 40.0;
    const AS_WIDE_AS_THE_WORDS: f32 = 188.0;

    let has_schedule = app.prefs.limits.has_schedule;
    let brushes = [
        (Hour::Unlimited, words::unlimited()),
        (Hour::Limited, words::limited()),
        (Hour::Paused, words::paused()),
    ]
    .into_iter()
    .map(|(hour, name)| {
        (
            name.to_owned(),
            app.brushing.with == hour,
            Message::Brush(hour),
        )
    })
    .collect();
    let mut inner = vec![fill("name of the schedule", bold(words::schedule()))];

    if has_schedule {
        inner.push(Element::at_most(
            AS_WIDE_AS_THE_WORDS * app.grown(),
            choices(brushes),
        ));
    }

    inner.push(fixed(
        "turns the schedule",
        SWITCH,
        Element::switch("", has_schedule, Message::Limits(Limited::Schedule))
            .called(words::schedule()),
    ));

    Area {
        least: TALL,
        ..Area::of("schedule", Element::apart(16, inner))
    }
    .into()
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
    let high = (CELL * app.grown()).round();
    let tall = high * DAYS as f32 + BETWEEN * (DAYS - 1) as f32;
    let names_by_day = [
        words::monday(),
        words::tuesday(),
        words::wednesday(),
        words::thursday(),
        words::friday(),
        words::saturday(),
        words::sunday(),
    ];
    let order: [usize; DAYS] = std::array::from_fn(|row| app.day_of_row(row));

    let days: [&'static str; DAYS] = order.map(|day| names_by_day[day]);

    let names = Element::Drawn(Drawn {
        wide: Some(names_wide(app)),
        tall,
        draw: Rc::new(move |rect, on| {
            let ink = Ink::of(on.wear.faint, on.wear.ground).small();
            let (cell, step) = (on.of(high), on.of(high + BETWEEN));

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

    let (row, hour) = stands_at;
    let day = order[row];

    let told = format!(
        "{} {hour:02}:00, {}",
        days[row],
        name_of_an_hour(week.hour(day, hour))
    );
    let cells = Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            const ROUND: f32 = 3.0;

            let (tall, radius) = (on.of(high), on.of(ROUND));

            for at in (0..DAYS).flat_map(|row| (0..HOURS).map(move |hour| (row, hour))) {
                let cell = cell_of(rect, at, tall, on);

                draw_an_hour(week.hour(order[at.0], at.1), cell, radius, on);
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
    const TINTED: f32 = 0.62;

    let wear = *on.wear;

    match hour {
        Hour::Unlimited => on.fill(cell, wear.raised, radius),

        Hour::Limited => {
            on.fill(cell, mixed(wear.ground, wear.accent, TINTED), radius);
        }

        Hour::Paused => {
            let edge = on.thin();

            on.border(cell, wear.line, radius, edge);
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

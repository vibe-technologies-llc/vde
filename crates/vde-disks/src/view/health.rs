use std::rc::Rc;

use vde_drives::{Deed, Disk, Reading, Readings, Test, Unit};
use vde_toolkit::{
    Area, Drawn, Element, Room, Tone, Wide,
    page_head::{Quiet, parting},
    soft_graph::{Curve, Kept, SoftGraph, draw, draw_in_a_grid},
    widgets::{Entry, Icon, Ink, Rect, Size},
};
use vde_words::{common, mid_sentence, sized};

use super::{
    BEFORE_THE_PAGE, Laid, WITHIN_THE_BAR,
    drive::{goes_on, warning},
    head, hollow, inset, laid, spaced,
};
use crate::{
    app::{Disks, Message, Period},
    bench::Errand,
    history::Sample,
    naming::warmth_told,
    parts::{View, both_ends, colour_of, icon, lined, pair, small, text},
    values::{Value, rounded_up},
    words,
};

const LEAST: f32 = 600.0;

struct Columns {
    past: Option<f32>,
    change: Option<f32>,
    now: f32,
}

impl Columns {
    fn of(app: &Disks) -> Self {
        const NAME: f32 = 190.0;
        const PAST: f32 = 150.0;
        const CHANGE: f32 = 120.0;
        const NOW: f32 = 120.0;

        let room = app.room() - app.as_wide_as_its_text(NAME + NOW);
        let (past, change) = (
            app.as_wide_as_its_text(PAST),
            app.as_wide_as_its_text(CHANGE),
        );

        Self {
            change: (room >= change).then_some(change),
            past: (room >= change + past).then_some(past),
            now: app.as_wide_as_its_text(NOW),
        }
    }
}

pub fn page(app: &Disks, disk: &Disk) -> View {
    let Some(health) = &disk.health else {
        return Element::stacked(vec![
            head::of_a_page_behind(disk, words::health(), Vec::new()),
            hollow(
                app.height - BEFORE_THE_PAGE,
                (Icon::Shield, words::no_health(), words::no_health_about()),
                Vec::new(),
            ),
        ]);
    };
    let readings = app.readings_of(disk);
    let known = Value::known_of(disk, readings);
    let chosen = app
        .value
        .filter(|chosen| known.iter().any(|(value, _)| value == chosen))
        .or_else(|| Value::first_to_look_at(&known));
    let samples = app
        .history
        .of(disk)
        .map_or(&[][..], |past| past.since(u64::from(app.period.days())));

    let mut above: Vec<View> = warning(app, disk).into_iter().collect();

    above.extend(app.underway_on(disk).map(goes_on));
    above.push(Element::with_room(
        Room {
            after: WITHIN_THE_BAR,
            below: 8.0,
            ..Room::default()
        },
        Element::row(
            [period(app.period), Element::Spread]
                .into_iter()
                .chain(last_test(health.test))
                .collect(),
        ),
    ));

    if let Some((value, now)) = known
        .iter()
        .find(|(value, _)| Some(*value) == chosen)
        .copied()
    {
        above.push(spaced((0.0, 8.0), past_of(app, (value, now), samples)));
    }

    let (heads, rows) = table(app, disk.id(), (&known, chosen), samples);
    let all_values = readings
        .filter(|readings| !readings.all.is_empty())
        .map(|readings| everything(app, readings));

    laid(
        app,
        ("health", disk.id()),
        head::of_a_page_behind(disk, words::health(), commands(app, disk, health.test)),
        Laid {
            below: [rows].into_iter().chain(all_values).collect(),
            above,
            heads,
        },
        LEAST,
    )
}

fn commands(app: &Disks, disk: &Disk, test: Test) -> Vec<View> {
    let has_words = !app.is_looked_at_narrowly();
    let does = |deed: Deed| Some(Message::Begins(Box::new(Errand::Does(deed))));
    let tests = |is_thorough| {
        does(Deed::Test {
            disk: Box::new(disk.clone()),
            is_thorough,
        })
    };
    let quiet = |key, sign, text: &str, means| {
        Quiet {
            has_words,
            ..Quiet::of(key, sign, text, means)
        }
        .element()
    };

    let mut all = if matches!(test, Test::Goes { .. }) {
        let stops = does(Deed::StopTheTest(Box::new(disk.clone())));

        vec![quiet("stops", Icon::Close, common::stop(), stops)]
    } else {
        let long = quiet(
            "tests-thoroughly",
            Icon::Hourglass,
            words::test_thoroughly(),
            tests(true),
        );

        vec![
            quiet(
                "tests-shortly",
                Icon::Play,
                words::test_shortly(),
                tests(false),
            ),
            if has_words {
                long.told(words::tests_about())
            } else {
                long
            },
        ]
    };

    all.extend([
        parting(),
        Quiet {
            has_words: false,
            ..Quiet::of(
                "looks-again",
                Icon::Restart,
                words::look_again(),
                does(Deed::LookAtTheHealth(Box::new(disk.clone()))),
            )
        }
        .element(),
        Element::blank(1.0, 1.0),
    ]);
    all
}

fn period_called(period: Period) -> &'static str {
    match period {
        Period::Quarter => words::three_months(),
        Period::HalfAYear => words::six_months(),
        Period::Year => words::one_year(),
    }
}

fn began(period: Period) -> &'static str {
    match period {
        Period::Quarter => words::three_months_ago(),
        Period::HalfAYear => words::six_months_ago(),
        Period::Year => words::one_year_ago(),
    }
}

fn period(shown: Period) -> View {
    let entries = Period::ALL
        .into_iter()
        .map(|period| Entry {
            text: period_called(period).to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
            icon: if period == shown {
                Icon::Check
            } else {
                Icon::Blank
            },
            means: Message::LooksAtTheLast(period),
        })
        .collect::<Vec<_>>();

    Area {
        wide: Wide::Snug,
        around: (WITHIN_THE_BAR, 3.0),
        menu: Some(Rc::new(move || vec![entries.clone()])),
        ..Area::of(
            "period",
            Element::apart(
                6,
                vec![
                    Element::text(period_called(shown)),
                    icon(Icon::Down, 12.0, Tone::Faint),
                ],
            ),
        )
    }
    .into()
}

fn last_test(test: Test) -> Vec<View> {
    let (told, tone) = match test {
        Test::Never => return Vec::new(),

        Test::Goes { left } => {
            let share = u32::from(100 - left.min(100));

            return vec![small(words::test_goes_on(share), Tone::Faint)];
        }

        Test::Passed => (words::no_errors(), Tone::Faint),
        Test::Failed => (words::errors_found(), Tone::Danger),
        Test::Broken => (words::not_completed(), Tone::Faint),
    };

    vec![Element::apart(
        4,
        vec![
            small(words::last_self_test_was(), Tone::Faint),
            small(mid_sentence(told), tone),
        ],
    )]
}

fn curve_of(value: Value, samples: &[Sample], period: Period) -> (Curve, (f64, f64)) {
    const POINTS: usize = 24;

    let newest = samples.last().map_or(0, |sample| sample.day);
    let days = f64::from(period.days());

    let all: Vec<(f64, f64)> = samples
        .iter()
        .filter_map(|sample| {
            let at = 1.0 - (newest - sample.day) as f64 / days;

            Some((at, value.on(sample)?))
        })
        .collect();
    let highest = all.iter().map(|(_, amount)| *amount).fold(0.0, f64::max);

    let lowest = all
        .iter()
        .map(|(_, amount)| *amount)
        .fold(f64::MAX, f64::min)
        .min(highest);

    let (from, to) = if value.begins_at_nothing() {
        (0.0, rounded_up(highest))
    } else {
        (lowest, highest)
    };

    let wide = (to - from).max(f64::EPSILON);
    let together = all.len().div_ceil(POINTS).max(1);
    let last = all.last().copied();

    let points = all
        .chunks(together)
        .map(|chunk| chunk[0])
        .chain(last.filter(|_| together > 1))
        .map(|(at, amount)| (at as f32, ((amount - from) / wide) as f32));

    (Curve::through(points), (from, to))
}

fn past_of(app: &Disks, (value, now): (Value, f64), samples: &[Sample]) -> View {
    const TALL: f32 = 130.0;

    let (curve, (from, to)) = curve_of(value, samples, app.period);
    let is_known = curve.points().len() > 1;
    let graph = SoftGraph {
        curve,
        tone: tone_of_a_curve(value, now, Tone::Accent),
        ..SoftGraph::default()
    };
    let kept = app.kept("history");

    let most = if !is_known {
        String::new()
    } else if value.begins_at_nothing() {
        value.told(to)
    } else {
        words::from_to(value.told(from), value.told(to))
    };

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            draw_in_a_grid(&graph, rect, &kept, on);

            if !is_known {
                let ink = Ink::of(on.wear.faint, on.wear.ground);

                on.middle(rect, words::history_comes(), ink);
            }
        }),
    });

    Element::stacked(vec![
        both_ends(value.name(), most),
        Element::gap(4.0),
        drawn,
        Element::gap(5.0),
        both_ends(began(app.period), common::today()),
    ])
}

fn tone_of_a_curve(value: Value, now: f64, usual: Tone) -> Tone {
    match value.tone(now) {
        Tone::Plain => usual,
        tone => tone,
    }
}

fn table(
    app: &Disks,
    disk: &str,
    (known, chosen): (&[(Value, f64)], Option<Value>),
    samples: &[Sample],
) -> (View, View) {
    let columns = Columns::of(app);
    let rows = known
        .iter()
        .flat_map(|(value, now)| {
            let row = row(
                app,
                (*value, *now),
                samples,
                &columns,
                chosen == Some(*value),
            );

            [row, Element::gap(1.0)]
        })
        .collect();

    (
        heads(app, &columns),
        Element::around(
            0.0,
            4.0,
            Element::with_one_mark(format!("values of {disk}"), Element::stacked(rows)),
        ),
    )
}

fn heads(app: &Disks, columns: &Columns) -> View {
    const TALL: f32 = 32.0;

    let head = |text: &str, wide, is_at_the_end| (text.to_owned(), wide, is_at_the_end);
    let all: Vec<(String, f32, bool)> = [
        columns
            .past
            .map(|wide| head(period_called(app.period), wide, false)),
        columns.change.map(|wide| head(words::change(), wide, true)),
        Some(head(words::now(), columns.now, true)),
    ]
    .into_iter()
    .flatten()
    .collect();

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let ink = Ink::of(on.wear.faint, on.wear.ground).small().bold();
            let taken: f32 = all.iter().map(|(_, wide, _)| on.of(*wide)).sum();
            let mut left = rect.right() - taken;

            on.left(
                within(rect, (rect.x, rect.width - taken), on.of(11.0)),
                words::value(),
                ink,
            );

            for (text, wide, is_at_the_end) in &all {
                let wide = on.of(*wide);
                let cell = within(rect, (left, wide), on.of(11.0));

                if *is_at_the_end {
                    on.right(cell, text, ink);
                } else {
                    on.left(cell, text, ink);
                }

                left += wide;
            }
        }),
    })
}

fn within(row: Rect, (left, wide): (f32, f32), aside: f32) -> Rect {
    Rect {
        x: left + aside,
        width: (wide - 2.0 * aside).max(0.0),
        ..row
    }
}

fn row(
    app: &Disks,
    (value, now): (Value, f64),
    samples: &[Sample],
    columns: &Columns,
    is_chosen: bool,
) -> View {
    const TALL: f32 = 31.0;
    const CURVE: f32 = 20.0;
    const ASIDE: f32 = 11.0;

    let (curve, _) = curve_of(value, samples, app.period);
    let quiet = if is_chosen { Tone::Accent } else { Tone::Faint };
    let plain = if is_chosen { Tone::Accent } else { Tone::Plain };
    let tone = match value.tone(now) {
        Tone::Plain => plain,
        tone => tone,
    };
    let is_bold = value.is_a_flaw() && now > 0.0;

    let grown = value
        .grown_by(samples)
        .map_or_else(String::new, |grown| words::grew_by(value.told(grown)));
    let told = value.told(now);
    let said = [value.name(), &*told, &*grown]
        .into_iter()
        .filter(|told| !told.is_empty())
        .collect::<Vec<_>>()
        .join(", ");

    let graph = SoftGraph {
        curve,
        tone: tone_of_a_curve(value, now, quiet),
        ..SoftGraph::default()
    };
    let kept: Kept = app.kept(value.name());
    let (past, change, wide_now) = (columns.past, columns.change, columns.now);

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let (aside, behind) = (on.of(ASIDE), on.wear.ground);
            let mut right = rect.right();

            let mut cell = |wide: f32| {
                right -= wide;
                within(rect, (right, wide), aside)
            };

            let at_now = cell(on.of(wide_now));
            let ink = Ink::of(colour_of(tone, on.wear), behind).bold_if(is_bold);

            on.right(at_now, &told, ink);

            if let Some(wide) = change {
                let ink = if is_bold {
                    ink
                } else {
                    Ink::of(colour_of(quiet, on.wear), behind)
                };

                on.right(cell(on.of(wide)), &grown, ink);
            }

            if let Some(wide) = past {
                let at = cell(on.of(wide));
                let tall = on.of(CURVE);

                draw(&graph, at.centered(at.width, tall), &kept, on);
            }

            let name = within(rect, (rect.x, right - rect.x), aside);

            on.left(
                name,
                value.name(),
                Ink::of(colour_of(plain, on.wear), behind),
            );
        }),
    })
    .spoken(said);

    Area {
        least: TALL,
        is_chosen,
        means: Some(Message::LooksAtTheValue(value)),
        ..Area::of(format!("value:{}", value.name()), drawn)
    }
    .into()
}

fn everything(app: &Disks, readings: &Readings) -> View {
    let told: Vec<View> = readings
        .all
        .iter()
        .map(|reading| {
            let tone = if reading.is_failing {
                Tone::Danger
            } else {
                Tone::Plain
            };

            pair(
                &name_of(reading),
                &value_of(reading),
                (tone, reading.is_failing),
            )
        })
        .collect();

    let all = if app.is_looked_at_narrowly() {
        Element::stacked(told)
    } else {
        let half = told.len().div_ceil(2);
        let mut first = told;

        let second = first.split_off(half);
        let column = |key: &str, rows| {
            Element::from(Area {
                wide: Wide::Stretched,
                is_from_the_top: true,
                ..Area::of(key, Element::stacked(rows))
            })
        };

        Element::apart(
            32,
            vec![
                column("first-half-of-all", first),
                column("second-half-of-all", second),
            ],
        )
    };

    inset(Element::stacked(vec![
        Element::gap(12.0),
        lined(
            "head-of-all-values",
            30.0,
            text(words::all_readings(), Size::Small, Tone::Faint, true),
        ),
        all,
    ]))
}

fn name_of(reading: &Reading) -> String {
    let name = reading.name.replace(['-', '_'], " ");
    let mut letters = name.chars();

    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

fn value_of(reading: &Reading) -> String {
    const HOUR: i64 = 60 * 60 * 1000;
    const FREEZES_AT: f64 = 273.15;

    let numbers = vde_words::numbers();
    let value = reading.value.max(0);

    match reading.unit {
        Unit::Milliseconds if value >= HOUR => {
            words::hours(numbers.whole((value / HOUR).unsigned_abs()))
        }

        Unit::Milliseconds => words::milliseconds(numbers.whole(value.unsigned_abs())),
        Unit::Millikelvin => warmth_told(value as f64 / 1e3 - FREEZES_AT),
        Unit::Bytes => sized(value.unsigned_abs()),
        Unit::Sectors | Unit::Plain => numbers.whole(value.unsigned_abs()),
    }
}

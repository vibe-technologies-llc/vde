use vde_drives::{Deed, Disk, Reading, Readings, Test, Unit, Verdict};
use vde_toolkit::{
    Area, Element, Ground, Tone,
    widgets::{Icon, Size},
};
use vde_words::{common, sized};

use super::title;
use crate::{
    app::{Disks, Message, Page},
    bench::Errand,
    history::Past,
    naming::{speed_told, verdict_told, warmth_told},
    parts::{
        View, badge, button, card, fill, graph, main_button, pair, prose, row_of_a_card, small,
        text,
    },
    words,
};

pub fn view(app: &Disks, disk: &Disk) -> View {
    let does = |deed: Deed| Message::Begins(Box::new(Errand::Does(deed)));
    let looks = disk
        .health
        .is_some()
        .then(|| does(Deed::LookAtTheHealth(Box::new(disk.clone()))));
    let mut all = vec![Element::row(
        [
            Some(button(
                Some(Icon::Back),
                words::back(),
                Some(Message::Goes(Page::Drive)),
            )),
            Some(fill("title", title(&disk.name))),
            looks.map(|looks| button(Some(Icon::Restart), words::look_again(), Some(looks))),
        ]
        .into_iter()
        .flatten()
        .collect(),
    )];

    if let (Some(health), Some(verdict)) = (&disk.health, app.verdict(disk)) {
        let readings = app.readings_of(disk);

        all.push(told_in_short(app, disk, verdict, health.test));
        all.extend(readings.map(|readings| numbers(disk, readings)));
        all.extend(app.history.of(disk).and_then(change));
    } else {
        all.push(card(
            "no-health",
            vec![row_of_a_card(
                "no-health-row",
                52.0,
                vec![
                    badge(Icon::Info, Tone::Faint),
                    fill(
                        "no-health-told",
                        Element::close(vec![
                            text(words::no_health(), Size::Plain, Tone::Plain, true),
                            small(words::no_health_about(), Tone::Faint),
                        ]),
                    ),
                ],
            )],
        ));
    }

    all.push(speed(app, disk));

    if let Some(readings) = app
        .readings_of(disk)
        .filter(|readings| !readings.all.is_empty())
    {
        all.push(everything(readings));
    }

    Element::column(all)
}

fn told_in_short(app: &Disks, disk: &Disk, verdict: Verdict, test: Test) -> View {
    let used = app
        .readings_of(disk)
        .and_then(|readings| readings.life_used);
    let is_worn_out = used.is_some_and(|used| used >= 100);

    let (sentence, about) = match verdict {
        Verdict::Good => (words::is_healthy(), words::is_healthy_about()),
        Verdict::Watch if is_worn_out => (words::is_worn(), words::is_worn_about()),
        Verdict::Watch => (words::is_worth_watching(), words::is_worth_watching_about()),
        Verdict::Failing => (words::is_failing(), words::is_failing_about()),
    };
    let sign = if verdict == Verdict::Good {
        Icon::Shield
    } else {
        Icon::Info
    };

    let lines = vec![
        text(sentence, Size::Plain, Tone::Plain, true),
        prose(about, Size::Small, Tone::Faint),
    ];

    card(
        "in-short",
        vec![
            Area {
                around: (14.0, 12.0),
                ..Area::of(
                    "in-short-row",
                    Element::row(vec![
                        badge(sign, verdict_told(verdict).1),
                        fill("in-short-told", Element::close(lines)),
                    ]),
                )
            }
            .into(),
            self_test(app, disk, test),
        ],
    )
}

fn self_test(app: &Disks, disk: &Disk, test: Test) -> View {
    const ROOM_FOR_BOTH_BESIDE: f32 = 620.0;

    let does = |deed: Deed| Some(Message::Begins(Box::new(Errand::Does(deed))));
    let tests = |is_thorough| {
        does(Deed::Test {
            disk: Box::new(disk.clone()),
            is_thorough,
        })
    };

    let told = match test {
        Test::Goes { left } => Some(words::test_goes_on(u32::from(100 - left.min(100)))),
        Test::Passed => Some(words::test_passed().to_owned()),
        Test::Failed => Some(words::test_failed().to_owned()),
        Test::Broken => Some(words::test_broken().to_owned()),
        Test::Never => None,
    };
    let presses = if matches!(test, Test::Goes { .. }) {
        let stops = does(Deed::StopTheTest(Box::new(disk.clone())));

        vec![button(None, common::stop(), stops)]
    } else {
        vec![
            button(None, words::test_shortly(), tests(false)),
            button(None, words::test_thoroughly(), tests(true)),
        ]
    };

    let mut lines = vec![text(words::self_test(), Size::Plain, Tone::Plain, false)];

    lines.extend(told.map(|told| small(told, Tone::Faint)));
    lines.push(prose(words::tests_about(), Size::Small, Tone::Faint));

    let lines = Element::close(lines);
    let inner = if app.room() < app.grown(ROOM_FOR_BOTH_BESIDE) {
        Element::column(vec![lines, Element::answers(presses)])
    } else {
        Element::row(
            std::iter::once(fill("self-test-told", lines))
                .chain(presses)
                .collect(),
        )
    };

    Area {
        around: (14.0, 10.0),
        ..Area::of("self-test", inner)
    }
    .into()
}

fn change(past: &Past) -> Option<View> {
    const MONTH: u64 = 30;

    let change = past.change()?;
    let numbers = vde_words::numbers();
    let grew = |is_more: bool, amount: String| {
        if is_more {
            words::grew_by(amount)
        } else {
            words::has_not_changed().to_owned()
        }
    };

    let flaws = |many: u64| grew(many > 0, numbers.whole(many));
    let bad_if = |many: u64| {
        if many > 0 { Tone::Danger } else { Tone::Plain }
    };

    let all: Vec<(&str, String, Tone)> = [
        change.life_used.map(|used| {
            let told = grew(used > 0, words::percent(u32::from(used)));

            (words::life_used(), told, Tone::Plain)
        }),
        change.was_written.map(|bytes| {
            let told = grew(bytes > 0, sized(bytes));

            (words::was_written(), told, Tone::Plain)
        }),
        change
            .errors
            .map(|errors| (words::errors(), flaws(errors), bad_if(errors))),
        (change.bad_sectors > 0).then(|| {
            (
                words::bad_sectors(),
                flaws(change.bad_sectors),
                bad_if(change.bad_sectors),
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    let over = match change.days / MONTH {
        0 | 1 => words::change_over_days(change.days),
        months => words::change_over_months(months),
    };

    let head = row_of_a_card("change-head", 34.0, vec![small(over, Tone::Faint)]);

    Some(card(
        "change",
        std::iter::once(head)
            .chain(in_pairs("change", &all))
            .collect(),
    ))
}

fn numbers(disk: &Disk, readings: &Readings) -> View {
    const HOUR: u64 = 60 * 60;

    let numbers = vde_words::numbers();
    let health = disk.health.as_ref();
    let percent = |share: u8| words::percent(u32::from(share));
    let good_unless = |is_bad: bool| if is_bad { Tone::Danger } else { Tone::Plain };

    let all: Vec<(&str, String, Tone)> = [
        health
            .and_then(|health| health.warmth)
            .map(|warmth| (words::warmth(), warmth_told(warmth), Tone::Plain)),
        readings.life_used.map(|used| {
            let tone = match used {
                100.. => Tone::Danger,
                80.. => Tone::Warning,
                _ => Tone::Plain,
            };

            (words::life_used(), percent(used), tone)
        }),
        readings
            .spare
            .map(|spare| (words::spare(), percent(spare), good_unless(spare < 20))),
        readings
            .was_written
            .map(|bytes| (words::was_written(), sized(bytes), Tone::Plain)),
        readings
            .was_read
            .map(|bytes| (words::was_read(), sized(bytes), Tone::Plain)),
        health.and_then(|health| health.worked).map(|worked| {
            (
                words::has_run(),
                words::hours(numbers.whole(worked.as_secs() / HOUR)),
                Tone::Plain,
            )
        }),
        readings
            .begun
            .map(|times| (words::was_begun(), numbers.whole(times), Tone::Plain)),
        readings
            .cut_off
            .map(|times| (words::was_cut_off(), numbers.whole(times), Tone::Plain)),
        readings.errors.map(|errors| {
            (
                words::errors(),
                numbers.whole(errors),
                good_unless(errors > 0),
            )
        }),
        health
            .filter(|health| health.bad_sectors > 0)
            .map(|health| {
                (
                    words::bad_sectors(),
                    numbers.whole(health.bad_sectors),
                    Tone::Danger,
                )
            }),
    ]
    .into_iter()
    .flatten()
    .collect();

    card("numbers", in_pairs("numbers", &all))
}

fn in_pairs(key: &str, all: &[(&str, String, Tone)]) -> Vec<View> {
    all.chunks(2)
        .enumerate()
        .map(|(place, both)| {
            let cell = |number: usize| {
                let inner = both.get(number).map_or_else(
                    || Element::gap(34.0),
                    |(name, value, tone)| pair(name, value, *tone),
                );

                fill(format!("{key}:cell:{place}:{number}"), inner)
            };

            Element::Several(vde_toolkit::Way::Across, vec![cell(0), cell(1)])
        })
        .collect()
}

fn speed(app: &Disks, disk: &Disk) -> View {
    let measured = app.speed_of(disk);
    let goes = app.measures(disk);
    let figure = |name: &str, value: String| {
        crate::parts::snug(
            format!("figure:{name}"),
            Element::close(vec![
                small(name, Tone::Faint),
                text(value, Size::Large, Tone::Plain, true),
            ]),
        )
    };
    let reads = measured
        .and_then(vde_drives::Speed::reads_at)
        .map_or_else(|| "\u{2013}".to_owned(), speed_told);
    let writes = measured
        .and_then(|speed| speed.writes_at)
        .map_or_else(|| "\u{2013}".to_owned(), speed_told);
    let answers = measured.and_then(|speed| speed.answers_after).map_or_else(
        || "\u{2013}".to_owned(),
        |time| words::milliseconds(vde_words::numbers().shortest(time.as_secs_f64() * 1e3, 2)),
    );

    let press = match goes {
        Some(number) => button(None, common::stop(), Some(Message::Stops(number))),
        None => main_button(
            Some(Icon::Play),
            words::measure_speed(),
            (!app.is_busy(disk))
                .then(|| Message::Begins(Box::new(Errand::Measures(Box::new(disk.clone()))))),
        ),
    };
    let mut all = vec![Element::row(vec![
        figure(words::reads_at(), reads),
        Element::gap(0.0),
        figure(words::writes_at(), writes),
        Element::gap(0.0),
        figure(words::answers_after(), answers),
        Element::Spread,
        press,
    ])];

    if let Some(measured) = measured.filter(|speed| !speed.reads.is_empty()) {
        all.push(graph(measured));
        all.push(Element::row(vec![
            small(words::begin_of_the_drive(), Tone::Faint),
            Element::Spread,
            small(words::end_of_the_drive(), Tone::Faint),
        ]));
    }

    let is_mounted = disk.parts().iter().any(|part| !part.at.is_empty());

    if !is_mounted {
        all.push(prose(words::measure_unmounted(), Size::Small, Tone::Faint));
    } else if measured.is_none() {
        all.push(prose(words::measure_about(), Size::Small, Tone::Faint));
    }

    Area {
        ground: Ground::Card,
        around: (14.0, 12.0),
        ..Area::of("speed-card", Element::column(all))
    }
    .into()
}

fn everything(readings: &Readings) -> View {
    let rows = std::iter::once(row_of_a_card(
        "all-head",
        34.0,
        vec![small(words::all_readings(), Tone::Faint)],
    ))
    .chain(readings.all.iter().map(|reading| {
        let tone = if reading.is_failing {
            Tone::Danger
        } else {
            Tone::Plain
        };

        pair(&name_of(reading), &value_of(reading), tone)
    }))
    .collect();

    card("everything", rows)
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

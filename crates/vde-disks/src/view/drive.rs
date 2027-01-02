use std::rc::Rc;

use vde_drives::{Disk, Kind, Move, Speed, Test, Verdict};
use vde_toolkit::{
    Area, Drawn, Element, Room, Tone,
    soft_graph::{SoftGraph, draw_in_a_grid},
    widgets::{Icon, Ink, Rect, Size},
};
use vde_words::common;

use super::{BEFORE_THE_PAGE, Laid, head, hollow, laid, spaced, speed::curve_of, strip, table};
use crate::{
    acts::{OnADrive, makes_a_part_in},
    app::{Disks, Message, Page},
    asking::Moving,
    bench::{Errand, Underway},
    draft::Draft,
    naming::{is_blank, part_called, sign_of, speed_told, told_left, verdict_told},
    parts::{
        View, bar, button, colour_of, fill, icon, in_two_lines, main_button, pair, prose, small,
        text,
    },
    values::{Value, rounded_up},
    words,
};

const LEAST: f32 = 480.0;
const LEAST_FOR_A_DRAFT: f32 = 580.0;
const ROWS_WITHOUT_HEALTH: usize = 5;
const LEAST_ROWS: usize = 4;
const ROW: f32 = 28.0;
const BESIDE: f32 = 8.0;

pub fn page(app: &Disks, disk: &Disk) -> View {
    if is_blank(disk) && !app.is_busy(disk) {
        return blank(app, disk);
    }

    let drafted = app.draft.as_ref();
    let head = match drafted {
        Some(draft) => head::of_a_draft(
            app,
            disk,
            (
                match draft {
                    Draft::Resizes(_) => words::resize_ellipsis(),
                    Draft::Moves(_) => words::move_ellipsis(),
                },
                draft.changes_something(),
            ),
        ),
        None => head::of_a_drive(app, disk),
    };

    let warned = app
        .move_left_on(disk)
        .map(|left| half_moved(app, disk, left))
        .or_else(|| warning(app, disk))
        .filter(|_| drafted.is_none());
    let mut above: Vec<View> = warned.into_iter().collect();

    above.extend(app.underway_on(disk).map(goes_on));

    match drafted {
        Some(draft) => above.extend([
            spaced((0.0, 8.0), strip::drafted(app, disk, draft)),
            sized(app, draft),
        ]),

        None => above.push(spaced((2.0, 6.0), strip::view(app, disk))),
    }

    let (heads, rows) = table::view(app, disk);

    laid(
        app,
        ("drive", disk.id()),
        head,
        Laid {
            below: vec![rows, below(app, disk)],
            above,
            heads,
        },
        if drafted.is_some() {
            LEAST_FOR_A_DRAFT
        } else {
            LEAST
        },
    )
}

fn blank(app: &Disks, disk: &Disk) -> View {
    let stretch = app.stretch(disk);
    let formats = stretch
        .and_then(|stretch| stretch.part)
        .and_then(|part| app.on_a_part(disk, part).formats)
        .or_else(|| makes_a_part_in(&app.seen, disk, None, app.standing(disk)));
    let acts = OnADrive::of(disk, app.is_busy(disk));

    let formats = formats.or(acts.erases_for_gpt);
    let presses = vec![
        button(None, words::write_an_image(), acts.writes),
        main_button(None, words::format_ellipsis(), formats),
    ];
    let told = (
        sign_of(disk),
        if disk.kind == Kind::Stick {
            words::stick_is_empty()
        } else {
            words::drive_is_empty()
        },
        words::stick_is_empty_about(),
    );

    Element::stacked(vec![
        head::of_a_drive(app, disk),
        hollow(app.height - BEFORE_THE_PAGE, told, presses),
    ])
}

pub fn warning(app: &Disks, disk: &Disk) -> Option<View> {
    let verdict = app.verdict(disk)?;
    let is_worn_out = app
        .readings_of(disk)
        .and_then(|readings| readings.life_used)
        .is_some_and(|used| used >= 100);

    let told = match verdict {
        Verdict::Good => return None,
        Verdict::Watch if is_worn_out => (words::is_worn(), words::is_worn_about()),
        Verdict::Watch => (words::is_worth_watching(), words::is_worth_watching_about()),
        Verdict::Failing => (words::is_failing(), words::is_failing_about()),
    };
    let saves = OnADrive::of(disk, app.is_busy(disk))
        .saves
        .map(|saves| button(None, words::save_an_image(), Some(saves)));

    Some(warned(app, told, verdict_told(verdict).1, saves))
}

fn half_moved(app: &Disks, disk: &Disk, left: &Move) -> View {
    let name = disk
        .parts()
        .into_iter()
        .find(|part| part.number == Some(left.number))
        .and_then(|part| part.called())
        .map_or_else(|| words::part_number(left.number), str::to_owned);
    let told = words::move_was_cut_off(&name);
    let goes_on = Message::Begins(Box::new(Errand::Moves {
        disk: Box::new(disk.clone()),
        moving: left.clone(),
        name,
    }));

    warned(
        app,
        (&told, words::move_was_cut_off_about()),
        Tone::Warning,
        Some(main_button(None, words::move_goes_on(), Some(goes_on))),
    )
}

fn warned(app: &Disks, (sentence, about): (&str, &str), tone: Tone, press: Option<View>) -> View {
    const SIGN: f32 = 26.0;
    const LINE: f32 = 18.0;

    let sentence = text(sentence, Size::Plain, tone, true);
    let (lines, beside, below) = if app.is_looked_at_narrowly() {
        let about = prose(about, Size::Plain, Tone::Plain);

        (Element::stacked(vec![sentence, about]), None, press)
    } else {
        let about = Element::text(about);

        (in_two_lines(sentence, about, (LINE, LINE)), press, None)
    };

    let mut all = vec![Element::apart(
        12,
        [icon(Icon::Trouble, SIGN, tone), fill("warned", lines)]
            .into_iter()
            .chain(beside)
            .collect(),
    )];

    all.extend(below.map(|press| {
        Element::with_room(
            Room {
                before: SIGN + 12.0,
                above: 8.0,
                ..Room::default()
            },
            Element::row(vec![press]),
        )
    }));

    spaced((2.0, 14.0), Element::stacked(all))
}

pub fn goes_on(underway: &Underway) -> View {
    const TALL: f32 = 6.0;

    let bytes = underway
        .told
        .map(|(done, whole)| words::done_of(vde_words::sized(done), vde_words::sized(whole)));
    let about: Vec<String> = [bytes, underway.left.map(told_left)]
        .into_iter()
        .flatten()
        .collect();
    let named = in_two_lines(
        text(&underway.what, Size::Plain, Tone::Plain, true),
        small(about.join(" \u{b7} "), Tone::Faint),
        (18.0, 16.0),
    );

    let stop = underway
        .can_be_stopped
        .then(|| button(None, common::stop(), Some(Message::Stops(underway.number))));
    let mut all = vec![Element::row(
        [fill(format!("underway:{}", underway.number), named)]
            .into_iter()
            .chain(stop)
            .collect(),
    )];

    all.extend(
        underway
            .share
            .map(|share| Element::stacked(vec![Element::gap(8.0), bar(TALL, share, Tone::Accent)])),
    );

    spaced((2.0, 14.0), Element::stacked(all))
}

fn sized(app: &Disks, draft: &Draft) -> View {
    let kept = draft.clone();
    let changed = move |sizing| Message::Drafts(Some(Box::new(kept.with(sizing))));

    let (name, about) = match draft {
        Draft::Resizes(resizing) => (
            words::size_of(part_called(&resizing.part)),
            words::resize_about(),
        ),
        Draft::Moves(moving) => (words::space_before().to_owned(), about_a_move(moving)),
    };
    let row = draft
        .sizing()
        .in_a_row(&name, app.as_wide_as_its_text(110.0), changed);
    let row = if app.is_looked_at_narrowly() {
        Element::Flowing(10.0, row)
    } else {
        Element::apart(12, row)
    };

    spaced(
        (0.0, 8.0),
        Element::stacked(vec![
            row,
            Element::gap(12.0),
            Element::apart(
                10,
                vec![
                    icon(Icon::Info, 16.0, Tone::Faint),
                    fill("about-the-draft", prose(about, Size::Plain, Tone::Faint)),
                ],
            ),
        ]),
    )
}

fn about_a_move(moving: &Moving) -> &'static str {
    let keeps_it_whole = moving
        .planned()
        .is_some_and(|planned| planned.keeps_the_old_place_whole());

    if keeps_it_whole {
        words::power_cut_move_whole()
    } else {
        words::power_cut_move()
    }
}

fn below(app: &Disks, disk: &Disk) -> View {
    const SIDE_BY_SIDE_FROM: f32 = 520.0;
    const BETWEEN: u16 = 16;

    let (health, rows) = health(app, disk).unzip();
    let speed = speed(app, disk, rows.unwrap_or(ROWS_WITHOUT_HEALTH));

    let all: Vec<View> = health.into_iter().chain([speed]).collect();
    let all = if app.room() / app.text_share.max(1.0) >= SIDE_BY_SIDE_FROM {
        Element::apart(BETWEEN, all)
    } else {
        Element::column(all)
    };

    Element::around(0.0, 8.0, all)
}

type End = Vec<(String, Tone, bool)>;

fn section((key, name): (&'static str, &str), page: Page, end: End, inner: Vec<View>) -> View {
    Area {
        around: (BESIDE, 4.0),
        is_from_the_top: true,
        means: Some(Message::Goes(page)),
        ..Area::of(
            key,
            Element::stacked([head_of(name, end)].into_iter().chain(inner).collect()),
        )
    }
    .into()
}

fn head_of(name: &str, end: End) -> View {
    const TALL: f32 = 30.0;

    let said = std::iter::once(name)
        .chain(end.iter().map(|(told, ..)| told.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    let name = name.to_owned();

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            const SIGN: f32 = 11.0;
            const BEFORE_THE_SIGN: f32 = 2.0;

            let (faint, behind) = (on.wear.faint, on.wear.ground);

            let taken = on.left(rect, &name, Ink::of(faint, behind).small().bold());

            let sign = Rect {
                x: (rect.x + taken + on.of(BEFORE_THE_SIGN)).round(),
                width: on.of(SIGN),
                ..rect
            };

            on.icon_within(sign, SIGN, Icon::Right, faint, behind);

            let mut room = rect;

            for (told, tone, is_bold) in end.iter().rev() {
                let ink = Ink::of(colour_of(*tone, on.wear), behind).bold_if(*is_bold);

                room.width -= on.right(room, told, ink);
            }
        }),
    })
    .spoken(said)
}

fn health(app: &Disks, disk: &Disk) -> Option<(View, usize)> {
    const OF_A_GOOD_ONE: [Value; 3] = [Value::Warmth, Value::Written, Value::Worked];
    const OF_A_BAD_ONE: [Value; 6] = [
        Value::BadSectors,
        Value::Errors,
        Value::Warmth,
        Value::LifeUsed,
        Value::Worked,
        Value::Written,
    ];

    let verdict = app.verdict(disk)?;
    let (told, tone) = verdict_told(verdict);
    let readings = app.readings_of(disk);
    let known = Value::known_of(disk, readings);
    let of = |wanted: &[Value]| -> Vec<View> {
        wanted
            .iter()
            .filter_map(|wanted| known.iter().find(|(value, _)| value == wanted))
            .map(|(value, now)| {
                pair(
                    value.name(),
                    &value.told(*now),
                    (value.tone(*now), value.is_a_flaw() && *now > 0.0),
                )
            })
            .collect()
    };

    let mut rows = if verdict == Verdict::Good {
        let left = readings
            .and_then(|readings| readings.life_used)
            .map(|used| {
                pair(
                    words::life_remaining(),
                    &words::percent(u32::from(100_u8.saturating_sub(used))),
                    (Tone::Plain, false),
                )
            });

        left.into_iter().chain(of(&OF_A_GOOD_ONE)).collect()
    } else {
        of(&OF_A_BAD_ONE)
    };
    let tested = disk.health.as_ref().and_then(|health| match health.test {
        Test::Never => None,
        Test::Goes { left } => Some((words::percent(u32::from(100 - left.min(100))), Tone::Plain)),
        Test::Passed => Some((words::no_errors().to_owned(), Tone::Plain)),
        Test::Failed => Some((words::errors_found().to_owned(), Tone::Danger)),
        Test::Broken => Some((words::not_completed().to_owned(), Tone::Plain)),
    });

    rows.extend(tested.map(|(told, tone)| pair(words::last_self_test(), &told, (tone, false))));

    let many = rows.len().max(LEAST_ROWS);
    let missing = many - rows.len();

    rows.extend((0..missing).map(|_| Element::gap(ROW)));

    let end = vec![(told.to_owned(), tone, true)];

    Some((
        section(("health", words::health()), Page::Health, end, rows),
        many,
    ))
}

fn speed(app: &Disks, disk: &Disk, rows: usize) -> View {
    const BELOW: f32 = 4.0;
    const POINTS: usize = 20;

    let measured = app.speed_of(disk);
    let of = |speed: Option<f64>, word: &str| {
        speed.map(|speed| {
            [
                (speed_told(speed), Tone::Plain, false),
                (format!(" {word}"), Tone::Faint, false),
            ]
        })
    };

    let reads = of(measured.and_then(Speed::reads_at), words::reads());
    let writes = of(measured.and_then(|speed| speed.writes_at), words::writes());

    let between =
        (reads.is_some() && writes.is_some()).then(|| ("   ".to_owned(), Tone::Plain, false));
    let told: End = reads
        .into_iter()
        .flatten()
        .chain(between)
        .chain(writes.into_iter().flatten())
        .collect();
    let end = if told.is_empty() {
        vec![(words::not_measured().to_owned(), Tone::Faint, false)]
    } else {
        told
    };

    let tall = rows as f32 * ROW - BELOW;
    let graph = measured
        .filter(|speed| !speed.reads.is_empty())
        .map_or_else(
            || Element::gap(tall),
            |speed| {
                let curve = curve_of(speed, POINTS);
                let graph = SoftGraph {
                    most: rounded_up(f64::from(curve.highest())) as f32,
                    curve,
                    ..SoftGraph::default()
                };
                let kept = app.kept("speed-below");

                Element::Drawn(Drawn {
                    wide: None,
                    tall,
                    draw: Rc::new(move |rect, on| draw_in_a_grid(&graph, rect, &kept, on)),
                })
            },
        );

    section(
        ("speed", words::speed()),
        Page::Speed,
        end,
        vec![graph, Element::gap(BELOW)],
    )
}

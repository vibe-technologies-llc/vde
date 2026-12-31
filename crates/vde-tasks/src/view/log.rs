use std::rc::Rc;

use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use vde_dates::Dates;
use vde_toolkit::{
    Area, Element, Ground, Many, Menus, Room, Tone, Typing, Way,
    widgets::{Icon, Size},
};
use vde_words::common;

use super::{AROUND, has_room};
use crate::{
    app::{Message, Page, SEARCH_THE_LOG, Tasks},
    journal::{Failure, Line},
    log::Log,
    parts::{View, entry, fill, fixed, icon, line, small, text, title, wrapping},
    services::Whose,
    words,
};

const TALL: f32 = 24.0;
const BESIDE: f32 = 8.0;
const ROOM_FOR_ONE_ROW: f32 = 520.0;
const SIGN: f32 = 14.0;

pub fn view(app: &Tasks, log: &Log) -> View {
    let is_in_one_row = has_room(app, ROOM_FOR_ONE_ROW);
    let mut column = vec![Element::with_room(
        Room {
            before: AROUND,
            after: AROUND,
            above: AROUND,
            below: 8.0,
        },
        head(app, log, is_in_one_row),
    )];

    column.push(line());

    let shown = log.shown();

    if let Some(failure) = log.failure {
        column.push(Element::around(
            AROUND,
            8.0,
            wrapping(why_not(failure), Tone::Warning),
        ));
    }

    if shown.is_empty() {
        let (name, about) = if log.failure.is_some() {
            (words::log_not_read(), "")
        } else if log.is_empty() {
            let about = match log.whose {
                Whose::Yours => words::log_is_empty_about(),
                Whose::TheSystems => words::log_is_empty_about_the_system(),
            };

            (words::log_is_empty(), about)
        } else {
            (words::no_line_matches(), "")
        };

        column.push(Element::scrolled(
            "nothing-logged",
            Element::Hollow(Icon::Page, name.to_owned(), about.to_owned()),
        ));
    } else {
        column.push(lines(app, log, shown));
    }

    column.extend(
        log.chosen
            .and_then(|number| log.line(number))
            .map(|chosen| Element::around(AROUND, 8.0, laid_open(app, chosen))),
    );
    Element::stacked(column)
}

fn head(app: &Tasks, log: &Log, is_in_one_row: bool) -> View {
    let name = app
        .services_of(log.whose)
        .iter()
        .find(|service| service.unit == log.unit)
        .map_or_else(|| log.unit.clone(), |service| service.name.clone());
    let back = Element::bar_button(Icon::Back, Some(Message::Goes(Page::Services)))
        .told(words::services());
    let copy = Element::bar_button(Icon::Copy, Some(Message::CopiesTheLog))
        .told(words::copy_what_is_shown());
    let search = Element::Typing(Typing {
        key: SEARCH_THE_LOG.to_owned(),
        text: log.sought.clone(),
        unless_typed: words::search_the_log().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: !is_in_one_row,
        selects: None,
        typed: Rc::new(Message::SearchesTheLog),
        entered: None,
    });

    let mut row = vec![back, fill("title", title(name))];

    if is_in_one_row {
        row.push(fixed("search-room", app.grown_by_the_text(230.0), search));
        row.push(copy);
        Element::row(row)
    } else {
        row.push(copy);
        Element::close(vec![Element::row(row), search])
    }
}

fn lines(app: &Tasks, log: &Log, shown: Vec<(u64, Rc<Line>)>) -> View {
    let today = ZonedDateTime::now().date();
    let is_of_other_days = has_room(app, ROOM_FOR_ONE_ROW)
        && shown
            .iter()
            .find_map(|(_, line)| line.at)
            .and_then(at_the_microsecond)
            .is_some_and(|at| at.date() != today);
    let dates = app.dates;
    let chosen = log.chosen;
    let count = shown.len();
    let shown: Rc<[(u64, Rc<Line>)]> = shown.into();

    Element::scrolled(
        format!("log:{}", log.opening),
        Element::Many(Many {
            count,
            wide: None,
            tall: TALL,
            is_a_table: true,
            made: Rc::new(move |at| {
                shown.get(at).map_or(Element::Spread, |(number, line)| {
                    let time = line
                        .at
                        .and_then(at_the_microsecond)
                        .map(|at| time_told(&at, &dates, is_of_other_days))
                        .unwrap_or_default();

                    Element::around(
                        BESIDE,
                        0.0,
                        row(line, *number, time, chosen == Some(*number)),
                    )
                })
            }),
            picks: None,
            naming: None,
            named: None,
        }),
    )
}

fn row(line: &Line, number: u64, time: String, is_chosen: bool) -> View {
    let (sign, tone) = weight_of(line.priority);
    let tone = if is_chosen { Tone::Accent } else { tone };
    let quiet = if is_chosen { Tone::Accent } else { Tone::Faint };
    let copied = line.text.clone();
    let menu: Menus<Message> = Rc::new(move || {
        vec![vec![entry(
            Icon::Copy,
            common::copy(),
            Message::Copies(copied.clone()),
        )]]
    });

    let inner = Element::row(vec![
        icon(sign.unwrap_or(Icon::Blank), SIGN, tone),
        text(time, Size::Fixed, quiet, false),
        fill(
            format!("line-text:{number}"),
            text(&line.text, Size::Fixed, tone, false),
        ),
    ]);

    Area {
        around: (AROUND - BESIDE, 0.0),
        least: TALL,
        is_chosen,
        means: Some(Message::LaysOpenALine(number)),
        menu: Some(menu),
        ..Area::of(format!("line:{number}"), inner)
    }
    .into()
}

fn laid_open(app: &Tasks, line: &Line) -> View {
    const TALLEST: f32 = 120.0;

    let told: Vec<String> = line
        .at
        .and_then(at_the_microsecond)
        .map(|at| time_told(&at, &app.dates, true))
        .into_iter()
        .chain(Some(line.from.to_string()).filter(|from| !from.is_empty()))
        .collect();
    let head = Element::row(vec![
        fill("from", small(told.join(" \u{b7} "), Tone::Faint)),
        Element::bar_button(Icon::Copy, Some(Message::Copies(line.text.clone())))
            .told(common::copy()),
    ]);
    let whole = Element::no_taller_than(
        TALLEST,
        "log-line",
        Element::prose(line.text.clone(), Tone::Plain),
    );

    Area {
        ground: Ground::Card,
        around: (14.0, 8.0),
        ..Area::of("laid-open", Element::Several(Way::Close, vec![head, whole]))
    }
    .into()
}

fn why_not(failure: Failure) -> &'static str {
    match failure {
        Failure::NotStarted { .. } => words::log_needs_journalctl(),
        Failure::NotRead { .. } => words::log_not_read(),
        Failure::Stopped { .. } => words::log_stopped(),
    }
}

const fn weight_of(priority: u8) -> (Option<Icon>, Tone) {
    match priority {
        0..=3 => (Some(Icon::Trouble), Tone::Danger),
        4 => (Some(Icon::Warning), Tone::Warning),
        _ => (None, Tone::Plain),
    }
}

fn at_the_microsecond(at: u64) -> Option<ZonedDateTime> {
    let at = Timestamp::from_microsecond(at.try_into().ok()?).ok()?;

    Some(at.to_zoned_datetime(TimeZone::system()))
}

fn time_told(at: &ZonedDateTime, dates: &Dates, with_the_day: bool) -> String {
    let (hours, minutes, half) = dates.time_in_parts(at.time());
    let half = half.map(|half| format!(" {half}")).unwrap_or_default();
    let time = format!("{hours:>2}:{minutes}:{:02}{half}", at.second());

    if with_the_day {
        format!("{:>6} {time}", dates.day_and_month_in_short(at.date()))
    } else {
        time
    }
}

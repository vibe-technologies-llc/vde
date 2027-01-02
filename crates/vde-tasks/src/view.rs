mod details;
mod log;
mod performance;
mod processes;
mod properties;
mod running;
mod services;
mod sidebar;
mod startup;
mod table;

use std::rc::Rc;

use vde_toolkit::{
    Area, Element, Ground, Text, Tone, Typing, Way,
    page_head::{PageHead, Quiet, SEARCH as WIDE_OF_THE_SEARCH, Search},
    widgets::{Icon, Size},
};

pub use self::{processes::columns, running::dialog};
use crate::{
    app::{Message, Page, SEARCH, Tasks},
    menus,
    naming::Resource,
    parts::{View, at_the_end, fill, icon, line, small, text, wrapping},
    rows::Subject,
    words,
};

pub const SIDEBAR: f32 = 232.0;
pub const FOLDED: f32 = 56.0;
const AROUND: f32 = 16.0;
const OUTSIDE: f32 = 8.0;
const WIDEST: f32 = 1200.0;

pub fn is_folded(app: &Tasks) -> bool {
    const FOLDS_BELOW: f32 = 720.0;

    app.width > 0.0 && app.width < app.grown_by_the_text(FOLDS_BELOW)
}

pub fn sidebar_wide(app: &Tasks) -> f32 {
    if is_folded(app) {
        FOLDED
    } else {
        app.grown_by_the_text(SIDEBAR)
    }
}

fn room(app: &Tasks) -> f32 {
    app.width - sidebar_wide(app)
}

fn has_room(app: &Tasks, needed: f32) -> bool {
    room(app) >= app.grown_by_the_text(needed)
}

fn room_for_numbers(app: &Tasks) -> f32 {
    const LEFT_FOR_THE_NAME: f32 = 150.0;

    room(app) - 2.0 * AROUND - app.grown_by_the_text(LEFT_FOR_THE_NAME)
}

fn in_even_rows(app: &Tasks, narrowest: f32, all: Vec<View>) -> View {
    const BETWEEN: f32 = 8.0;

    let count = all.len();
    let is_in_one_row = has_room(app, (narrowest + BETWEEN) * count as f32 + 2.0 * AROUND);

    let most = if is_in_one_row {
        count
    } else {
        count.div_ceil(2)
    };

    Element::Wrapped(most, app.grown_by_the_text(narrowest), all)
}

pub fn window(app: &Tasks) -> View {
    let page = match &app.page {
        Page::Processes | Page::Users => processes::view(app),
        Page::Details => details::view(app),
        Page::Machine(resource) => performance::view(app, *resource),
        Page::Startup => startup::view(app),
        Page::Services => services::view(app),

        Page::Log(..) => app
            .log
            .as_ref()
            .map_or(Element::Spread, |log| log::view(app, log)),

        Page::Task(key) => app
            .seen
            .task(key)
            .map_or(Element::Spread, |task| properties::of_a_task(app, task)),

        Page::One(who) => app
            .seen
            .process(*who)
            .map_or(Element::Spread, |process| properties::of_one(app, process)),
    };
    let (place, depth) = place_of(&app.page);

    let shown = Element::tab_of(
        "deeper",
        (depth, format!("{depth}{}", key_of(&app.page))),
        page,
    );
    let key = format!("{place}");

    Element::Several(
        Way::Joined,
        vec![
            sidebar::view(app),
            fill("page", Element::entry_of("places", (place, key), shown)),
        ],
    )
}

fn key_of(page: &Page) -> String {
    match page {
        Page::Task(key) => format!("{key:?}"),
        Page::One(who) => format!("{who:?}"),
        _ => String::new(),
    }
}

const fn place_of(page: &Page) -> (usize, usize) {
    const fn of(resource: Resource) -> usize {
        match resource {
            Resource::Processor => 2,
            Resource::Memory => 3,
            Resource::Disk => 4,
            Resource::Network => 5,
            Resource::Graphics => 6,
        }
    }

    match page {
        Page::Processes => (0, 0),
        Page::Task(_) => (0, 1),
        Page::One(_) => (0, 2),
        Page::Details => (1, 0),
        Page::Machine(resource) => (of(*resource), 0),
        Page::Startup => (7, 0),
        Page::Users => (8, 0),
        Page::Services => (9, 0),
        Page::Log(..) => (9, 1),
    }
}

fn search(app: &Tasks) -> Typing<Message> {
    let (text, unless_typed): (&str, &str) = match (&app.page, &app.log) {
        (Page::Log(..), Some(log)) => (&log.sought, words::search_the_log()),
        (Page::Startup, _) => (&app.sought, words::search_startup_apps()),
        (Page::Services, _) => (&app.sought, words::search_services()),
        _ => (&app.sought, words::name_number_or_command()),
    };
    let typed: fn(String) -> Message = if app.log.is_some() {
        Message::SearchesTheLog
    } else {
        Message::Searches
    };

    Typing {
        key: SEARCH.to_owned(),
        text: text.to_owned(),
        unless_typed: unless_typed.to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(typed),
        entered: None,
    }
}

fn has_a_search_field(app: &Tasks) -> bool {
    const LEAST: f32 = 560.0;

    app.can_be_searched() && has_room(app, LEAST)
}

fn paged(app: &Tasks, head: PageHead<Message>, below: Vec<View>) -> View {
    let head = if app.can_be_searched() {
        head.searched(Search {
            field: search(app),
            begins: Message::BeginsToSearch,
            is_begun: app.is_searching || !app.sought.is_empty(),
            has_room: has_a_search_field(app),
        })
    } else {
        head
    };

    Element::stacked([head.element()].into_iter().chain(below).collect())
}

fn scrolled(key: &str, inner: View) -> View {
    Element::scrolled(
        key,
        Element::around(
            AROUND - OUTSIDE,
            4.0,
            Element::page_as_wide_as(WIDEST, inner),
        ),
    )
}

fn inset(inner: View) -> View {
    Element::around(OUTSIDE, 0.0, inner)
}

fn act(
    app: &Tasks,
    (key, sign, name): (&'static str, Icon, &str),
    means: Option<Message>,
    tone: Tone,
) -> View {
    const ROOM_FOR_THE_WORDS: f32 = 600.0;

    let taken = if has_a_search_field(app) {
        WIDE_OF_THE_SEARCH
    } else {
        0.0
    };

    Quiet {
        tone,
        has_words: has_room(app, ROOM_FOR_THE_WORDS + taken),
        ..Quiet::of(key, sign, name, means)
    }
    .element()
}

fn runs_a_new_task(app: &Tasks) -> View {
    act(
        app,
        ("run", Icon::Plus, words::run_new_task()),
        Some(Message::AsksWhatToRun),
        Tone::Plain,
    )
}

fn ends_a_task(app: &Tasks, subject: Option<&Subject>) -> View {
    let victim = subject.and_then(|subject| app.victim_of(subject));
    let sign = match &victim {
        Some(victim) if victim.is_of_others => Icon::Lock,
        _ => Icon::Prohibited,
    };
    let means = subject
        .filter(|_| victim.is_some())
        .map(|subject| Message::AsksToEnd(subject.clone()));

    act(app, ("end", sign, words::end()), means, Tone::Danger)
}

fn all_else(app: &Tasks) -> View {
    Quiet {
        has_words: false,
        menu: Some(menus::offered(menus::of_the_chosen(app))),
        ..Quiet::of("more", Icon::More, words::more(), None)
    }
    .element()
}

fn warning(app: &Tasks, key: &str, title: String, about: String, buttons: Vec<View>) -> View {
    const ROOM_FOR_THE_BUTTONS_BESIDE: f32 = 520.0;

    let is_in_one_row = has_room(app, ROOM_FOR_THE_BUTTONS_BESIDE);
    let (title, told) = if is_in_one_row {
        (
            text(title, Size::Plain, Tone::Warning, true),
            small(about, Tone::Plain),
        )
    } else {
        (
            Element::Prose(Text {
                text: title,
                size: Size::Plain,
                tone: Tone::Warning,
                is_bold: true,
            }),
            wrapping(about, Tone::Plain),
        )
    };

    let mut row = vec![
        icon(Icon::Warning, 18.0, Tone::Warning),
        fill(
            format!("{key}:told"),
            Element::Several(Way::Flush, vec![title, told]),
        ),
    ];

    let inner = if is_in_one_row {
        row.extend(buttons);
        Element::row(row)
    } else {
        Element::close(vec![Element::row(row), at_the_end(buttons)])
    };

    Area {
        ground: Ground::Warning,
        around: (14.0, 8.0),
        least: 48.0,
        ..Area::of(key, inner)
    }
    .into()
}

fn nothing_found() -> View {
    said_alone(words::nothing_found())
}

fn said_alone(words: &str) -> View {
    Element::scrolled(
        "said alone",
        Element::around(AROUND, 12.0, wrapping(words, Tone::Faint)),
    )
}

fn parted_from(heads: View) -> Vec<View> {
    vec![heads, line()]
}

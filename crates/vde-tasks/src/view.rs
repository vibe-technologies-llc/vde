mod log;
mod machine;
mod processes;
mod program;
mod services;
mod sidebar;

use vde_toolkit::{
    Area, Element, Ground, Text, Tone, Way,
    widgets::{Icon, Size},
};

use crate::{
    app::{Page, Tasks},
    parts::{View, at_the_end, fill, icon, small, text, wrapping},
};

pub const SIDEBAR: f32 = 264.0;
pub const FOLDED: f32 = 56.0;
const AROUND: f32 = 16.0;
const WIDEST: f32 = 1000.0;

pub fn shows_the_network_in_the_table(app: &Tasks) -> bool {
    processes::shows_the_network(app)
}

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
        Page::Machine => scrolled("machine", machine::view(app)),
        Page::Services => scrolled("services", services::view(app)),
        Page::Processes => processes::view(app),

        Page::Log(..) => app
            .log
            .as_ref()
            .map_or(Element::Spread, |log| log::view(app, log)),

        Page::Task(key) => app.seen.task(key).map_or(Element::Spread, |task| {
            scrolled("program", program::view(app, task))
        }),
    };

    let (place, key, depth) = match &app.page {
        Page::Machine => (0, "machine".to_owned(), 0),

        Page::Task(key) => {
            let at = app
                .in_front()
                .chain(app.in_the_background())
                .position(|task| task.key == *key)
                .unwrap_or_default();

            (1 + at, format!("{key:?}"), 0)
        }

        Page::Services => (usize::MAX - 1, "services".to_owned(), 0),
        Page::Log(..) => (usize::MAX - 1, "services".to_owned(), 1),
        Page::Processes => (usize::MAX, "processes".to_owned(), 0),
    };
    let shown = Element::tab_of("deeper", (depth, depth.to_string()), page);

    Element::Several(
        Way::Joined,
        vec![
            sidebar::view(app),
            fill("page", Element::entry_of("places", (place, key), shown)),
        ],
    )
}

fn scrolled(key: &str, inner: View) -> View {
    Element::scrolled(
        key,
        Element::around(AROUND, AROUND, Element::page_as_wide_as(WIDEST, inner)),
    )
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

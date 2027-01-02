mod adding;
mod files;
mod graph;
mod limiting;
mod limits;
mod menus;
mod pane;
mod parts;
mod settings;
mod sidebar;
mod signing;
mod table;

use std::rc::Rc;

use vde_toolkit::{Dialog, Element, Halves, Leaf, Typing, Way, widgets::Icon};
use vde_words::common;

use self::{
    parts::{View, fill, fixed, main_button},
    table::heads,
};
pub use self::{settings::settings, table::key_of_a_row};
use crate::{
    app::{FetchApp, Message, Part, Place},
    words,
};

pub const SEARCH: &str = "search";
pub const PLACES: &str = "places";

pub fn window(app: &FetchApp) -> View {
    let page = if app.place == Place::Limits {
        limits::view(app)
    } else {
        list(app)
    };
    let page = fill("page", page)
        .takes(Message::BringsFiles)
        .keeps(|gift| Message::Brings(gift.address.into_iter().collect()));

    if app.is_narrow() {
        Element::stacked(vec![page])
    } else {
        Element::Several(Way::Joined, vec![sidebar::view(app), page])
    }
}

pub fn places_in_a_leaf(app: &FetchApp) -> Leaf<Message> {
    sidebar::in_a_leaf(app)
}

pub fn dialog(app: &FetchApp) -> Option<Dialog<Message>> {
    if let Some(signing) = &app.signing {
        return Some(signing::dialog(app, signing));
    }

    if let Some(limiting) = &app.limiting {
        return Some(limiting::dialog(app, limiting));
    }

    app.adding
        .as_ref()
        .map(|adding| adding::dialog(app, adding))
}

fn list(app: &FetchApp) -> View {
    let tools = tools(app);

    if app.shown.is_empty() {
        return Element::stacked(vec![tools, nothing(app)]);
    }

    let table = Element::stacked(vec![tools, heads(app), parts::line(), table::rows(app)]);

    if !app.shows_details() {
        return table;
    }

    Element::halves(Halves {
        first: table,
        second: pane::view(app),
        share: Some(app.prefs.share.unwrap_or_else(|| usual_share(app))),
        is_stacked: true,
        shared: Rc::new(Message::Shares),
    })
}

fn usual_share(app: &FetchApp) -> f32 {
    const OF_THE_FILES: f32 = 236.0;
    const OF_THE_OTHERS: f32 = 196.0;
    const TITLE: f32 = 34.0;
    const LEAST: f32 = 0.35;

    let tall = if app.part == Part::Files {
        OF_THE_FILES
    } else {
        OF_THE_OTHERS
    };

    let room = app.size.1 - TITLE * app.grown();

    (1.0 - tall * app.grown() / room.max(1.0)).max(LEAST)
}

fn tools(app: &FetchApp) -> View {
    const AROUND: (f32, f32) = (10.0, 7.0);
    const SEARCH_WIDE: (f32, f32) = (150.0, 220.0);

    let has_any = !app.told.downloads.is_empty();
    let mut row = Vec::new();

    if app.is_narrow() {
        row.push(
            Element::icon(Icon::List, None)
                .raises(PLACES)
                .told(words::sections()),
        );
    }

    row.push(main_button(
        words::add(),
        Some(Icon::Plus),
        Some(Message::Adds),
    ));

    if has_any {
        let (icon, name, means) = if app.goes_on_next() {
            (Icon::Play, words::go_on(), Message::GoesOn)
        } else {
            (Icon::Pause, words::pause(), Message::Pauses)
        };
        let is_chosen = !app.chosen.is_empty();

        let removes = Element::icon(Icon::Trash, is_chosen.then_some(Message::Removes));

        row.extend([
            Element::icon(icon, app.can_be_paused_or_go_on().then_some(means)).told(name),
            removes.told(if is_chosen {
                words::remove()
            } else {
                words::select_a_download()
            }),
        ]);
    }

    let (narrow, wide) = SEARCH_WIDE;
    let search = Element::Typing(Typing {
        key: SEARCH.to_owned(),
        text: app.search.clone(),
        unless_typed: common::search().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::SearchTyped),
        entered: None,
    });

    row.extend([
        Element::Spread,
        fixed(
            "search-room",
            if app.is_narrow() { narrow } else { wide },
            search,
        ),
    ]);

    Element::around(AROUND.0, AROUND.1, Element::row(row))
}

fn nothing(app: &FetchApp) -> View {
    let hollow =
        |icon, title: &str, about: &str| Element::Hollow(icon, title.to_owned(), about.to_owned());

    let told = if app.told.downloads.is_empty() {
        hollow(
            Icon::Fetch,
            words::no_downloads(),
            words::no_downloads_about(),
        )
    } else if app.search.trim().is_empty() {
        hollow(Icon::Fetch, words::nothing_here(), "")
    } else {
        hollow(Icon::Search, words::no_results(), "")
    };

    Element::scrolled(
        "nothing",
        Element::stacked(vec![
            Element::Spread,
            told,
            Element::Spread,
            Element::gap(48.0),
        ]),
    )
}

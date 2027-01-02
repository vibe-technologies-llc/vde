mod adding;
mod blocks;
mod details;
mod files;
mod graph;
mod limiting;
mod menus;
mod parts;
mod peers;
mod settings;
mod sidebar;
mod signing;
mod speed;
mod table;

use std::rc::Rc;

use vde_toolkit::{
    Dialog, Element, Menus, Tone, Typing, Way,
    page_head::{PageHead, Quiet, parting},
    widgets::{Icon, Size},
};

pub use self::{menus::limits_of_what_is_chosen, settings::settings};
use self::{
    parts::{View, fill, line, text},
    table::heads,
};
use crate::{
    app::{FetchApp, Group, Message, Place},
    words,
};

pub const SEARCH: &str = "search";
const AROUND: f32 = 16.0;

pub fn window(app: &FetchApp) -> View {
    let (depth, page) = match app.opened_download() {
        Some(download) => (1, details::view(app, download)),
        None if app.place == Place::Speed => (0, speed::view(app)),
        None => (0, list(app)),
    };
    let opened = app.opened.unwrap_or_default();

    let shown = Element::tab_of("deeper", (depth, format!("{depth} {opened}")), page);
    let shown = Element::entry_of("places", (place_of(app), app.place.key()), shown);

    let page = fill("page", shown)
        .takes(Message::BringsFiles)
        .keeps(|gift| Message::Brings(gift.address.into_iter().collect()));

    Element::Several(Way::Joined, vec![sidebar::view(app), page])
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

fn place_of(app: &FetchApp) -> usize {
    match &app.place {
        Place::All => 0,
        Place::Of(Group::Downloading) => 1,
        Place::Of(Group::Waiting) => 2,
        Place::Of(Group::Failed) => 3,
        Place::Of(Group::Finished) => 4,
        Place::Speed => 5,

        Place::Folder(folder) => {
            let among = app
                .counts
                .folders
                .iter()
                .position(|saved| saved.folder == *folder);

            6 + among.unwrap_or_default()
        }
    }
}

fn has_room(app: &FetchApp, needed: f32) -> bool {
    app.size.0 <= 0.0 || app.size.0 - sidebar::wide(app) >= needed * app.grown()
}

fn headed(app: &FetchApp, name: &str, commands: Vec<View>) -> View {
    let head = PageHead {
        name: text(name, Size::Large, Tone::Plain, true),
        ..PageHead::of("", commands)
    };
    let is_sought = app.is_searching || !app.search.is_empty();
    let mut above = vec![head.element()];

    if app.is_narrow() && is_sought {
        above.extend([
            Element::around(AROUND, 0.0, Element::Typing(search(app))),
            Element::gap(8.0),
        ]);
    }

    Element::stacked(above)
}

fn search(app: &FetchApp) -> Typing<Message> {
    Typing {
        key: SEARCH.to_owned(),
        text: app.search.clone(),
        unless_typed: words::search_downloads().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::SearchTyped),
        entered: None,
    }
}

fn list(app: &FetchApp) -> View {
    let name: &str = match &app.place {
        Place::All | Place::Speed => words::app_name(),
        Place::Of(group) => name_of_a_group(*group),

        Place::Folder(folder) => app
            .counts
            .folders
            .iter()
            .find(|saved| saved.folder == *folder)
            .map_or(words::app_name(), |saved| &saved.name),
    };
    let head = headed(app, name, commands(app));

    if app.shown.is_empty() {
        return Element::stacked(vec![head, nothing(app)]);
    }

    Element::stacked(vec![head, heads(app), line(), table::rows(app)])
}

pub fn name_of_a_group(group: Group) -> &'static str {
    match group {
        Group::Downloading => words::downloading(),
        Group::Waiting => words::waiting(),
        Group::Failed => words::failed(),
        Group::Finished => words::finished(),
    }
}

fn commands(app: &FetchApp) -> Vec<View> {
    const ROOM_FOR_THE_WORDS: f32 = 560.0;

    let has_words = has_room(app, ROOM_FOR_THE_WORDS);
    let is_chosen = !app.chosen_downloads().is_empty();

    vec![
        Quiet {
            has_words,
            ..Quiet::of("add", Icon::Plus, words::add(), Some(Message::Adds))
        }
        .element(),
        parting(),
        pauses_or_goes_on(app, has_words),
        Quiet {
            has_words,
            tone: if is_chosen { Tone::Danger } else { Tone::Plain },
            ..Quiet::of(
                "remove",
                Icon::Trash,
                words::remove(),
                is_chosen.then_some(Message::Removes),
            )
        }
        .element(),
        more(menus::of_all(app)),
    ]
}

fn pauses_or_goes_on(app: &FetchApp, has_words: bool) -> View {
    let (icon, name, means) = if app.goes_on_next() {
        (Icon::Play, words::go_on(), Message::GoesOn)
    } else {
        (Icon::Pause, words::pause(), Message::Pauses)
    };

    Quiet {
        has_words,
        ..Quiet::of(
            "pause",
            icon,
            name,
            app.can_be_paused_or_go_on().then_some(means),
        )
    }
    .element()
}

fn more(menu: Menus<Message>) -> View {
    Quiet {
        has_words: false,
        menu: Some(menu),
        ..Quiet::of("more", Icon::More, words::more(), None)
    }
    .element()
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
            Element::gap(60.0),
        ]),
    )
}

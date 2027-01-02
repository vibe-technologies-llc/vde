use std::rc::Rc;

use vde_toolkit::{
    Element, Room, Tone, Typing,
    page_head::{PageHead, Quiet},
    widgets::Icon,
};
use vde_words::common;
use vde_work::name_of;

use super::{SEARCH_KEY, fixed, menus, small, stretched};
use crate::{
    app::{Archive, ArchiveApp, Hindrance, Message},
    words,
};

pub(super) fn of_the_archive(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    const SEARCH: f32 = 170.0;
    const BEFORE_THE_SEARCH: f32 = 8.0;

    let is_narrow = app.is_narrow();
    let is_inside = !archive.folder.as_os_str().is_empty();
    let hides_all = archive.hides_its_names();

    let before = is_inside
        .then(|| {
            let back = if archive.before.is_empty() {
                Message::GoUp
            } else {
                Message::GoBack
            };

            sign_alone("back", Icon::Back, words::go_back(), Some(back))
        })
        .into_iter()
        .collect();

    if is_narrow && (archive.is_seeking || !archive.search.is_empty()) {
        return PageHead {
            before,
            name: search(archive),
            about: String::new(),
            commands: vec![sign_alone(
                "end the search",
                Icon::Close,
                common::close(),
                Some(Message::StepBack),
            )],
        }
        .element();
    }

    let mut commands = Vec::new();

    if !hides_all {
        commands.push(if is_narrow {
            sign_alone(
                "search",
                Icon::Search,
                words::search_placeholder(),
                Some(Message::Search),
            )
        } else {
            fixed(
                "search",
                BEFORE_THE_SEARCH + SEARCH,
                Element::with_room(
                    Room {
                        before: BEFORE_THE_SEARCH,
                        ..Room::default()
                    },
                    search(archive),
                ),
            )
        });
        commands.push(add_files(
            app.has_room_for_words(),
            archive.why_it_cannot_be_changed(),
            Message::AddFiles,
        ));
    }

    let of_more = menus::of_more(archive);

    commands.push(
        Quiet {
            has_words: false,
            menu: Some(Rc::new(move || of_more.clone())),
            ..Quiet::of("more", Icon::More, words::more(), None)
        }
        .element(),
    );

    let title = if is_inside {
        name_of(&archive.folder)
    } else {
        archive.title()
    };
    let (about, is_about_the_chosen) = about(archive, is_inside);

    named(
        before,
        title,
        about,
        is_about_the_chosen && !is_narrow,
        commands,
        is_narrow,
    )
}

pub(super) fn of_a_new_one(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    let is_narrow = app.is_narrow();
    let can_change = archive.working.is_none();
    let can_remove = can_change && archive.chosen_tops().any(|node| node.parent.is_none());

    let commands = vec![
        Quiet {
            has_words: !is_narrow,
            ..Quiet::of(
                "add to the new one",
                Icon::Plus,
                words::tool_add_files(),
                can_change.then_some(Message::AddToTheNew),
            )
        }
        .element(),
        Quiet {
            has_words: !is_narrow,
            ..Quiet::of(
                "remove from the new one",
                Icon::Minus,
                words::remove(),
                can_remove.then_some(Message::RemoveFromTheNew),
            )
        }
        .element(),
    ];
    let (title, before) = if archive.folder.as_os_str().is_empty() {
        (archive.title(), Vec::new())
    } else {
        (
            name_of(&archive.folder),
            vec![sign_alone(
                "back",
                Icon::Back,
                words::go_back(),
                Some(Message::GoUp),
            )],
        )
    };
    let files = archive.tree.summary.file_count;
    let about = if files > 0 {
        words::fact_files(files)
    } else {
        String::new()
    };

    named(before, title, about, false, commands, is_narrow)
}

fn named(
    before: Vec<Element<Message>>,
    title: String,
    about: String,
    is_about_the_chosen: bool,
    commands: Vec<Element<Message>>,
    is_narrow: bool,
) -> Element<Message> {
    let name = Element::title(title);

    let (name, about) = if is_narrow {
        (name, String::new())
    } else if is_about_the_chosen {
        (
            Element::row(vec![
                name,
                stretched("how many are chosen", small(about, Tone::Accent)),
            ]),
            String::new(),
        )
    } else {
        (name, about)
    };

    PageHead {
        before,
        name,
        about,
        commands,
    }
    .element()
}

fn about(archive: &Archive, is_inside: bool) -> (String, bool) {
    let chosen = archive.chosen.count() as u64;
    let shown = archive.tree.shown.len() as u64;

    if archive.hides_its_names() {
        (String::new(), false)
    } else if chosen > 0 && is_inside {
        (words::selected_of(chosen, shown), true)
    } else if chosen > 0 {
        (words::files_selected(chosen), true)
    } else if archive.scanning {
        (words::facts_reading(archive.tree.summary.file_count), false)
    } else if !archive.search.trim().is_empty() || is_inside {
        (common::items(shown), false)
    } else {
        (words::fact_files(archive.tree.summary.file_count), false)
    }
}

fn add_files(has_words: bool, hindrance: Option<Hindrance>, means: Message) -> Element<Message> {
    let button = Quiet {
        has_words,
        ..Quiet::of(
            "add files",
            Icon::Plus,
            words::tool_add_files(),
            hindrance.is_none().then_some(means),
        )
    }
    .element();

    match hindrance {
        Some(hindrance) => button.told(hindrance.told()),
        None => button,
    }
}

fn sign_alone(
    key: &'static str,
    icon: Icon,
    told: &str,
    means: Option<Message>,
) -> Element<Message> {
    Quiet {
        has_words: false,
        ..Quiet::of(key, icon, told, means)
    }
    .element()
}

fn search(archive: &Archive) -> Element<Message> {
    Element::Typing(Typing {
        key: SEARCH_KEY.to_owned(),
        text: archive.search.clone(),
        unless_typed: words::search_placeholder().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: archive.is_seeking,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::SearchTyped),
        entered: (!archive.tree.shown.is_empty())
            .then_some(Message::Picked(vde_toolkit::Pick::Open(0))),
    })
}

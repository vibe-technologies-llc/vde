use vde_toolkit::{
    Menus,
    widgets::{Entry, Icon},
};
use vde_words::common;

use super::parts::{entry, menu_of};
use crate::{
    app::{FetchApp, Message, commands},
    fetches::Stand,
    words,
};

pub fn of_what_is_chosen(app: &FetchApp) -> Menus<Message> {
    let chosen = app.chosen_downloads();
    let is_one = chosen.len() == 1;
    let are_finished = !chosen.is_empty() && chosen.iter().all(|one| one.stand.is_finished());

    let needs_a_sign_in = is_one && matches!(chosen[0].stand, Stand::NeedsSignIn { .. });

    let on = |icon, text: &str, means, chord: vde_core::Chord| Entry {
        chords: vec![chord.to_string()],
        ..entry(icon, text, means)
    };
    let mut first = Vec::new();

    if needs_a_sign_in {
        first.push(entry(Icon::Key, words::sign_in(), Message::SignsIn));
    }

    if are_finished {
        first.push(entry(Icon::Open, common::open(), Message::Opens));
    }

    if app.goes_on_next() {
        let has_failed = chosen.iter().all(|one| one.stand.has_failed());

        first.push(if has_failed {
            on(
                Icon::Restart,
                words::retry(),
                Message::GoesOn,
                commands::PAUSE,
            )
        } else {
            on(Icon::Play, words::go_on(), Message::GoesOn, commands::PAUSE)
        });
    } else if app.can_be_paused_or_go_on() {
        first.push(on(
            Icon::Pause,
            words::pause(),
            Message::Pauses,
            commands::PAUSE,
        ));
    }

    if !are_finished {
        first.push(entry(Icon::Above, words::move_to_top(), Message::ToTheTop));
    }

    let mut second = vec![on(
        Icon::Copy,
        words::copy_link(),
        Message::CopiesTheLink,
        commands::COPY_LINK,
    )];

    if is_one {
        second.extend([
            entry(Icon::FolderOpen, words::show_in_folder(), Message::Shows),
            on(
                Icon::Info,
                words::details(),
                Message::TellsDetails,
                commands::DETAILS,
            ),
        ]);
    }

    let mut third = vec![on(
        Icon::Close,
        words::remove(),
        Message::Removes,
        commands::REMOVE,
    )];

    if are_finished {
        third.push(entry(
            Icon::Trash,
            words::move_to_trash(),
            Message::BinsTheFiles,
        ));
    } else {
        third[0].icon = Icon::Trash;
    }

    menu_of(vec![first, second, third])
}

pub fn of_the_list(app: &FetchApp) -> Menus<Message> {
    let mut all = vec![vec![
        Entry {
            chords: vec![commands::ADD.to_string()],
            ..entry(Icon::Plus, words::add(), Message::Adds)
        },
        Entry {
            chords: vec![commands::PASTE.to_string()],
            ..entry(Icon::Paste, common::paste(), Message::Pastes)
        },
    ]];

    if app.can_be_paused_or_go_on() {
        let goes_on = app.goes_on_next();

        all.push(vec![if goes_on {
            entry(Icon::Play, words::go_on_all(), Message::GoesOn)
        } else {
            entry(Icon::Pause, words::pause_all(), Message::Pauses)
        }]);
    }

    menu_of(all)
}

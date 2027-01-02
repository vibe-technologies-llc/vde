use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    Menus, OwnAsked,
    widgets::{Entry, Icon},
};
use vde_words::common;

use super::parts::{entry, menu_of};
use crate::{
    app::{FetchApp, Message, Place, commands},
    fetches::Stand,
    words,
};

pub fn of_what_is_chosen(app: &FetchApp) -> Menus<Message> {
    menu_of(acts(app, app.opened.is_some()))
}

pub fn of_the_opened(app: &FetchApp) -> Menus<Message> {
    menu_of(acts(app, true))
}

fn acts(app: &FetchApp, is_opened: bool) -> Vec<Vec<Entry<Message>>> {
    let chosen = app.chosen_downloads();
    let is_one = chosen.len() == 1;
    let are_finished = !chosen.is_empty() && chosen.iter().all(|one| one.stand.is_finished());

    let needs_a_sign_in = is_one && matches!(chosen[0].stand, Stand::NeedsSignIn { .. });
    let needs_plain_text = is_one && matches!(chosen[0].stand, Stand::NeedsPlainText { .. });
    let is_with_a_provider = chosen.iter().any(|one| one.is_with_a_provider());
    let mut first = Vec::new();

    if needs_a_sign_in {
        first.push(entry(Icon::Key, words::sign_in(), Message::SignsIn));
    }

    if needs_plain_text {
        first.push(entry(
            Icon::Key,
            words::send_without_encryption(),
            Message::AllowsWithoutEncryption(chosen[0].number),
        ));
    }

    if are_finished {
        first.push(with_a_key(
            entry(Icon::Open, common::open(), Message::Opens),
            &Chord::new(Modifiers::NONE, Key::Enter),
        ));
    }

    if app.goes_on_next() {
        let has_failed = chosen.iter().all(|one| one.stand.has_failed());

        let goes_on = if has_failed {
            entry(Icon::Restart, words::retry(), Message::GoesOn)
        } else {
            entry(Icon::Play, words::go_on(), Message::GoesOn)
        };

        first.push(with_a_key(goes_on, &commands::PAUSE));
    } else if app.can_be_paused_or_go_on() {
        first.push(with_a_key(
            entry(Icon::Pause, words::pause(), Message::Pauses),
            &commands::PAUSE,
        ));
    }

    if !are_finished && !is_with_a_provider {
        first.push(entry(Icon::Above, words::move_to_top(), Message::ToTheTop));
    }

    if app.can_be_limited() {
        first.push(Entry {
            chords: vec![Entry::<Message>::LEADS_ON.to_owned()],
            ..entry(Icon::Gauge, words::speed_limit(), Message::OffersLimits)
        });
    }

    let mut second = vec![with_a_key(
        entry(Icon::Copy, words::copy_link(), Message::CopiesTheLink),
        &commands::COPY_LINK,
    )];

    if is_one && !is_with_a_provider {
        second.push(entry(
            Icon::FolderOpen,
            words::show_in_folder(),
            Message::Shows,
        ));
    }

    if is_one && !is_opened {
        second.push(with_a_key(
            entry(Icon::Info, words::details(), Message::TellsDetails),
            &commands::DETAILS,
        ));
    }

    let (sign, name) = if are_finished {
        (Icon::Close, words::remove_from_list())
    } else {
        (Icon::Trash, words::remove())
    };

    let mut third = vec![with_a_key(
        entry(sign, name, Message::Removes),
        &commands::REMOVE,
    )];

    if are_finished {
        third.push(entry(
            Icon::Trash,
            words::move_to_trash(),
            Message::BinsTheFiles,
        ));
    }

    vec![first, second, third]
}

pub fn limits_of_what_is_chosen(app: &FetchApp) -> Vec<Vec<Entry<Message>>> {
    const OFTEN_WANTED: [u32; 5] = [0, 100, 50, 20, 5];

    let set = app.shared_limit();
    let is_another = set.is_some_and(|set| !OFTEN_WANTED.contains(&set));
    let sign_if = |is_set| if is_set { Icon::Check } else { Icon::Blank };

    let often_wanted = OFTEN_WANTED
        .into_iter()
        .map(|limit| {
            entry(
                sign_if(set == Some(limit)),
                told_as_a_limit(limit),
                Message::LimitsTo(limit),
            )
        })
        .collect();
    let custom = match set.filter(|_| is_another) {
        Some(set) => format!("{} {}", words::custom(), told_as_a_limit(set)),
        None => words::custom().to_owned(),
    };

    vec![
        often_wanted,
        vec![entry(sign_if(is_another), custom, Message::AsksForALimit)],
    ]
}

pub fn told_as_a_limit(limit: u32) -> String {
    if limit == 0 {
        words::unlimited().to_owned()
    } else {
        words::megabytes_by_second(limit)
    }
}

pub fn of_the_list(app: &FetchApp) -> Menus<Message> {
    menu_of(vec![adds(), all_at_once(app)])
}

pub fn of_all(app: &FetchApp) -> Menus<Message> {
    menu_of(vec![
        vec![pastes()],
        all_at_once(app),
        vec![
            entry(
                Icon::Gauge,
                words::speed_limits(),
                Message::Goes(Place::Speed),
            ),
            entry(
                Icon::Settings,
                common::settings(),
                Message::Own(OwnAsked::Open),
            ),
        ],
    ])
}

fn adds() -> Vec<Entry<Message>> {
    vec![
        with_a_key(
            entry(Icon::Plus, words::add(), Message::Adds),
            &commands::ADD,
        ),
        pastes(),
    ]
}

fn pastes() -> Entry<Message> {
    with_a_key(
        entry(Icon::Paste, common::paste(), Message::Pastes),
        &commands::PASTE,
    )
}

fn all_at_once(app: &FetchApp) -> Vec<Entry<Message>> {
    let pauses = app
        .can_all_be_paused()
        .then(|| entry(Icon::Pause, words::pause_all(), Message::PausesAll));
    let goes_on = app
        .can_all_go_on()
        .then(|| entry(Icon::Play, words::go_on_all(), Message::GoesOnAll));

    pauses.into_iter().chain(goes_on).collect()
}

fn with_a_key(entry: Entry<Message>, chord: &Chord) -> Entry<Message> {
    Entry {
        chords: vec![chord.to_string()],
        ..entry
    }
}

#[cfg(test)]
mod tests {
    use vde_toolkit::{App, Desk, Pick, widgets::Icon};

    use super::{limits_of_what_is_chosen, of_what_is_chosen};
    use crate::{
        app::{FetchApp, Message},
        fetches::Speeds,
        made_up::{app_with, told, usual},
    };

    fn offered(app: &FetchApp) -> Vec<String> {
        of_what_is_chosen(app)()
            .into_iter()
            .flatten()
            .map(|entry| entry.text)
            .collect()
    }

    #[test]
    fn a_limit_is_offered_for_what_can_still_be_limited_and_the_one_that_is_set_is_ticked() {
        let mut downloads = usual();

        downloads[1].limits = Speeds { down: 50, up: 0 };
        downloads[2].limits = Speeds { down: 7, up: 0 };

        let (mut app, _) = app_with(told(downloads));
        let mut desk = Desk::default();

        let ticked = |app: &FetchApp| {
            limits_of_what_is_chosen(app)
                .into_iter()
                .flatten()
                .filter(|entry| entry.icon == Icon::Check)
                .map(|entry| entry.text.replace('\u{a0}', " "))
                .collect::<Vec<_>>()
        };

        vde_words::settle(Some(vde_words::Language::English));
        app.begin(&mut desk);
        app.update(Message::Picked(Pick::Only(1)), &mut desk);

        assert!(offered(&app).contains(&"Speed limit".to_owned()));
        assert_eq!(ticked(&app), ["Unlimited"]);

        app.update(Message::Picked(Pick::Only(2)), &mut desk);

        assert_eq!(ticked(&app), ["50 MB/s"]);

        app.update(Message::Picked(Pick::Only(3)), &mut desk);

        assert_eq!(ticked(&app), ["Custom… 7 MB/s"]);

        app.update(Message::Picked(Pick::UpTo(1)), &mut desk);

        assert!(ticked(&app).is_empty());

        app.update(Message::Picked(Pick::Only(10)), &mut desk);

        assert!(offered(&app).contains(&"Remove from list".to_owned()));
        assert!(!offered(&app).contains(&"Speed limit".to_owned()));
    }
}

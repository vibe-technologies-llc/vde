use std::{
    fs::{self, File},
    path::Path,
    time::Duration,
};

use vde_config::Settings;
use vde_core::{Edge, Key, KeyEvent, Modifiers};
use vde_picture::write_a_png;
use vde_theme::Appearance;
use vde_toolkit::{App, Desk, Offscreen, Wish, render::Renderer, widgets::Measure};
use vde_words::Language;

use super::{Answer, Asked, Welcome, apps_told, keys_worth_knowing};
use crate::{Message, pictures::whole, sheet::Change};

fn welcome(settings: Settings) -> (Welcome, Desk<Message>) {
    (Welcome::of(settings), Desk::default())
}

fn used(name: &str) -> (String, String) {
    (name.to_owned(), String::new())
}

#[test]
fn one_answer_is_open_at_a_time_and_pressing_it_again_folds_it_up() {
    let (mut welcome, mut desk) = welcome(Settings::default());

    for answer in [Answer::Look, Answer::Privacy] {
        welcome.update(Asked::Turn(answer).into(), &mut desk);

        assert_eq!(welcome.opened, Some(answer));
    }

    welcome.update(Asked::Turn(Answer::Privacy).into(), &mut desk);

    assert_eq!(welcome.opened, None);
}

#[test]
fn escape_folds_up_what_is_open_before_it_closes() {
    let (mut welcome, mut desk) = welcome(Settings::default());

    welcome.update(Asked::Turn(Answer::Look).into(), &mut desk);
    welcome.update(Asked::FoldUp.into(), &mut desk);

    assert!(desk.wishes().is_empty());

    welcome.update(Asked::FoldUp.into(), &mut desk);

    assert_eq!(desk.wishes(), [Wish::Close]);
    assert!(
        !welcome
            .has_started
            .load(std::sync::atomic::Ordering::Acquire)
    );
}

#[test]
fn enter_starts_once_everything_is_ready() {
    let settings = Settings::default();
    let mut window = Offscreen::of(
        Welcome::of(settings.clone()),
        &settings,
        Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(1440, 900);
    window.types(&KeyEvent::pressed(Key::Enter, Modifiers::NONE));

    assert!(window.wishes().contains(&Wish::Close));
}

#[test]
fn what_was_chosen_is_told_at_its_answer() {
    let (mut welcome, mut desk) = welcome(Settings::default());

    welcome.update(
        Message::Change(Change::by(|settings| {
            settings.appearance = Appearance::Light;
            settings.panel.edge = Edge::Left;
        })),
        &mut desk,
    );

    assert_eq!(welcome.told(Answer::Look).0, "Light, taskbar on the left");
}

#[test]
fn two_apps_are_named_and_the_others_counted() {
    let names = ["Heron", "Mailbox", "Tidepool", "Okular"].map(str::to_owned);

    assert_eq!(apps_told(&[]), "");
    assert_eq!(apps_told(&names[..1]), "Heron");
    assert_eq!(apps_told(&names[..2]), "Heron and Mailbox");
    assert_eq!(apps_told(&names), "Heron, Mailbox and 2 more");
}

#[test]
fn the_keys_worth_knowing_are_those_the_person_has() {
    let told = keys_worth_knowing(&Settings::default());

    assert!(told.starts_with("Super: Start menu and search\n"), "{told}");
    assert_eq!(told.lines().count(), 5, "{told}");
}

#[test]
fn the_layouts_offered_go_by_the_language_hold_all_that_are_used_and_stay_where_they_are() {
    let german = Settings {
        language: Some(Language::German),
        ..Settings::default()
    };
    let (welcome, _) = welcome(german);
    let offered = welcome.layouts_offered(&[used("it")]);

    assert_eq!(offered[..2], [used("it"), used("de")]);
    assert_eq!(offered.len(), 4);
    assert_eq!(welcome.layouts_offered(&[used("de"), used("it")]), offered);

    let mut started_with_italian = welcome;

    started_with_italian.layouts_before = vec![used("it")];

    assert_eq!(started_with_italian.layouts_offered(&[used("de")]), offered);

    let many = ["us", "it", "fr", "es", "pt"].map(used);
    let offered = started_with_italian.layouts_offered(&many);

    assert!(many.iter().all(|layout| offered.contains(layout)));
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn every_answer_is_drawn_to_look_at() {
    const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        for opened in [None].into_iter().chain(Answer::ALL.map(Some)) {
            let settings = Settings {
                appearance,
                ..Settings::default()
            };
            let app = Welcome {
                app: whole::known(&settings),
                opened,
                ..Welcome::of(settings.clone())
            };
            let measure = Offscreen::<Welcome>::measure_of(&renderer, &settings);

            let mut window = Offscreen::of(app, &settings, measure);

            window.is_sized(1440, 852);

            for message in whole::said() {
                window.says(message);
            }

            window.waits(Duration::from_secs(1));

            let name = opened.map_or_else(|| "ready".to_owned(), |answer| format!("{answer:?}"));
            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-first-start-{name}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

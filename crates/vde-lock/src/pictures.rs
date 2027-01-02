use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};

use vde_core::{Pixels, Secret, Size};
use vde_keys::stand_in;
use vde_password::{Checker, People};
use vde_picture::write_a_png;
use vde_status::{
    Battery, KeyStands, Link, Playing, Power, Proves, Scan, SigningIn, Slip, Touched,
};
use vde_toolkit::{
    Offscreen, Stroke, config::Settings, render::Renderer, theme::Appearance, wayland::ForTheHands,
    widgets::Measure,
};
use vde_words::Language;

use crate::{
    Answer, Finger, Lock, Message, SecurityKeyWay, Stands, Switching, Way, around::News,
    layouts::LayoutNews,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

pub fn way() -> Way {
    way_of("Ada Example")
}

fn way_of(called: &str) -> Way {
    Way {
        checker: Checker::with(PathBuf::from("/nowhere")),
        person: People::read(&format!("ada:x:1000:1000:{called}:/home/ada:/bin/sh"))
            .who_may_log_in()
            .next()
            .unwrap()
            .clone(),
        unlocks: Arc::new(|| {}),
        opens_the_keyring: |_| {},
        is_open: Arc::default(),
        is_being_checked: Arc::default(),
        wrong: Arc::default(),
        finger: Arc::new(Finger::new(None)),
        security_key: Arc::new(SecurityKeyWay::new(None)),
        switching: Arc::new(Switching::new(
            SigningIn::at(Path::new("/nowhere/session"), 0),
            Arc::new(Finger::new(None)),
            Arc::new(SecurityKeyWay::new(None)),
        )),
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_lock_that_offers_another_person_is_drawn() {
    const INTO_THE_LOOKS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h");

    fs::create_dir_all(INTO_THE_LOOKS).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let offered = Stands {
        is_offered: true,
        ..Stands::default()
    };

    for (look, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        let settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        vde_words::settle(settings.language);

        for (state, stands) in [
            ("offered", offered),
            (
                "refused",
                Stands {
                    has_failed: true,
                    ..offered
                },
            ),
        ] {
            let measure = Offscreen::<Lock>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(Lock::new(way(), None), &settings, measure);

            window.is_sized(1280, 800);
            window.says(Message::Switching(stands));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO_THE_LOOKS).join(format!("lock-{state}-{look}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

const LOOKS: [(&str, Appearance, Language); 3] = [
    ("dark", Appearance::Dark, Language::English),
    ("light", Appearance::Light, Language::English),
    ("right-to-left", Appearance::Dark, Language::Arabic),
];

fn drawn(states: &[(&str, Vec<Message>)]) {
    drawn_at((1280, 800), states);
}

fn drawn_at((width, height): (u32, u32), states: &[(&str, Vec<Message>)]) {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, language) in LOOKS {
        let settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        vde_words::settle(settings.language);

        for (state, said) in states {
            let measure = Offscreen::<Lock>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(Lock::new(way(), None), &settings, measure);

            window.is_sized(width, height);

            for message in said {
                window.says(message.clone());
            }

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-lock-{state}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_lock_with_a_reader_is_drawn() {
    let finger = |touched| vec![Message::Finger(touched)];

    drawn(&[
        ("touch", finger(Touched::Listening(Scan::Press))),
        ("again", finger(Touched::Slipped(Slip::NotCentred))),
        ("wrong", finger(Touched::NotThatOne)),
        (
            "given-up",
            vec![
                Message::Finger(Touched::GivenUp),
                Message::Typed(Secret::of("harbour")),
            ],
        ),
    ]);
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_lock_with_a_security_key_is_drawn() {
    let key = |stands| vec![Message::SecurityKey(stands)];
    let chosen = |stands| vec![Message::SecurityKey(stands), Message::UsesTheKey];

    drawn(&[
        ("key-touch", key(KeyStands::Awaits(Proves::Touch))),
        (
            "key-and-reader",
            vec![
                Message::Finger(Touched::Listening(Scan::Press)),
                Message::SecurityKey(KeyStands::Awaits(Proves::Touch)),
            ],
        ),
        (
            "key-touch-or-pin",
            key(KeyStands::AwaitsOrWantsPin(Proves::Touch)),
        ),
        ("key-offered", key(KeyStands::WantsPin)),
        ("key-pin", chosen(KeyStands::WantsPin)),
        ("key-pin-wrong", chosen(KeyStands::WrongPin { left: 2 })),
        ("key-plug-in-again", key(KeyStands::BlockedUntilReplugged)),
        ("key-copy", key(KeyStands::MayBeACopy)),
    ]);
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_lock_is_drawn_as_it_was_designed() {
    const COVER: &str = "/covers/harbour.png";

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let around = |news| Message::Around(news);
    let cover = vde_core::with_round_corners(
        Pixels {
            size: Size {
                width: 80,
                height: 80,
            },
            bytes: [200, 140, 110, 255].repeat(80 * 80),
        },
        14.0,
    );
    let signs = || {
        vec![
            Message::Layout(LayoutNews::Named(
                ["English (UK)", "German"].map(str::to_owned).into(),
            )),
            around(News::Link(Link::Wireless { strength: 90 })),
            around(News::Battery(Some(Battery {
                share: 0.7,
                power: Power::Drains,
                lasts: None,
            }))),
        ]
    };
    let song = Playing {
        title: "Evening on the Harbour".to_owned(),
        by: "The Lantern Keepers".to_owned(),
        cover: Some(COVER.to_owned()),
        is_playing: true,
        has_a_previous: true,
        has_a_next: true,
        ..Playing::default()
    };

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(Language::English),
            ..Settings::default()
        };

        settings.text.size = text;
        vde_words::settle(settings.language);

        let states = [
            (
                "locked",
                vec![
                    Message::Finger(Touched::Listening(Scan::Press)),
                    around(News::Plays(vec![song.clone()])),
                    around(News::Cover(COVER.to_owned(), cover.clone().into())),
                ],
            ),
            ("wrong", vec![Message::Tried(Answer::Wrong)]),
            (
                "key",
                vec![
                    Message::SecurityKey(KeyStands::WantsPin),
                    Message::UsesTheKey,
                    Message::Typed(Secret::of("1234")),
                ],
            ),
        ];

        for (state, said) in states {
            let measure = Offscreen::<Lock>::measure_of(&renderer, &settings);
            let mut window =
                Offscreen::of(Lock::new(way_of("Mara Lind"), None), &settings, measure);

            window.is_sized(864, 540);

            for message in signs().into_iter().chain(said) {
                window.says(message);
            }

            window.waits(std::time::Duration::from_secs(1));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("drawn-{look}-lock-{state}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

fn keymap() -> Message {
    Message::Hands(ForTheHands::Keymap(stand_in::keymap("us")))
}

fn taps(row: f32, units: f32) -> [Message; 2] {
    let (across, down) = (units / vde_keys::UNITS_ACROSS, (row + 0.5) / vde_keys::ROWS);

    [
        Message::Stroked(Stroke::Begins { across, down }),
        Message::Stroked(Stroke::Ends),
    ]
}

#[test]
fn a_password_is_typed_with_the_keyboard_on_the_lock_itself() {
    const SHIFT: (f32, f32) = (3.0, 1.0);
    const Q: (f32, f32) = (1.0, 2.0);
    const W: (f32, f32) = (1.0, 3.0);
    const BACKSPACE: (f32, f32) = (0.0, 14.8);

    let settings = Settings::default();
    let mut window = Offscreen::of(
        Lock::new(way(), None),
        &settings,
        Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(1280, 800);
    window.says(keymap());
    window.says(Message::TurnsTheKeys);

    for (row, units) in [SHIFT, Q, W, W, BACKSPACE] {
        for message in taps(row, units) {
            window.says(message);
        }
    }

    assert_eq!(window.app().typed.reveal(), "Qw");
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_lock_with_a_keyboard_is_drawn() {
    let said = vec![
        keymap(),
        Message::TurnsTheKeys,
        Message::Typed(Secret::of("harbour")),
    ];

    drawn(&[("keyboard", said.clone())]);
    drawn_at((1280, 720), &[("keyboard-low", said)]);
}

#[test]
fn lock_screen_passes_the_window_check() {
    let mut window = Offscreen::of(
        Lock::new(way(), None),
        &Settings::default(),
        vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(1280, 800);
    window.check().assert_clean();

    window.says(keymap());
    window.says(Message::TurnsTheKeys);
    window.check().assert_clean();
}

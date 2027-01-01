use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};

use vde_core::Secret;
use vde_password::{Checker, People};
use vde_picture::write_a_png;
use vde_status::{KeyStands, Proves, Scan, SigningIn, Slip, Touched};
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, theme::Appearance};
use vde_words::Language;

use crate::{Finger, Lock, Message, SecurityKeyWay, Stands, Switching, Way};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

fn way() -> Way {
    Way {
        checker: Checker::with(PathBuf::from("/nowhere")),
        person: People::read("ada:x:1000:1000:Ada Example:/home/ada:/bin/sh")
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
        ("german", Appearance::Dark, Language::German),
        ("polish", Appearance::Dark, Language::Polish),
        ("arabic", Appearance::Dark, Language::Arabic),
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

const LOOKS: [(&str, Appearance, Language); 4] = [
    ("dark", Appearance::Dark, Language::English),
    ("light", Appearance::Light, Language::English),
    ("german", Appearance::Dark, Language::German),
    ("arabic", Appearance::Dark, Language::Arabic),
];

fn drawn(states: &[(&str, Vec<Message>)]) {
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

            window.is_sized(1280, 800);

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
        ("key-offered", key(KeyStands::WantsPin)),
        ("key-pin", chosen(KeyStands::WantsPin)),
        ("key-pin-wrong", chosen(KeyStands::WrongPin { left: 2 })),
        ("key-plug-in-again", key(KeyStands::BlockedUntilReplugged)),
        ("key-copy", key(KeyStands::MayBeACopy)),
    ]);
}

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};

use vde_core::Secret;
use vde_password::{Checker, People};
use vde_picture::write_a_png;
use vde_status::{Scan, Slip, Touched};
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, theme::Appearance};
use vde_words::Language;

use crate::{Finger, Lock, Message, Way};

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
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_lock_with_a_reader_is_drawn() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let states = [
        ("touch", Touched::Listening(Scan::Press), ""),
        ("again", Touched::Slipped(Slip::NotCentred), ""),
        ("wrong", Touched::NotThatOne, ""),
        ("given-up", Touched::GivenUp, "harbour"),
    ];

    for (look, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("german", Appearance::Dark, Language::German),
        ("arabic", Appearance::Dark, Language::Arabic),
    ] {
        let settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        vde_words::settle(settings.language);

        for (state, touched, typed) in states {
            let measure = Offscreen::<Lock>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(Lock::new(way(), None), &settings, measure);

            window.is_sized(1280, 800);
            window.says(Message::Finger(touched));

            if !typed.is_empty() {
                window.says(Message::Typed(Secret::of(typed)));
            }

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-lock-{state}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

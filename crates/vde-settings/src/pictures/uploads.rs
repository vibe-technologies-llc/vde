use std::{env, fs, fs::File, path::Path, sync::Arc, time::Duration};

use vde_config::Page;
use vde_core::Secret;
use vde_picture::write_a_png;
use vde_services::{Asked, InMemory, Keys, Shelf, Uploaders};
use vde_theme::Appearance;
use vde_toolkit::{Offscreen, render::Renderer};

use crate::{
    Message, SettingsApp,
    pages::{parts::Part, uploaders::UploadersPage},
    pictures::whole::as_it_is_drawn,
};

const INTO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/look/settings-upload"
);

fn named(name: &str, host: &str) -> String {
    include_str!("../pages/uploaders/example.toml")
        .replace("My uploader", name)
        .replace("example.com", host)
}

#[test]
#[ignore = "needs a GPU"]
fn the_uploaders_are_drawn_to_look_at() {
    let folder = env::temp_dir().join("vde-settings-uploads-drawn");
    let _ = fs::remove_dir_all(&folder);
    let shelf = |name: &str| Uploaders {
        shelf: Shelf::at(folder.join(name)),
        keys: Keys::in_a("vde-pictures", Arc::new(InMemory::default())),
    };
    let (none, some) = (shelf("none"), shelf("some"));

    for (id, name, host) in [
        ("beach", "Beach", "beach.example"),
        ("reef", "Reef", "reef.example"),
    ] {
        some.shelf.keeps(id, &named(name, host)).unwrap();
        some.keys
            .keeps(
                name.to_owned(),
                (id, "key", &[format!("api.{host}")]),
                &Secret::of("tern-4711"),
            )
            .unwrap();
    }

    some.shelf
        .keeps(
            "zoo",
            &named("Zoo", "zoo.example").replace("[upload.finds]", "[upload.find]"),
        )
        .unwrap();
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        for (name, uploaders, is_on, opens, size) in [
            ("off", &none, false, None, (1060, 1500)),
            ("none", &none, true, None, (1060, 1500)),
            ("on", &some, true, None, (1060, 1500)),
            ("narrow", &some, true, None, (560, 1700)),
            ("editing", &some, true, Some("beach"), (1060, 860)),
            ("editing-narrow", &some, true, Some("beach"), (560, 860)),
            ("error", &some, true, Some("zoo"), (1060, 860)),
        ] {
            let mut settings = as_it_is_drawn(appearance);

            settings.text.size = text;
            settings.pictures.uploads = is_on;

            let mut app = SettingsApp {
                page: Page::Pictures,
                settings: settings.clone(),
                uploaders: UploadersPage::of(uploaders.clone()),
                ..SettingsApp::default()
            };

            app.parts.choose(Part::Screenshots);

            let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(app, &settings, measure);

            window.is_sized(size.0, size.1);
            window.says(Message::Turn(Page::Appearance));
            window.says(Message::Turn(Page::Pictures));

            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(10));
                window.hears_what_is_posted();
            }

            if let Some(id) = opens {
                window.says(Message::Uploaders(Asked::Open(id.to_owned())));
            }

            for _ in 0..10 {
                let _ = window.pictured(&renderer).unwrap();

                std::thread::sleep(Duration::from_millis(10));
                window.hears_what_is_posted();
            }

            window.waits(Duration::from_secs(2));

            let path = Path::new(INTO).join(format!("{look}-{name}.png"));

            write_a_png(
                &window.pictured(&renderer).unwrap(),
                File::create(path).unwrap(),
            )
            .unwrap();
        }
    }

    fs::remove_dir_all(folder).unwrap();
}

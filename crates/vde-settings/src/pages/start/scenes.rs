use std::{fs, fs::File, path::Path, thread, time::Duration};

use vde_config::{Page, Settings, StartPage, StartPart, StartPlace};
use vde_core::{Edge, Picture};
use vde_picture::write_a_png;
use vde_programs::{Dress, Entry, Shelf};
use vde_start::Chosen;
use vde_theme::Appearance;
use vde_toolkit::{Desk, Offscreen, render::Renderer};

use super::Asked;
use crate::{Message, SettingsApp};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/scenes");
const APPS: [(&str, &str, &str); 11] = [
    ("files", "Files", "vde-files"),
    ("heron", "Heron", "internet-web-browser"),
    ("terminal", "Terminal", "vde-terminal"),
    ("mail", "Mailbox", "internet-mail"),
    ("tidepool", "Tidepool", "lollypop"),
    ("editor", "Text Editor", "vde-editor"),
    ("calculator", "Calculator", "accessories-calculator"),
    ("parley", "Parley", "element"),
    ("canvas", "Canvas", "krita"),
    ("viewer", "Viewer", "image-viewer"),
    ("settings", "Settings", "vde-settings"),
];
const KINDS: [&str; 4] = [
    "x-office-document",
    "image-x-generic",
    "x-office-spreadsheet",
    "application-pdf",
];

fn drawn(shelf: &mut Shelf, icon: &str) -> Option<Picture> {
    const SIDE: u32 = 48;

    let dress = Dress {
        theme: Some("Papirus-Dark".to_owned()),
        ..Dress::default()
    };

    shelf.icons(&dress).drawn(icon, SIDE)
}

fn app_with(settings: &Settings) -> SettingsApp {
    let mut app = SettingsApp {
        page: Page::Start,
        settings: settings.clone(),
        ..SettingsApp::default()
    };

    app.shortcuts.programs = APPS
        .map(|(id, name, icon)| Entry {
            id: id.to_owned(),
            icon: Some(icon.to_owned()),
            ..Entry::of_a_command(name.to_owned(), id.to_owned())
        })
        .into();
    app.walls.look(settings, None, &Desk::default().post());
    thread::sleep(Duration::from_millis(1200));
    app
}

#[test]
#[ignore = "draws the page of the start menu in its states, to be held beside its drawing"]
fn the_page_of_the_start_menu_is_drawn_as_it_was_designed() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, (width, height), scale, text) in [
        ("dark", Appearance::Dark, (1060, 1500), 1.5, 1.0),
        ("light", Appearance::Light, (1060, 1500), 1.5, 1.0),
        ("narrow", Appearance::Dark, (640, 900), 1.0, 1.0),
        ("large", Appearance::Dark, (1060, 1500), 1.0, 1.5),
    ] {
        for (name, chosen) in [
            ("rest", None),
            ("used", None),
            ("app", Some(Chosen::App("heron".to_owned()))),
            ("page", Some(Chosen::Page(StartPage::All))),
            ("folder", Some(Chosen::Place(StartPlace::Downloads))),
            ("floats", Some(Chosen::Part(StartPart::Recent))),
            ("upright", None),
        ] {
            if look != "dark" && !matches!(name, "rest" | "folder") {
                continue;
            }

            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.text.size = text;
            settings.start.pinned = APPS[..10].iter().map(|(id, ..)| (*id).to_owned()).collect();
            settings.panel.pinned = APPS[..5].iter().map(|(id, ..)| (*id).to_owned()).collect();
            settings.panel.floats = name == "floats";

            if name == "used" {
                settings.start.parts.push(StartPart::MostUsed);
                settings.start.most_used = 6;
            }

            if name == "upright" {
                settings.panel.edge = Edge::Left;
            }

            vde_words::settle(settings.language);

            let measure = Offscreen::<SettingsApp>::measure_at(&renderer, &settings, scale);
            let mut window = Offscreen::of(app_with(&settings), &settings, measure);
            let mut shelf = Shelf::default();

            window.is_sized(width - 1, height);
            window.waits(Duration::from_millis(50));

            for icon in APPS.iter().map(|(_, _, icon)| *icon).chain(KINDS) {
                if let Some(picture) = drawn(&mut shelf, icon) {
                    window.app_mut().faces.knows(icon, picture);
                }
            }

            window.is_sized(width, height);
            window.says(Message::StartMenu(Asked::Undo));

            if let Some(chosen) = chosen {
                window.says(Message::StartMenu(Asked::Choose(chosen)));
            }

            window.waits(Duration::from_secs(1));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("settings-start-{name}-{look}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

use std::{fs, fs::File, path::Path, thread, time::Duration};

use vde_config::{Page, Part, SeenIcon, Settings};
use vde_core::Picture;
use vde_picture::write_a_png;
use vde_programs::{Dress, Entry, Shelf};
use vde_taskbar::Chosen;
use vde_theme::Appearance;
use vde_toolkit::{Desk, Offscreen, render::Renderer};

use super::{Asked, Remembered, Tab};
use crate::{Message, SettingsApp};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/scenes");
const PROGRAMS: [(&str, &str, &str); 7] = [
    ("files", "Files", "vde-files"),
    ("heron", "Heron", "internet-web-browser"),
    ("terminal", "Terminal", "vde-terminal"),
    ("editor", "Text Editor", "vde-editor"),
    ("mail", "Mailbox", "internet-mail"),
    ("tidepool", "Tidepool", "lollypop"),
    ("settings", "Settings", "vde-settings"),
];
const SIGNS: [(&str, &str, &str); 4] = [
    ("driftsync", "Driftsync", "syncthing"),
    ("keepass", "KeePassXC", "keepassxc"),
    ("parley", "Parley", "element"),
    ("steam", "Steam", "steam"),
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
    let mut shelf = Shelf::default();
    let mut app = SettingsApp {
        page: Page::Panel,
        settings: settings.clone(),
        ..SettingsApp::default()
    };

    app.shortcuts.programs = PROGRAMS
        .map(|(id, name, icon)| Entry {
            id: id.to_owned(),
            icon: Some(icon.to_owned()),
            ..Entry::of_a_command(name.to_owned(), id.to_owned())
        })
        .into();

    app.remembered = SIGNS
        .map(|(id, name, icon)| Remembered {
            seen: SeenIcon {
                id: id.to_owned(),
                name: name.to_owned(),
            },
            picture: drawn(&mut shelf, icon),
        })
        .into();
    app.walls.look(settings, None, &Desk::default().post());
    thread::sleep(Duration::from_millis(1200));
    app
}

#[test]
#[ignore = "draws the page of the taskbar with what its drawing has on it, to be held beside it"]
fn the_page_of_the_taskbar_is_drawn_as_it_was_designed() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, (width, height), scale, text) in [
        ("dark", Appearance::Dark, (1060, 875), 1.5, 1.0),
        ("light", Appearance::Light, (1060, 875), 1.5, 1.0),
        ("narrow", Appearance::Dark, (640, 760), 1.0, 1.0),
        ("large", Appearance::Dark, (1060, 1000), 1.0, 1.5),
    ] {
        for (name, chosen, tab) in [
            ("clock", Some(Chosen::Item(Part::Time)), Tab::Items),
            ("tray", Some(Chosen::Item(Part::Signs)), Tab::Items),
            ("app", Some(Chosen::App("heron".to_owned())), Tab::Items),
            ("nothing", None, Tab::Items),
            ("place", None, Tab::Place),
            ("upright", None, Tab::Place),
        ] {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.text.size = text;
            settings.panel.floats = tab == Tab::Place;
            settings.panel.pinned = PROGRAMS.map(|(id, ..)| id.to_owned()).into();
            settings.panel.put_away = ["keepass", "parley", "steam", "vde:clipboard"]
                .map(str::to_owned)
                .into();

            if name == "upright" {
                settings.panel.edge = vde_core::Edge::Left;
            }

            vde_words::settle(settings.language);

            let measure =
                Offscreen::<SettingsApp>::measure_at(&renderer, &settings, scale * text as f32);
            let mut window = Offscreen::of(app_with(&settings), &settings, measure);

            let mut shelf = Shelf::default();

            for (_, _, icon) in PROGRAMS {
                if let Some(picture) = drawn(&mut shelf, icon) {
                    window.app_mut().faces.knows(icon, picture);
                }
            }

            window.is_sized(width, height);
            window.says(Message::Taskbar(Asked::Turned(tab)));

            if let Some(chosen) = chosen {
                window.says(Message::Taskbar(Asked::Choose(chosen)));
            }

            window.waits(Duration::from_secs(2));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("settings-{name}-{look}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

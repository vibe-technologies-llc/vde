use std::{
    ffi::OsString,
    fs::{self, File},
    path::{Path, PathBuf},
};

use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, theme::Appearance};
use vde_words::Language;

use crate::{
    app::{Message, SpaceApp},
    count::Unreadable,
    tests::{demo_snapshot, empty_snapshot},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/space");

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    language: Language,
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
}

impl Stage<'_> {
    fn open(&self, snapshot: crate::count::Snapshot) -> Offscreen<SpaceApp> {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let measure = Offscreen::<SpaceApp>::measure_of(self.renderer, &settings);
        let root = snapshot.root_path.clone();
        let app = SpaceApp::imagined(root, PathBuf::from("/home/person"), snapshot);
        let sign = |side| own_icons::drawn(own_icons::SPACE, side, None);

        let mut window = Offscreen::of(app, &settings, measure);

        window.says(Message::Icons(sign(18), sign(128)));
        window
    }

    fn takes(&self, name: &str, window: &mut Offscreen<SpaceApp>) {
        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn takes_all(&self) {
        let mut finished = self.open(demo_snapshot(true));

        finished.says(Message::Select(Some(0)));
        self.takes("01-finished", &mut finished);

        let mut counting = self.open(demo_snapshot(false));

        counting.says(Message::Select(Some(0)));
        self.takes("02-counting", &mut counting);

        let mut inside = self.open(demo_snapshot(true));

        inside.says(Message::EnterRow(0));
        self.takes("03-inside-folder", &mut inside);

        let mut chosen = self.open(demo_snapshot(true));

        chosen.says(Message::Select(Some(1)));
        self.takes("04-chosen", &mut chosen);

        let mut empty = self.open(empty_snapshot());

        empty.app_mut().trail = vec![OsString::from("Empty")];
        empty.says(Message::Nothing);
        self.takes("05-empty", &mut empty);

        let mut unreadable_snap = demo_snapshot(true);

        unreadable_snap.unreadable = Unreadable {
            count: 3,
            names: vec![
                PathBuf::from("root-only"),
                PathBuf::from("var/private"),
                PathBuf::from("backup/locked"),
            ],
        };

        let mut unreadable = self.open(unreadable_snap);

        unreadable.says(Message::Select(Some(0)));
        self.takes("06-unreadable", &mut unreadable);

        let mut undo = self.open(demo_snapshot(true));

        undo.says(Message::Select(Some(0)));
        undo.says(Message::BinSelected);
        self.takes("07-undo-toast", &mut undo);

        if self.look.name == "dark" {
            let mut narrow = self.open(demo_snapshot(true));

            narrow.is_sized(740, 480);
            narrow.says(Message::Select(Some(0)));
            self.takes("08-narrow", &mut narrow);

            let mut large = self.open(demo_snapshot(true));

            large.is_sized(1440, 880);
            large.says(Message::Select(Some(0)));
            self.takes("09-large-window", &mut large);
        }
    }
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();
    let look = |name, appearance, text, language| Look {
        name,
        appearance,
        text,
        language,
    };

    fs::create_dir_all(INTO).unwrap();

    for look in [
        look("dark", Appearance::Dark, 1.0, Language::English),
        look("light", Appearance::Light, 1.0, Language::English),
        look("text15", Appearance::Dark, 1.5, Language::English),
        look("german", Appearance::Dark, 1.0, Language::German),
        look("arabic", Appearance::Dark, 1.0, Language::Arabic),
    ] {
        vde_words::settle(Some(look.language));

        Stage {
            renderer: &renderer,
            look,
        }
        .takes_all();
    }
}

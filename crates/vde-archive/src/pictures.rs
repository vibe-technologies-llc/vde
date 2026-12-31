use std::{
    fs::{self, File},
    path::Path,
};

use vde_picture::write_a_png;
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, theme::Appearance};
use vde_words::Language;

use crate::{
    app::{ArchiveApp, Launch},
    tests::{
        demo_damaged_app, demo_done_app, demo_harbour_app, demo_locked_app, demo_new_archive_app,
        demo_preview_app, demo_tested_app, demo_warned_app, demo_working_app,
    },
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/archive");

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
    fn snap(&self, name: &str, app: ArchiveApp, width: i32, height: i32) {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let measure = Offscreen::<ArchiveApp>::measure_of(self.renderer, &settings);
        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(width as u32, height as u32);

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn takes_all(&self) {
        let scale = if self.look.text > 1.2 { 1.45 } else { 1.0 };
        let w_card = (460.0 * scale) as i32;
        let h_card = (450.0 * scale) as i32;
        let w_inside = (760.0 * scale) as i32;
        let h_inside = (560.0 * scale) as i32;

        self.snap("01-card", demo_harbour_app(false), w_card, h_card);
        self.snap("02-inside", demo_harbour_app(true), w_inside, h_inside);
        self.snap(
            "03-locked",
            demo_locked_app(),
            w_card,
            (460.0 * scale) as i32,
        );
        self.snap(
            "04-warned",
            demo_warned_app(),
            w_card,
            (500.0 * scale) as i32,
        );

        if matches!(self.look.name, "dark" | "light" | "arabic") {
            self.snap(
                "05-new-archive",
                demo_new_archive_app(),
                w_card,
                (470.0 * scale) as i32,
            );
            self.snap(
                "06-empty",
                ArchiveApp::new(Launch::MadeUp),
                w_card,
                (360.0 * scale) as i32,
            );
            self.snap(
                "07-working",
                demo_working_app(),
                w_card,
                (270.0 * scale) as i32,
            );
            self.snap("08-done", demo_done_app(), w_card, (290.0 * scale) as i32);
            self.snap(
                "09-damaged",
                demo_damaged_app(),
                w_card,
                (310.0 * scale) as i32,
            );
            self.snap(
                "10-tested",
                demo_tested_app(),
                w_card,
                (180.0 * scale) as i32,
            );
            self.snap("11-preview", demo_preview_app(), w_inside, h_inside);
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
        look("large", Appearance::Dark, 1.5, Language::English),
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

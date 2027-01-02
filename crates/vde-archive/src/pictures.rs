use std::{
    fs::{self, File},
    path::Path,
    time::Duration,
};

use vde_picture::write_a_png;
use vde_toolkit::{
    App, Film, Offscreen,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};
use vde_words::Language;

use crate::{
    app::{Archive, ArchiveApp, Message},
    tests,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/archive");

type Made = fn() -> Archive;

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
}

impl Stage<'_> {
    fn window(&self, app: ArchiveApp, (width, height): (u32, u32)) -> Offscreen<ArchiveApp> {
        let mut settings = Settings {
            appearance: self.look.appearance,
            language: Some(Language::English),
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let measure = Offscreen::<ArchiveApp>::measure_of(self.renderer, &settings);
        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(width, height);
        window
    }

    fn takes(&self, name: &str, window: &mut Offscreen<ArchiveApp>) {
        const PATIENCE: usize = 40;

        for _ in 0..PATIENCE {
            let _ = window.pictured(self.renderer).unwrap();

            std::thread::sleep(Duration::from_millis(15));
            window.hears_what_is_posted();
        }

        window.waits(Duration::from_secs(2));

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();

        if let Some(raised) = window.pictured_raised(self.renderer).unwrap() {
            let path = Path::new(INTO).join(format!("{}-{name}-raised.png", self.look.name));

            write_a_png(&raised, File::create(path).unwrap()).unwrap();
        }
    }

    fn snaps(&self, name: &str, app: ArchiveApp, size: (u32, u32)) {
        self.takes(name, &mut self.window(app, size));
    }
}

fn presses(window: &mut Offscreen<ArchiveApp>, button: PointerButton, at: (f32, f32)) {
    let (x, y) = window.on_the_surface(at);

    window.points(Pointed::Moved { x, y });
    window.points(Pointed::Pressed { button, at: 0 });
    window.points(Pointed::Released { button });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at() {
    const USUAL: (u32, u32) = (920, 560);

    let renderer = Renderer::open_to_draw().unwrap();
    let states: [(&str, Made); 11] = [
        ("01-opened", tests::lisbon),
        ("02-selected", tests::photos),
        ("03-extracting", tests::extracting),
        ("04-encrypted", tests::taxes),
        ("05-names-encrypted", tests::diary),
        ("08-extracted", tests::extracted),
        ("09-no-room", tests::without_room),
        ("10-damaged", tests::damaged),
        ("11-preview", tests::previewed),
        ("12-found", tests::found),
        ("13-read-only", || {
            let mut archive = tests::lisbon();

            archive.kind = Some(vde_packing::Kind::TarZstd);
            archive
        }),
    ];

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    for (name, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                text,
            },
        };

        for (name, archive) in states {
            stage.snaps(name, tests::with(archive()), USUAL);
        }

        stage.snaps("06-nothing-open", tests::nothing_open(), USUAL);
        stage.snaps("07-new-archive", tests::new_archive(), USUAL);
        stage.snaps("14-narrow", tests::with(tests::photos()), (520, 420));

        let mut extract = stage.window(tests::with(tests::lisbon()), USUAL);

        presses(&mut extract, PointerButton::Left, (134.0, 101.0));
        stage.takes("15-extract-menu", &mut extract);

        let mut row = stage.window(tests::with(tests::photos()), USUAL);

        presses(&mut row, PointerButton::Right, (384.0, 242.0));
        stage.takes("16-row-menu", &mut row);

        let mut about = stage.window(tests::with(tests::photos()), USUAL);

        about.says(Message::TellAboutTheArchive);
        stage.takes("17-properties", &mut about);

        let mut several = stage.window(tests::with(tests::lisbon()), USUAL);
        let mut desk = vde_toolkit::Desk::default();

        several.app_mut().update(Message::NewTab, &mut desk);
        several.says(Message::ClosePreview);
        stage.takes("18-two-tabs", &mut several);

        let working = tests::extracting().working.unwrap();
        let (number, progress) = (working.number, working.progress.clone().unwrap());

        let mut behind = tests::lisbon();

        behind.working = Some(working);

        let mut behind = stage.window(tests::with(behind), USUAL);

        behind.app_mut().update(Message::NewTab, &mut desk);
        behind.says(Message::WorkProgress(number, progress));
        stage.takes("20-works-in-another-tab", &mut behind);

        let mut naming = tests::photos();

        naming.is_chosen_anew(vde_toolkit::Chosen::only(3));

        let mut naming = stage.window(tests::with(naming), USUAL);

        naming.says(Message::StartRename);
        stage.takes("19-rename", &mut naming);
    }
}

#[test]
#[ignore = "needs a GPU"]
fn opening_a_folder_and_going_back_is_filmed() {
    const MOMENTS: [u64; 6] = [0, 24, 64, 96, 128, 240];
    const PAGING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/paging");

    fs::create_dir_all(PAGING).unwrap();
    vde_words::settle(Some(Language::English));

    let renderer = Renderer::open_to_draw().unwrap();
    let stage = Stage {
        renderer: &renderer,
        look: Look {
            name: "dark",
            appearance: Appearance::Dark,
            text: 1.0,
        },
    };
    let mut window = stage.window(tests::with(tests::lisbon()), (760, 420));
    let mut film = Film::of(&Settings::default().motion);

    for _ in 0..40 {
        window.pictured(&renderer).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        window.hears_what_is_posted();
    }

    window.rests(&mut film);

    for (name, said) in [
        ("opened", Message::Go("Photos".into())),
        ("back", Message::GoBack),
    ] {
        window.says(said);

        let pixels = window
            .filmed(&renderer, &mut film, &MOMENTS.map(Duration::from_millis), 3)
            .unwrap();
        let path = Path::new(PAGING).join(format!("archive-{name}.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        window.rests(&mut film);
    }
}

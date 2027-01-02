use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use vde_compress::Said;
use vde_core::{Picture, Pixels, Size};
use vde_picture::write_a_png;
use vde_toolkit::{
    App, Film, Offscreen, Pick,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
    widgets::Shape,
};
use vde_words::Language;
use vde_work::Format;

use crate::{
    app::{Archive, ArchiveApp, Message},
    tests,
    worker::There,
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
    fn window(&self, mut app: ArchiveApp, (width, height): (u32, u32)) -> Offscreen<ArchiveApp> {
        app.recent = tests::opened_before();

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

    fn settles(&self, window: &mut Offscreen<ArchiveApp>) {
        const PATIENCE: usize = 40;

        for _ in 0..PATIENCE {
            let _ = window.pictured(self.renderer).unwrap();

            std::thread::sleep(Duration::from_millis(15));
            window.hears_what_is_posted();
        }
    }

    fn takes(&self, name: &str, window: &mut Offscreen<ArchiveApp>) {
        self.settles(window);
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

fn place_of_the(window: &mut Offscreen<ArchiveApp>, words: &str) -> (f32, f32) {
    window
        .shapes()
        .into_iter()
        .find_map(|shape| match shape {
            Shape::Text { x, y, text, .. } if text.as_str() == words => Some((x + 6.0, y + 8.0)),
            _ => None,
        })
        .unwrap()
}

fn made_up_photos(app: &ArchiveApp) -> (u64, Vec<(PathBuf, Picture)>) {
    const SHAPES: [(i32, i32); 4] = [(300, 200), (200, 300), (320, 180), (240, 240)];

    let archive = app.shown();
    let photos = archive.photos.as_ref().unwrap();

    let seen = archive
        .tree
        .shown
        .iter()
        .map(|id| &archive.tree.nodes[*id])
        .filter(|node| !node.is_folder)
        .enumerate()
        .map(|(nth, node)| {
            (
                node.path.clone(),
                sky(SHAPES[nth % SHAPES.len()], nth as f32),
            )
        })
        .collect();

    (photos.id, seen)
}

fn sky((width, height): (i32, i32), nth: f32) -> Picture {
    let bytes = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x as f32, y as f32 / height as f32)))
        .flat_map(|(x, down)| {
            let shore = 0.62 + 0.04 * (x / 40.0 + nth).sin();
            let warm = (nth * 0.9).sin() * 0.5 + 0.5;

            let (red, green, blue) = if down < shore {
                (
                    0.35 + warm * down,
                    0.45 + 0.3 * down,
                    0.8 - 0.4 * warm * down,
                )
            } else {
                (0.1 + 0.1 * warm, 0.3, 0.42 - 0.2 * (down - shore))
            };

            [blue, green, red, 1.0].map(|part| (part.clamp(0.0, 1.0) * 255.0) as u8)
        })
        .collect();

    Picture::from(Pixels {
        size: Size { width, height },
        bytes,
    })
}

fn every_state_is_drawn(look: Look) {
    const USUAL: (u32, u32) = (980, 620);
    const NARROW: (u32, u32) = (520, 620);

    let renderer = Renderer::open_to_draw().unwrap();
    let states: [(&str, Made); 11] = [
        ("opened", tests::lisbon),
        ("unfolded", tests::unfolded),
        ("extracting", tests::extracting),
        ("extracted", tests::extracted),
        ("password", tests::taxes),
        ("names-encrypted", tests::diary),
        ("damaged", tests::damaged),
        ("preview", tests::previewed),
        ("found", tests::found),
        ("very-full", tests::website),
        ("read-only", || {
            let mut archive = tests::lisbon();

            archive.kind = Some(vde_packing::Kind::TarZstd);
            archive
        }),
    ];

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    let stage = Stage {
        renderer: &renderer,
        look,
    };

    for (name, archive) in states {
        stage.snaps(name, tests::with(archive()), USUAL);
    }

    for (name, archive) in [
        ("narrow-opened", tests::lisbon as Made),
        ("narrow-extracting", tests::extracting),
        ("narrow-extracted", tests::extracted),
        ("narrow-password", tests::taxes),
    ] {
        stage.snaps(name, tests::with(archive()), NARROW);
    }

    let mut full = tests::with(tests::without_room());

    full.there = full.there.take().map(|(folder, there)| {
        let there = There {
            free: 91_000_000,
            ..There::clone(&there)
        };

        (folder, Arc::new(there))
    });
    stage.snaps("no-room", full, USUAL);

    let mut inside = stage.window(tests::with(tests::lisbon()), USUAL);

    inside.says(Message::Go("Photos".into()));

    let (number, seen) = made_up_photos(inside.app());

    inside.says(Message::PhotosSeen(number, seen));
    inside.says(Message::Picked(Pick::Only(5)));
    inside.says(Message::Picked(Pick::Also(6)));
    stage.takes("inside", &mut inside);

    stage.snaps("nothing-open", tests::nothing_open(), USUAL);
    stage.snaps("narrow-nothing-open", tests::nothing_open(), NARROW);
    stage.snaps("new-archive", tests::new_archive(), USUAL);
    stage.snaps("narrow-new-archive", tests::new_archive(), NARROW);

    let mut empty = stage.window(tests::with(Archive::default()), USUAL);

    empty.says(Message::StartNewArchive);
    stage.takes("new-archive-empty", &mut empty);

    let mut locks = stage.window(tests::new_archive(), USUAL);

    let tab = locks.app_mut().tabs.focused().id;

    for said in [Said::As(Format::SevenZip), Said::Locks] {
        locks.says(Message::Compress(tab, said));
    }

    stage.takes("new-archive-password", &mut locks);

    let mut into = stage.window(tests::with(tests::lisbon()), USUAL);

    stage.settles(&mut into);

    let at = place_of_the(&mut into, "Downloads");

    presses(&mut into, PointerButton::Left, at);
    stage.takes("destination-menu", &mut into);

    let mut row = stage.window(tests::with(tests::unfolded()), USUAL);

    stage.settles(&mut row);

    let at = place_of_the(&mut row, "Ferry to Cacilhas.jpg");

    presses(&mut row, PointerButton::Right, at);
    stage.takes("right-click", &mut row);

    let mut about = stage.window(tests::with(tests::photos()), USUAL);

    about.says(Message::TellAboutTheArchive);
    stage.takes("properties", &mut about);

    let mut several = stage.window(tests::with(tests::lisbon()), USUAL);
    let mut desk = vde_toolkit::Desk::default();

    several.app_mut().update(Message::NewTab, &mut desk);
    several.says(Message::StepBack);
    stage.takes("two-tabs", &mut several);

    let working = tests::extracting().working.unwrap();
    let (number, progress) = (working.number, working.progress.clone().unwrap());

    let mut behind = tests::lisbon();

    behind.working = Some(working);

    let mut behind = stage.window(tests::with(behind), USUAL);

    behind.app_mut().update(Message::NewTab, &mut desk);
    behind.says(Message::WorkProgress(number, progress));
    stage.takes("works-in-another-tab", &mut behind);

    let mut naming = tests::photos();

    naming.is_chosen_anew(vde_toolkit::Chosen::only(3));

    let mut naming = stage.window(tests::with(naming), USUAL);

    naming.says(Message::StartRename);
    stage.takes("rename", &mut naming);
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_the_dark() {
    every_state_is_drawn(Look {
        name: "dark",
        appearance: Appearance::Dark,
        text: 1.0,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_the_light() {
    every_state_is_drawn(Look {
        name: "light",
        appearance: Appearance::Light,
        text: 1.0,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_with_large_text() {
    every_state_is_drawn(Look {
        name: "large",
        appearance: Appearance::Dark,
        text: 1.5,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn unfolding_a_folder_opening_it_and_going_back_is_filmed() {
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
    let mut window = stage.window(tests::with(tests::lisbon()), (980, 620));
    let mut film = Film::of(&Settings::default().motion);

    for _ in 0..40 {
        window.pictured(&renderer).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        window.hears_what_is_posted();
    }

    window.rests(&mut film);

    for (name, said) in [
        ("unfolded", Message::Unfold("Photos".into())),
        ("folded", Message::Unfold("Photos".into())),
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

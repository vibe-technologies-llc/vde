use std::{
    fs::{self, File},
    path::Path,
    sync::Arc,
    time::Duration,
};

use vde_drives::Piece;
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{
    Film, Offscreen,
    config::{Motion, Settings},
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};
use vde_words::Language;

use crate::{
    app::{Disks, Message, Page},
    asking::{Asks, Filling, Moving, OwnErasing, Place, Resizing},
    bench::{Seen, Underway},
    draft::Draft,
    imagined::{
        blank_stick, drive, drives, measured, past_of, readings_of, with_a_closed_archive, writing,
    },
    tests::{GIGABYTE, pressed_at},
};

const WIDE: u32 = 1000;
const TALL: u32 = 700;
const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/disks");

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
    fn window(&self) -> Offscreen<Disks> {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let measure = Offscreen::<Disks>::measure_of(self.renderer, &settings);

        let sign = |side| own_icons::drawn(own_icons::DISKS, side, None);
        let mut window = Offscreen::of(Disks::default(), &settings, measure);

        window.says(Message::Icons(sign(18), sign(128)));
        window
    }

    fn open(&self, seen: Seen) -> Offscreen<Disks> {
        let mut window = self.window();
        let disks = seen.disks.clone();

        window.is_sized(WIDE, TALL);
        window.says(Message::Seen(Arc::new(seen)));
        window.says(Message::SpeedsKept(measured()));
        window.says(Message::Remembered(past_of(&drive("Boreal Red"))));

        for disk in disks.iter().filter(|disk| disk.health.is_some()) {
            window.says(Message::Readings(disk.id().to_owned(), readings_of(disk)));
        }

        window
    }

    fn takes(&self, name: &str, window: &mut Offscreen<Disks>) {
        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn after(&self, name: &str, seen: Seen, messages: Vec<Message>) {
        let mut window = self.open(seen);

        for message in messages {
            window.says(message);
        }

        self.takes(name, &mut window);
    }

    fn takes_what_lies_open(&self) {
        let seen = || drives(false);

        self.after("01-drive", seen(), vec![piece_of("Norden M2", 2)]);
        self.after("02-failing", seen(), vec![chooses("Boreal Red")]);
        self.after(
            "03-health",
            seen(),
            vec![chooses("Boreal Red"), Message::Goes(Page::Health)],
        );
        self.after("04-healthy", seen(), vec![Message::Goes(Page::Health)]);
        self.after(
            "05-speed",
            seen(),
            vec![chooses("Boreal Red"), Message::Goes(Page::Speed)],
        );
        self.after(
            "06-writing",
            seen(),
            vec![chooses("Pocket"), Message::Underway(vec![writing(0.215)])],
        );
        self.after(
            "07-verifying",
            seen(),
            vec![chooses("Pocket"), Message::Underway(vec![writing(0.7)])],
        );
        self.after(
            "08-very-full",
            drives(true),
            vec![Message::ChoosesPiece(
                drives(true).disks[0].parts()[4].start,
            )],
        );
        self.after("09-blank-stick", blank_stick(), vec![chooses("Pocket")]);
        self.after("10-stick", seen(), vec![chooses("Camera card")]);
        self.after(
            "11-no-health",
            seen(),
            vec![chooses("Pocket"), Message::Goes(Page::Health)],
        );
        self.after(
            "12-other-work",
            seen(),
            vec![
                chooses("Kestrel S3"),
                Message::Underway(vec![Underway {
                    disk: drive("Kestrel S3").id().to_owned(),
                    what: crate::words::doing_saves("Kestrel S3"),
                    is_an_image_written: false,
                    ..writing(0.4)
                }]),
            ],
        );
        self.after(
            "13-half-moved",
            seen(),
            vec![
                chooses("Kestrel S3"),
                Message::Chooses(drive("Boreal Red").id().to_owned()),
                Message::MovesLeft(vec![half_moved()]),
            ],
        );
        self.after(
            "14-nothing-found",
            seen(),
            vec![Message::Searches("zebra".to_owned())],
        );
        self.after(
            "15-no-drives",
            Seen {
                disks: Vec::new(),
                ..seen()
            },
            Vec::new(),
        );
        self.after(
            "16-not-reached",
            Seen {
                is_known: true,
                ..Seen::default()
            },
            Vec::new(),
        );
    }

    fn takes_what_is_drafted_and_asked(&self) {
        let asks = |asks| Message::Asks(Box::new(asks));
        let boreal = drive("Boreal Red");
        let archive = with_a_closed_archive().disks[1].parts()[0].clone();
        let vault = boreal.parts()[1].clone();

        let resizing = Resizing::of(&archive, &with_a_closed_archive()).unwrap();
        let resized = Resizing {
            sizing: resizing.sizing.typed("2,400".to_owned()),
            ..resizing
        };
        let moving = Moving::of(&boreal, &vault, None).unwrap();
        let moved = Moving {
            before: moving.before.typed("200".to_owned()),
            ..moving
        };
        let drafts = |draft| Message::Drafts(Some(Box::new(draft)));

        self.after(
            "20-resizes",
            with_a_closed_archive(),
            vec![
                chooses("Boreal Red"),
                drafts(Draft::Resizes(resized.clone())),
            ],
        );
        self.after(
            "21-moves",
            drives(false),
            vec![chooses("Boreal Red"), drafts(Draft::Moves(moved.clone()))],
        );
        self.after(
            "22-asks-to-resize",
            with_a_closed_archive(),
            vec![chooses("Boreal Red"), asks(Asks::Resizes(resized))],
        );
        self.after(
            "23-asks-to-move",
            drives(false),
            vec![chooses("Boreal Red"), asks(Asks::Moves(moved))],
        );
        self.after(
            "24-formats",
            drives(false),
            vec![
                piece_of("Norden M2", 4),
                asks(Asks::Fills(Filling::of(
                    Place::Part(Box::new(drive("Norden M2").parts()[4].clone())),
                    &drives(false),
                ))),
            ],
        );
        self.after(
            "25-properties",
            drives(false),
            vec![
                piece_of("Norden M2", 4),
                Message::ShowsTheProperties(Some(drive("Norden M2").parts()[4].device.clone())),
            ],
        );
        self.after(
            "26-writes",
            drives(false),
            vec![chooses("Pocket"), asks(crate::tests::writing())],
        );

        let free = drive("Boreal Red")
            .pieces
            .iter()
            .find_map(|piece| match piece {
                Piece::Free(free) => Some(*free),
                Piece::Part(_) => None,
            })
            .unwrap();

        self.after(
            "27-new-part",
            drives(false),
            vec![
                chooses("Boreal Red"),
                Message::ChoosesPiece(free.start),
                asks(Asks::Fills(Filling::of(
                    Place::Free(Box::new(boreal.clone()), free),
                    &drives(false),
                ))),
            ],
        );
        self.after(
            "28-unlocks",
            drives(false),
            vec![
                chooses("Boreal Red"),
                Message::ChoosesPiece(vault.start),
                asks(Asks::Unlocks {
                    part: Box::new(vault),
                    secret: vde_core::Secret::of("harbour"),
                    is_wrong: true,
                }),
            ],
        );
        self.after(
            "29-erases-itself",
            drives(false),
            vec![
                chooses("Boreal Red"),
                asks(Asks::ErasesItself(
                    OwnErasing::of(&crate::tests::disk("Boreal")).unwrap(),
                )),
            ],
        );
    }

    fn takes_what_is_pointed_at(&self) {
        let games = drive("Norden M2").parts()[4].start;
        let of_boreal = format!("disk:{}", drive("Boreal Red").id());

        for (name, area) in [
            ("40-right-click", format!("row:{games}")),
            ("41-right-click-on-a-drive", of_boreal),
        ] {
            let mut window = self.open(drives(false));

            window.says(Message::ChoosesPiece(games));

            let at = middle_of(&window, &area);

            pressed_at(&mut window, at, PointerButton::Right);
            self.takes(name, &mut window);
        }

        let mut window = self.open(drives(false));

        window.says(chooses("Boreal Red"));
        window.says(Message::Goes(Page::Speed));

        let (x, y) = window.on_the_surface((760.0, 440.0));

        window.points(Pointed::Moved { x: x - 9.0, y });
        window.points(Pointed::Moved { x, y });
        self.takes("42-speed-pointed-at", &mut window);
    }

    fn takes_every_size(&self) {
        for (name, drive, page, (wide, tall)) in [
            ("30-narrow", "Norden M2", Page::Drive, (560, 720)),
            ("31-narrow-failing", "Boreal Red", Page::Drive, (560, 720)),
            ("32-narrow-health", "Boreal Red", Page::Health, (560, 720)),
            ("33-narrow-speed", "Boreal Red", Page::Speed, (560, 720)),
            ("34-between", "Norden M2", Page::Drive, (760, 700)),
            ("35-large", "Norden M2", Page::Drive, (1920, 1080)),
        ] {
            let mut window = self.open(drives(false));

            window.is_sized(wide, tall);
            window.says(chooses(drive));
            window.says(Message::Goes(page));
            self.takes(name, &mut window);
        }

        self.takes_what_is_pointed_at();

        let mut window = self.open(drives(false));

        window.is_sized(560, 720);
        window.says(Message::LooksForSomething);
        self.takes("36-narrow-search", &mut window);
    }
}

fn middle_of(window: &Offscreen<Disks>, area: &str) -> (f32, f32) {
    let rect = window.lies_where(area).unwrap();

    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

fn chooses(name: &str) -> Message {
    Message::Chooses(drive(name).id().to_owned())
}

fn piece_of(name: &str, place: usize) -> Message {
    Message::ChoosesPiece(drive(name).parts()[place].start)
}

fn half_moved() -> vde_drives::Move {
    let boreal = drive("Boreal Red");

    boreal
        .move_of(boreal.parts()[1], boreal.parts()[1].start + 100 * GIGABYTE)
        .unwrap()
}

#[test]
#[ignore = "needs a GPU"]
fn every_page_and_question_is_drawn_to_look_at() {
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
        look("right-to-left", Appearance::Dark, 1.0, Language::Arabic),
    ] {
        vde_words::settle(Some(look.language));

        let stage = Stage {
            renderer: &renderer,
            look,
        };

        stage.takes_what_lies_open();
        stage.takes_what_is_drafted_and_asked();
        stage.takes_every_size();
    }
}

#[test]
#[ignore = "needs a GPU"]
fn another_disk_and_its_health_are_filmed_to_look_at() {
    const MOMENTS: [u64; 8] = [0, 8, 24, 40, 64, 96, 136, 200];

    let renderer = Renderer::open_to_draw().unwrap();
    let moments = MOMENTS.map(Duration::from_millis);

    fs::create_dir_all(INTO).unwrap();

    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                text: 1.0,
                language: Language::English,
            },
        };

        for (film, before, pressed) in [
            ("disk-below", vec![], chooses("Boreal Red")),
            (
                "disk-above",
                vec![chooses("Boreal Red")],
                chooses("Norden M2"),
            ),
            ("health", vec![], Message::Goes(Page::Health)),
            (
                "back-from-health",
                vec![Message::Goes(Page::Health)],
                Message::Goes(Page::Drive),
            ),
        ] {
            let mut window = stage.open(drives(false));
            let mut reel = Film::of(&Motion::default());

            before.into_iter().for_each(|message| window.says(message));
            window.rests(&mut reel);
            window.says(pressed);

            let pictures = window.filmed(&renderer, &mut reel, &moments, 4).unwrap();
            let path = Path::new(INTO).join(format!("film-{film}-{name}.png"));

            write_a_png(&pictures, File::create(path).unwrap()).unwrap();
        }
    }
}

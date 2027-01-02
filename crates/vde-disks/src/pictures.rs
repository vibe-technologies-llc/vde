use std::{
    fs::{self, File},
    path::Path,
    sync::Arc,
    time::Duration,
};

use vde_drives::Readings;
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{
    Film, Offscreen,
    config::{Motion, Settings},
    render::Renderer,
    theme::Appearance,
};
use vde_words::Language;

use crate::{
    app::{Disks, Message, Page},
    asking::{Asks, Filling, Moving, OwnErasing, Place, Resizing},
    bench::{Seen, Underway},
    history::History,
    tests::{GIGABYTE, closed, disk, part_of, readings, seen, speed, writing},
};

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

    fn open(&self) -> Offscreen<Disks> {
        let mut window = self.window();

        window.says(Message::Seen(Arc::new(seen())));
        window.says(Message::Readings(
            disk("Norden").id().to_owned(),
            readings(),
        ));
        window
    }

    fn takes(&self, name: &str, window: &mut Offscreen<Disks>) {
        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn after(&self, name: &str, messages: Vec<Message>) {
        let mut window = self.open();

        for message in messages {
            window.says(message);
        }

        self.takes(name, &mut window);
    }

    fn takes_all(&self) {
        let chooses = |name| Message::Chooses(disk(name).id().to_owned());
        let asks = |asks| Message::Asks(Box::new(asks));
        let measured = Message::Measured(disk("Norden").id().to_owned(), speed());
        let writes = Message::Underway(vec![Underway {
            number: 1,
            disk: disk("Pocket").id().to_owned(),
            what: crate::words::doing_writes("Pocket 64 GB", "Win11_English_x64.iso"),
            share: Some(0.42),
            told: Some((27 * GIGABYTE / 10, 64 * GIGABYTE / 10)),
            left: Some(Duration::from_secs(170)),
            can_be_stopped: true,
        }]);

        self.after("01-drive", vec![measured.clone()]);
        self.after("02-health", vec![measured, Message::Goes(Page::Health)]);
        self.after("15-changed", changed());
        self.after("03-large", vec![chooses("Boreal")]);
        self.after(
            "04-unused",
            vec![chooses("Boreal"), Message::ChoosesPiece(3501 * GIGABYTE)],
        );
        self.after(
            "13-new-part",
            vec![
                chooses("Boreal"),
                Message::ChoosesPiece(3501 * GIGABYTE),
                asks(Asks::Fills(Filling::of(
                    Place::Free(
                        Box::new(disk("Boreal")),
                        vde_drives::Free {
                            start: 3501 * GIGABYTE,
                            size: 499 * GIGABYTE,
                            is_inside: false,
                        },
                    ),
                    &seen(),
                ))),
            ],
        );
        self.after("05-writing", vec![chooses("Pocket"), writes]);
        self.after(
            "06-formats",
            vec![
                chooses("Pocket"),
                asks(Asks::Fills(Filling::of(
                    Place::Part(Box::new(part_of("Pocket", 0))),
                    &seen(),
                ))),
            ],
        );
        self.after("07-writes", vec![chooses("Pocket"), asks(writing())]);

        let archive = closed(part_of("Boreal", 0));

        self.after(
            "08-resizes",
            vec![
                chooses("Boreal"),
                asks(Asks::Resizes(Resizing::of(&archive, &seen()).unwrap())),
            ],
        );

        let boreal = disk("Boreal");
        let vault = part_of("Boreal", 1);

        let moving = Moving::of(&boreal, &vault, None).unwrap();
        let moved = |gigabytes: &str| {
            asks(Asks::Moves(Moving {
                before: moving.before.typed(gigabytes.to_owned()),
                ..moving.clone()
            }))
        };

        self.after("16-moves", vec![chooses("Boreal"), moved("100")]);
        self.after(
            "17-half-moved",
            vec![
                chooses("Boreal"),
                Message::ChoosesPiece(vault.start),
                Message::MovesLeft(vec![boreal.move_of(&vault, 3101 * GIGABYTE).unwrap()]),
            ],
        );
        self.after(
            "18-erases-itself",
            vec![
                chooses("Boreal"),
                asks(Asks::ErasesItself(OwnErasing::of(&boreal).unwrap())),
            ],
        );
        self.after(
            "09-unlocks",
            vec![
                chooses("Boreal"),
                Message::ChoosesPiece(3001 * GIGABYTE),
                asks(Asks::Unlocks {
                    part: Box::new(part_of("Boreal", 1)),
                    secret: vde_core::Secret::of("harbour"),
                    is_wrong: true,
                }),
            ],
        );

        let mut window = self.window();

        window.says(Message::Seen(Arc::new(Seen {
            is_known: true,
            ..Seen::default()
        })));
        self.takes("10-not-reached", &mut window);

        for (name, width) in [("11-folded", 700), ("12-least", 560), ("14-large", 1920)] {
            let mut window = self.open();

            window.is_sized(width, 640);
            self.takes(name, &mut window);
        }
    }
}

fn changed() -> Vec<Message> {
    let machine = disk("Norden");
    let mut history = History::default();
    let later = Readings {
        life_used: Some(6),
        was_written: readings().was_written.map(|bytes| bytes + 912 * GIGABYTE),
        errors: Some(3),
        ..readings()
    };

    history.learns(&machine, &readings(), 100);
    history.learns(&machine, &later, 250);

    vec![
        Message::Readings(machine.id().to_owned(), later),
        Message::Remembered(history),
        Message::Goes(Page::Health),
    ]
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

        Stage {
            renderer: &renderer,
            look,
        }
        .takes_all();
    }
}

#[test]
#[ignore = "needs a GPU"]
fn another_disk_and_its_health_are_filmed_to_look_at() {
    const MOMENTS: [u64; 8] = [0, 8, 24, 40, 64, 96, 136, 200];

    let renderer = Renderer::open_to_draw().unwrap();
    let moments = MOMENTS.map(Duration::from_millis);
    let chosen = |name: &str| Message::Chooses(disk(name).id().to_owned());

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
            ("disk-below", vec![], chosen("Boreal")),
            ("disk-above", vec![chosen("Boreal")], chosen("Norden")),
            ("health", vec![], Message::Goes(Page::Health)),
            (
                "back-from-health",
                vec![Message::Goes(Page::Health)],
                Message::Goes(Page::Drive),
            ),
        ] {
            let mut window = stage.open();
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

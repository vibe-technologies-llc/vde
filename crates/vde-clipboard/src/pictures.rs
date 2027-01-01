use std::{
    fs::{self, File},
    path::Path,
    sync::{Arc, OnceLock},
    time::{Duration, SystemTime},
};

use vde_core::{Key, KeyEvent, Modifiers, Pixels, Size};
use vde_emoji::Book;
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{
    Offscreen,
    config::Settings,
    document::{Action, Selection},
    render::Renderer,
    theme::Appearance,
    wayland::{Copied, Pasting},
};
use vde_words::Language;

use crate::{
    Keeper,
    history::{History, Message, Part, Quick},
    kept::{Heard, Kept, Shelf, tests::text},
    kind::{FILES, Filter},
    picker::{OpensAt, Picker, Remembered},
    pinned::Pinned,
    signs::Program,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/clipboard");
const FERRY: &str = "The first ferry crosses before the mist lifts. From the jetty it is a \
                     twenty minute walk to the viewpoint, and in winter you will likely have \
                     the lake to yourself.\n\nBring a warm jacket, gloves and a thermos.\n\n\
                     The last one back leaves at six.";
const SUNRISE: &str = "fn sunrise(day: Day) -> Time {\n    let late = day.after(21);\n\n    \
                       match late {\n        0..=6 => Time::at(8, 5),\n        _ => \
                       Time::at(8, 2),\n    }\n}";

const MANY_SCRIPTS: &str = "Meet me at the jetty, العبارة تغادر في السابعة.\n\
                            שלום וברוכים הבאים to the lake.\n\
                            फ़ेरी सुबह चलती है 👨‍👩‍👧 ✌🏽 🇵🇱 minimum illumination";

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
    fn popup(&self) -> Offscreen<History> {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let history = History::new(kept(), Some(Pasting::Usual), 25, (24, 16));
        let measure = Offscreen::<History>::measure_of(self.renderer, &settings);

        let mut window = Offscreen::of(history, &settings, measure);

        window.is_sized(780, 660);
        window
    }

    fn after(&self, name: &str, keys: &[(Key, Modifiers)], change: impl FnOnce(&mut History)) {
        let mut window = self.popup();

        for (key, modifiers) in keys {
            let mut event = KeyEvent::pressed(*key, *modifiers);

            if let Key::Letter(letter) = key
                && modifiers.is_empty()
            {
                event.text = letter.to_string();
            }

            window.types(&event);
        }

        change(window.app_mut());
        window.is_sized(781, 660);
        window.waits(Duration::from_secs(1));

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn takes_all(&self) {
        let down = |times: usize| vec![(Key::Down, Modifiers::NONE); times];
        let typed = |said: &str| -> Vec<_> {
            said.chars()
                .map(|letter| (Key::Letter(letter), Modifiers::NONE))
                .collect()
        };
        let then = |mut keys: Vec<_>, key, modifiers| {
            keys.push((key, modifiers));
            keys
        };
        let nothing = |_: &mut History| {};

        self.after("1-usual", &[], nothing);
        self.after("2-picture", &down(3), nothing);
        self.after("3-searching", &typed("lake"), nothing);
        self.after("4-pointed", &[], |history| {
            history.pointed = Some(Part::Quick(2, Quick::Pin));
        });

        let ringed = then(down(1), Key::Right, Modifiers::NONE);

        self.after("5-ringed", &ringed, nothing);
        self.after("6-pinned", &[(Key::End, Modifiers::NONE)], nothing);
        self.after(
            "7-question",
            &[(Key::Delete, Modifiers::CONTROL | Modifiers::SHIFT)],
            nothing,
        );
        self.after(
            "8-cleared",
            &[(Key::Delete, Modifiers::CONTROL | Modifiers::SHIFT); 2],
            nothing,
        );
        self.after(
            "9-edited",
            &then(down(6), Key::Letter('e'), Modifiers::CONTROL),
            nothing,
        );
        self.after("10-code", &down(4), nothing);

        self.after("11-files", &down(5), nothing);
        self.after("12-colour", &down(2), nothing);
        self.after(
            "13-looked-at",
            &then(down(6), Key::Letter(' '), Modifiers::NONE),
            nothing,
        );
        self.after("14-nothing-found", &typed("walrus"), nothing);
        self.after("15-far-down", &down(9), nothing);
        self.after("16-folded", &[(Key::Letter(' '), Modifiers::NONE)], nothing);

        let mut window = self.popup();

        window.says(Message::ShowsOnly(Some(Filter::Pictures)));

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-17-one-kind.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();

        self.takes_many_scripts();
        self.takes_the_picker();
    }

    fn takes_many_scripts(&self) {
        let mut window = self.popup();
        let mut opens = vec![(Key::Down, Modifiers::NONE); 6];

        opens.push((Key::Letter('e'), Modifiers::CONTROL));

        for (key, modifiers) in opens {
            window.types(&KeyEvent::pressed(key, modifiers));
        }

        for action in [
            Action::SelectAll,
            Action::Type(MANY_SCRIPTS.to_owned()),
            Action::Select {
                selection: Selection {
                    anchor: MANY_SCRIPTS.find("jetty").unwrap(),
                    head: MANY_SCRIPTS.find("تغادر").unwrap(),
                },
                follows: true,
            },
        ] {
            window.says(Message::Written(action));
        }

        window.waits(Duration::from_secs(1));

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-18-many-scripts.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn picker(&self) -> Offscreen<Picker> {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let remembered = Remembered::default();
        let book = Arc::new(Book::in_language(self.look.language));
        let opens_at = OpensAt::Pointer((60, 40));

        remembered.uses(&["🎉", "😂", "👍", "🔥", "🎉", "👍", "🎉", "→", "🤝", "❤️"]);

        let picker = Picker::new(kept(), book, remembered, Some(Pasting::Usual), 25, opens_at);
        let measure = Offscreen::<Picker>::measure_of(self.renderer, &settings);

        let mut window = Offscreen::of(picker, &settings, measure);

        window.is_sized(720, 680);
        window
    }

    fn shows_the_picker(&self, name: &str, keys: &[(Key, Modifiers)]) {
        let mut window = self.picker();

        for (key, modifiers) in keys {
            let mut event = KeyEvent::pressed(*key, *modifiers);

            if let Key::Letter(letter) = key
                && modifiers.is_empty()
            {
                event.text = letter.to_string();
            }

            window.types(&event);
        }

        window.waits(Duration::from_secs(1));

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-picker-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn takes_the_picker(&self) {
        let tones = |moves: &[Key]| -> Vec<_> {
            "handshake"
                .chars()
                .map(|letter| (Key::Letter(letter), Modifiers::NONE))
                .chain([(Key::Enter, Modifiers::SHIFT)])
                .chain(moves.iter().map(|key| (*key, Modifiers::NONE)))
                .collect()
        };

        self.shows_the_picker("usual", &[]);
        self.shows_the_picker(
            "tones-of-one",
            &[
                (Key::Right, Modifiers::NONE),
                (Key::Enter, Modifiers::SHIFT),
            ],
        );
        self.shows_the_picker("tones-of-two", &tones(&[Key::Down, Key::Right, Key::Right]));
        self.shows_the_picker("switch-of-two", &tones(&[Key::Tab]));
    }
}

fn picture((width, height): (i32, i32)) -> Arc<Copied> {
    let bytes: Vec<u8> = (0..width * height)
        .flat_map(|at| {
            let (x, y) = (at % width, at / width);
            let hill = height * 2 / 3 + ((x as f32 / 90.0).sin() * 40.0) as i32;

            if y > hill {
                [40, 30, 60, 255]
            } else {
                [90 + (y * 120 / height) as u8, 70, 120, 255]
            }
        })
        .collect();
    let mut png = Vec::new();

    write_a_png(
        &Pixels {
            size: Size { width, height },
            bytes,
        },
        &mut png,
    )
    .unwrap();
    Arc::new(Copied {
        kinds: vec![("image/png".to_owned(), png)],
    })
}

fn files(paths: &[&str]) -> Arc<Copied> {
    let list: Vec<String> = paths.iter().map(|path| format!("file://{path}")).collect();

    Arc::new(Copied {
        kinds: vec![(FILES.to_owned(), list.join("\r\n").into_bytes())],
    })
}

fn pictures_copied() -> [Arc<Copied>; 2] {
    static MADE_ONCE: OnceLock<[Arc<Copied>; 2]> = OnceLock::new();

    MADE_ONCE
        .get_or_init(|| [picture((1040, 672)), picture((1552, 720))])
        .clone()
}

fn kept() -> Arc<Keeper> {
    let keeper = Arc::<Keeper>::default();
    let mut shelf = Shelf::with(Pinned::nowhere());
    let minutes = |minutes: u64| SystemTime::now().checked_sub(Duration::from_secs(60 * minutes));
    let long = files(&["/lake/North-shore-walking-map-with-every-path-and-bench-final-2.pdf"]);

    let [jetty, hill] = pictures_copied();

    let all = [
        (
            text("Ferry leaves at 07:30 from the old jetty."),
            "editor",
            0,
        ),
        (text("https://northtrails.example/lake-arden"), "heron", 2),
        (text("#C4A7E7"), "shot", 4),
        (jetty, "shot", 9),
        (text(SUNRISE), "editor", 22),
        (
            files(&["/lake/lake-map.pdf", "/lake/tides.ods", "/lake/jetty.jpg"]),
            "files",
            40,
        ),
        (text(FERRY), "heron", 60),
        (text("NT-4471-QK"), "keyring", 90),
        (hill, "heron", 100),
        (text("tar -xzf lake-maps.tar.gz && ls"), "tasks", 180),
        (long, "files", 190),
        (text("€ 184.00"), "heron", 200),
        (text("湖の北岸は、朝がいちばん静かです。"), "heron", 300),
        (text("Free to cancel until 6 January."), "editor", 2000),
        (text("alex@example.com"), "heron", 2900),
        (text("git log --oneline -20"), "tasks", 4300),
        (text("See you at the jetty."), "heron", 5000),
    ];
    let pinned: Vec<_> = all[14..]
        .iter()
        .map(|(copied, ..)| Arc::clone(copied))
        .collect();

    for (copied, program, since) in all.into_iter().rev() {
        let kept = Kept {
            copied_at: minutes(since),
            program: Some(program.to_owned()),
            ..Kept::of(copied)
        };

        shelf.hears(Heard::Copied(kept), 25);
    }

    for copied in &pinned {
        shelf.turn_the_pin(copied).unwrap();
    }

    let programs = [
        ("editor", "Text Editor", own_icons::EDITOR),
        ("heron", "Heron", own_icons::VIEW),
        ("shot", "Screenshot", own_icons::SHOT),
        ("files", "Files", own_icons::FILES),
        ("keyring", "Keyring", own_icons::KEYRING),
        ("tasks", "Terminal", own_icons::TASKS),
    ];

    for (id, name, icon) in programs {
        keeper.signs.lock().programs.insert(
            id.to_owned(),
            Some(Program {
                name: name.to_owned(),
                icon: own_icons::drawn(icon, 28, None),
            }),
        );
    }

    *keeper.shelf.lock() = shelf;
    keeper
}

fn drawn(look: Look) {
    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(look.language));

    Stage {
        renderer: &Renderer::open_to_draw().unwrap(),
        look,
    }
    .takes_all();
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at_while_it_is_dark() {
    drawn(Look {
        name: "dark",
        appearance: Appearance::Dark,
        text: 1.0,
        language: Language::English,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at_while_it_is_light() {
    drawn(Look {
        name: "light",
        appearance: Appearance::Light,
        text: 1.0,
        language: Language::English,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at_while_its_text_is_large() {
    drawn(Look {
        name: "large",
        appearance: Appearance::Dark,
        text: 1.5,
        language: Language::English,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at_while_it_speaks_german() {
    drawn(Look {
        name: "german",
        appearance: Appearance::Dark,
        text: 1.0,
        language: Language::German,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at_while_it_speaks_arabic() {
    drawn(Look {
        name: "arabic",
        appearance: Appearance::Dark,
        text: 1.0,
        language: Language::Arabic,
    });
}

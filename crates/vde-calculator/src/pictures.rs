use std::{
    fs::{self, File},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_sums::{Angles, Word};
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, theme::Appearance};
use vde_words::Language;

use crate::{
    app::{Calculator, Loaded, Message, Mode},
    kept::{Choices, Kept},
    sheet::{Book, Sum, Written},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/calculator");
const USUAL: (u32, u32) = (380, 580);
const DEGREES: Written = Written::Plain(Angles::Degrees);
const SIXTEEN: Word = Word {
    bits: 16,
    is_signed: false,
};

#[derive(Clone, Copy)]
struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    language: Language,
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
    now: u64,
}

impl Stage<'_> {
    fn window(&self, kept: Kept, (width, height): (u32, u32)) -> Offscreen<Calculator> {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let measure = Offscreen::<Calculator>::measure_of(self.renderer, &settings);
        let mut window = Offscreen::of(Calculator::default(), &settings, measure);
        let sign = |side| own_icons::drawn(own_icons::CALCULATOR, side, None);

        window.is_sized(width, height);
        window.says(Message::OwnIcons(sign(18), sign(128)));
        window.says(Message::Loaded(Loaded::Kept(Box::new(kept))));
        window
    }

    fn takes(&self, name: &str, window: &mut Offscreen<Calculator>) {
        window.waits(Duration::from_secs(1));

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn sums(&self, all: &[(&str, u64, Written)]) -> Book {
        Book {
            sums: all
                .iter()
                .map(|(typed, ago, written)| Sum {
                    typed: (*typed).to_owned(),
                    at: self.now - ago,
                    written: *written,
                    answer: None,
                })
                .collect(),
            ..Book::default()
        }
    }

    fn kept(&self, choices: Choices) -> Kept {
        let mut kept = Kept {
            choices,
            sheet: self.sums(&[
                ("1 480 - 325", 0, DEGREES),
                ("2 400 ÷ 12", 0, DEGREES),
                ("19.50 × 4 + 12", 0, DEGREES),
                ("3 840 ÷ 16 × 9", 0, DEGREES),
            ]),
            program: self.sums(&[
                ("1 << 12", 0, Written::Word(SIXTEEN)),
                ("0xFF ^ 0x2A", 0, Written::Word(SIXTEEN)),
                ("0xC4A7 >> 4", 0, Written::Word(SIXTEEN)),
            ]),
        };

        self.reckons(&mut kept);
        kept
    }

    fn reckons(&self, kept: &mut Kept) {
        let numbers = Calculator::default();

        kept.reckon(|written| numbers.ways(written));
    }

    fn open(&self, choices: Choices, size: (u32, u32)) -> Offscreen<Calculator> {
        self.window(self.kept(choices), size)
    }

    fn typed(&self, window: &mut Offscreen<Calculator>, text: &str) {
        window.says(Message::Typed(text.to_owned()));
    }

    fn takes_the_sheet(&self) {
        let science = Choices {
            is_scientific: true,
            ..Choices::default()
        };

        let mut window = self.window(Kept::default(), USUAL);

        self.takes("01-empty", &mut window);

        let mut window = self.open(Choices::default(), USUAL);

        self.typed(&mut window, "(148 + 32) × 1.19");
        self.takes("02-sheet", &mut window);

        window.says(Message::PointedAt(1, true));
        self.takes("03-pointed", &mut window);

        let mut window = self.open(science.clone(), USUAL);

        self.typed(&mut window, "sin(30) × 24");
        self.takes("04-scientific", &mut window);

        window.says(Message::TogglesSecond);
        self.takes("05-second", &mut window);

        let mut window = self.open(Choices::default(), (340, 480));

        self.typed(&mut window, "1234567 * 7654321");
        self.takes("06-narrow", &mut window);

        let mut window = self.open(science.clone(), (548, 480));

        self.typed(&mut window, "sin(30) × 24");
        self.takes("07-wide", &mut window);

        let mut window = self.open(Choices::default(), USUAL);

        self.typed(&mut window, "42 ÷ 0");
        self.takes("08-mistake", &mut window);

        self.typed(&mut window, "240 + 35 ×");
        self.takes("09-unfinished", &mut window);

        self.typed(&mut window, "2 ^ 64");
        window.says(Message::Entered);
        self.typed(&mut window, "100!");
        self.takes("10-long-answers", &mut window);

        let mut window = self.open(Choices::default(), USUAL);

        window.says(Message::Edits(1));
        self.takes("11-editing", &mut window);

        let mut window = self.open(Choices::default(), USUAL);

        window.says(Message::ClearsTheSheet);
        self.takes("12-cleared", &mut window);

        let mut window = self.open(Choices::default(), USUAL);

        window.types(&KeyEvent::pressed(Key::Tab, Modifiers::SHIFT));
        window.types(&KeyEvent::pressed(Key::Tab, Modifiers::SHIFT));
        window.types(&KeyEvent::pressed(Key::Tab, Modifiers::SHIFT));
        self.takes("13-keyboard", &mut window);
    }

    fn takes_the_history(&self) {
        let yesterday = 86_400;
        let mut kept = Kept {
            sheet: self.sums(&[
                ("640 × 12.5%", yesterday, DEGREES),
                ("(76 + 84 + 92) ÷ 3", yesterday, DEGREES),
                ("2^10 - 1", yesterday, DEGREES),
                ("1 480 - 325", 0, DEGREES),
                ("2 400 ÷ 12", 0, DEGREES),
                ("19.50 × 4 + 12", 0, DEGREES),
                ("3 840 ÷ 16 × 9", 0, DEGREES),
                ("5 km in mi", 0, DEGREES),
            ]),
            ..Kept::default()
        };

        self.reckons(&mut kept);

        let mut window = self.window(kept.clone(), USUAL);

        window.says(Message::Searches);
        self.takes("20-search", &mut window);

        window.says(Message::Sought("zebra".to_owned()));
        self.takes("21-nothing-found", &mut window);

        window.says(Message::Sought(String::new()));
        window.says(Message::AsksToClearHistory);
        self.takes("22-question", &mut window);

        let mut window = self.window(kept, USUAL);

        let menu = window.app().menu_of_the_window();

        window.offers(menu);
        self.takes("23-menu", &mut window);
    }

    fn takes_the_programmer(&self) {
        let mut window = self.open(Choices::default(), USUAL);

        window.says(Message::Goes(Mode::Programmer));
        self.typed(&mut window, "0x0A50 | 0x000F");
        self.takes("30-programmer", &mut window);

        window.says(Message::Sized(64));
        self.typed(&mut window, "0xDEADBEEFCAFE");
        self.takes("31-programmer-64", &mut window);

        window.says(Message::Sized(8));
        window.says(Message::TogglesSigned);
        self.typed(&mut window, "-5");
        self.takes("32-programmer-8", &mut window);
    }

    fn takes_the_units(&self) {
        let mut window = self.open(
            Choices {
                amount: "5.5".to_owned(),
                ..Choices::default()
            },
            USUAL,
        );

        window.says(Message::Goes(Mode::Units));
        self.takes("40-units", &mut window);

        window.says(Message::InCategory(3));
        window.says(Message::Amount("2 +".to_owned()));
        self.takes("41-units-data", &mut window);

        window.says(Message::InCategory(2));
        window.says(Message::Amount("5 /".to_owned() + " 0"));
        self.takes("42-units-mistake", &mut window);
    }
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_of_the_design_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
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
        look("polish", Appearance::Dark, 1.0, Language::Polish),
        look("arabic", Appearance::Dark, 1.0, Language::Arabic),
        look("large-german", Appearance::Dark, 1.5, Language::German),
    ] {
        vde_words::settle(Some(look.language));

        let stage = Stage {
            renderer: &renderer,
            look,
            now,
        };

        stage.takes_the_sheet();
        stage.takes_the_history();
        stage.takes_the_programmer();
        stage.takes_the_units();
    }
}

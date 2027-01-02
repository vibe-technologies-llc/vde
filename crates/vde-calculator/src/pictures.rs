use std::{
    fs::{self, File},
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_sums::{Angles, Word};
use vde_toolkit::{
    Offscreen,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};
use vde_words::Language;

use crate::{
    app::{Calculator, Loaded, Message, Mode},
    kept::{Choices, Kept},
    programmer::Base,
    sheet::{Book, Sum, Written},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/calculator");
const DEGREES: Written = Written::Plain(Angles::Degrees);
const SIXTEEN: Word = Word {
    bits: 16,
    is_signed: false,
};
const SIXTY_FOUR_SIGNED: Word = Word {
    bits: 64,
    is_signed: true,
};
const DAY: u64 = 86_400;

struct Stage<'a> {
    renderer: &'a Renderer,
    now: u64,
}

impl Stage<'_> {
    fn window(
        &self,
        appearance: Appearance,
        text: f64,
        scale: f32,
        kept: Kept,
        (width, height): (u32, u32),
    ) -> Offscreen<Calculator> {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = text;

        let measure = Offscreen::<Calculator>::measure_at(self.renderer, &settings, scale);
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
        let path = Path::new(INTO).join(format!("{name}.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn takes_at_once(&self, name: &str, window: &mut Offscreen<Calculator>) {
        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{name}.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn sums(&self, all: &[(&str, u64, Written)]) -> Book {
        Book {
            sums: all
                .iter()
                .map(|(typed, ago, written)| Sum {
                    typed: (*typed).to_owned(),
                    at: self.now.saturating_sub(*ago),
                    written: *written,
                    answer: None,
                })
                .collect(),
            ..Book::default()
        }
    }

    fn basic_kept(&self, choices: Choices) -> Kept {
        let mut kept = Kept {
            choices,
            sheet: self.sums(&[
                ("640 × 12.5%", DAY, DEGREES),
                ("(76 + 84 + 92) ÷ 3", DAY, DEGREES),
                ("2^10 − 1", DAY, DEGREES),
                ("1,480 − 325", 0, DEGREES),
                ("2,400 ÷ 12", 0, DEGREES),
                ("19.50 × 4 + 12", 0, DEGREES),
                ("3,840 ÷ 16 × 9", 0, DEGREES),
            ]),
            program: self.sums(&[
                ("0xFF & 0x0F", 0, Written::Word(SIXTEEN)),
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

    fn typed(&self, window: &mut Offscreen<Calculator>, text: &str) {
        window.says(Message::Typed(text.to_owned()));
    }

    fn right_click(&self, window: &mut Offscreen<Calculator>, area: &str) {
        let lies = window.lies_where(area).unwrap();
        let (x, y) = window.on_the_surface((lies.x + 110.0, lies.y + lies.height / 2.0));

        window.points(Pointed::Moved { x, y });
        window.points(Pointed::Pressed {
            button: PointerButton::Right,
            at: 0,
        });
        window.points(Pointed::Released {
            button: PointerButton::Right,
        });
    }

    fn click(&self, window: &mut Offscreen<Calculator>, area: &str) {
        let lies = window.lies_where(area).unwrap();
        let (x, y) = window.on_the_surface((lies.x + lies.width / 2.0, lies.y + lies.height / 2.0));

        window.points(Pointed::Moved { x, y });
        window.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
        window.points(Pointed::Released {
            button: PointerButton::Left,
        });
    }

    fn takes_all_a_states(&self) {
        for (suffix, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
            let mut window = self.window(
                appearance,
                1.0,
                1.0,
                self.basic_kept(Choices::default()),
                (380, 580),
            );

            self.typed(&mut window, "(148 + 32) × 1.19");
            self.takes(&format!("a-at-rest-{suffix}"), &mut window);
        }

        let mut window = self.window(
            Appearance::Dark,
            1.0,
            1.0,
            self.basic_kept(Choices::default()),
            (300, 420),
        );

        self.typed(&mut window, "(148 + 32) × 1.19");
        self.takes("a-at-rest-narrow-dark", &mut window);

        let mut window = self.window(Appearance::Dark, 1.0, 1.0, Kept::default(), (380, 580));

        self.takes("a-empty-dark", &mut window);

        for (suffix, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
            let mut window = self.window(
                appearance,
                1.0,
                1.0,
                self.basic_kept(Choices::default()),
                (380, 580),
            );

            self.typed(&mut window, "(148 + 32) × 1.19");
            window.waits(Duration::from_secs(1));
            window.says(Message::PointedAt(4, true));
            self.right_click(&mut window, "sum:4");
            window.app_mut().struck = Some(("8", Instant::now() + Duration::from_secs(5)));
            window.says(Message::Nothing);
            self.takes_at_once(&format!("a-right-click-{suffix}"), &mut window);
        }

        let science = Choices {
            is_scientific: true,
            ..Choices::default()
        };

        let mut window = self.window(
            Appearance::Dark,
            1.0,
            1.0,
            self.basic_kept(science.clone()),
            (380, 640),
        );

        self.typed(&mut window, "sin(30) × 24");
        self.takes("a-scientific-dark", &mut window);

        window.says(Message::TogglesSecond);
        self.typed(&mut window, "cbrt(1728) + 1");
        self.takes("a-scientific-2nd-dark", &mut window);

        let mut window = self.window(
            Appearance::Dark,
            1.0,
            1.0,
            self.basic_kept(science),
            (680, 520),
        );

        self.typed(&mut window, "sin(30) × 24");
        self.takes("a-scientific-wide-dark", &mut window);

        for (suffix, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
            let mut window = self.window(
                appearance,
                1.0,
                1.0,
                self.basic_kept(Choices::default()),
                (380, 620),
            );

            window.says(Message::Goes(Mode::Programmer));
            self.typed(&mut window, "0x0A50 | 0x000F");
            self.takes(&format!("a-programmer-{suffix}"), &mut window);
        }

        let mut kept64 = Kept {
            choices: Choices {
                word: SIXTY_FOUR_SIGNED,
                base: Base::Decimal,
                ..Choices::default()
            },
            ..Kept::default()
        };

        self.reckons(&mut kept64);

        let mut window = self.window(Appearance::Dark, 1.0, 1.0, kept64, (380, 700));

        window.says(Message::Goes(Mode::Programmer));
        self.typed(&mut window, "0xDEADBEEFCAFE");
        self.takes("a-programmer-64-bit-dark", &mut window);

        for (suffix, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
            let mut window = self.window(
                appearance,
                1.0,
                1.0,
                self.basic_kept(Choices {
                    amount: "5.5".to_owned(),
                    ..Choices::default()
                }),
                (380, 620),
            );

            window.says(Message::Goes(Mode::Units));
            window.says(Message::PointedUnit(4, true));
            self.takes(&format!("a-units-{suffix}"), &mut window);
        }

        let mut window = self.window(
            Appearance::Dark,
            1.0,
            1.0,
            self.basic_kept(Choices {
                category: 3,
                amount: "2".to_owned(),
                ..Choices::default()
            }),
            (380, 620),
        );

        window.says(Message::Goes(Mode::Units));
        window.waits(Duration::from_secs(1));
        self.click(&mut window, "category");
        self.takes("a-units-data-dark", &mut window);

        let mut window = self.window(
            Appearance::Dark,
            1.0,
            1.0,
            self.basic_kept(Choices::default()),
            (380, 580),
        );

        self.typed(&mut window, "42 ÷ 0");
        self.takes("a-mistake-dark", &mut window);

        let mut full_kept = Kept {
            choices: Choices::default(),
            sheet: self.sums(&[
                ("640 × 12.5%", DAY, DEGREES),
                ("(76 + 84 + 92) ÷ 3", DAY, DEGREES),
                ("2^10 − 1", DAY, DEGREES),
                ("1,480 − 325", 0, DEGREES),
                ("2,400 ÷ 12", 0, DEGREES),
                ("19.50 × 4 + 12", 0, DEGREES),
                ("3,840 ÷ 16 × 9", 0, DEGREES),
                (
                    "(18.5 × 24 + 7 × 12.25 + 96 ÷ 8 + 1,240.75) × 1.19 − 125",
                    0,
                    DEGREES,
                ),
                ("2^64", 0, DEGREES),
                ("100!", 0, DEGREES),
                ("26 mi + 385 yd in km", 0, DEGREES),
                ("1h 45min × 3", 0, DEGREES),
            ]),
            ..Kept::default()
        };

        self.reckons(&mut full_kept);

        let mut window = self.window(Appearance::Dark, 1.0, 1.0, full_kept, (380, 580));

        self.typed(&mut window, "(18.5 × 24 + 7 × 12.25 + 96 ÷ 8) × 2^33");
        self.takes("a-very-full-dark", &mut window);

        let mut history_sums: Vec<(&str, u64, Written)> = Vec::new();

        for _ in 0..143 {
            history_sums.push(("3 + 4", 30 * DAY, DEGREES));
        }

        history_sums.extend([
            ("144 ÷ 12", 14 * DAY, DEGREES),
            ("7 × 12.25", 14 * DAY, DEGREES),
            ("640 × 12.5%", DAY, DEGREES),
            ("2,400 ÷ 12", 0, DEGREES),
            ("19.50 × 4 + 12", 0, DEGREES),
        ]);

        let mut history_kept = Kept {
            choices: Choices::default(),
            sheet: self.sums(&history_sums),
            ..Kept::default()
        };

        self.reckons(&mut history_kept);

        let mut window = self.window(Appearance::Dark, 1.0, 1.0, history_kept, (380, 580));

        window.says(Message::Searches);
        window.says(Message::Sought("12".to_owned()));
        window.says(Message::PointedAt(145, true));
        self.takes("a-history-dark", &mut window);

        let mut keysoff_kept = Kept {
            choices: Choices {
                has_keys: false,
                ..Choices::default()
            },
            sheet: self.sums(&[
                ("1,480 − 325", 0, DEGREES),
                ("2,400 ÷ 12", 0, DEGREES),
                ("19.50 × 4 + 12", 0, DEGREES),
                ("3,840 ÷ 16 × 9", 0, DEGREES),
                ("26 mi + 385 yd in km", 0, DEGREES),
            ]),
            ..Kept::default()
        };

        self.reckons(&mut keysoff_kept);

        let mut window = self.window(Appearance::Dark, 1.0, 1.0, keysoff_kept, (380, 420));

        self.typed(&mut window, "(148 + 32) × 1.19");
        window.waits(Duration::from_secs(1));

        if let Some(more) = window.lies_at("More") {
            let (x, y) =
                window.on_the_surface((more.x + more.width / 2.0, more.y + more.height / 2.0));

            window.points(Pointed::Moved { x, y });
            window.points(Pointed::Pressed {
                button: PointerButton::Left,
                at: 0,
            });
            window.points(Pointed::Released {
                button: PointerButton::Left,
            });
        }

        self.takes("a-without-number-keys-dark", &mut window);

        let mut large = self.window(
            Appearance::Dark,
            1.5,
            1.0,
            self.basic_kept(Choices::default()),
            (380, 580),
        );

        self.typed(&mut large, "(148 + 32) × 1.19");
        self.takes("a-large-text-dark", &mut large);

        for (name, scale) in [
            ("a-scale-125-dark", 1.25_f32),
            ("a-scale-150-dark", 1.5_f32),
        ] {
            let mut scaled = self.window(
                Appearance::Dark,
                1.0,
                scale,
                self.basic_kept(Choices::default()),
                (380, 580),
            );

            self.typed(&mut scaled, "(148 + 32) × 1.19");
            self.takes(name, &mut scaled);
        }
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

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    let stage = Stage {
        renderer: &renderer,
        now,
    };

    stage.takes_all_a_states();
}

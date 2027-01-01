use std::{
    fs::{self, File},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use vde_core::{Key, KeyEvent, Modifiers, Picture, Pixels, Secret, Size, Stroke};
use vde_picture::write_a_png;
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, theme::Appearance};
use vde_vault::{
    Bytes, Heed, Id, Item, Listed, Outcome, PASSING, Place, Read, Recipe, Ring, Stands, Trouble,
    USUAL,
};
use vde_wallets::{Desktop, kept_in, keyrings_in};
use vde_words::Language;

use crate::{
    app::{Keyring, Message, Page},
    error::{NotBroughtBack, NotBroughtOver},
    keeper::{Answer, InTheWallet, Purpose},
    looking::Face,
    tests::made_wallets,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/keyring");
const ACROSS: usize = 2;
const BETWEEN: usize = 16;
const THUNDERBIRD: &str = "/usr/bin/thunderbird";
const GIT: &str = "/usr/bin/git";
const NETWORK: &str = "/usr/bin/network";
const FIREFOX: &str = "/usr/bin/firefox";
const SECRET: &str = "Vanilla-Harbour-28-lantern";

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
    taken: Vec<(&'static str, Pixels)>,
}

fn square(side: i32, [red, green, blue]: [u8; 3]) -> Picture {
    let edge = side / 5;
    let bytes = (0..side)
        .flat_map(|y| (0..side).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let is_inside = x.min(side - 1 - x) + y.min(side - 1 - y) >= edge;

            if is_inside {
                [blue, green, red, 255]
            } else {
                [0; 4]
            }
        })
        .collect();

    Picture::from(Pixels {
        size: Size {
            width: side,
            height: side,
        },
        bytes,
    })
}

fn faces() -> Vec<(String, Face)> {
    [
        (THUNDERBIRD, "Thunderbird", [0x2f, 0x7d, 0xd8]),
        (GIT, "Git", [0xe0, 0x50, 0x2c]),
        (NETWORK, "Network", [0x55, 0x60, 0x70]),
        (FIREFOX, "Firefox", [0xf0, 0x8a, 0x24]),
    ]
    .map(|(id, name, colour)| {
        (
            id.to_owned(),
            Face {
                name: name.to_owned(),
                small: Some(square(36, colour)),
                large: Some(square(88, colour)),
            },
        )
    })
    .into()
}

fn item(id: u64, label: &str, by: &str, now: u64) -> Item {
    Item {
        id: Id(id),
        label: label.to_owned(),
        by: by.to_owned(),
        content: "text/plain".to_owned(),
        value: Bytes::of(b"x"),
        made: now - 40_000_000,
        changed: now - 900_000,
        read: Some(now - 600),
        ..Item::default()
    }
}

fn listed(now: u64) -> Listed {
    let mut mail = item(1, "Mail password for nora@example.org", THUNDERBIRD, now);

    mail.attributes = [
        ("server", "imap.lumenmail.example"),
        ("user", "nora@example.org"),
        ("protocol", "imap"),
        ("port", "993"),
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .into();
    mail.readers = [(FIREFOX.to_owned(), now - 3_000_000)].into();

    let read = |ago: u64, program: &str, id: u64, label: &str, came_of_it| Read {
        at: now - ago,
        program: program.to_owned(),
        item: Id(id),
        label: label.to_owned(),
        came_of_it,
    };

    Listed {
        rings: vec![
            Ring {
                id: USUAL.to_owned(),
                items: vec![
                    mail,
                    item(2, "Mail password for studio@example.net", THUNDERBIRD, now),
                    item(3, "Calendar of nora@example.org", THUNDERBIRD, now),
                    item(
                        4,
                        "Sign-in token for nora.lindqvist@studio-nordlicht.example, calendars and address books",
                        THUNDERBIRD,
                        now,
                    ),
                    item(5, "git.example.org as nora", GIT, now),
                    item(6, "Token for github.com", GIT, now),
                    item(7, "Wi-Fi \"Lakeside Cabin\"", NETWORK, now),
                ],
                ..Ring::default()
            },
            Ring {
                id: "work".to_owned(),
                label: "Work".to_owned(),
                items: vec![item(8, "VPN \"Home\"", NETWORK, now)],
                ..Ring::default()
            },
            Ring {
                id: PASSING.to_owned(),
                items: vec![item(9, "git.example.net as nora", GIT, now)],
                ..Ring::default()
            },
        ],
        usual: USUAL.to_owned(),
        lately: vec![
            read(
                120,
                THUNDERBIRD,
                1,
                "Mail password for nora@example.org",
                Outcome::Read,
            ),
            read(
                700,
                FIREFOX,
                1,
                "Mail password for nora@example.org",
                Outcome::PersonSaidNo,
            ),
            read(1500, GIT, 5, "git.example.org as nora", Outcome::Read),
            read(
                90_000,
                GIT,
                6,
                "Token for github.com",
                Outcome::IsSetToNever,
            ),
            read(
                91_000,
                NETWORK,
                7,
                "Wi-Fi \"Lakeside Cabin\"",
                Outcome::Read,
            ),
            read(
                3_000_000,
                FIREFOX,
                1,
                "Mail password for nora@example.org",
                Outcome::Read,
            ),
        ],
        ..Listed::default()
    }
}

fn place(ring: &str, id: u64) -> Place {
    Place {
        ring: ring.to_owned(),
        item: Id(id),
    }
}

fn mail() -> Place {
    place(USUAL, 1)
}

fn stands(is_open: bool, wants_the_former_password: bool) -> Stands {
    Stands {
        recipe: Recipe::fresh().unwrap(),
        is_new: false,
        is_open,
        wants_the_former_password,
        trouble: None,
    }
}

fn pressed(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        on_a_latin_layout: None,
        modifiers: Modifiers::NONE,
        text: String::new(),
        shifted: None,
        stroke: Stroke::Press,
    }
}

impl Stage<'_> {
    fn settings(&self) -> Settings {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;
        settings
    }

    fn window(&self) -> Offscreen<Keyring> {
        let settings = self.settings();
        let measure = Offscreen::<Keyring>::measure_of(self.renderer, &settings);

        let mut window = Offscreen::of(Keyring::default(), &settings, measure);
        let sign =
            |side| vde_programs::own_icons::drawn(vde_programs::own_icons::KEYRING, side, None);

        window.says(Message::OwnIcons(sign(18), sign(128)));
        window
    }

    fn open(&self) -> Offscreen<Keyring> {
        let mut window = self.window();

        window.says(Message::Answered(Answer::Listed(listed(self.now))));
        window.says(Message::Looked(faces()));
        window
    }

    fn takes(&mut self, name: &'static str, window: &mut Offscreen<Keyring>) {
        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        self.taken.push((name, pixels));
    }

    fn after(&mut self, name: &'static str, messages: Vec<Message>) {
        let mut window = self.open();

        for message in messages {
            window.says(message);
        }

        self.takes(name, &mut window);
    }

    fn takes_the_open_states(&mut self) {
        self.after("01-open", vec![Message::Pressed(mail())]);
        self.after(
            "02-copied",
            vec![
                Message::Pressed(mail()),
                Message::Copies(mail()),
                Message::Answered(Answer::Revealed(mail(), Purpose::Copy, Bytes::of(b"x"))),
            ],
        );
        self.after(
            "03-keeps-nothing",
            vec![Message::Goes(Page::Program(FIREFOX.to_owned()))],
        );
        self.after("04-lately", vec![Message::Goes(Page::Lately)]);
        self.after(
            "05-refused",
            vec![Message::Goes(Page::Lately), Message::Filters(true)],
        );
        self.after(
            "06-keyring",
            vec![Message::Goes(Page::Ring(USUAL.to_owned()))],
        );
        self.after(
            "22-restores-over",
            vec![
                Message::Answered(Answer::Stands(Stands {
                    trouble: Some(Trouble::IsOfANewerVersion),
                    ..stands(false, false)
                })),
                Message::Answered(Answer::ChoseACopy("/x/Keyring backup.vde-keyring".into())),
            ],
        );
        self.after(
            "23-program",
            vec![Message::Goes(Page::Program("/usr/bin/git".to_owned()))],
        );
        self.after(
            "20-own-keys",
            vec![
                Message::Answered(Answer::Listed(Listed {
                    own: vec![
                        "flatpak:org.example.Notes".to_owned(),
                        "flatpak:org.example.Chat".to_owned(),
                    ],
                    ..listed(self.now)
                })),
                Message::Goes(Page::Ring(USUAL.to_owned())),
            ],
        );
        self.after(
            "21-moves",
            vec![Message::AsksToMoveTheProgram {
                program: FIREFOX.to_owned(),
                to: "/opt/firefox/firefox".to_owned(),
            }],
        );
        self.after("07-search", vec![Message::Searched("git".to_owned())]);

        let mut window = self.open();

        window.says(Message::Searched("git".to_owned()));
        window.app_mut().chosen = vec![place(USUAL, 5), place(USUAL, 6)];
        window.says(Message::Nothing);
        self.takes("08-chosen", &mut window);

        self.after(
            "09-nothing-found",
            vec![Message::Searched("gym".to_owned())],
        );
        self.after(
            "10-shown",
            vec![
                Message::Shows(mail()),
                Message::Answered(Answer::Revealed(
                    mail(),
                    Purpose::Show,
                    Bytes::of(SECRET.as_bytes()),
                )),
            ],
        );
        self.after(
            "11-changing",
            vec![
                Message::Changes(mail()),
                Message::Typed(Secret::of("not-so-long")),
            ],
        );
        self.after(
            "33-heeds",
            vec![Message::Answered(Answer::Listed(Listed {
                heed: Some(Heed::AnotherFileWasPutThere),
                answered_by_another: Some("GNOME Keyring".to_owned()),
                ..listed(self.now)
            }))],
        );
        self.after("12-renaming", vec![Message::Renames(mail())]);
        self.after("13-removed", vec![Message::Removes(vec![place(USUAL, 3)])]);

        let mut window = self.open();

        window.types(&pressed(Key::Down));
        window.types(&pressed(Key::Down));
        self.takes("14-keyboard", &mut window);

        let mut window = self.open();

        let menu = window.app().main_menu();

        window.offers(menu);
        self.takes("15-menu", &mut window);

        let mut window = self.open();

        let menu = window.app().entry_menu(&mail());

        window.offers(menu);
        self.takes("16-entry-menu", &mut window);

        let mut window = self.open();

        window.says(Message::Goes(Page::Ring("work".to_owned())));

        let menu = window.app().ring_menu("work");

        window.offers(menu);
        self.takes("17-ring-menu", &mut window);
    }

    fn takes_the_dialogs(&mut self) {
        self.after(
            "18-new-keyring",
            vec![
                Message::AsksForARing,
                Message::NamedTheNewRing("Studio".to_owned()),
            ],
        );
        self.after(
            "19-remove-keyring",
            vec![
                Message::Goes(Page::Ring("work".to_owned())),
                Message::AsksToRemoveTheRing("work".to_owned()),
            ],
        );
        self.after(
            "20-save-a-copy",
            vec![
                Message::AsksToSaveACopy,
                Message::TypedTheFirst(Secret::of("first one")),
                Message::TypedTheSecond(Secret::of("another")),
                Message::SavesTheCopy,
            ],
        );
        self.after(
            "21-bring-back",
            vec![
                Message::Answered(Answer::ChoseACopy("/x/Keyring copy.vde-keyring".into())),
                Message::TypedTheCopyPassword(Secret::of("wrong one")),
                Message::BringsTheCopyBack,
                Message::Answered(Answer::BroughtBack(Err(NotBroughtBack::NotThePassword))),
            ],
        );

        let found = || {
            let mut wallets = kept_in(&made_wallets());

            wallets.extend(keyrings_in(&made_wallets().join("../keyrings")));
            Message::Answered(Answer::FoundWallets(wallets))
        };

        self.after(
            "22-from-kde",
            vec![
                Message::Goes(Page::Ring(USUAL.to_owned())),
                found(),
                Message::AsksToBringOver(Desktop::Kde),
                Message::OpensTheWallet,
                Message::Answered(Answer::WalletOpened(Err(NotBroughtOver::NotThePassword))),
            ],
        );
        self.after(
            "24-from-gnome",
            vec![found(), Message::AsksToBringOver(Desktop::Gnome)],
        );
        self.after(
            "23-in-the-wallet",
            vec![
                found(),
                Message::AsksToBringOver(Desktop::Kde),
                Message::OpensTheWallet,
                Message::Answered(Answer::WalletOpened(Ok(InTheWallet {
                    many: 16,
                    missing: 12,
                }))),
            ],
        );
    }

    fn takes_the_shut_states(&mut self) {
        let locked = |former| Message::Answered(Answer::Stands(stands(false, former)));
        let typed = Message::PasswordTyped(Secret::of("ten letters"));
        let shut = |stage: &mut Self, name, messages: Vec<Message>| {
            let mut window = stage.window();

            for message in messages {
                window.says(message);
            }

            stage.takes(name, &mut window);
        };

        shut(self, "22-locked", vec![locked(false)]);
        shut(
            self,
            "23-wrong",
            vec![
                locked(false),
                typed.clone(),
                Message::Unlocks,
                Message::Answered(Answer::NotThePassword),
            ],
        );
        shut(self, "24-former", vec![locked(true)]);
        shut(
            self,
            "25-nothing-kept",
            vec![Message::Answered(Answer::Listed(Listed {
                rings: vec![Ring {
                    id: USUAL.to_owned(),
                    ..Ring::default()
                }],
                ..Listed::default()
            }))],
        );
        shut(
            self,
            "26-will-not-open",
            vec![locked(false), Message::Answered(Answer::WillNotOpen)],
        );
        shut(
            self,
            "27-unreachable",
            vec![Message::Answered(Answer::Lost)],
        );
    }

    fn takes_the_narrow_states(&mut self) {
        for (name, width) in [
            ("28-stacked", 900),
            ("29-folded", 640),
            ("30-least", 560),
            ("32-large", 1920),
        ] {
            let mut window = self.open();

            window.says(Message::Pressed(mail()));
            window.is_sized(width, 760);
            self.takes(name, &mut window);
        }

        let mut window = self.open();

        window.says(Message::Goes(Page::Ring(USUAL.to_owned())));
        window.is_sized(640, 760);
        self.takes("31-folded-keyring", &mut window);
    }

    fn lays_out_the_sheets(&self) {
        const ON_A_SHEET: usize = 6;

        let is_narrow = |name: &str| {
            ["28", "29", "30", "31"]
                .iter()
                .any(|at| name.starts_with(at))
        };
        let wide = self
            .taken
            .iter()
            .filter(|(name, _)| !is_narrow(name))
            .map(|(_, pixels)| pixels);
        let narrow = self
            .taken
            .iter()
            .filter(|(name, _)| is_narrow(name))
            .map(|(_, pixels)| pixels);
        let mut sheets: Vec<(usize, Vec<&Pixels>)> = wide
            .collect::<Vec<_>>()
            .chunks(ON_A_SHEET)
            .map(|chunk| (ACROSS, chunk.to_vec()))
            .collect();

        sheets.push((4, narrow.collect()));

        for (at, (across, pictures)) in sheets.into_iter().enumerate() {
            let sheet = laid_out(across, &pictures);
            let path = Path::new(INTO).join(format!("sheet-{}-{}.png", self.look.name, at + 1));

            write_a_png(&sheet, File::create(path).unwrap()).unwrap();
        }
    }
}

fn laid_out(across: usize, pictures: &[&Pixels]) -> Pixels {
    let cell = pictures.iter().fold((0, 0), |(wide, tall), picture| {
        (
            wide.max(picture.size.width as usize),
            tall.max(picture.size.height as usize),
        )
    });
    let rows = pictures.len().div_ceil(across);
    let wide = across * cell.0 + (across + 1) * BETWEEN;

    let tall = rows * cell.1 + (rows + 1) * BETWEEN;
    let mut bytes = [0x80, 0x40, 0x80, 0xff].repeat(wide * tall);

    for (at, picture) in pictures.iter().enumerate() {
        let left = BETWEEN + at % across * (cell.0 + BETWEEN);
        let top = BETWEEN + at / across * (cell.1 + BETWEEN);
        let row = picture.size.width as usize * 4;

        for (line, pixels) in picture.bytes.chunks_exact(row).enumerate() {
            let from = ((top + line) * wide + left) * 4;

            bytes[from..from + row].copy_from_slice(pixels);
        }
    }

    Pixels {
        size: Size {
            width: wide as i32,
            height: tall as i32,
        },
        bytes,
    }
}

fn drawn(look: Look) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(look.language));

    let mut stage = Stage {
        renderer: &Renderer::open_to_draw().unwrap(),
        look,
        now,
        taken: Vec::new(),
    };

    stage.takes_the_open_states();
    stage.takes_the_dialogs();
    stage.takes_the_shut_states();
    stage.takes_the_narrow_states();
    stage.lays_out_the_sheets();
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
fn every_state_is_drawn_to_look_at_while_it_runs_from_right_to_left() {
    drawn(Look {
        name: "right-to-left",
        appearance: Appearance::Dark,
        text: 1.0,
        language: Language::Arabic,
    });
}

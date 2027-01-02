use std::{
    fs::{self, File},
    path::Path,
};

use jiff::ZonedDateTime;
use vde_core::{Key, KeyEvent, Modifiers, Picture, Pixels, Secret, Size, Stroke};
use vde_picture::write_a_png;
use vde_toolkit::{
    Offscreen, config::Settings, render::Renderer, theme::Appearance, widgets::Entry,
};
use vde_vault::{
    Bytes, Day, Heed, Id, Item, Listed, LocksWithin, OnADay, Outcome, PASSING, Place, Read, Recipe,
    Ring, Rule, Stands, Trouble, USUAL,
};
use vde_wallets::{Desktop, kept_in, keyrings_in};
use vde_words::Language;

use crate::{
    app::{Keyring, Message, Page},
    error::{NotBroughtBack, NotBroughtOver},
    keeper::{Answer, InTheWallet, Purpose},
    looking::Face,
    model::group_of_a_program,
    tests::made_wallets,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/keyring");
const ACROSS: usize = 2;
const BETWEEN: usize = 16;
const MAILBOX: &str = "/usr/bin/mailbox";
const GIT: &str = "/usr/bin/git";
const NETWORK: &str = "/usr/bin/network";
const DRIFTSYNC: &str = "/usr/bin/driftsync";
const PARLEY: &str = "/usr/bin/parley";
const HERON: &str = "/usr/bin/heron";
const CALENDAR: &str = "/usr/bin/calendar";
const FERRY: &str = "/usr/bin/ferry";
const NOTES: &str = "flatpak:org.example.Notes";
const SECRET: &str = "Vanilla-Harbour-28-lantern";
const AN_HOUR: u64 = 60 * 60;
const A_DAY: u64 = 24 * AN_HOUR;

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
        (MAILBOX, "Mailbox", [0xf2, 0xc0, 0x30]),
        (GIT, "Git", [0xc8, 0x3c, 0x32]),
        (NETWORK, "Network", [0x8a, 0x8f, 0x98]),
        (DRIFTSYNC, "Driftsync", [0x2b, 0xa0, 0xc8]),
        (PARLEY, "Parley", [0x18, 0xb0, 0x7c]),
        (HERON, "Heron", [0x3c, 0x5c, 0xc8]),
        (CALENDAR, "Calendar", [0xe8, 0xe8, 0xee]),
        (FERRY, "Ferry", [0xe0, 0x3c, 0x34]),
        (NOTES, "Notes", [0x28, 0x6c, 0xd8]),
    ]
    .map(|(id, name, colour)| {
        (
            id.to_owned(),
            Face {
                name: name.to_owned(),
                small: Some(square(48, colour)),
                large: Some(square(96, colour)),
            },
        )
    })
    .into()
}

fn item(id: u64, label: &str, by: &str, (now, read): (u64, Option<u64>)) -> Item {
    Item {
        id: Id(id),
        label: label.to_owned(),
        by: by.to_owned(),
        content: "text/plain".to_owned(),
        value: Bytes::of(b"x"),
        made: now - 400 * A_DAY,
        changed: now - 400 * A_DAY,
        read: read.map(|ago| now - ago),
        ..Item::default()
    }
}

fn read_by(item: Item, readers: &[(&str, u64)], now: u64) -> Item {
    Item {
        readers: readers
            .iter()
            .map(|(reader, ago)| ((*reader).to_owned(), now - ago))
            .collect(),
        ..item
    }
}

fn mail_password(now: u64) -> Item {
    const READS: [u32; 30] = [
        3, 4, 6, 8, 8, 7, 7, 6, 5, 5, 5, 5, 5, 5, 5, 5, 4, 4, 3, 2, 2, 2, 3, 4, 5, 6, 6, 6, 6, 5,
    ];

    let today = (now / A_DAY) as u32;
    let mail = item(
        1,
        "Mail password for tern@lumenmail.example",
        MAILBOX,
        (now, Some(600)),
    );

    Item {
        attributes: [
            ("server", "imap.lumenmail.example"),
            ("user", "tern@lumenmail.example"),
            ("protocol", "imap"),
            ("port", "993"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .into(),
        by_day: (0..30)
            .zip(READS)
            .map(|(ago, reads)| OnADay {
                day: Day(today - 29 + ago),
                reads,
                refusals: u32::from(ago == 26),
            })
            .collect(),
        ..read_by(mail, &[(HERON, 35 * A_DAY), (CALENDAR, 30 * A_DAY)], now)
    }
}

fn listed(now: u64) -> Listed {
    let read = |ago: u64, program: &str, id: u64, label: &str, came_of_it| Read {
        at: now - ago,
        program: program.to_owned(),
        item: Id(id),
        label: label.to_owned(),
        came_of_it,
    };
    let of = |id, label, by, read| item(id, label, by, (now, read));

    Listed {
        rings: vec![
            Ring {
                id: USUAL.to_owned(),
                items: vec![
                    mail_password(now),
                    of(
                        2,
                        "Mail password for studio@harbour.example",
                        MAILBOX,
                        Some(2520),
                    ),
                    read_by(
                        of(3, "Calendar of tern@lumenmail.example", MAILBOX, Some(2530)),
                        &[(CALENDAR, 30 * A_DAY)],
                        now,
                    ),
                    of(4, "Sign-in token for contacts", MAILBOX, None),
                    of(5, "git.birch.example as tern", GIT, Some(1980)),
                    read_by(
                        of(
                            6,
                            "Token for forge.birch.example",
                            GIT,
                            Some(AN_HOUR * 5 + 480),
                        ),
                        &[(FERRY, 30 * A_DAY)],
                        now,
                    ),
                    of(
                        7,
                        "Wi-Fi “Lakeside Cabin”",
                        NETWORK,
                        Some(AN_HOUR * 2 + 1500),
                    ),
                    read_by(
                        of(10, "Folder key of Driftsync", DRIFTSYNC, Some(4920)),
                        &[(MAILBOX, 20 * A_DAY)],
                        now,
                    ),
                    of(11, "Message key of Parley", PARLEY, Some(3 * A_DAY)),
                    of(9, "git.mirrors.example as tern", GIT, None),
                ],
                ..Ring::default()
            },
            Ring {
                id: "work".to_owned(),
                label: "Work".to_owned(),
                items: vec![of(8, "Wi-Fi “Harbour Office”", NETWORK, Some(11 * A_DAY))],
                ..Ring::default()
            },
            Ring {
                id: PASSING.to_owned(),
                ..Ring::default()
            },
        ],
        usual: USUAL.to_owned(),
        rules: [(HERON.to_owned(), Rule::Never)].into(),
        lately: vec![
            read(
                600,
                MAILBOX,
                1,
                "Mail password for tern@lumenmail.example",
                Outcome::Read,
            ),
            read(
                1200,
                HERON,
                2,
                "Mail password for studio@harbour.example",
                Outcome::PersonSaidNo,
            ),
            read(1980, GIT, 5, "git.birch.example as tern", Outcome::Read),
            read(
                2530,
                CALENDAR,
                3,
                "Calendar of tern@lumenmail.example",
                Outcome::Read,
            ),
            read(
                2540,
                MAILBOX,
                2,
                "Mail password for studio@harbour.example",
                Outcome::Read,
            ),
            read(
                4920,
                DRIFTSYNC,
                10,
                "Folder key of Driftsync",
                Outcome::Read,
            ),
            read(
                AN_HOUR * 2 + 1500,
                NETWORK,
                7,
                "Wi-Fi “Lakeside Cabin”",
                Outcome::Read,
            ),
            read(
                AN_HOUR * 5 + 480,
                FERRY,
                6,
                "Token for forge.birch.example",
                Outcome::Read,
            ),
            read(
                AN_HOUR * 5 + 540,
                GIT,
                6,
                "Token for forge.birch.example",
                Outcome::IsSetToNever,
            ),
        ],
        locks_within: Some(LocksWithin {
            seconds: 720,
            of: 900,
        }),
        ..Listed::default()
    }
}

fn very_full(now: u64) -> Listed {
    let mut full = listed(now);

    let items = &mut full.rings[0].items;

    items.push(read_by(
        item(
            40,
            "Sign-in token for tern.holmgren-aldersund@studio-nordlicht-and-partners.example, calendars, contacts and address books",
            MAILBOX,
            (now, Some(60)),
        ),
        &[(HERON, A_DAY), (CALENDAR, A_DAY), (PARLEY, A_DAY), (FERRY, A_DAY)],
        now,
    ));
    items.push(item(
        41,
        "Пароль к почте ветер@море.example",
        MAILBOX,
        (now, Some(100)),
    ));
    items.push(item(
        42,
        "港の事務所の共有フォルダー",
        FERRY,
        (now, Some(200)),
    ));
    items.extend((0..60).map(|at| {
        item(
            50 + at,
            &format!("Server north-{at:02}.harbour.example as root"),
            [FERRY, GIT, PARLEY][at as usize % 3],
            (now, Some(4 * A_DAY + at * 900)),
        )
    }));
    full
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

fn shown(value: &[u8]) -> [Message; 2] {
    [
        Message::Shows(mail()),
        Message::Answered(Answer::Revealed(mail(), Purpose::Show, Bytes::of(value))),
    ]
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

fn found() -> Message {
    let mut wallets = kept_in(&made_wallets());

    wallets.extend(keyrings_in(&made_wallets().join("../keyrings")));
    Message::Answered(Answer::FoundWallets(wallets))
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
        settings.keyring.locks_after = 15;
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

    fn takes_what_is_offered(
        &mut self,
        name: &'static str,
        first: Message,
        menu: impl Fn(&Keyring) -> Vec<Vec<Entry<Message>>>,
    ) {
        let mut window = self.open();

        window.says(first);

        let menu = menu(window.app());

        window.offers(menu);
        self.takes(name, &mut window);
    }

    fn takes_the_open_states(&mut self) {
        let now = self.now;
        let lists = |listed| Message::Answered(Answer::Listed(listed));

        self.after("01-at-rest", Vec::new());
        self.after("02-shown", shown(SECRET.as_bytes()).into());
        self.after(
            "03-copied",
            vec![
                Message::Copies(mail()),
                Message::Answered(Answer::Revealed(mail(), Purpose::Copy, Bytes::of(b"x"))),
            ],
        );
        self.after(
            "04-copied-and-gone-on",
            vec![
                Message::Copies(mail()),
                Message::Answered(Answer::Revealed(mail(), Purpose::Copy, Bytes::of(b"x"))),
                Message::Pressed(place(USUAL, 5)),
            ],
        );

        let mut window = self.open();

        window.app_mut().chosen = vec![place(USUAL, 5), place(USUAL, 6), place(USUAL, 9)];
        window.says(Message::Nothing);
        self.takes("05-several", &mut window);

        let mut window = self.open();

        window.app_mut().chosen = vec![place(USUAL, 5), place(USUAL, 6)];
        window.says(Message::Nothing);
        self.takes("06-two", &mut window);

        self.after(
            "07-one-app",
            vec![Message::Goes(Page::Program(MAILBOX.to_owned()))],
        );
        self.after(
            "08-an-app-without-items",
            vec![Message::Goes(Page::Program(FERRY.to_owned()))],
        );
        self.after("09-recent-access", vec![Message::Goes(Page::Lately)]);
        self.after(
            "10-blocked",
            vec![Message::Goes(Page::Lately), Message::Filters(true)],
        );
        self.after(
            "11-keyring",
            vec![
                lists(Listed {
                    own: vec![NOTES.to_owned()],
                    ..listed(now)
                }),
                found(),
                Message::Goes(Page::Ring(USUAL.to_owned())),
            ],
        );
        self.after(
            "12-passing-keyring",
            vec![Message::Goes(Page::Ring(PASSING.to_owned()))],
        );
        self.after("13-very-full", vec![lists(very_full(now))]);
        self.after(
            "14-asking",
            vec![lists(Listed {
                asking: Some(HERON.to_owned()),
                locks_within: None,
                ..listed(now)
            })],
        );
        self.after("15-search", vec![Message::Searched("git".to_owned())]);
        self.after(
            "16-nothing-found",
            vec![Message::Searched("gym".to_owned())],
        );
        self.after(
            "17-changing",
            vec![
                Message::Changes(mail()),
                Message::Typed(Secret::of("not-so-long")),
            ],
        );
        self.after("18-renaming", vec![Message::Renames(mail())]);
        self.after("19-removed", vec![Message::Removes(vec![place(USUAL, 3)])]);
        self.after(
            "20-heeds",
            vec![lists(Listed {
                heed: Some(Heed::AnotherFileWasPutThere),
                answered_by_another: Some("GNOME Keyring".to_owned()),
                ..listed(now)
            })],
        );
        self.after(
            "21-long-secret",
            shown(b"-----BEGIN KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7\n\nlast line of it").into(),
        );
        self.after(
            "22-folded",
            vec![Message::FoldsAGroup(group_of_a_program(MAILBOX))],
        );
        self.after(
            "23-empty",
            vec![
                found(),
                lists(Listed {
                    rings: vec![Ring {
                        id: USUAL.to_owned(),
                        ..Ring::default()
                    }],
                    ..Listed::default()
                }),
            ],
        );

        let mut window = self.open();

        window.types(&pressed(Key::Down));
        window.types(&pressed(Key::Right));
        self.takes("24-keyboard", &mut window);

        self.takes_what_is_offered("25-menu", Message::Nothing, Keyring::main_menu);
        self.takes_what_is_offered("26-item-menu", Message::Pressed(place(USUAL, 2)), |app| {
            app.entry_menu(&place(USUAL, 2))
        });
        self.takes_what_is_offered("27-move-to", Message::Nothing, |app| {
            app.move_menu(&[mail()])
        });
        self.takes_what_is_offered(
            "28-ring-menu",
            Message::Goes(Page::Ring("work".to_owned())),
            |app| app.ring_menu("work"),
        );
    }

    fn takes_the_dialogs(&mut self) {
        self.after(
            "30-new-keyring",
            vec![
                Message::AsksForARing(Vec::new()),
                Message::NamedTheNewRing("Studio".to_owned()),
            ],
        );
        self.after(
            "31-remove-keyring",
            vec![
                Message::Goes(Page::Ring("work".to_owned())),
                Message::AsksToRemoveTheRing("work".to_owned()),
            ],
        );
        self.after(
            "32-save-a-copy",
            vec![
                Message::AsksToSaveACopy,
                Message::TypedTheFirst(Secret::of("first one")),
                Message::TypedTheSecond(Secret::of("another")),
                Message::SavesTheCopy,
            ],
        );
        self.after(
            "33-bring-back",
            vec![
                Message::Answered(Answer::ChoseACopy("/x/Keyring copy.vde-keyring".into())),
                Message::TypedTheCopyPassword(Secret::of("wrong one")),
                Message::BringsTheCopyBack,
                Message::Answered(Answer::BroughtBack(Err(NotBroughtBack::NotThePassword))),
            ],
        );

        self.after(
            "34-restores-over",
            vec![
                Message::Answered(Answer::Stands(Stands {
                    trouble: Some(Trouble::IsOfANewerVersion),
                    ..stands(false, false)
                })),
                Message::Answered(Answer::ChoseACopy("/x/Keyring backup.vde-keyring".into())),
            ],
        );
        self.after(
            "35-moves",
            vec![Message::AsksToMoveTheProgram {
                program: HERON.to_owned(),
                to: "/opt/heron/heron".to_owned(),
            }],
        );
        self.after(
            "36-from-kde",
            vec![
                Message::Goes(Page::Ring(USUAL.to_owned())),
                found(),
                Message::AsksToBringOver(Desktop::Kde),
                Message::OpensTheWallet,
                Message::Answered(Answer::WalletOpened(Err(NotBroughtOver::NotThePassword))),
            ],
        );
        self.after(
            "37-from-gnome",
            vec![found(), Message::AsksToBringOver(Desktop::Gnome)],
        );
        self.after(
            "38-in-the-wallet",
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

        shut(self, "40-locked", vec![locked(false)]);
        shut(
            self,
            "41-wrong",
            vec![
                locked(false),
                typed.clone(),
                Message::Unlocks,
                Message::Answered(Answer::NotThePassword),
            ],
        );
        shut(self, "42-former", vec![locked(true)]);
        shut(
            self,
            "43-will-not-open",
            vec![locked(false), Message::Answered(Answer::WillNotOpen)],
        );
        shut(
            self,
            "44-unreachable",
            vec![Message::Answered(Answer::Lost)],
        );
    }

    fn takes_the_narrow_states(&mut self) {
        for (name, width) in [("50-narrow", 560), ("51-between", 780), ("60-large", 1920)] {
            let mut window = self.open();

            window.is_sized(width, 660);
            self.takes(name, &mut window);
        }

        for (name, goes) in [
            ("52-narrow-item", shown(SECRET.as_bytes()).to_vec()),
            (
                "53-narrow-keyring",
                vec![Message::Goes(Page::Ring(USUAL.to_owned()))],
            ),
            (
                "54-narrow-search",
                vec![Message::Searched("git".to_owned())],
            ),
            ("55-narrow-recent", vec![Message::Goes(Page::Lately)]),
            (
                "56-narrow-app",
                vec![Message::Goes(Page::Program(MAILBOX.to_owned()))],
            ),
        ] {
            let mut window = self.open();

            window.is_sized(560, 660);

            for message in goes {
                window.says(message);
            }

            self.takes(name, &mut window);
        }

        let mut window = self.open();

        window.is_sized(560, 660);
        window.app_mut().chosen = vec![place(USUAL, 5), place(USUAL, 6)];
        window.says(Message::Nothing);
        self.takes("57-narrow-several", &mut window);
    }

    fn lays_out_the_sheets(&self) {
        const ON_A_SHEET: usize = 6;

        let is_narrow = |name: &str| name.starts_with('5') && !name.starts_with("51");
        let wide = self
            .taken
            .iter()
            .filter(|(name, _)| !is_narrow(name) && !name.starts_with("60"))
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

fn at_half_past_one() -> u64 {
    let midnight = ZonedDateTime::now().start_of_day().unwrap();

    (midnight.timestamp().as_second() + 94 * 60) as u64
}

fn drawn(look: Look) {
    let now = at_half_past_one();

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

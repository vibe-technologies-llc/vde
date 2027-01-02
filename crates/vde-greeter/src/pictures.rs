use std::{
    fs::{self, File},
    path::Path,
    sync::mpsc::{Sender, channel},
    time::Duration,
};

use vde_core::{Pixels, Secret};
use vde_greet::{Desktop, Guest, Refusal, Welcome, WithoutAPassword};
use vde_keys::stand_in;
use vde_picture::write_a_png;
use vde_status::{Battery, KeyRack, KeyStands, Leaving, Power, Proves, Scan, Touched};
use vde_toolkit::{
    BESIDE_WHAT_IS_RAISED, Offscreen, config::Settings, render::Renderer, theme::Appearance,
    wayland::ForTheHands,
};
use vde_words::Language;

use crate::{
    greeter::{Greeter, Host, Message, Teller},
    talk::{Incoming, Talk, Told},
    ways_in::WaysIn,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/greeter");

struct Look {
    name: &'static str,
    text: f64,
    screen: (u32, u32),
    language: Language,
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
}

fn host_heard_by(asks: Sender<Incoming>) -> Host {
    let (talk, teller) = (Talk::heard_by(asks), Teller::default());

    Host {
        ways: WaysIn::new(talk.clone(), teller.clone(), KeyRack::default().keyholes()),
        teller,
        talk,
        wears: std::sync::Arc::new(|_| {}),
    }
}

impl Stage<'_> {
    fn takes(&self, name: &str, people: &[&str], messages: Vec<Message>) {
        self.takes_with(Settings::default(), name, people, messages);
    }

    fn takes_with(
        &self,
        mut settings: Settings,
        name: &str,
        people: &[&str],
        messages: Vec<Message>,
    ) {
        settings.text.size = self.look.text;

        let (asks, _asked) = channel();
        let host = host_heard_by(asks);
        let measure = Offscreen::<Greeter>::measure_of(self.renderer, &settings);

        let mut window = Offscreen::of(Greeter::new(host, None), &settings, measure);
        let (width, height) = self.look.screen;

        window.is_sized(width, height);
        window.says(Message::Told(Told::Welcome(welcome(
            people,
            name.ends_with("elsewhere"),
        ))));

        for message in messages {
            window.says(message);
        }

        window.waits(Duration::from_secs(2));

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn takes_all(&self) {
        const ONE: &[&str] = &["Ada Lovelace"];
        const THREE: &[&str] = &["Ada Lovelace", "Grace Hopper", "Alan Turing"];

        let told = |told| Message::Told(told);
        let asks = |prompt: &str, said: &[&str]| {
            told(Told::Change {
                step: 1,
                said: said.iter().map(|line| (*line).to_owned()).collect(),
                prompt: prompt.to_owned(),
            })
        };
        let typed = || Message::Typed(Secret::of("a new one"));

        self.takes("01-password", ONE, Vec::new());
        self.takes("02-people", THREE, vec![typed()]);
        self.takes("03-run-out", ONE, vec![asks("Current password: ", &[])]);
        self.takes(
            "04-new-password",
            THREE,
            vec![
                asks(
                    "New password: ",
                    &["BAD PASSWORD: The password is shorter than 8 characters"],
                ),
                typed(),
            ],
        );
        self.takes(
            "05-changed",
            ONE,
            vec![told(Told::Changed {
                said: vec![
                    "Changing password for ada.".to_owned(),
                    "passwd: password updated successfully".to_owned(),
                ],
            })],
        );
        self.takes(
            "06-unchanged",
            ONE,
            vec![told(Told::Unchanged {
                said: vec![
                    "BAD PASSWORD: The password fails the dictionary check - it is based on a \
                     dictionary word and so it is far too easy to guess for anybody who tries"
                        .to_owned(),
                    "passwd: Authentication token manipulation error".to_owned(),
                    "passwd: password unchanged".to_owned(),
                ],
            })],
        );
        self.takes(
            "08-refused-by-the-rules",
            ONE,
            vec![told(Told::Unchanged {
                said: vec![
                    "BAD PASSWORD: The password is shorter than 8 characters".to_owned(),
                    "passwd: Authentication token manipulation error".to_owned(),
                    "passwd: password unchanged".to_owned(),
                ],
            })],
        );
        self.takes("09-people-elsewhere", THREE, Vec::new());
        self.takes(
            "10-name-elsewhere",
            THREE,
            vec![
                Message::SomebodyElse,
                Message::Naming(Secret::of("nora@example.org")),
            ],
        );
        self.takes("11-nobody-listed-elsewhere", &[], Vec::new());
        self.takes(
            "07-account-run-out",
            ONE,
            vec![told(Told::Refused(Refusal::HasExpired))],
        );

        let key = Message::SecurityKey;
        let finger = Message::Finger(Touched::Listening(Scan::Press));

        self.takes(
            "12-key-by-touch-and-finger",
            THREE,
            vec![finger, key(KeyStands::Awaits(Proves::Touch))],
        );
        self.takes("13-key-offers-its-pin", ONE, vec![key(KeyStands::WantsPin)]);
        self.takes(
            "18-key-by-touch-or-pin",
            ONE,
            vec![key(KeyStands::AwaitsOrWantsPin(Proves::Touch))],
        );
        self.takes(
            "14-key-pin-wrong",
            THREE,
            vec![
                key(KeyStands::WantsPin),
                Message::UsesTheKey,
                key(KeyStands::WrongPin { left: 7 }),
            ],
        );
        self.takes(
            "15-key-touch-after-the-pin",
            ONE,
            vec![
                key(KeyStands::WantsPin),
                Message::UsesTheKey,
                key(KeyStands::TriesPin),
            ],
        );
        self.takes(
            "16-key-not-proven",
            ONE,
            vec![
                key(KeyStands::WantsPin),
                told(Told::NotProven(Refusal::NotProven)),
            ],
        );
        self.takes(
            "17-finger-not-that-one",
            ONE,
            vec![Message::Finger(Touched::NotThatOne)],
        );
    }
}

fn welcome(people: &[&str], takes_a_name: bool) -> Welcome {
    Welcome {
        takes_a_name,
        people: people
            .iter()
            .map(|called| Guest {
                is_signed_in: false,
                name: called.to_lowercase(),
                called: (*called).to_owned(),
                picture: None,
                desktop: None,
                without_a_password: WithoutAPassword::default(),
            })
            .collect(),
        desktops: vec![Desktop {
            id: "vde".to_owned(),
            name: "VDE".to_owned(),
            speaks_x11: false,
        }],
        last: None,
    }
}

#[test]
#[ignore = "needs a GPU"]
fn the_login_screen_with_somebody_signed_in_is_drawn() {
    const INTO_THE_LOOKS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h");
    const ONE: &[&str] = &["Ada Lovelace"];
    const THREE: &[&str] = &["Ada Lovelace", "Grace Hopper", "Alan Turing"];

    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO_THE_LOOKS).unwrap();

    for (look, language) in [
        ("english", Language::English),
        ("right-to-left", Language::Arabic),
    ] {
        vde_words::settle(Some(language));

        let mut settings = Settings::default();

        settings.keyboard.layout = Some("us".to_owned());

        let pictured = |name: &str, people: &[&str], ends: &[Leaving], then: &[Message]| {
            let (asks, _asked) = channel();
            let host = host_heard_by(asks);
            let measure = Offscreen::<Greeter>::measure_of(&renderer, &settings);

            let mut window = Offscreen::of(Greeter::new(host, None), &settings, measure);
            let mut welcome = welcome(people, false);

            welcome.people[0].is_signed_in = true;
            window.is_sized(1280, 800);
            window.raises_what_opens();
            window.says(Message::Told(Told::Welcome(welcome)));
            window.says(Message::Ends(ends.to_vec()));

            if !then.is_empty() {
                window.raises("power");

                for message in then {
                    window.says(message.clone());
                }
            }

            window.waits(Duration::from_secs(2));

            let mut pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO_THE_LOOKS).join(format!("login-{name}-{look}.png"));

            if let Some(raised) = window.pictured_raised(&renderer).unwrap() {
                let left = if language.is_leftward() {
                    0
                } else {
                    pixels.size.width - raised.size.width
                };

                laid_over(&mut pixels, &raised, (left, 760 - raised.size.height));
            }

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        };

        pictured("signed-in-one", ONE, &Leaving::ALL, &[]);
        pictured("signed-in-people", THREE, &Leaving::ALL, &[]);
        pictured(
            "turn-off-asked",
            THREE,
            &Leaving::ALL,
            &[Message::End(Leaving::TurnOff)],
        );
        pictured(
            "turn-off-left-out",
            THREE,
            &[Leaving::Sleep],
            &[Message::Tick],
        );
    }
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_of_the_login_screen_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();
    let look = |name, text, screen, language| Look {
        name,
        text,
        screen,
        language,
    };

    fs::create_dir_all(INTO).unwrap();

    for look in [
        look("english", 1.0, (1280, 800), Language::English),
        look("large", 1.5, (1280, 800), Language::English),
        look("small", 1.0, (800, 600), Language::English),
        look("right-to-left", 1.0, (1280, 800), Language::Arabic),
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
fn the_login_screen_with_its_keyboard_is_drawn() {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    for (name, appearance, screen) in [
        ("dark", Appearance::Dark, (1280, 800)),
        ("light", Appearance::Light, (1280, 720)),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.ease.types_on_the_screen = true;

        Stage {
            renderer: &renderer,
            look: Look {
                name,
                text: 1.0,
                screen,
                language: Language::English,
            },
        }
        .takes_with(
            settings,
            "18-keyboard",
            &["Ada Lovelace"],
            vec![
                Message::Hands(ForTheHands::Keymap(stand_in::keymap("us"))),
                Message::Typed(Secret::of("harbour")),
            ],
        );
    }
}

fn laid_over(screen: &mut Pixels, part: &Pixels, (left, top): (i32, i32)) {
    for y in 0..part.size.height {
        for x in 0..part.size.width {
            let (to_x, to_y) = (left + x, top + y);

            if to_x < 0 || to_y < 0 || to_x >= screen.size.width || to_y >= screen.size.height {
                continue;
            }

            let from = ((y * part.size.width + x) * 4) as usize;
            let to = ((to_y * screen.size.width + to_x) * 4) as usize;
            let left_of_what_is_below = 255 - u32::from(part.bytes[from + 3]);

            for channel in 0..4 {
                let below = u32::from(screen.bytes[to + channel]) * left_of_what_is_below / 255;

                screen.bytes[to + channel] =
                    (u32::from(part.bytes[from + channel]) + below).min(255) as u8;
            }
        }
    }
}

#[test]
#[ignore = "needs a GPU"]
fn the_menus_of_the_login_screen_are_drawn_to_look_at() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for menu in ["desktops", "power"] {
        let settings = Settings::default();

        vde_words::settle(Some(Language::English));

        let (asks, _asked) = channel();
        let host = host_heard_by(asks);
        let measure = Offscreen::<Greeter>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Greeter::new(host, None), &settings, measure);

        window.is_sized(1280, 800);
        window.raises_what_opens();

        let mut welcomed = welcome(&["Ada Lovelace"], false);

        welcomed.desktops.push(Desktop {
            id: "plasma".to_owned(),
            name: "Plasma".to_owned(),
            speaks_x11: false,
        });
        welcomed.desktops.push(Desktop {
            id: "xfce".to_owned(),
            name: "Xfce Session".to_owned(),
            speaks_x11: true,
        });

        window.says(Message::Told(Told::Welcome(welcomed)));
        window.says(Message::Ends(vec![
            Leaving::Sleep,
            Leaving::Restart,
            Leaving::TurnOff,
        ]));
        window.says(Message::Battery(Some(Battery {
            share: 0.68,
            power: Power::Drains,
            lasts: None,
        })));
        window.raises(menu);
        window.waits(Duration::from_secs(2));

        let mut screen = window.pictured(&renderer).unwrap();
        let card = window.raised().unwrap();
        let leaf = window.pictured_raised(&renderer).unwrap().unwrap();

        let tall = card.height.round() as i32;
        let under = card.y.round() as i32;

        let top = if under + tall > screen.size.height {
            under - tall
        } else {
            under
        };
        let left = (card.x.round() as i32).min(screen.size.width - card.width.round() as i32 - 8);

        laid_over(
            &mut screen,
            &leaf,
            (left - BESIDE_WHAT_IS_RAISED, top - BESIDE_WHAT_IS_RAISED),
        );

        let path = Path::new(INTO).join(format!("menu-{menu}.png"));

        write_a_png(&screen, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "needs a GPU"]
fn the_login_screen_is_drawn_as_it_was_designed() {
    const MARA: &[&str] = &["Mara Lind"];
    const THREE: &[&str] = &["Mara Lind", "Ines Lind", "Jonas Berg"];
    const MANY: &[&str] = &[
        "Mara Lind",
        "Ines Lind",
        "Jonas Berg",
        "Helga Kristín Þórðardóttir-Magnússon",
        "Viktor Petrov",
        "Guest account",
    ];

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    let renderer = Renderer::open_to_draw().unwrap();
    let typed = || Message::Typed(Secret::of("a new one"));
    let change = || {
        Message::Told(Told::Change {
            step: 1,
            said: Vec::new(),
            prompt: "New password: ".to_owned(),
        })
    };

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        for (name, people, messages, raised) in [
            ("login", THREE, vec![typed()], None),
            ("power", MARA, Vec::new(), Some("power")),
            ("desktops", MARA, Vec::new(), Some("desktops")),
            ("expired", MARA, vec![change()], None),
            ("many", MANY, Vec::new(), None),
            (
                "wrong",
                MARA,
                vec![Message::Told(Told::Refused(Refusal::Wrong {
                    again_in: Duration::ZERO,
                }))],
                None,
            ),
        ] {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.text.size = text;
            settings.keyboard.layout = Some("gb".to_owned());

            let (asks, _asked) = channel();
            let measure = Offscreen::<Greeter>::measure_of(&renderer, &settings);
            let greeter = Greeter::new(host_heard_by(asks), None);

            let mut window = Offscreen::of(greeter, &settings, measure);
            let mut welcomed = welcome(people, false);

            if let [_, second, _] = &mut welcomed.people[..] {
                second.is_signed_in = true;
            }

            welcomed.desktops.push(Desktop {
                id: "plasma".to_owned(),
                name: "Plasma".to_owned(),
                speaks_x11: false,
            });
            window.is_sized(864, 540);
            window.raises_what_opens();
            window.says(Message::Told(Told::Welcome(welcomed)));
            window.says(Message::Ends(Leaving::ALL.to_vec()));

            for message in messages {
                window.says(message);
            }

            if let Some(raised) = raised {
                window.raises(raised);
            }

            window.waits(Duration::from_secs(2));

            let mut pixels = window.pictured(&renderer).unwrap();

            if let Some(leaf) = window.pictured_raised(&renderer).unwrap() {
                let scale = pixels.size.height / 540;
                let left = if raised == Some("power") {
                    pixels.size.width - leaf.size.width
                } else {
                    0
                };
                let top = pixels.size.height - 48 * scale - leaf.size.height;

                laid_over(&mut pixels, &leaf, (left, top));
            }

            let path = Path::new(INTO).join(format!("drawn-{look}-{name}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

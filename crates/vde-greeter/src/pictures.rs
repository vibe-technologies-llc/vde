use std::{
    fs::{self, File},
    path::Path,
    sync::mpsc::channel,
    time::Duration,
};

use vde_core::Secret;
use vde_greet::{Desktop, Guest, Refusal, Welcome};
use vde_picture::write_a_png;
use vde_toolkit::{Offscreen, config::Settings, render::Renderer};
use vde_words::Language;

use crate::{
    greeter::{Greeter, Host, Message, Teller},
    talk::{Talk, Told},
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

impl Stage<'_> {
    fn takes(&self, name: &str, people: &[&str], messages: Vec<Message>) {
        let mut settings = Settings::default();

        settings.text.size = self.look.text;

        let (asks, _asked) = channel();
        let host = Host {
            teller: Teller::default(),
            talk: Talk::heard_by(asks),
        };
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
    }
}

fn welcome(people: &[&str], takes_a_name: bool) -> Welcome {
    Welcome {
        takes_a_name,
        people: people
            .iter()
            .map(|called| Guest {
                name: called.to_lowercase(),
                called: (*called).to_owned(),
                picture: None,
                desktop: None,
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
        look("german", 1.0, (1280, 800), Language::German),
        look("polish", 1.0, (1280, 800), Language::Polish),
        look("arabic", 1.0, (1280, 800), Language::Arabic),
    ] {
        vde_words::settle(Some(look.language));

        Stage {
            renderer: &renderer,
            look,
        }
        .takes_all();
    }
}

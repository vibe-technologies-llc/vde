use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::mpsc::channel,
};

use vde_core::{Pixels, Secret, Size};
use vde_picture::write_a_png;
use vde_status::{Consent, Heard, Reply, VpnReply, VpnSignIn, Wanted};
use vde_toolkit::{
    App, Offscreen,
    config::{Bindings, Settings},
    render::Renderer,
    theme::Appearance,
};
use vde_words::Language;
use vde_work::{
    Asker, KeptSecret, Leave, Missed, Question, Seen, Sharing, ToShare, ToStrike, WantsAnAnswer,
    WantsKeys, WantsPowers, WantsSecrets, WantsTheKeyring, WantsToSee,
};

use crate::{
    Asking, Message as OfPolkit, keyring, keys, leave,
    question::{Answering, Message},
    seeing, share,
    tunnel::{self, SigningIn},
    wanting::Wanting,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/askpass");
const PICTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");
const CELL: Size = Size {
    width: 480,
    height: 640,
};
const ACROSS: usize = 4;
const TALL_CELL: u32 = 780;
const FINGERPRINT: &str = "SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s";

struct State {
    name: &'static str,
    wants: WantsAnAnswer,
    typed: &'static str,
}

struct OfATunnel {
    name: &'static str,
    called: &'static str,
    said: Option<&'static str>,
    wanted: Vec<Wanted>,
    is_again: bool,
    typed: &'static [&'static str],
}

#[derive(Clone, Copy)]
struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    language: Language,
}

fn state(name: &'static str, question: Question, can_be_remembered: bool) -> State {
    State {
        name,
        wants: WantsAnAnswer {
            asker: Asker::Ssh,
            question,
            can_be_remembered,
            missed: None,
        },
        typed: "",
    }
}

fn of(asker: Asker, state: State) -> State {
    State {
        wants: WantsAnAnswer {
            asker,
            ..state.wants
        },
        ..state
    }
}

fn missed(missed: Missed, typed: &'static str, state: State) -> State {
    State {
        wants: WantsAnAnswer {
            missed: Some(missed),
            ..state.wants
        },
        typed,
        ..state
    }
}

fn states() -> Vec<State> {
    let passphrase = |name| {
        state(
            name,
            Question::Passphrase {
                key: "/home/nora/.ssh/id_ed25519".to_owned(),
            },
            true,
        )
    };
    let unknown = Question::UnknownHost {
        host: "files.lumenmail.example".to_owned(),
        kind: "ED25519".to_owned(),
        fingerprint: FINGERPRINT.to_owned(),
    };
    let password = Question::Password {
        person: "nora".to_owned(),
        host: "files.lumenmail.example".to_owned(),
    };
    let long = Question::Passphrase {
        key: format!(
            "/home/nora/Documents/Work/Studio Nordlicht/keys/{}-deploy",
            "a-very-long-name-of-a-key".repeat(2)
        ),
    };
    let script = Asker::Program {
        name: "fetch-everything.py".to_owned(),
        path: "script:/home/nora/bin/fetch-everything.py".to_owned(),
    };

    vec![
        passphrase("passphrase"),
        missed(Missed::Remembered, "harbour", passphrase("not-it")),
        missed(Missed::KeyChanged, "", passphrase("key-changed")),
        state("password", password, true),
        of(
            Asker::Git,
            state(
                "git-name",
                Question::GitName {
                    at: "https://git.studio-nordlicht.example".to_owned(),
                },
                true,
            ),
        ),
        of(
            Asker::Git,
            state(
                "git-password",
                Question::GitPassword {
                    at: "https://nora@git.studio-nordlicht.example/team".to_owned(),
                },
                true,
            ),
        ),
        of(
            Asker::Sudo,
            state("sudo", Question::Sudo { person: None }, false),
        ),
        state("unknown-host", unknown, false),
        state(
            "key-use",
            Question::KeyUse {
                key: "nora@laptop".to_owned(),
                fingerprint: FINGERPRINT.to_owned(),
            },
            false,
        ),
        state(
            "touch",
            Question::Touch {
                fingerprint: FINGERPRINT.to_owned(),
            },
            false,
        ),
        of(script, state("another-program", long, false)),
        state(
            "server",
            Question::FromAServer {
                server: "nora@files.lumenmail.example".to_owned(),
                said: "Verification code:".to_owned(),
            },
            false,
        ),
    ]
}

fn settings_of(look: Look) -> Settings {
    let mut settings = Settings {
        appearance: look.appearance,
        language: Some(look.language),
        ..Settings::default()
    };

    settings.text.size = look.text;
    settings
}

fn taken<A: App>(renderer: &Renderer, mut window: Offscreen<A>) -> Pixels {
    const BEHIND: [u8; 3] = [0x6b, 0x55, 0x47];

    let mut pixels = window.pictured(renderer).unwrap();

    for pixel in pixels.bytes.as_chunks_mut::<4>().0 {
        let through = 255 - u32::from(pixel[3]);

        for (part, behind) in pixel.iter_mut().zip(BEHIND) {
            *part = (u32::from(*part) + u32::from(behind) * through / 255).min(255) as u8;
        }

        pixel[3] = 255;
    }

    pixels
}

fn drawn(renderer: &Renderer, look: Look, state: &State) -> Pixels {
    let settings = settings_of(look);
    let measure = Offscreen::<Answering>::measure_of(renderer, &settings);
    let asked = Answering::new(state.wants.clone(), |_| {});

    let mut window = Offscreen::of(asked, &settings, measure);

    window.is_sized(CELL.width as u32, CELL.height as u32);

    if !state.typed.is_empty() {
        window.says(Message::Typed(Secret::of(state.typed)));
    }

    taken(renderer, window)
}

fn drawn_of_a_tunnel(renderer: &Renderer, look: Look, tunnel: &OfATunnel) -> Pixels {
    let settings = settings_of(look);
    let measure = Offscreen::<SigningIn>::measure_of(renderer, &settings);
    let asked = SigningIn::new(VpnSignIn {
        name: tunnel.called.to_owned(),
        said: tunnel.said.map(str::to_owned),
        wanted: tunnel.wanted.clone(),
        is_again: tunnel.is_again,
        reply: VpnReply::to_nobody(),
        over: channel().1,
    });

    let mut window = Offscreen::of(asked, &settings, measure);

    window.is_sized(CELL.width as u32, CELL.height as u32);

    for (at, typed) in tunnel.typed.iter().enumerate() {
        window.says(tunnel::Message::Typed(at, Secret::of(typed)));
    }

    taken(renderer, window)
}

fn drawn_of_powers(renderer: &Renderer, look: Look, powers: &[&str]) -> Pixels {
    let settings = settings_of(look);
    let measure = Offscreen::<Wanting>::measure_of(renderer, &settings);
    let wants = WantsPowers {
        program: "/usr/bin/bar".to_owned(),
        powers: powers.iter().map(|power| (*power).to_owned()).collect(),
    };

    let mut window = Offscreen::of(Wanting::new(wants, |_| {}), &settings, measure);

    window.is_sized(CELL.width as u32, CELL.height as u32);
    taken(renderer, window)
}

fn tunnels() -> Vec<OfATunnel> {
    vec![
        OfATunnel {
            name: "password",
            called: "Studio Nordlicht",
            said: None,
            wanted: vec![Wanted::Password],
            is_again: false,
            typed: &[],
        },
        OfATunnel {
            name: "refused",
            called: "Studio Nordlicht",
            said: None,
            wanted: vec![Wanted::Password],
            is_again: true,
            typed: &["harbour"],
        },
        OfATunnel {
            name: "code",
            called: "Studio Nordlicht",
            said: Some("Enter the code from your authenticator app"),
            wanted: vec![Wanted::Code { is_shown: true }],
            is_again: false,
            typed: &["481 023"],
        },
        OfATunnel {
            name: "two-passwords",
            called: "A tunnel with a very long name that does not fit on one line at all",
            said: None,
            wanted: vec![Wanted::Password, Wanted::KeyPassword],
            is_again: false,
            typed: &["harbour"],
        },
    ]
}

fn sheet(pictures: &[Pixels]) -> Pixels {
    let cell = (CELL.width as usize, CELL.height as usize);
    let rows = pictures.len().div_ceil(ACROSS);
    let wide = ACROSS * cell.0;

    let mut bytes = [0, 0, 0, 255].repeat(wide * rows * cell.1);

    for (at, picture) in pictures.iter().enumerate() {
        let left = at % ACROSS * cell.0;
        let top = at / ACROSS * cell.1;

        for (line, pixels) in picture.bytes.chunks_exact(cell.0 * 4).enumerate() {
            let from = ((top + line) * wide + left) * 4;

            bytes[from..from + pixels.len()].copy_from_slice(pixels);
        }
    }

    Pixels {
        size: Size {
            width: wide as i32,
            height: (rows * cell.1) as i32,
        },
        bytes,
    }
}

#[test]
#[ignore = "needs a GPU"]
fn every_question_of_a_program_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();
    let look = |name, appearance, text, language| Look {
        name,
        appearance,
        text,
        language,
    };
    let written = |name: String, pixels: &Pixels| {
        let path = Path::new(INTO).join(format!("{name}.png"));

        write_a_png(pixels, File::create(path).unwrap()).unwrap();
    };

    fs::create_dir_all(INTO).unwrap();

    for look in [
        look("dark", Appearance::Dark, 1.0, Language::English),
        look("light", Appearance::Light, 1.0, Language::English),
        look("large", Appearance::Dark, 1.5, Language::English),
        look("german", Appearance::Dark, 1.0, Language::German),
        look("polish", Appearance::Light, 1.0, Language::Polish),
        look("arabic", Appearance::Dark, 1.0, Language::Arabic),
    ] {
        vde_words::settle(Some(look.language));

        let pictures: Vec<Pixels> = states()
            .iter()
            .map(|state| {
                let pixels = drawn(&renderer, look, state);

                written(format!("{}-{}", look.name, state.name), &pixels);
                pixels
            })
            .collect();

        written(format!("{}-all", look.name), &sheet(&pictures));

        let pictures: Vec<Pixels> = tunnels()
            .iter()
            .map(|tunnel| {
                let pixels = drawn_of_a_tunnel(&renderer, look, tunnel);

                written(format!("{}-tunnel-{}", look.name, tunnel.name), &pixels);
                pixels
            })
            .collect();

        written(format!("{}-tunnels", look.name), &sheet(&pictures));

        let powers = drawn_of_powers(&renderer, look, &["overlay", "windows", "clipboard"]);

        written(format!("{}-powers", look.name), &powers);
    }
}

#[test]
#[ignore = "needs a GPU"]
fn the_question_of_polkit_with_a_finger_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();
    let says = |text: &str| Heard::Says(text.to_owned());
    let states = [
        (
            "touch",
            vec![says(
                "Place your right index finger on the fingerprint reader",
            )],
        ),
        (
            "missed",
            vec![
                says("Place your right index finger on the fingerprint reader"),
                Heard::Warns("Failed to match fingerprint".to_owned()),
            ],
        ),
        (
            "password",
            vec![
                says("Place your right index finger on the fingerprint reader"),
                Heard::Wants {
                    asked: "Password:".to_owned(),
                    is_secret: true,
                },
            ],
        ),
    ];

    for (look, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("german", Appearance::Dark, Language::German),
        ("arabic", Appearance::Dark, Language::Arabic),
    ] {
        let settings = settings_of(Look {
            name: look,
            appearance,
            text: 1.0,
            language,
        });

        vde_words::settle(Some(language));

        for (state, heard) in &states {
            let (_, nobody) = channel();
            let asked = Asking {
                about: "Authentication is required to install software".to_owned(),
                program: Some("Software".to_owned()),
                asker: None,
                picture: None,
                people: Vec::new(),
                person: 0,
                reply: Reply::to_nobody(),
                heard: Some(nobody),
                waits_for_a_touch: true,
                is_shown: false,
                finger: None,
                wants: None,
                typed: Secret::default(),
                said: String::new(),
                is_wrong: false,
                is_over: false,
            };
            let measure = Offscreen::<Asking>::measure_of(&renderer, &settings);

            let mut window = Offscreen::of(asked, &settings, measure);

            window.is_sized(CELL.width as u32, CELL.height as u32);

            for heard in heard {
                window.says(crate::Message::Heard(heard.clone()));
            }

            let path = Path::new(PICTURES).join(format!("{look}-polkit-{state}.png"));

            fs::create_dir_all(PICTURES).unwrap();
            write_a_png(&taken(&renderer, window), File::create(path).unwrap()).unwrap();
        }
    }
}

fn drawn_of<A: App>(renderer: &Renderer, settings: &Settings, app: A) -> Pixels {
    let measure = Offscreen::<A>::measure_of(renderer, settings);

    let mut window = Offscreen::of(app, settings, measure);

    window.is_sized(CELL.width as u32, TALL_CELL);
    taken(renderer, window)
}

fn polkit(renderer: &Renderer, settings: &Settings, heard: Vec<Heard>) -> Pixels {
    let measure = Offscreen::<Asking>::measure_of(renderer, settings);
    let app = Asking::new(
        Consent {
            about: "Authentication is required to install software".to_owned(),
            action: "org.example.install".to_owned(),
            program: None,
            people: Vec::new(),
            heard: channel().1,
            reply: Reply::to_nobody(),
        },
        false,
    );

    let mut window = Offscreen::of(app, settings, measure);

    window.is_sized(CELL.width as u32, TALL_CELL);

    for heard in heard {
        window.says(OfPolkit::Heard(heard));
    }

    taken(renderer, window)
}

fn a_picture_to_hang() -> PathBuf {
    let size = Size {
        width: 640,
        height: 400,
    };
    let bytes: Vec<u8> = (0..size.height)
        .flat_map(|y| (0..size.width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let is_hill = y > 220 + (x - 320).abs() / 3;

            if is_hill {
                [70, 46, 34, 255]
            } else {
                [
                    (90 + y / 4) as u8,
                    (70 + y / 5) as u8,
                    (60 + x / 5) as u8,
                    255,
                ]
            }
        })
        .collect();
    let path = env::temp_dir().join("vde-consent-picture.png");

    write_a_png(&Pixels { size, bytes }, File::create(&path).unwrap()).unwrap();
    path
}

fn to_share(seen: Seen, name: &str, about: &str, program: &str) -> ToShare {
    ToShare {
        seen,
        id: name.to_owned(),
        name: name.to_owned(),
        about: about.to_owned(),
        program: program.to_owned(),
    }
}

#[test]
#[ignore = "needs a GPU"]
fn every_leave_a_program_asks_for_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();

    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let settings = Settings {
            appearance,
            language: Some(Language::English),
            ..Settings::default()
        };

        vde_words::settle(settings.language);

        let written = |scene: &str, pixels: Pixels| {
            let path = Path::new(INTO).join(format!("{name}-leave-{scene}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        };
        let leave =
            |leave: Leave| drawn_of(&renderer, &settings, leave::Asking::new(leave, |_| {}));

        let asks = || Heard::Wants {
            asked: "Password:".to_owned(),
            is_secret: true,
        };

        written("polkit", polkit(&renderer, &settings, vec![asks()]));
        written(
            "polkit-wrong",
            polkit(&renderer, &settings, vec![asks(), Heard::Wrong, asks()]),
        );
        written(
            "background",
            leave(Leave {
                title: "Parley is running in the background".to_owned(),
                about: "It has no window open.".to_owned(),
                grants: "Allow".to_owned(),
                denies: "Only this time".to_owned(),
                also: "Stop it".to_owned(),
                ..Leave::default()
            }),
        );
        written(
            "wallpaper",
            leave(Leave {
                title: "Use this picture as the wallpaper?".to_owned(),
                about: "Darkroom would like to change it.".to_owned(),
                picture: Some(a_picture_to_hang()),
                grants: "Use it".to_owned(),
                ..Leave::default()
            }),
        );
        written(
            "share",
            drawn_of(
                &renderer,
                &settings,
                share::Choosing::new(
                    Sharing {
                        title: "Parley wants to see your screen".to_owned(),
                        program: "Parley".to_owned(),
                        all: vec![
                            to_share(Seen::Screen, "Screen 1", "2560 × 1440", ""),
                            to_share(Seen::Screen, "Screen 2", "1920 × 1080", ""),
                            to_share(
                                Seen::Window,
                                "Trip to the lake",
                                "Text Editor",
                                "vde-editor",
                            ),
                            to_share(Seen::Window, "Home", "Files", "vde-files"),
                        ],
                        takes_several: false,
                        can_be_remembered: true,
                        controls: 0,
                        sends: 0,
                    },
                    |_| {},
                ),
            ),
        );
        written(
            "keys",
            drawn_of(
                &renderer,
                &settings,
                keys::Giving::new(
                    WantsKeys {
                        title: "Parley wants keys of its own".to_owned(),
                        all: vec![
                            ToStrike {
                                about: "Turn the microphone off and on".to_owned(),
                                keys: "super+m".parse().ok(),
                            },
                            ToStrike {
                                about: "Answer a call".to_owned(),
                                keys: None,
                            },
                        ],
                    },
                    Bindings::default(),
                    |_| {},
                ),
            ),
        );
        written(
            "secrets",
            drawn_of(
                &renderer,
                &settings,
                keyring::Reading::new(
                    WantsSecrets {
                        program: "Parley".to_owned(),
                        kept: vec![
                            KeptSecret {
                                label: "Password for chat.example.org".to_owned(),
                                by: "Harbour Web".to_owned(),
                            },
                            KeptSecret {
                                label: "Mail at example.org".to_owned(),
                                by: "Postbox".to_owned(),
                            },
                        ],
                    },
                    |_| {},
                ),
            ),
        );
        written(
            "screen",
            drawn_of(
                &renderer,
                &settings,
                seeing::Seeing::new(
                    WantsToSee {
                        program: "Parley".to_owned(),
                    },
                    |_| {},
                ),
            ),
        );
        written(
            "keyring",
            drawn_of(
                &renderer,
                &settings,
                keyring::Opening::new(
                    WantsTheKeyring {
                        program: "Postbox".to_owned(),
                    },
                    |_, _| keyring::Came::Opened,
                ),
            ),
        );
    }
}

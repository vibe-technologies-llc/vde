use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::mpsc::channel,
};

use vde_core::{Pixels, Secret, Size};
use vde_picture::write_a_png;
use vde_proof::{AskedOfAKey, Challenge};
use vde_status::{
    Consent, Heard, KeyStands, KeyWink, Person, Proves, Reply, VpnReply, VpnSignIn, Wanted,
};
use vde_toolkit::{
    App, Offscreen,
    config::{Bindings, Settings},
    render::Renderer,
    theme::Appearance,
};
use vde_words::Language;
use vde_work::{
    Asker, Doing, KeptSecret, Leave, Missed, Question, Silent, ToStrike, WantsAnAnswer, WantsKeys,
    WantsPowers, WantsSecrets, WantsTheKeyring, WantsToSee,
};

use crate::{
    Asking, Message as OfPolkit,
    closing::Closing,
    dress_of, keyring, keys, leave,
    question::{Answering, Message},
    seeing,
    tunnel::{self, SigningIn},
    wanting::Wanting,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/askpass");
const CELL: Size = Size {
    width: 500,
    height: 460,
};
const ACROSS: usize = 4;
const TALL_CELL: u32 = 620;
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
    trouble: Option<&'static str>,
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
        trouble: tunnel.trouble.map(str::to_owned),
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
            trouble: None,
            typed: &[],
        },
        OfATunnel {
            name: "refused",
            called: "Studio Nordlicht",
            said: None,
            wanted: vec![Wanted::Password],
            is_again: true,
            trouble: None,
            typed: &["harbour"],
        },
        OfATunnel {
            name: "code",
            called: "Studio Nordlicht",
            said: Some("Enter the code from your authenticator app"),
            wanted: vec![Wanted::Code { is_shown: true }],
            is_again: false,
            trouble: None,
            typed: &["481 023"],
        },
        OfATunnel {
            name: "two-passwords",
            called: "A tunnel with a very long name that does not fit on one line at all",
            said: None,
            wanted: vec![Wanted::Password, Wanted::KeyPassword],
            is_again: false,
            trouble: None,
            typed: &["harbour"],
        },
        OfATunnel {
            name: "web-failed",
            called: "Studio Nordlicht",
            said: None,
            wanted: Vec::new(),
            is_again: false,
            trouble: Some(
                "The sign-in was not completed, or this server does not support signing in with a browser.",
            ),
            typed: &[],
        },
    ]
}

fn sheet(pictures: &[Pixels]) -> Pixels {
    let cell = pictures.first().map_or((0, 0), |first| {
        (first.size.width as usize, first.size.height as usize)
    });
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
        look("right-to-left", Appearance::Dark, 1.0, Language::Arabic),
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
fn the_administrator_password_is_drawn_in_every_state_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    for (name, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let settings = settings_of(Look {
            name,
            appearance,
            text,
            language: Language::English,
        });
        let path = Path::new(INTO).join(format!("{name}-polkit.png"));
        let pictures = states_of_polkit(&renderer, &settings);

        write_a_png(&sheet(&pictures), File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "needs a GPU"]
fn the_administrator_password_with_directory_people_is_drawn_to_look_at() {
    const SIDE: u32 = 76;

    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    let people = vec![
        Person::called("nora".to_owned(), "Nora Lind".to_owned(), 60_123),
        Person::called(
            "carl@nordlicht.example".to_owned(),
            "Carl Meyer".to_owned(),
            1_234_567_890,
        ),
        Person::of("root".to_owned(), 0),
    ];

    for (name, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let settings = settings_of(Look {
            name,
            appearance,
            text,
            language: Language::English,
        });
        let render = |people: Vec<Person>, waiting_for: Option<u32>, says: Vec<OfPolkit>| {
            let measure = Offscreen::<Asking>::measure_of(&renderer, &settings);
            let app = Asking::new(
                Consent {
                    about: "Authentication is required to format a drive".to_owned(),
                    action: "org.example.format".to_owned(),
                    program: None,
                    people,
                    waiting_for,
                    heard: channel().1,
                    reply: Reply::to_nobody(),
                },
                false,
            );

            let mut window = Offscreen::of(app, &settings, measure);

            window.is_sized(CELL.width as u32, CELL.height as u32);
            window.says(OfPolkit::Known(
                "Disks".to_owned(),
                vde_programs::icon_of("vde-disks", &dress_of(&settings), SIDE),
            ));

            for message in says {
                window.says(message);
            }

            taken(&renderer, window)
        };
        let asks = || {
            OfPolkit::Heard(Heard::Wants {
                asked: "Password:".to_owned(),
                is_secret: true,
            })
        };

        let pictures = vec![
            render(people.clone(), None, vec![asks()]),
            render(people.clone(), None, vec![OfPolkit::As(1), asks()]),
            render(
                Vec::new(),
                Some(99_999),
                vec![OfPolkit::Heard(Heard::AccountNotFound)],
            ),
        ];
        let path = Path::new(INTO).join(format!("{name}-polkit-directory.png"));

        write_a_png(&sheet(&pictures), File::create(path).unwrap()).unwrap();
    }
}

fn drawn_of<A: App>(renderer: &Renderer, settings: &Settings, app: A) -> Pixels {
    let measure = Offscreen::<A>::measure_of(renderer, settings);

    let mut window = Offscreen::of(app, settings, measure);

    window.is_sized(CELL.width as u32, TALL_CELL);
    taken(renderer, window)
}

fn polkit(
    renderer: &Renderer,
    settings: &Settings,
    (people, takes_a_finger): (&[&str], bool),
    says: Vec<OfPolkit>,
) -> Pixels {
    const SIDE: u32 = 76;

    let measure = Offscreen::<Asking>::measure_of(renderer, settings);
    let app = Asking::new(
        Consent {
            about: "Authentication is required to format a drive".to_owned(),
            action: "org.example.format".to_owned(),
            program: None,
            people: (1000..)
                .zip(people)
                .map(|(number, name)| Person::of((*name).to_owned(), number))
                .collect(),
            waiting_for: None,
            heard: channel().1,
            reply: Reply::to_nobody(),
        },
        takes_a_finger,
    );

    let mut window = Offscreen::of(app, settings, measure);

    window.is_sized(CELL.width as u32, CELL.height as u32);
    window.says(OfPolkit::Known(
        "Disks".to_owned(),
        vde_programs::icon_of("vde-disks", &dress_of(settings), SIDE),
    ));

    for message in says {
        window.says(message);
    }

    taken(renderer, window)
}

fn states_of_polkit(renderer: &Renderer, settings: &Settings) -> Vec<Pixels> {
    const ONE: [&str; 1] = ["Nora Lind"];
    const TWO: [&str; 2] = ["Nora Lind", "Ada"];

    let asks = || {
        OfPolkit::Heard(Heard::Wants {
            asked: "Password:".to_owned(),
            is_secret: true,
        })
    };
    let typed = || OfPolkit::Typed(Secret::of("maple-harbour"));
    let finger = || {
        OfPolkit::Heard(Heard::Says(
            "Place your right index finger on the fingerprint reader".to_owned(),
        ))
    };
    let missed = || OfPolkit::Heard(Heard::Warns("Failed to match fingerprint".to_owned()));
    let of_a_key = |stands: &[KeyStands]| {
        let asked = AskedOfAKey(Challenge::of([7; 32])).said();

        [OfPolkit::Heard(Heard::Says(asked)), asks()]
            .into_iter()
            .chain(
                stands
                    .iter()
                    .map(|stands| OfPolkit::OfTheKey(1, KeyWink::Stands(*stands))),
            )
            .collect::<Vec<_>>()
    };
    let with = |mut says: Vec<OfPolkit>, more: Vec<OfPolkit>| {
        says.extend(more);
        says
    };

    [
        (&TWO[..], false, vec![asks()]),
        (&ONE[..], false, vec![asks(), typed()]),
        (
            &TWO[..],
            false,
            vec![asks(), OfPolkit::Heard(Heard::Wrong), asks()],
        ),
        (&TWO[..], false, vec![asks(), typed(), OfPolkit::Answer]),
        (
            &TWO[..],
            false,
            vec![asks(), typed(), OfPolkit::Reveal, OfPolkit::CapsLock(true)],
        ),
        (&TWO[..], true, vec![finger()]),
        (&TWO[..], true, vec![finger(), missed()]),
        (
            &ONE[..],
            true,
            vec![finger(), OfPolkit::PreferTyping, typed(), OfPolkit::Answer],
        ),
        (
            &TWO[..],
            false,
            of_a_key(&[KeyStands::Awaits(Proves::Touch)]),
        ),
        (
            &TWO[..],
            false,
            of_a_key(&[KeyStands::Awaits(Proves::Finger), KeyStands::WrongFinger]),
        ),
        (&TWO[..], false, of_a_key(&[KeyStands::WantsPin])),
        (
            &TWO[..],
            false,
            of_a_key(&[KeyStands::AwaitsOrWantsPin(Proves::Touch)]),
        ),
        (
            &TWO[..],
            false,
            with(
                of_a_key(&[KeyStands::WantsPin]),
                vec![
                    OfPolkit::UseTheKey,
                    OfPolkit::Typed(Secret::of("2468")),
                    OfPolkit::OfTheKey(1, KeyWink::Stands(KeyStands::WrongPin { left: 7 })),
                ],
            ),
        ),
    ]
    .into_iter()
    .map(|(people, takes_a_finger, says)| {
        polkit(renderer, settings, (people, takes_a_finger), says)
    })
    .collect()
}

#[test]
#[ignore = "needs a GPU"]
fn closing_a_program_that_hangs_is_drawn_to_look_at() {
    const STATES: [(&str, &str, bool); 3] = [
        ("vde-files", "Files", false),
        ("vde-files", "Files", true),
        (
            "org.example.nothing",
            "A program with a very long name that goes on and on for two lines",
            false,
        ),
    ];

    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    for (name, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let settings = settings_of(Look {
            name,
            appearance,
            text,
            language: Language::English,
        });
        let pictures: Vec<Pixels> = STATES
            .iter()
            .map(|(app_id, called, is_paused)| {
                let silent = Silent {
                    window: String::new(),
                    app_id: (*app_id).to_owned(),
                    name: (*called).to_owned(),
                    is_paused: *is_paused,
                };

                drawn_of(&renderer, &settings, Closing::new(silent, |_| {}))
            })
            .collect();
        let path = Path::new(INTO).join(format!("{name}-hangs.png"));

        write_a_png(&sheet(&pictures), File::create(path).unwrap()).unwrap();
    }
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

        written(
            "background",
            leave(Leave {
                title: "Parley is running in the background".to_owned(),
                about: "It has no open window.".to_owned(),
                grants: "Allow".to_owned(),
                denies: "Allow once".to_owned(),
                also: "Stop".to_owned(),
                ..Leave::default()
            }),
        );
        written(
            "wallpaper",
            leave(Leave {
                title: "Set this image as wallpaper?".to_owned(),
                about: "Darkroom wants to change your wallpaper.".to_owned(),
                picture: Some(a_picture_to_hang()),
                grants: "Set as wallpaper".to_owned(),
                ..Leave::default()
            }),
        );
        written(
            "keys",
            drawn_of(
                &renderer,
                &settings,
                keys::Giving::new(
                    WantsKeys {
                        title: "Parley wants to use global shortcuts".to_owned(),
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
                        doing: Doing::Reads,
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
            "secret-deleted",
            drawn_of(
                &renderer,
                &settings,
                keyring::Reading::new(
                    WantsSecrets {
                        program: "Parley".to_owned(),
                        doing: Doing::Deletes,
                        kept: vec![KeptSecret {
                            label: "Mail at example.org".to_owned(),
                            by: "Postbox".to_owned(),
                        }],
                    },
                    |_| {},
                ),
            ),
        );
        written(
            "secrets-taken-over",
            drawn_of(
                &renderer,
                &settings,
                keyring::Reading::new(
                    WantsSecrets {
                        program: "Parley".to_owned(),
                        doing: Doing::TakesOver,
                        kept: vec![KeptSecret {
                            label: "Chromium Safe Storage".to_owned(),
                            by: "/usr/lib/electron43/electron".to_owned(),
                        }],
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

#[test]
fn consent_dialogs_pass_the_window_check() {
    use vde_toolkit::widgets::Measure;

    let settings = Settings::default();
    let measure = Measure::like(1.0, 8.0, 17.0);

    let mut opening = Offscreen::of(
        keyring::Opening::new(
            WantsTheKeyring {
                program: "Postbox".to_owned(),
            },
            |_, _| keyring::Came::Opened,
        ),
        &settings,
        measure.clone(),
    );

    opening.is_sized(520, 400);
    opening.check().assert_clean();

    let mut seeing = Offscreen::of(
        seeing::Seeing::new(
            WantsToSee {
                program: "Parley".to_owned(),
            },
            |_| {},
        ),
        &settings,
        measure.clone(),
    );

    seeing.is_sized(520, 400);
    seeing.check().assert_clean();

    let mut tunnel = Offscreen::of(
        SigningIn::new(VpnSignIn {
            name: "Office".to_owned(),
            said: None,
            wanted: vec![Wanted::Password],
            is_again: false,
            trouble: None,
            reply: VpnReply::to_nobody(),
            over: channel().1,
        }),
        &settings,
        measure,
    );

    tunnel.is_sized(520, 400);
    tunnel.check().assert_clean();
}

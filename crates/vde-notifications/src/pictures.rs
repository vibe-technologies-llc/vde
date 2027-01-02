use std::{
    fs::{self, File},
    path::Path,
    sync::{Arc, mpsc::channel},
    time::{Duration, Instant},
};

use vde_core::{Picture, Pixels, Size};
use vde_picture::write_a_png;
use vde_programs::{Dress, Shelf as Icons};
use vde_toolkit::{
    App, Offscreen,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};
use vde_words::Language;

use super::{Message, Notifications};
use crate::{
    board::Board,
    levels::Levels,
    notice::{Notice, Share, Urgency},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

struct Words {
    program: &'static str,
    asks: [&'static str; 2],
    typed: &'static str,
    urgent: [&'static str; 3],
    lifted: [&'static str; 3],
    waiting: &'static str,
}

fn said(words: &Words) -> Board {
    let (says, _said) = channel();
    let board = Board::new(says);
    let ends = || Some(Instant::now() + Duration::from_secs(600));
    let [program, summary, body] = words.lifted;

    board.pin(Notice::new(program, summary, body, &[]), 0, ends());

    let [program, summary, body] = words.urgent;

    let urgent = Notice {
        urgency: Urgency::Critical,
        ..Notice::new(program, summary, body, &[])
    };

    board.pin(urgent, 0, None);

    let [summary, body] = words.asks;

    let asking = Notice::new(
        words.program,
        summary,
        body,
        &["inline-reply", ""].map(str::to_owned),
    );
    let asking = Notice {
        reply: asking.answered_by(None),
        ..asking
    };

    board.pin(asking, 0, ends());
    board.pin(Notice::new("Later", words.waiting, "", &[]), 0, ends());
    board
}

fn taken<A: App>(window: &mut Offscreen<A>, renderer: &Renderer, is_light: bool, name: &str) {
    let part = window.pictured(renderer).unwrap();
    let behind: [u8; 4] = if is_light {
        [0xd8, 0xc8, 0xb8, 0xff]
    } else {
        [0x6a, 0x58, 0x4c, 0xff]
    };

    let mut screen = Pixels {
        size: part.size,
        bytes: behind.repeat((part.size.width * part.size.height) as usize),
    };

    for (below, above) in screen
        .bytes
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(part.bytes.as_chunks::<4>().0)
    {
        let left_of_what_is_below = 255 - u32::from(above[3]);

        for (below, above) in below.iter_mut().zip(above) {
            let under = u32::from(*below) * left_of_what_is_below / 255;

            *below = (u32::from(*above) + under).min(255) as u8;
        }
    }

    let path = Path::new(INTO).join(format!("{name}.png"));

    write_a_png(&screen, File::create(path).unwrap()).unwrap();
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_cards_are_drawn_in_every_look() {
    const ON_THE_LAST_CARD: f64 = 340.0;
    const SCREEN: Size = Size {
        width: 624,
        height: 520,
    };

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let english = Words {
        program: "Parley",
        asks: ["Mira", "Are you still coming to the harbour tonight?"],
        typed: "On my way",
        urgent: ["Power", "Battery low", "Plug the computer in."],
        lifted: ["Mail", "Tickets", "Your train leaves at 18:04."],
        waiting: "A card that waits",
    };
    let arabic = Words {
        program: "محادثة",
        asks: ["ميرا", "هل ستأتي إلى الميناء الليلة؟"],
        typed: "أنا في الطريق",
        urgent: ["الطاقة", "البطارية ضعيفة", "صِل الحاسوب بالكهرباء."],
        lifted: ["البريد", "التذاكر", "يغادر قطارك الساعة ١٨:٠٤."],
        waiting: "بطاقة تنتظر",
    };

    for (look, appearance, language, words) in [
        ("dark", Appearance::Dark, Language::English, &english),
        ("light", Appearance::Light, Language::English, &english),
        ("right-to-left", Appearance::Dark, Language::Arabic, &arabic),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        settings.notifications.at_most = 3;
        vde_words::settle(settings.language);

        let board = Arc::new(said(words));
        let asking = board
            .notices()
            .into_iter()
            .find(|notice| notice.reply.is_some())
            .unwrap()
            .id;
        let measure = Offscreen::<Notifications>::measure_of(&renderer, &settings);
        let app = Notifications::new(Arc::clone(&board), &settings);

        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(SCREEN.width as u32, SCREEN.height as u32);
        window.says(Message::Write(asking, words.typed.to_owned()));
        window.waits(Duration::from_secs(2));

        let is_light = appearance == Appearance::Light;

        taken(&mut window, &renderer, is_light, &format!("{look}-cards"));

        window.points(Pointed::Moved {
            x: ON_THE_LAST_CARD,
            y: f64::from(SCREEN.height) - 25.0,
        });
        window.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
        window.points(Pointed::Moved {
            x: ON_THE_LAST_CARD,
            y: f64::from(SCREEN.height) + 40.0,
        });
        window.waits(Duration::from_secs(2));
        taken(&mut window, &renderer, is_light, &format!("{look}-lifted"));
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_volume_the_light_and_a_countdown_are_drawn() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, (icon, summary), percent, body, actions) in [
        (
            "volume",
            Appearance::Dark,
            ("audio-volume-high", "Speakers"),
            62,
            "",
            &[][..],
        ),
        (
            "volume-off",
            Appearance::Dark,
            (
                "audio-volume-muted",
                "Headphones with a name that is much too long",
            ),
            62,
            "",
            &[],
        ),
        (
            "brightness",
            Appearance::Light,
            ("display-brightness", "Brightness"),
            100,
            "",
            &[],
        ),
        (
            "countdown",
            Appearance::Dark,
            ("camera-photo", "Capturing in 3 s"),
            60,
            "3 s",
            &["default", "Stop"],
        ),
    ] {
        let settings = Settings {
            appearance,
            ..Settings::default()
        };
        let board = Arc::new(Board::new(channel().0));
        let actions: Vec<String> = actions.iter().map(|&said| said.to_owned()).collect();
        let level = Notice {
            is_passing: true,
            is_a_level: true,
            share: Some(Share::of(percent)),
            icon: icon.to_owned(),
            ..Notice::new("vde-panel", summary, body, &actions)
        };

        board.pin(level, 0, Some(Instant::now() + Duration::from_secs(600)));

        let measure = Offscreen::<Levels>::measure_of(&renderer, &settings);
        let mut window = Offscreen::of(Levels { board }, &settings, measure);

        window.is_sized(272, 80);
        window.waits(Duration::from_secs(1));

        taken(
            &mut window,
            &renderer,
            appearance == Appearance::Light,
            name,
        );
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn that_an_app_could_not_start_is_drawn() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let settings = Settings {
            appearance,
            ..Settings::default()
        };
        let board = Arc::new(Board::new(channel().0));

        for (program, why) in [
            (
                "Old scanner tool with a very long name that goes on and on",
                "It needs python2, which is not installed",
            ),
            (
                "Image Scanner",
                "Libraries are missing: libgtk-x11-2.0.so.0, libgdk-x11-2.0.so.0\nInstall gtk2 to get it.",
            ),
            ("FileZilla", "A library is missing: libgtk-x11-2.0.so.0"),
        ] {
            let notice = Notice {
                icon: "application-x-executable".to_owned(),
                ..Notice::new(program, &format!("{program} could not start"), why, &[])
            };

            board.pin(notice, 0, Some(Instant::now() + Duration::from_secs(600)));
        }

        let measure = Offscreen::<Notifications>::measure_of(&renderer, &settings);
        let app = Notifications::new(Arc::clone(&board), &settings);

        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(624, 420);
        window.waits(Duration::from_secs(2));
        taken(
            &mut window,
            &renderer,
            appearance == Appearance::Light,
            &format!("{look}-could-not-start"),
        );
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_notices_from_phones_are_drawn_in_dark_light_and_large() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = text;
        settings.notifications.at_most = 4;

        let ends = || Some(Instant::now() + Duration::from_secs(600));
        let cases = [
            (
                "offer",
                Notice {
                    icon: "phone".to_owned(),
                    ..Notice::new(
                        "Phones and PCs",
                        "Fairphone 5 wants to send Holiday album.zip",
                        "48.2 MB",
                        &["accept", "Accept", "refuse", "Refuse"].map(str::to_owned),
                    )
                },
                None,
            ),
            (
                "progress",
                Notice {
                    icon: "phone".to_owned(),
                    share: Some(Share::of(64)),
                    is_passing: true,
                    ..Notice::new(
                        "Phones and PCs",
                        "Receiving from Studio Windows PC",
                        "Presentation.pdf · 12.8 MB of 20.0 MB",
                        &["stop", "Cancel"].map(str::to_owned),
                    )
                },
                ends(),
            ),
            (
                "arrived",
                Notice {
                    icon: "phone".to_owned(),
                    ..Notice::new(
                        "Phones and PCs",
                        "Received from Fairphone 5",
                        "Beach sunset.jpg",
                        &["show", "Show", "open", "Open"].map(str::to_owned),
                    )
                },
                ends(),
            ),
            (
                "link",
                Notice {
                    icon: "phone".to_owned(),
                    ..Notice::new(
                        "Phones and PCs",
                        "Link from Travel Laptop",
                        "https://example.org/guides/local-network-sharing?lang=en",
                        &["open", "Open"].map(str::to_owned),
                    )
                },
                ends(),
            ),
        ];

        for (kind, notice, until) in cases {
            let board = Arc::new(Board::new(channel().0));

            board.pin(notice, 0, until);

            let measure = Offscreen::<Notifications>::measure_of(&renderer, &settings);
            let app = Notifications::new(Arc::clone(&board), &settings);

            let mut window = Offscreen::of(app, &settings, measure);

            window.is_sized(460, if text > 1.0 { 260 } else { 200 });
            window.waits(Duration::from_secs(2));
            taken(
                &mut window,
                &renderer,
                appearance == Appearance::Light,
                &format!("{look}-phones-notice-{kind}"),
            );
        }
    }
}

fn drawn_icon(name: &str) -> Option<Picture> {
    let dress = Dress {
        theme: Some("Papirus-Dark".to_owned()),
        ..Dress::default()
    };

    Icons::default()
        .icons(&dress)
        .drawn_for(None, name, &[32, 64])
}

fn a_bay() -> Picture {
    const SIZE: Size = Size {
        width: 548,
        height: 240,
    };

    let row = |y: i32| -> [u8; 4] {
        match y * 100 / SIZE.height {
            0..40 => [0xcc, 0x9a, 0x6a, 0xff],
            40..50 => [0x8a, 0x7a, 0x5a, 0xff],
            50..92 => [0xa4, 0x86, 0x2a, 0xff],
            _ => [0x3a, 0x70, 0x4a, 0xff],
        }
    };

    Pixels {
        size: SIZE,
        bytes: (0..SIZE.height)
            .flat_map(|y| row(y).repeat(SIZE.width as usize))
            .collect(),
    }
    .into()
}

fn messages_of_the_drawing() -> Vec<Notice> {
    let of = |icon: &str, program: &str, summary: &str, body: &str, actions: &[&str]| Notice {
        badge: drawn_icon(icon),
        ..Notice::new(
            program,
            summary,
            body,
            &actions
                .iter()
                .map(|said| (*said).to_owned())
                .collect::<Vec<String>>(),
        )
    };
    let asking = of(
        "element",
        "Parley",
        "Ines",
        "Are you still coming to the harbour tonight?",
        &["inline-reply", ""],
    );

    vec![
        Notice {
            urgency: Urgency::Critical,
            icon: "battery-low".to_owned(),
            ..of(
                "",
                "Power",
                "Battery low",
                "10 % left. Plug in the computer.",
                &[],
            )
        },
        of(
            "internet-mail",
            "Mailbox",
            "Ferry tickets",
            "Your crossing leaves at 18:04 from pier 3.",
            &["show", "Show", "archive", "Archive"],
        ),
        Notice {
            reply: asking.answered_by(None),
            ..asking
        },
        of("lollypop", "One that waits", "Later", "", &[]),
        of("lollypop", "Another that waits", "Later", "", &[]),
    ]
}

fn kinds_of_the_drawing() -> Vec<Notice> {
    let of = |icon: &str, program: &str, summary: &str, body: &str, actions: &[&str]| Notice {
        badge: drawn_icon(icon),
        ..Notice::new(
            program,
            summary,
            body,
            &actions
                .iter()
                .map(|said| (*said).to_owned())
                .collect::<Vec<String>>(),
        )
    };

    vec![
        Notice {
            share: Some(Share::of(62)),
            ..of(
                "vde-fetch",
                "Downloads",
                "Harbour film, final cut.mov",
                "1.2 GB of 1.9 GB, 20 s left",
                &[],
            )
        },
        Notice {
            picture: Some(vde_toolkit::Art {
                picture: a_bay(),
                is_wide: true,
            }),
            ..of(
                "vde-shot",
                "Screenshots",
                "Screenshot saved",
                "Copied to the clipboard",
                &["edit", "Edit", "show", "Show in folder"],
            )
        },
        of(
            "lollypop",
            "Tidepool",
            "Evening on the Harbour",
            "The Lantern Keepers",
            &[],
        ),
    ]
}

#[test]
#[ignore = "draws the cards of the design, to be held beside it"]
fn the_cards_are_drawn_as_they_were_designed() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, scale, text) in [
        ("dark", Appearance::Dark, 2.0, 1.0),
        ("light", Appearance::Light, 2.0, 1.0),
        ("at-125", Appearance::Dark, 1.25, 1.0),
        ("large", Appearance::Dark, 2.0, 1.5),
    ] {
        for (name, notices) in [
            ("messages", messages_of_the_drawing()),
            ("kinds", kinds_of_the_drawing()),
        ] {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.notifications.at_most = 3;
            settings.text.size = text;

            let board = Arc::new(Board::new(channel().0));
            let ends = Some(Instant::now() + Duration::from_secs(600));

            for notice in notices {
                board.pin(notice, 0, ends);
            }

            let asking = board
                .notices()
                .into_iter()
                .find(|notice| notice.reply.is_some())
                .map(|notice| notice.id);
            let scale = scale * text as f32;
            let measure = Offscreen::<Notifications>::measure_at(&renderer, &settings, scale);
            let app = Notifications::new(Arc::clone(&board), &settings);

            let mut window = Offscreen::of(app, &settings, measure);

            window.is_sized(484, if text > 1.0 { 560 } else { 420 });

            if let Some(asking) = asking {
                window.says(Message::Write(asking, "On my way".to_owned()));
            }

            window.waits(Duration::from_secs(2));
            taken(
                &mut window,
                &renderer,
                appearance == Appearance::Light,
                &format!("{look}-{name}-as-designed"),
            );
        }
    }
}

fn uploads_of_the_drawing() -> [(&'static str, Notice); 4] {
    let of = |summary: &str, body: &str, actions: &[&str]| Notice {
        badge: drawn_icon("vde-shot"),
        has_action_icons: true,
        picture: Some(vde_toolkit::Art {
            picture: a_bay(),
            is_wide: true,
        }),
        ..Notice::new(
            "Screenshots",
            summary,
            body,
            &actions
                .iter()
                .map(|said| (*said).to_owned())
                .collect::<Vec<String>>(),
        )
    };

    [
        (
            "saved",
            of(
                "Screenshot saved and copied",
                "Ready to paste.",
                &[
                    "default",
                    "Open",
                    "document-edit",
                    "Edit",
                    "folder-open",
                    "Show in folder",
                    "document-send",
                    "Upload",
                ],
            ),
        ),
        (
            "asked",
            of(
                "Upload to up.beach.example?",
                "Screen 2026-12-30 14.45.10.png",
                &["document-send", "Upload", "cancel", "Cancel"],
            ),
        ),
        (
            "uploading",
            Notice {
                share: Some(Share::of(43)),
                ..of("Uploading\u{2026}", "Beach", &["cancel", "Cancel"])
            },
        ),
        (
            "link",
            of(
                "Link copied",
                "https://beach.example/a7Qx.png",
                &[
                    "default",
                    "Open",
                    "open",
                    "Open",
                    "deletion",
                    "Copy deletion link",
                ],
            ),
        ),
    ]
}

#[test]
#[ignore = "needs a GPU"]
fn an_upload_is_drawn_from_the_question_to_its_link() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        for (name, notice) in uploads_of_the_drawing() {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.text.size = text;

            let board = Arc::new(Board::new(channel().0));

            board.pin(notice, 0, Some(Instant::now() + Duration::from_secs(600)));

            let measure =
                Offscreen::<Notifications>::measure_at(&renderer, &settings, 2.0 * text as f32);
            let app = Notifications::new(Arc::clone(&board), &settings);

            let mut window = Offscreen::of(app, &settings, measure);

            window.is_sized(484, if text > 1.0 { 560 } else { 420 });
            window.waits(Duration::from_secs(2));
            taken(
                &mut window,
                &renderer,
                appearance == Appearance::Light,
                &format!("{look}-upload-{name}"),
            );
        }
    }
}

#[test]
fn notifications_window_passes_the_window_check() {
    let settings = Settings::default();
    let english = Words {
        program: "Parley",
        asks: ["Mira", "Are you still coming to the harbour tonight?"],
        typed: "On my way",
        urgent: ["Power", "Battery low", "Plug the computer in."],
        lifted: ["Mail", "Tickets", "Your train leaves at 18:04."],
        waiting: "A card that waits",
    };
    let board = Arc::new(said(&english));

    let app = Notifications::new(Arc::clone(&board), &settings);
    let mut window = Offscreen::of(
        app,
        &settings,
        vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(1280, 800);
    window.check().assert_clean();
}

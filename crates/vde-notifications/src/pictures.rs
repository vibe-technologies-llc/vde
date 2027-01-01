use std::{
    fs::{self, File},
    path::Path,
    sync::{Arc, mpsc::channel},
    time::{Duration, Instant},
};

use vde_core::{Pixels, Size};
use vde_picture::write_a_png;
use vde_toolkit::{
    Offscreen,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};
use vde_words::Language;

use super::{Message, Notifications};
use crate::{
    board::Board,
    notice::{Notice, Urgency},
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

fn taken(window: &mut Offscreen<Notifications>, renderer: &Renderer, is_light: bool, name: &str) {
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

use std::{
    fs,
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_toolkit::{
    Offscreen,
    config::Settings,
    document::{Action, Selection},
    render::Renderer,
    wayland::Pointed,
};

use crate::{
    app::{Editor, Message},
    pictures::opened,
};

const PROSE: &str =
    "The first ferry crosses before the mist lifts and the last one leaves at six. ";
const PROGRAM: &str =
    "    let value = call(\"text\", 42); // and a comment of some length beside it\n";
const DATA: &str = "{\"name\": \"jetty\", \"opens\": 7, \"is_covered\": true}, ";
const ARABIC: &str = "العبارة الأخيرة تغادر في السادسة مساءً، لا تتأخر عنها يا صديقي العزيز. ";
const MIXED: &str = "{\"name\": \"العبارة الأخيرة\", \"opens\": 7, \"by\": \"👨‍👩‍👧\"}, ";

struct Typed<'a> {
    name: &'a str,
    ending: &'a str,
    text: String,
    at: usize,
    wraps: bool,
}

fn numbered(rows: usize, row: &str) -> String {
    (0..rows).map(|nth| format!("{nth} {row}\n")).collect()
}

fn took_for_each_key(typed: &Typed<'_>, renderer: &Renderer) -> Vec<Duration> {
    const KEYS: usize = 120;
    const WORD: [char; 6] = ['a', 'n', 'd', 's', 'o', ' '];

    let folder = std::env::temp_dir().join("vde-editor-speed");
    let path = folder.join(format!("typed.{}", typed.ending));

    fs::create_dir_all(&folder).unwrap();
    fs::write(&path, &typed.text).unwrap();

    let settings = Settings::default();
    let measure = Offscreen::<Editor>::measure_of(renderer, &settings);

    let mut window = Offscreen::of(opened(&path), &settings, measure);

    window.is_sized(1280, 1000);

    let tab = window.app().focused();
    let at = typed.text.floor_char_boundary(typed.at);

    window.says(Message::Wrap(typed.wraps));
    window.says(Message::Edit(
        tab,
        Action::Select {
            selection: Selection::at(at),
            follows: true,
        },
    ));

    let took = (0..KEYS)
        .map(|nth| {
            let letter = WORD[nth % WORD.len()];
            let event = KeyEvent {
                text: letter.to_string(),
                ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
            };
            let begun = Instant::now();

            window.types(&event);
            begun.elapsed()
        })
        .collect();

    assert_eq!(
        window.app().sheet().document.text().len(),
        typed.text.len() + KEYS
    );

    fs::remove_dir_all(&folder).unwrap();
    took
}

#[test]
#[ignore = "needs a GPU and measures: run with --release and --nocapture"]
fn how_long_a_key_takes() {
    const ROWS: usize = 400;
    const LONG: usize = 60 * 1024;

    let long = |piece: &str| piece.repeat(LONG / piece.len());
    let renderer = Renderer::open_to_draw().unwrap();

    let texts = [
        ("plain rows", "txt", numbered(ROWS, PROSE), 1000, true),
        ("a program", "rs", PROGRAM.repeat(ROWS), 1000, true),
        (
            "a program, unwrapped",
            "rs",
            PROGRAM.repeat(ROWS),
            1000,
            false,
        ),
        ("plain long line, wrapped", "txt", long(PROSE), 3000, true),
        (
            "plain long line, unwrapped",
            "txt",
            long(PROSE),
            30_000,
            false,
        ),
        (
            "data on one line, wrapped",
            "json",
            long(DATA),
            30_000,
            true,
        ),
        (
            "data on one line, unwrapped",
            "json",
            long(DATA),
            30_000,
            false,
        ),
        ("Arabic rows", "txt", numbered(ROWS, ARABIC), 1000, true),
        (
            "Arabic rows, unwrapped",
            "txt",
            numbered(ROWS, ARABIC),
            1000,
            false,
        ),
        ("Arabic long line, wrapped", "txt", long(ARABIC), 300, true),
        (
            "Arabic long line, unwrapped",
            "txt",
            long(ARABIC),
            30_000,
            false,
        ),
        (
            "mixed data on one line, unwrapped",
            "json",
            long(MIXED),
            30_000,
            false,
        ),
    ];

    for (name, ending, text, at, wraps) in texts {
        let typed = Typed {
            name,
            ending,
            text,
            at,
            wraps,
        };
        let mut took = took_for_each_key(&typed, &renderer);

        let first = took[0];

        took.sort_unstable();

        println!(
            "{:36} first {first:>10.1?}  median {:>10.1?}  slow {:>10.1?}",
            typed.name,
            took[took.len() / 2],
            took[took.len() * 9 / 10],
        );
    }
}

#[test]
#[ignore = "needs a GPU and measures: run with --release and --nocapture"]
fn how_long_a_large_text_takes() {
    const LARGE: usize = 190 * 1024 * 1024;
    const PRESSES: usize = 120;

    let renderer = Renderer::open_to_draw().unwrap();
    let folder = std::env::temp_dir().join("vde-editor-speed-large");
    let settings = Settings::default();

    fs::create_dir_all(&folder).unwrap();

    for (name, size) in [("small.rs", 64 * 1024), ("large.rs", LARGE)] {
        let path = folder.join(name);

        fs::write(&path, PROGRAM.repeat(size / PROGRAM.len())).unwrap();

        let begun = Instant::now();
        let app = opened(&path);
        let read_in = begun.elapsed();
        let measure = Offscreen::<Editor>::measure_of(&renderer, &settings);
        let begun = Instant::now();

        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(1280, 1000);
        window.pictured(&renderer).unwrap();

        let first_picture = begun.elapsed();
        let middle = size / PROGRAM.len() / 2 * PROGRAM.len() + 30;

        window.says(Message::Edit(
            window.app().focused(),
            Action::Select {
                selection: Selection::at(middle),
                follows: true,
            },
        ));

        let mut keys: Vec<Duration> = (0..PRESSES)
            .map(|_| {
                let event = KeyEvent {
                    text: "a".to_owned(),
                    ..KeyEvent::pressed(Key::Letter('a'), Modifiers::NONE)
                };
                let begun = Instant::now();

                window.types(&event);
                begun.elapsed()
            })
            .collect();

        window.points(Pointed::Moved { x: 640.0, y: 500.0 });

        let mut scrolls: Vec<Duration> = (0..PRESSES)
            .map(|_| {
                let begun = Instant::now();

                window.points(Pointed::Scrolled {
                    across: 0.0,
                    down: 45.0,
                    is_smooth: true,
                });
                begun.elapsed()
            })
            .collect();

        keys.sort_unstable();
        scrolls.sort_unstable();
        println!(
            "{name:10} read {read_in:>9.1?}  first picture {first_picture:>9.1?}  key {:>9.1?} slow {:>9.1?}  scroll {:>9.1?} slow {:>9.1?}",
            keys[PRESSES / 2],
            keys[PRESSES * 9 / 10],
            scrolls[PRESSES / 2],
            scrolls[PRESSES * 9 / 10],
        );
    }

    fs::remove_dir_all(&folder).unwrap();
}

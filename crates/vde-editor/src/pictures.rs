use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

use vde_picture::write_a_png;
use vde_toolkit::{
    Offscreen,
    config::Settings,
    document::{Action, Selection},
    render::Renderer,
    theme::Appearance,
};
use vde_words::Language;

use crate::app::{Editor, Message};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/editor");
const LETTER: &str = "Meet me at the jetty, العبارة تغادر في السابعة صباحًا.\n\
                      שלום וברוכים הבאים to the lake: bring 2 jackets.\n\
                      العبارة الأخيرة تغادر في السادسة مساءً، لا تتأخر عنها.\n\
                      फ़ेरी सुबह सात बजे चलती है, गर्म कपड़े लाइए।\n\
                      The family 👨‍👩‍👧‍👦 waves ✌🏽 from 🇵🇱 at 1️⃣ o'clock 👋🏿 ❤️‍🔥 done\n\
                      \tone tab\tand two, 湖の北岸は静かです。\n\
                      A long line that has to be wrapped somewhere: the first ferry crosses \
                      before the mist lifts, العبارة تغادر قبل أن يرتفع الضباب عن البحيرة في الصباح \
                      الباكر من كل يوم, and the last one back leaves at six in the evening.\n\
                      plain ASCII below stays as it was\n";
const PROGRAM: &str = "fn greeting(name: &str) -> String {\n    \
                       // مرحبا بكم في البحيرة\n    \
                       let arabic = \"أهلاً وسهلاً\";\n    \
                       let hebrew = \"שלום\"; // and 👨‍👩‍👧 waves ✌🏽\n    \
                       format!(\"{arabic}, {name}! {hebrew}\")\n}\n";
const NOTES: &str = "# The ferry, العبارة الأخيرة تغادر في السادسة\n\n\
                     العبارة الأخيرة تغادر في السادسة\n\n\
                     ## שלום וברוכים הבאים to the lake\n\n\
                     שלום וברוכים הבאים to the lake\n\n\
                     ### Plain letters beside them\n";

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    language: Language,
}

pub fn opened(path: &Path) -> Editor {
    let mut editor = Editor::opening(Vec::new());
    let mut desk = vde_toolkit::Desk::default();

    editor.remembered_at = None;
    editor.recent_at = None;
    editor.open(path.to_path_buf());

    while !editor.jobs.is_empty() {
        if let Some(message) = editor.jobs.remove(0).done(None) {
            editor.handle(message, &mut desk);
        }
    }

    editor
}

fn chosen(text: &str, from: &str, to: &str) -> Action {
    Action::Select {
        selection: Selection {
            anchor: text.find(from).unwrap(),
            head: text.find(to).unwrap(),
        },
        follows: true,
    }
}

fn drawn(look: &Look) {
    let folder = std::env::temp_dir().join(format!("vde-editor-pictures-{}", look.name));
    let (letter, program) = (folder.join("letter.txt"), folder.join("greeting.rs"));
    let (notes, long) = (folder.join("notes.md"), folder.join("long.json"));
    let data = "{\"name\": \"العبارة الأخيرة\", \"by\": \"👨‍👩‍👧\", \"at\": 7}, ".repeat(400);

    fs::create_dir_all(INTO).unwrap();
    fs::create_dir_all(&folder).unwrap();
    fs::write(&letter, LETTER).unwrap();
    fs::write(&program, PROGRAM).unwrap();
    fs::write(&notes, NOTES).unwrap();
    fs::write(&long, &data).unwrap();
    vde_words::settle(Some(look.language));

    let renderer = Renderer::open_to_draw().unwrap();
    let took_at = |name: &str,
                   path: &PathBuf,
                   (width, height): (u32, u32),
                   messages: &dyn Fn(&Editor) -> Vec<Message>| {
        let mut settings = Settings {
            appearance: look.appearance,
            ..Settings::default()
        };

        settings.text.size = look.text;

        let measure = Offscreen::<Editor>::measure_of(&renderer, &settings);
        let mut window = Offscreen::of(opened(path), &settings, measure);

        window.is_sized(width, height);

        for message in messages(window.app()) {
            window.says(message);
        }

        let pixels = window.pictured(&renderer).unwrap();
        let into = Path::new(INTO).join(format!("{}-{name}.png", look.name));

        write_a_png(&pixels, File::create(into).unwrap()).unwrap();
    };

    let took = |name: &str, path: &PathBuf, messages: &dyn Fn(&Editor) -> Vec<Message>| {
        took_at(name, path, (760, 520), messages);
    };

    took("1-text", &letter, &|editor| {
        let tab = editor.focused();

        vec![
            Message::Numbers(true),
            Message::Edit(tab, chosen(LETTER, "jetty", "تغادر في السابعة")),
        ]
    });
    took("2-program", &program, &|editor| {
        let tab = editor.focused();

        vec![
            Message::Numbers(true),
            Message::Edit(tab, chosen(PROGRAM, "وسهلاً", "שלום")),
        ]
    });
    took("3-found", &letter, &|_| {
        vec![Message::Find, Message::Seek("العبارة".to_owned())]
    });
    took("4-unwrapped", &letter, &|editor| {
        let tab = editor.focused();

        vec![
            Message::Wrap(false),
            Message::Edit(tab, chosen(LETTER, "العبارة الأخيرة", "الأخيرة")),
        ]
    });
    took("6-headings", &notes, &|_| vec![Message::Numbers(true)]);
    took("7-long", &long, &|editor| {
        let tab = editor.focused();
        let middle = data.floor_char_boundary(data.len() * 3 / 4);
        let head = middle + data[middle..].find("at").unwrap();

        vec![
            Message::Wrap(false),
            Message::Edit(
                tab,
                Action::Select {
                    selection: Selection::at(head),
                    follows: true,
                },
            ),
        ]
    });
    took("5-zoomed", &letter, &|_| vec![Message::Zoom(8)]);
    took_at("8-narrow-found", &letter, (440, 400), &|_| {
        vec![Message::Find, Message::Seek("the".to_owned())]
    });

    fs::remove_dir_all(&folder).unwrap();
}

#[test]
#[ignore = "needs a GPU"]
fn every_script_is_drawn_to_look_at_while_it_is_dark() {
    drawn(&Look {
        name: "dark",
        appearance: Appearance::Dark,
        text: 1.0,
        language: Language::English,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_script_is_drawn_to_look_at_while_it_is_light() {
    drawn(&Look {
        name: "light",
        appearance: Appearance::Light,
        text: 1.0,
        language: Language::English,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_script_is_drawn_to_look_at_while_its_text_is_large() {
    drawn(&Look {
        name: "large",
        appearance: Appearance::Dark,
        text: 1.5,
        language: Language::English,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_script_is_drawn_to_look_at_while_it_runs_from_right_to_left() {
    drawn(&Look {
        name: "right-to-left",
        appearance: Appearance::Dark,
        text: 1.0,
        language: Language::Arabic,
    });
}

#[test]
fn editor_window_passes_the_window_check() {
    let folder =
        std::env::temp_dir().join(format!("vde-editor-window-check-{}", std::process::id()));
    let path = folder.join("letter.txt");

    fs::create_dir_all(&folder).unwrap();
    fs::write(&path, LETTER).unwrap();

    let mut window = Offscreen::of(
        opened(&path),
        &Settings::default(),
        vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
    );

    let exceptions = [
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::FocusInCircles,
            words: "letter.txt",
            reason: "full-window code editor consumes Tab for indentation",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::Unreached,
            words: "Line 1, column 1",
            reason: "status bar button reached via Ctrl+G while editor consumes Tab",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::Unreached,
            words: "Language",
            reason: "status bar button behind full-window editor that consumes Tab",
        },
    ];

    window.is_sized(960, 640);
    window.check_with(&exceptions).assert_clean();

    let _ = fs::remove_dir_all(&folder);
}

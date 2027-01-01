use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process,
    sync::Arc,
    thread,
    time::Duration,
};

use vde_core::Size;
use vde_picture::write_a_png;
use vde_toolkit::{
    App, Offscreen,
    config::{Arranged, Settings},
    render::Renderer,
    theme::Appearance,
    widgets::Icon,
};
use vde_work::{Choosing, Clash, Orders, Sort, Way, Work};

use crate::{
    doing::Deed,
    files::{Files, Message},
    places::{Place, Places},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");
const ROUNDS: usize = 12;
const A_MOMENT: Duration = Duration::from_millis(60);

fn places() -> Places {
    let place = |name: &str, sign| Place {
        key: "",
        path: PathBuf::from("/usr").join(name),
        name: name.to_owned(),
        icon: "folder",
        sign,
    };

    Places {
        own: vec![
            place("Home", Icon::House),
            place("Documents", Icon::File),
            place("Downloads", Icon::Fetch),
            place("Trash", Icon::Trash),
        ],
        favourites: vec![place("Development", Icon::Folder)],
    }
}

fn draw(
    renderer: &Renderer,
    settings: &Settings,
    files: Files,
    typed: Option<&str>,
    (size, called): (Size, &str),
) {
    let measure = Offscreen::<Files>::measure_of(renderer, settings);

    let mut window = Offscreen::of(files, settings, measure);

    window.is_sized(size.width.unsigned_abs(), size.height.unsigned_abs());
    window.says(Message::Begun(Orders::default()));
    window.says(Message::Placed(Arc::new(places())));

    if let Some(typed) = typed {
        window.says(Message::Typed(typed.to_owned()));
    }

    for _ in 0..ROUNDS {
        thread::sleep(A_MOMENT);
        window.hears_what_is_posted();
        window.pictured(renderer).unwrap();
    }

    let path = Path::new(INTO).join(format!("{called}.png"));
    let pixels = window.pictured(renderer).unwrap();

    write_a_png(&pixels, File::create(path).unwrap()).unwrap();
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_window_and_the_dialog_are_drawn() {
    const NARROW: Size = Size {
        width: 560,
        height: 420,
    };

    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.files.arranged = Arranged::List;
        settings.text.size = text;

        let asked = || Choosing {
            title: "Open a picture".to_owned(),
            folder: Some(PathBuf::from("/usr/share")),
            sorts: vec![Sort {
                name: "All files".to_owned(),
                rules: Vec::new(),
            }],
            ..Choosing::default()
        };
        let folder = || Files::new(PathBuf::from("/usr/share"));
        let dialog = || Files::choosing(asked());

        for (name, files, typed) in [
            ("window", folder(), None),
            ("window-typed", folder(), Some("/usr/share/fo")),
            ("dialog", dialog(), None),
            ("dialog-typed", dialog(), Some("/usr/l")),
        ] {
            let size = files.size();

            draw(
                &renderer,
                &settings,
                files,
                typed,
                (size, &format!("{look}-files-{name}")),
            );
        }

        draw(
            &renderer,
            &settings,
            folder(),
            None,
            (NARROW, &format!("{look}-files-narrow")),
        );

        settings.files.arranged = Arranged::Grid;
        draw(
            &renderer,
            &settings,
            folder(),
            None,
            (folder().size(), &format!("{look}-files-icons")),
        );
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn what_is_asked_about_files_is_drawn() {
    let renderer = Renderer::open_to_draw().unwrap();
    let scratch = env::temp_dir().join(format!("vde-files-asked-{}", process::id()));
    let (here, there) = (scratch.join("Rowing club"), scratch.join("Harbour"));
    let names = [
        "Boat trip, uncut.mp4",
        "Old pictures of the harbour from before the storm and after it.zip",
        "Ferry timetable 2025.pdf",
        "Budget 2027.ods",
    ];

    fs::create_dir_all(INTO).unwrap();

    for folder in [&here, &there] {
        fs::create_dir_all(folder).unwrap();

        for (length, name) in (1..).zip(names) {
            fs::write(folder.join(name), vec![b'x'; length * 84_000]).unwrap();
        }
    }

    let all = |folder: &Path, many: usize| -> Vec<PathBuf> {
        names
            .iter()
            .take(many)
            .map(|name| folder.join(name))
            .collect()
    };
    let bring = |many: usize| {
        Message::Do(Deed::Start(Work::Bring {
            paths: all(&here, many),
            into: there.clone(),
            way: Way::Copy,
            clash: Clash::KeepBoth,
        }))
    };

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

        for (name, says) in [
            (
                "delete",
                Message::Do(Deed::DeleteAfterAsking(all(&here, 3))),
            ),
            ("exists", bring(1)),
            ("several-exist", bring(4)),
            ("properties", Message::Do(Deed::TellAbout(all(&here, 1)))),
        ] {
            let measure = Offscreen::<Files>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(Files::new(here.clone()), &settings, measure);

            window.is_sized(900, 760);
            window.stands_its_dialogs_apart();
            window.says(Message::Begun(Orders::default()));
            window.says(Message::Placed(Arc::new(places())));

            for _ in 0..ROUNDS {
                thread::sleep(A_MOMENT);
                window.hears_what_is_posted();
            }

            window.says(says);

            for _ in 0..ROUNDS {
                thread::sleep(A_MOMENT);
                window.hears_what_is_posted();
            }

            window.turns_to_its_dialog();

            for _ in 0..ROUNDS {
                thread::sleep(A_MOMENT);
                window.hears_what_is_posted();
                window.pictured(&renderer).unwrap();
            }

            let path = Path::new(INTO).join(format!("{look}-asked-{name}.png"));
            let pixels = window.pictured(&renderer).unwrap();

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }

    fs::remove_dir_all(&scratch).unwrap();
}

use std::{
    fs,
    fs::File,
    path::Path,
    time::{Duration, Instant, SystemTime},
};

use jiff::ZonedDateTime;
use vde_core::{Edge, Picture, Pixels};
use vde_picture::write_a_png;
use vde_programs::{Action, Dress, Entry, Shelf};
use vde_search::{Learned, OwnFile};
use vde_status::Leaving;
use vde_toolkit::{
    Crew, Offscreen,
    config::{Settings, StartPage, StartPart, StartPlace},
    render::Renderer,
    theme::Appearance,
};

use crate::{
    Message, Panel,
    faces::{Found, Known},
    scenes, start,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/scenes");
const SIDES: [u32; 4] = [20, 32, 48, 64];
const PINNED: [&str; 10] = [
    "files", "heron", "terminal", "editor", "mail", "tidepool", "parley", "settings", "ledger",
    "darkroom",
];
const APPS: [(&str, &str, &str); 40] = [
    ("files", "Files", "vde-files"),
    ("heron", "Heron", "internet-web-browser"),
    ("terminal", "Terminal", "vde-terminal"),
    ("editor", "Text Editor", "vde-editor"),
    ("mail", "Mailbox", "internet-mail"),
    ("tidepool", "Tidepool", "lollypop"),
    ("parley", "Parley", "element"),
    ("settings", "Settings", "vde-settings"),
    ("ledger", "Ledger", "libreoffice-calc"),
    ("darkroom", "Darkroom", "darktable"),
    ("anki", "Anki", "anki"),
    ("ardour", "Ardour", "ardour"),
    ("archive", "Archives", "vde-archive"),
    ("audacity", "Audacity", "audacity"),
    ("blender", "Blender", "blender"),
    ("calculator", "Calculator", "accessories-calculator"),
    ("calendar", "Calendar", "office-calendar"),
    ("calibre", "Calibre", "calibre-gui"),
    ("camera", "Camera", "camera"),
    ("chess", "Chess", "gnome-chess"),
    ("clipwright", "Clipwright", "kdenlive"),
    ("disks", "Disks", "gnome-disks"),
    ("fetch", "Downloads", "vde-fetch"),
    ("driftsync", "Driftsync", "syncthing"),
    ("ftp", "FileZilla", "filezilla"),
    ("freecad", "FreeCAD", "freecad"),
    ("gimp", "GIMP", "gimp"),
    ("godot", "Godot", "godot"),
    ("inkscape", "Inkscape", "inkscape"),
    ("keepass", "KeePassXC", "keepassxc"),
    ("krita", "Krita", "krita"),
    ("lutris", "Lutris", "lutris"),
    ("maps", "Maps", "gnome-maps"),
    ("musescore", "MuseScore", "musescore"),
    ("notes", "Заметки о путешествиях", "accessories-notes"),
    ("obs", "OBS Studio", "obs"),
    ("okular", "Okular", "okular"),
    ("steam", "Steam", "steam"),
    ("vlc", "VLC", "vlc"),
    ("pro", "Ledger Professional Edition", "libreoffice-calc"),
];
const FILES: [Opened; 7] = [
    (
        "Programme draft 4.odt",
        "Documents",
        "x-office-document",
        (0, 14, 20),
    ),
    (
        "Poster final.png",
        "Posters",
        "image-x-generic",
        (0, 14, 20),
    ),
    (
        "Budget 2027.ods",
        "Documents",
        "x-office-spreadsheet",
        (0, 9, 36),
    ),
    ("Site map.pdf", "Downloads", "application-pdf", (1, 21, 7)),
    (
        "Opening speech.odt",
        "Documents",
        "x-office-document",
        (1, 21, 7),
    ),
    (
        "Poster draft 2.png",
        "Posters",
        "image-x-generic",
        (1, 18, 41),
    ),
    (
        "Festival jingle.flac",
        "Music",
        "audio-x-generic",
        (14, 9, 0),
    ),
];

type Opened = (&'static str, &'static str, &'static str, (i64, i8, i8));
type Done = Box<dyn FnMut(&mut Offscreen<Panel>) -> Duration>;

struct Look {
    name: &'static str,
    appearance: Appearance,
    scale: f32,
    edge: Edge,
    text: f64,
}

fn dress() -> Dress {
    Dress {
        theme: Some("Papirus-Dark".to_owned()),
        ..Dress::default()
    }
}

fn drawn(shelf: &mut Shelf, icon: &str) -> Option<Picture> {
    shelf.icons(&dress()).drawn_for(None, icon, &SIDES)
}

fn apps(shelf: &mut Shelf) -> Vec<Known> {
    let mut all = APPS;

    all.sort_by_key(|(_, name, _)| name.to_lowercase());

    all.map(|(id, name, icon)| Known {
        entry: Some(Entry {
            id: id.to_owned(),
            about: if id == "files" {
                "Browse folders and drives".to_owned()
            } else {
                String::new()
            },
            actions: if matches!(id, "files" | "heron") {
                ["New window", "Trash"]
                    .map(|name| Action {
                        name: name.to_owned(),
                        command: id.to_owned(),
                    })
                    .into()
            } else {
                Vec::new()
            },
            ..Entry::of_a_command(name.to_owned(), id.to_owned())
        }),
        picture: drawn(shelf, icon),
    })
    .into()
}

fn lately(shelf: &mut Shelf) -> Vec<start::Lately> {
    let now = ZonedDateTime::now();

    FILES
        .map(|(name, place, icon, (days, hour, minute))| start::Lately {
            file: OwnFile {
                name: name.to_owned(),
                place: place.to_owned(),
                path: format!("/home/alex/{place}/{name}").into(),
            },
            when: SystemTime::UNIX_EPOCH
                + Duration::from_secs(
                    (now.date() - jiff::Span::new().days(days))
                        .at(hour, minute, 0, 0)
                        .to_zoned_datetime(now.time_zone().clone())
                        .unwrap()
                        .timestamp()
                        .as_second()
                        .unsigned_abs(),
                ),
            picture: drawn(shelf, icon),
        })
        .into()
}

fn keep(name: &str, pixels: &Pixels) {
    let path = Path::new(INTO).join(format!("start-{name}.png"));

    write_a_png(pixels, File::create(path).unwrap()).unwrap();
}

fn a_menu(renderer: &Renderer, settings: &Settings, look: &Look) -> Offscreen<Panel> {
    const LENGTH: u32 = 1700;
    const HIGH: u32 = 1000;

    let measure = Offscreen::<Panel>::measure_at(renderer, settings, look.scale);
    let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);

    let mut shelf = Shelf::default();
    let mut bar = Offscreen::of(panel, settings, measure);
    let thick = settings.panel.thick() + if settings.panel.floats { 20 } else { 0 };

    if matches!(look.edge, Edge::Left | Edge::Right) {
        bar.is_sized(thick, HIGH);
    } else {
        bar.is_sized(LENGTH, thick);
    }

    bar.raises_what_opens();
    bar.app_mut().now = "2027-01-02T14:32[UTC]".parse().unwrap();
    bar.app_mut().faces = Some(scenes::faces());

    for news in scenes::news() {
        bar.says(Message::Heard(news));
    }

    bar.says(Message::Open(scenes::opened(
        scenes::usual_windows(false),
        true,
    )));
    bar.says(Message::Found(Found::All(apps(&mut shelf))));
    bar.raises(start::NAME);
    bar.waits(Duration::from_millis(100));
    bar.says(Message::Start(start::Asked::Lately(
        lately(&mut shelf),
        StartPlace::ALL
            .into_iter()
            .map(|kind| start::Place {
                kind,
                path: "/".into(),
            })
            .collect(),
    )));
    bar.says(Message::Start(start::Asked::Learned(Learned::Ends(vec![
        Leaving::Sleep,
        Leaving::Restart,
        Leaving::TurnOff,
    ]))));
    bar
}

fn files_called(
    pictures: &start::FilePictures,
    settings: &Settings,
    names: &[(&str, &str)],
) -> Message {
    let files: Vec<OwnFile> = names
        .iter()
        .map(|(name, place)| OwnFile {
            name: (*name).to_owned(),
            place: (*place).to_owned(),
            path: format!("/home/alex/{place}/{name}").into(),
        })
        .collect();

    pictures.look_for(&files, settings);
    Message::Start(start::Asked::Learned(Learned::Files(files)))
}

#[test]
#[ignore = "draws the start menu in its states, to be held beside its drawing"]
fn the_start_menu_is_drawn_as_it_was_designed() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let look = |name, appearance, scale, edge, text| Look {
        name,
        appearance,
        scale,
        edge,
        text,
    };

    for look in [
        look("dark", Appearance::Dark, 1.5, Edge::Bottom, 1.0),
        look("light", Appearance::Light, 1.5, Edge::Bottom, 1.0),
        look("one", Appearance::Dark, 1.0, Edge::Bottom, 1.0),
        look("day", Appearance::Light, 1.0, Edge::Bottom, 1.0),
        look("quarter", Appearance::Light, 1.25, Edge::Bottom, 1.0),
        look("two", Appearance::Dark, 2.0, Edge::Bottom, 1.0),
        look("letters", Appearance::Dark, 1.0, Edge::Bottom, 1.5),
        look("top", Appearance::Dark, 1.0, Edge::Top, 1.0),
        look("left", Appearance::Dark, 1.0, Edge::Left, 1.0),
        look("right", Appearance::Dark, 1.0, Edge::Right, 1.0),
    ] {
        for scene in [
            "rest", "floats", "all", "recent", "small", "full", "sought", "sum", "nothing",
            "question", "menu",
        ] {
            if !matches!(look.name, "dark" | "light" | "one")
                && !matches!(scene, "rest" | "floats" | "sought")
            {
                continue;
            }

            let mut settings = Settings {
                appearance: look.appearance,
                ..Settings::default()
            };

            settings.text.size = look.text;
            settings.panel.edge = look.edge;
            settings.panel.floats = scene == "floats";
            settings.start.has_a_sidebar = scene != "small";
            settings.start.pinned = PINNED.map(str::to_owned).into();
            settings.panel.pinned = PINNED[..7].iter().map(|id| (*id).to_owned()).collect();

            if scene == "small" {
                settings.start.parts = vec![StartPart::Pinned];
                settings.start.pages = vec![StartPage::Pinned, StartPage::All];
                settings.start.buttons = Vec::new();
            }

            if scene == "full" {
                settings
                    .start
                    .pinned
                    .extend(["krita", "blender", "steam", "pro", "notes"].map(str::to_owned));
            }

            let mut bar = a_menu(&renderer, &settings, &look);

            let typed = |text: &str| Message::Start(start::Asked::Typed(text.to_owned()));
            let shown = |page| Message::Start(start::Asked::Shown(page));

            match scene {
                "all" => bar.says(shown(StartPage::All)),
                "recent" => bar.says(shown(StartPage::Recent)),
                "sum" => bar.says(typed("12 % of 9324")),
                "nothing" => bar.says(typed("zzeppl")),

                "sought" => {
                    bar.says(typed("fi"));

                    let pictures = bar.app().start.pictures.clone();

                    bar.says(files_called(
                        &pictures,
                        &settings,
                        &[
                            ("Field notes", "Documents"),
                            ("Film of the whole day, uncut.mkv", "Videos"),
                            ("Fire safety.pdf", "Downloads"),
                            ("First aid on the jetty.odt", "Documents"),
                        ],
                    ));
                }

                "question" => bar.says(Message::Start(start::Asked::End(Some(
                    vde_search::Ending::LogOut,
                )))),

                _ => {}
            }

            bar.waits(Duration::from_secs(1));

            if scene == "menu" {
                let menu = bar.app().start.menu_called("heron", &settings).unwrap();

                bar.offers(menu);
                bar.waits(Duration::from_secs(1));
            }

            if let Some(raised) = bar.pictured_raised(&renderer).unwrap() {
                keep(&format!("{scene}-{}", look.name), &raised);
            }

            keep(
                &format!("{scene}-bar-{}", look.name),
                &bar.pictured(&renderer).unwrap(),
            );
        }
    }
}

fn many_apps(count: usize) -> Vec<Known> {
    const ICONS: [&str; 8] = [
        "vde-files",
        "internet-web-browser",
        "vde-terminal",
        "internet-mail",
        "krita",
        "blender",
        "steam",
        "vlc",
    ];

    let dress = Dress {
        theme: Some("Papirus-Dark".to_owned()),
        ..Dress::default()
    };
    let mut shelf = Shelf::default();

    (0..count)
        .map(|at| {
            let letter = char::from(b'A' + (at * 26 / count) as u8);
            let id = format!("app{at}");

            Known {
                entry: Some(Entry {
                    id: id.clone(),
                    ..Entry::of_a_command(format!("{letter}pp number {at}"), id)
                }),
                picture: shelf
                    .icons(&dress)
                    .drawn_for(None, ICONS[at % ICONS.len()], &SIDES),
            }
        })
        .collect()
}

#[test]
#[ignore = "tells how long the start menu takes to open, scroll and search"]
fn the_start_menu_opens_scrolls_and_searches_in_this_time() {
    const TIMES: usize = 60;

    let renderer = Renderer::open_to_draw().unwrap();
    let mut settings = Settings::default();

    settings.start.pinned = (0..15).map(|at| format!("app{}", at * 7)).collect();

    let measure = Offscreen::<Panel>::measure_at(&renderer, &settings, 1.25);
    let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);

    let mut bar = Offscreen::of(panel, &settings, measure);

    bar.is_sized(2048, 44);
    bar.raises_what_opens();
    bar.says(Message::Found(Found::All(many_apps(180))));

    let mut told = |name: &str, mut done: Done| {
        let mut all: Vec<Duration> = (0..TIMES).map(|_| done(&mut bar)).collect();

        all.sort();
        println!(
            "{name}: median {:?}, slowest tenth {:?}",
            all[TIMES / 2],
            all[TIMES * 9 / 10]
        );
    };

    let opened = |bar: &mut Offscreen<Panel>, renderer: Option<&Renderer>| {
        let since = Instant::now();

        bar.raises(start::NAME);

        if let Some(renderer) = renderer {
            bar.pictured_raised(renderer).unwrap();
        }

        let taken = since.elapsed();

        bar.raises(start::NAME);
        taken
    };

    told("laid out", Box::new(move |bar| opened(bar, None)));

    let drawing = Renderer::open_to_draw().unwrap();

    told(
        "laid out and drawn",
        Box::new(move |bar| opened(bar, Some(&drawing))),
    );
    told(
        "all apps",
        Box::new(|bar| {
            bar.raises(start::NAME);

            let since = Instant::now();

            bar.says(Message::Start(start::Asked::Shown(StartPage::All)));

            let taken = since.elapsed();

            bar.raises(start::NAME);
            taken
        }),
    );
    told(
        "a letter typed",
        Box::new(|bar| {
            bar.raises(start::NAME);

            let since = Instant::now();

            bar.says(Message::Start(start::Asked::Typed("a".to_owned())));

            let taken = since.elapsed();

            bar.raises(start::NAME);
            taken
        }),
    );
}

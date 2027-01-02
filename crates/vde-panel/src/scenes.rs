use std::{
    fs::{self, File},
    path::Path,
    time::Duration,
};

use vde_core::{Edge, Pixels, Rect, Size};
use vde_picture::write_a_png;
use vde_programs::{Dress, Entry, Shelf as Icons};
use vde_status::{
    Battery, Device, Emblem, Link, Missed, Network, Ongoing, Playing, Power, Radios, Sound,
};
use vde_toolkit::{
    Crew, Offscreen,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Desks, Open, OpenWindow, Pointed, PointerButton},
    widgets::Rect as Place,
};

use crate::{
    Message, Panel,
    faces::{Drawing, Faces, Known, Memory},
    hidden, missed, ongoing, previews,
    status::News,
};

pub const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/scenes");
const SIDES: [u32; 10] = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64];
const A_LONG_TITLE: &str = "Norðurljós: Landkort og veðurathuganir";
const USUAL: [(&str, usize); 7] = [
    ("files", 1),
    ("heron", 2),
    ("terminal", 0),
    ("editor", 0),
    ("mail", 0),
    ("tidepool", 1),
    ("settings", 0),
];
const MANY: [&str; 20] = [
    "files",
    "heron",
    "terminal",
    "editor",
    "mail",
    "tidepool",
    "fetch",
    "settings",
    "parley",
    "ledger",
    "writer",
    "darkroom",
    "clipwright",
    "krita",
    "blender",
    "steam",
    "obs",
    "vlc",
    "godot",
    "tasks",
];
const PROGRAMS: [(&str, &str, &str); 23] = [
    ("files", "Files", "vde-files"),
    ("heron", "Heron", "internet-web-browser"),
    ("terminal", "Terminal", "vde-terminal"),
    ("editor", "Text Editor", "vde-editor"),
    ("mail", "Mailbox", "internet-mail"),
    ("tidepool", "Tidepool", "lollypop"),
    ("settings", "Settings", "vde-settings"),
    ("fetch", "Downloads", "vde-fetch"),
    ("parley", "Parley", "element"),
    ("ledger", "Ledger", "libreoffice-calc"),
    ("writer", "Writer", "libreoffice-writer"),
    ("darkroom", "Darkroom", "darktable"),
    ("clipwright", "Clipwright", "kdenlive"),
    ("krita", "Krita", "krita"),
    ("blender", "Blender", "blender"),
    ("steam", "Steam", "steam"),
    ("obs", "OBS Studio", "obs"),
    ("vlc", "VLC", "vlc"),
    ("godot", "Godot", "godot"),
    ("tasks", "Task Manager", "vde-tasks"),
    ("driftsync", "Driftsync", "syncthing"),
    ("keepass", "KeePassXC", "keepassxc"),
    ("kart", "Keeper of the Skerry", "supertuxkart"),
];

pub struct Scene<'a> {
    pub renderer: &'a Renderer,
    pub settings: Settings,
    pub scale: f32,
    pub length: u32,
}

impl Scene<'_> {
    pub fn bar(&self, windows: Vec<OpenWindow>, has_desks: bool) -> Offscreen<Panel> {
        let settings = &self.settings;
        let measure = Offscreen::<Panel>::measure_at(self.renderer, settings, self.scale);
        let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);

        let mut bar = Offscreen::of(panel, settings, measure);
        let floats = if settings.panel.floats { 20 } else { 0 };
        let thick = settings.panel.thick() + floats;

        if matches!(settings.panel.edge, Edge::Left | Edge::Right) {
            bar.is_sized(thick, self.length);
        } else {
            bar.is_sized(self.length, thick);
        }

        bar.raises_what_opens();
        bar.app_mut().now = "2027-01-02T14:32[UTC]".parse().unwrap();
        bar.app_mut().faces = Some(faces());
        bar.app_mut().shelf.learn(vec![
            emblem("driftsync", "Driftsync", "Up to date"),
            emblem("keepass", "KeePassXC", "Locked"),
            emblem("parley", "Parley", "3 new"),
        ]);

        for news in news() {
            bar.says(Message::Heard(news));
        }

        bar.says(Message::Open(opened(windows, has_desks)));
        bar
    }

    fn copies(bar: &mut Offscreen<Panel>) {
        bar.app_mut().at_work.goes_on_as(&[
            0.0, 0.01, 0.03, 0.06, 0.11, 0.16, 0.21, 0.27, 0.33, 0.39, 0.44, 0.48, 0.51, 0.54,
            0.58, 0.61,
        ]);
        bar.says(Message::Ongoing(ongoing::Asked::Told(vec![Ongoing {
            number: 1,
            program: "files".to_owned(),
            what: "Copying to Skagerrak".to_owned(),
            about: "4.1 of 6.6 GB · 30 s left".to_owned(),
            share: Some(0.62),
            can_be_stopped: true,
            ..Ongoing::default()
        }])));
    }

    fn misses(bar: &mut Offscreen<Panel>, count: usize) {
        bar.says(Message::Missed(missed::Asked::Heard(Some(Missed {
            count,
            notices: Vec::new(),
            quiet_suppressed_until: 0,
        }))));
    }

    fn plays(bar: &mut Offscreen<Panel>) {
        bar.says(Message::Playing(vec![Playing {
            player: "tidepool".to_owned(),
            program: "Tidepool".to_owned(),
            title: "Long way to the light".to_owned(),
            icon: Some("tidepool".to_owned()),
            is_playing: true,
            has_a_next: true,
            has_a_previous: true,
            ..Playing::default()
        }]));
    }

    pub fn takes(&self, name: &str, bar: &mut Offscreen<Panel>) {
        bar.waits(Duration::from_secs(2));

        let look = if self.settings.appearance == Appearance::Light {
            "light"
        } else {
            "dark"
        };
        let of_the_bar = bar.pictured(self.renderer).unwrap();

        keep(&format!("{name}-{look}"), &of_the_bar);

        if let Some(raised) = bar.pictured_raised(self.renderer).unwrap() {
            keep(&format!("{name}-leaf-{look}"), &raised);
        }
    }
}

fn keep(name: &str, pixels: &Pixels) {
    let path = Path::new(INTO).join(format!("{name}.png"));

    write_a_png(pixels, File::create(path).unwrap()).unwrap();
}

pub fn faces() -> Faces {
    let dress = Dress {
        theme: Some("Papirus-Dark".to_owned()),
        ..Dress::default()
    };
    let mut shelf = Icons::default();
    let mut faces = Faces::found_by(dress.clone(), Memory::default(), |_| true);

    for (id, name, icon) in PROGRAMS {
        let picture = shelf.icons(&dress).drawn_for(None, icon, &SIDES);

        faces.learn(
            id.to_owned(),
            Known {
                entry: Some(Entry {
                    id: id.to_owned(),
                    ..Entry::of_a_command(name.to_owned(), id.to_owned())
                }),
                picture: picture.clone(),
            },
        );
        faces.learn_a_drawing(
            Drawing {
                name: id.to_owned(),
                folder: None,
            },
            picture,
        );
    }

    faces
}

fn emblem(id: &str, called: &str, says: &str) -> Emblem {
    Emblem {
        key: id.to_owned(),
        id: id.to_owned(),
        name: called.to_owned(),
        called: called.to_owned(),
        says: says.to_owned(),
        icon: Some(id.to_owned()),
        ..Emblem::default()
    }
}

pub fn news() -> [News; 3] {
    [
        News::Sound(Some(Sound {
            outputs: vec![Device {
                name: "Speakers".to_owned(),
                share: 0.8,
                is_chosen: true,
                ..Device::default()
            }],
            ..Sound::default()
        })),
        News::Network(Some(Network {
            link: Link::Wireless { strength: 90 },
            name: "Cabin".to_owned(),
            reaches_the_internet: true,
            radios: Radios::default(),
        })),
        News::Battery(Some(Battery {
            share: 0.6,
            power: Power::Drains,
            lasts: None,
        })),
    ]
}

fn window(number: usize, program: &str, title: &str, desk: u32, lies: [i32; 4]) -> OpenWindow {
    let number = number.to_string();
    let mut window = OpenWindow::without_a_desktop(&number, program, title).unwrap();
    let [x, y, wide, tall] = lies;

    window.desk = Some(desk);
    window.size = Size {
        width: 1470,
        height: 990,
    };
    window.lies = Some(Rect::new(x, y, wide, tall));
    window
}

pub fn usual_windows(has_many: bool) -> Vec<OpenWindow> {
    let mut all = vec![
        window(1, "files", "Harbour festival", 1, [90, 140, 470, 560]),
        window(
            2,
            "heron",
            "Tide tables – Northport Harbour",
            1,
            [380, 280, 480, 600],
        ),
        window(
            3,
            "heron",
            "How to prune an old pear tree",
            2,
            [60, 100, 380, 720],
        ),
        window(
            4,
            "tidepool",
            "Long way to the light",
            2,
            [490, 190, 430, 590],
        ),
    ];

    if has_many {
        all.push(window(
            5,
            "heron",
            "Ferry times for spring 2027 – Ferry office",
            2,
            [60, 100, 380, 720],
        ));
    }

    all[1].is_active = true;
    all
}

fn very_many_windows() -> Vec<OpenWindow> {
    let mut all = Vec::new();

    for (at, program) in MANY.into_iter().enumerate() {
        let count = if at % 4 == 0 { 1 } else { at % 3 + 1 };

        for nth in 0..count {
            let mut window = window(at * 10 + nth, program, A_LONG_TITLE, 1, [90, 140, 470, 560]);

            window.is_active = at == 1 && nth == 0;
            window.asks_to_be_seen = at == 8;
            window.is_minimized = at == 11;
            all.push(window);
        }
    }

    all
}

pub fn opened(windows: Vec<OpenWindow>, has_desks: bool) -> Open {
    let mut desks = Desks::default();

    desks.count = if has_desks { 3 } else { 1 };
    desks.shown = 1;

    Open {
        windows,
        desks: vec![desks],
        ..Open::default()
    }
}

pub fn settings_of(appearance: Appearance) -> Settings {
    let mut settings = Settings {
        appearance,
        ..Settings::default()
    };

    settings.panel.floats = false;
    settings.panel.pinned = USUAL.map(|(program, _)| program.to_owned()).into();
    settings.panel.put_away = ["driftsync", "keepass", "parley", "vde:clipboard"]
        .map(str::to_owned)
        .into();
    settings
}

fn middle_of(at: Place) -> (f64, f64) {
    (
        f64::from(at.x + at.width / 2.0),
        f64::from(at.y + at.height / 2.0),
    )
}

pub fn points_at(bar: &mut Offscreen<Panel>, told: &str) {
    let (x, y) = middle_of(bar.lies_at(told).unwrap_or_else(|| panic!("no {told}")));

    bar.points(Pointed::Moved { x, y });
    bar.points(Pointed::Moved { x, y });
}

pub fn presses(bar: &mut Offscreen<Panel>, button: PointerButton) {
    bar.points(Pointed::Pressed { button, at: 0 });
    bar.points(Pointed::Released { button });
}

#[test]
#[ignore = "draws the taskbar at each scale, for its room to be measured"]
fn the_taskbar_is_drawn_at_each_scale_to_be_measured() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, scale, text, edge) in [
        ("at-100", 1.0, 1.0, Edge::Bottom),
        ("at-125", 1.25, 1.0, Edge::Bottom),
        ("at-150", 1.5, 1.0, Edge::Bottom),
        ("at-200", 2.0, 1.0, Edge::Bottom),
        ("large-text", 1.0, 1.5, Edge::Bottom),
        ("upright-100", 1.0, 1.0, Edge::Left),
        ("upright-150", 1.5, 1.0, Edge::Left),
        ("upright-large-text", 1.0, 1.5, Edge::Left),
    ] {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let mut settings = settings_of(appearance);

            settings.text.size = text;
            settings.panel.edge = edge;

            let scene = Scene {
                renderer: &renderer,
                settings,
                scale: scale * text as f32,
                length: 1600,
            };
            let mut bar = scene.bar(usual_windows(false), true);

            Scene::copies(&mut bar);
            Scene::misses(&mut bar, 3);
            scene.takes(name, &mut bar);
        }
    }
}

#[test]
#[ignore = "draws the taskbar with what its drawing has on it, to be held beside it"]
fn the_taskbar_is_drawn_as_it_was_designed() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for appearance in [Appearance::Dark, Appearance::Light] {
        let scene = |change: &dyn Fn(&mut Settings)| {
            let mut settings = settings_of(appearance);

            change(&mut settings);

            Scene {
                renderer: &renderer,
                settings,
                scale: 2.0,
                length: 1600,
            }
        };

        for (name, thickness) in [("medium", 44), ("slim", 36), ("large", 60)] {
            let scene = scene(&|settings| settings.panel.thickness = thickness);
            let mut bar = scene.bar(usual_windows(false), true);

            Scene::copies(&mut bar);
            Scene::misses(&mut bar, 3);
            scene.takes(name, &mut bar);
        }

        let floating = scene(&|settings| settings.panel.floats = true);
        let mut bar = floating.bar(usual_windows(false), true);

        Scene::copies(&mut bar);
        Scene::misses(&mut bar, 3);
        Scene::plays(&mut bar);
        floating.takes("floating", &mut bar);

        let full = scene(&|settings| {
            settings.panel.pinned = MANY.map(str::to_owned).into();
        });
        let mut bar = full.bar(very_many_windows(), true);

        bar.app_mut().tallies = [("mail", 120, false), ("parley", 12, true)]
            .map(|(program, count, is_urgent)| {
                let tally = vde_status::Tally {
                    count: Some(count),
                    is_urgent,
                    ..vde_status::Tally::default()
                };

                (program.to_owned(), tally)
            })
            .into();
        Scene::copies(&mut bar);
        Scene::misses(&mut bar, 120);
        full.takes("full", &mut bar);

        let empty = scene(&|_| {});
        let mut bar = empty.bar(Vec::new(), false);

        empty.takes("nothing-open", &mut bar);

        let upright = scene(&|settings| {
            settings.panel.edge = Edge::Left;
            settings.panel.thickness = 48;
        });
        let upright = Scene {
            length: 1000,
            ..upright
        };
        let mut bar = upright.bar(usual_windows(false), true);

        Scene::copies(&mut bar);
        Scene::misses(&mut bar, 3);
        upright.takes("upright", &mut bar);
    }
}

#[test]
#[ignore = "draws what opens from the taskbar, to be held beside its drawing"]
fn what_opens_from_the_taskbar_is_drawn_as_it_was_designed() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for appearance in [Appearance::Dark, Appearance::Light] {
        let scene = Scene {
            renderer: &renderer,
            settings: settings_of(appearance),
            scale: 2.0,
            length: 1600,
        };
        let begun = || {
            let mut bar = scene.bar(usual_windows(true), true);

            Scene::copies(&mut bar);
            Scene::misses(&mut bar, 3);
            bar
        };
        let mut bar = begun();

        points_at(&mut bar, "Heron");
        presses(&mut bar, PointerButton::Left);

        assert!(bar.raised().is_some(), "{}", previews::NAME);

        scene.takes("windows", &mut bar);

        let mut bar = begun();

        bar.raises(hidden::NAME);
        bar.waits(Duration::from_secs(1));
        scene.takes("hidden", &mut bar);

        let mut bar = begun();

        points_at(&mut bar, "Harbour festival");
        presses(&mut bar, PointerButton::Right);
        scene.takes("menu", &mut bar);
    }
}

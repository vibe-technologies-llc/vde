use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_compress::{Part, PartSize, Said};
use vde_core::{Secret, Size};
use vde_picture::write_a_png;
use vde_shares::{Joined, Neighbour, ShareKind};
use vde_toolkit::{
    App, Desk, Offscreen,
    config::{Arranged, Settings},
    render::Renderer,
    theme::Appearance,
    widgets::Icon,
};
use vde_work::{
    Choosing, Clash, Format, How, Orders, Outcome, Sort, Told, Trouble, Way, Why, Work, WriteAccess,
};

use crate::{
    behind::Line,
    doing::{Deed, Running},
    files::{Files, Message},
    packing::Packs,
    places::{Place, Places},
    shares::Net,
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

fn draw_what_is_compressed(renderer: &Renderer, settings: &Settings, folder: &Path, look: &str) {
    const WIDE: u32 = 620;
    const TALL: u32 = 500;

    let says = |said| Message::Packs(Packs::Compress(said));
    let secret = || Secret::of("open sesame");
    let pattern = |text: &str| {
        [
            says(Said::Adds),
            says(Said::Adding(text.to_owned())),
            says(Said::Added),
        ]
    };
    let names = || [pattern("*.tmp"), pattern("Thumbs.db")].concat();

    let states: Vec<(&str, Vec<Message>)> = vec![
        ("archive", vec![says(Said::As(Format::Zip))]),
        ("tar", vec![says(Said::As(Format::Tar))]),
        ("tar-zst", vec![says(Said::As(Format::TarZstd))]),
        ("no-name", vec![says(Said::Named(String::new()))]),
        (
            "long-name",
            vec![says(Said::Named(
                "A very long name of an archive ".repeat(5),
            ))],
        ),
        (
            "password",
            vec![
                says(Said::As(Format::SevenZip)),
                says(Said::Turned(Part::Password)),
                says(Said::Typed(secret())),
                says(Said::Again(secret())),
            ],
        ),
        (
            "password-differs",
            vec![
                says(Said::As(Format::Zip)),
                says(Said::Turned(Part::Password)),
                says(Said::Typed(secret())),
                says(Said::Again(Secret::of("other"))),
            ],
        ),
        (
            "password-cannot",
            vec![
                says(Said::As(Format::TarZstd)),
                says(Said::Turned(Part::Password)),
            ],
        ),
        (
            "files",
            [
                vec![says(Said::Turned(Part::Files)), says(Said::SkipsHidden)],
                names(),
                vec![says(Said::Splits(PartSize::Fat))],
            ]
            .concat(),
        ),
        (
            "files-adding",
            [
                vec![says(Said::Turned(Part::Files))],
                names(),
                vec![says(Said::Adds)],
            ]
            .concat(),
        ),
        (
            "files-nothing",
            [vec![says(Said::Turned(Part::Files))], pattern("*").to_vec()].concat(),
        ),
    ];

    for (name, all) in states {
        let measure = Offscreen::<Files>::measure_of(renderer, settings);
        let mut window = Offscreen::of(Files::new(folder.to_path_buf()), settings, measure);
        let chosen = ["Photos", "Videos", "Budget.ods"]
            .map(|name| folder.join(name))
            .to_vec();

        window.is_sized(WIDE, TALL);
        window.says(Message::Begun(Orders::default()));
        window.says(Message::Placed(Arc::new(places())));
        window.says(Message::Packs(Packs::Begin(chosen)));

        for message in all {
            window.says(message);
        }

        for _ in 0..ROUNDS {
            thread::sleep(A_MOMENT);
            window.hears_what_is_posted();
            window.pictured(renderer).unwrap();
        }

        let path = Path::new(INTO).join(format!("{look}-compress-{name}.png"));
        let pixels = window.pictured(renderer).unwrap();

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

fn draw_how_far_it_is(renderer: &Renderer, settings: &Settings, folder: &Path, look: &str) {
    const NUMBER: u64 = 1;

    let measure = Offscreen::<Files>::measure_of(renderer, settings);
    let mut files = Files::new(folder.to_path_buf());
    let work = Work::Pack {
        paths: vec![folder.join("Photos")],
        into: folder.to_path_buf(),
        name: "Lisbon spring.zip".into(),
        how: How::of(Format::Zip),
    };
    let mut running = Running::of(NUMBER, work, None, Line::to(Desk::default().post()));

    running.began = Instant::now() - Duration::from_secs(14);
    running.told = Some(Told {
        done: 61,
        whole: 100,
        name: "Photos".to_owned(),
        gone: Vec::new(),
    });
    files.doing.running.push(running);

    let mut window = Offscreen::of(files, settings, measure);

    window.is_sized(700, 396);
    window.says(Message::Begun(Orders::default()));
    window.says(Message::Placed(Arc::new(places())));

    for _ in 0..ROUNDS {
        thread::sleep(A_MOMENT);
        window.hears_what_is_posted();
        window.pictured(renderer).unwrap();
    }

    let path = Path::new(INTO).join(format!("{look}-compress-going.png"));
    let pixels = window.pictured(renderer).unwrap();

    write_a_png(&pixels, File::create(path).unwrap()).unwrap();
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn every_state_of_the_dialog_to_compress_is_drawn() {
    let renderer = Renderer::open_to_draw().unwrap();
    let above = env::temp_dir().join(format!("vde-files-compress-{}", process::id()));
    let folder = above.join("Lisbon spring");

    fs::create_dir_all(INTO).unwrap();

    for name in ["Photos", "Videos", "Recordings", "Tickets"] {
        fs::create_dir_all(folder.join(name)).unwrap();
    }

    for name in [
        "Budget.ods",
        "Hotel booking.pdf",
        "Photos/a.jpg",
        "Photos/b.tmp",
        "Photos/.directory",
        "Videos/.directory",
        "Videos/c.mp4",
    ] {
        fs::write(folder.join(name), vec![7; 400_000]).unwrap();
    }

    for (look, appearance, scale) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.files.arranged = Arranged::List;
        settings.text.size = scale;
        draw_what_is_compressed(&renderer, &settings, &folder, look);
        draw_how_far_it_is(&renderer, &settings, &folder, look);
    }

    fs::remove_dir_all(above).unwrap();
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

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn nfs_shares_and_read_only_folder_are_drawn() {
    let renderer = Renderer::open_to_draw().unwrap();
    let scratch = env::temp_dir().join(format!("vde-files-nfs-{}", process::id()));
    let folder = scratch.join("archive");

    fs::create_dir_all(INTO).unwrap();
    fs::create_dir_all(&folder).unwrap();

    for name in [
        "Field recordings 2026.flac",
        "Harbour notes.txt",
        "Old maps.pdf",
        "Summer photographs",
    ] {
        if name.contains('.') {
            fs::write(folder.join(name), vec![b'a'; 12_000]).unwrap();
        } else {
            fs::create_dir_all(folder.join(name)).unwrap();
        }
    }

    let neighbours = vec![
        Neighbour {
            name: "studio-nas".to_owned(),
            address: "10.0.0.20".to_owned(),
            shares: true,
            nfs_port: Some(2049),
            ssh_port: Some(22),
        },
        Neighbour {
            name: "archive-box".to_owned(),
            address: "10.0.0.21".to_owned(),
            shares: false,
            nfs_port: Some(2049),
            ssh_port: None,
        },
    ];
    let joined = vec![Joined::Share {
        kind: ShareKind::Nfs,
        host: "studio-nas".to_owned(),
        share: "/srv/archive".to_owned(),
        at: folder.clone(),
    }];
    let other_owner = rustix::process::getuid().as_raw().wrapping_add(42);

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.files.arranged = Arranged::List;

        let network = Files::new(folder.clone());
        let measure = Offscreen::<Files>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(network, &settings, measure);

        window.is_sized(960, 620);
        window.says(Message::Begun(Orders::default()));
        window.says(Message::Placed(Arc::new(places())));

        for _ in 0..ROUNDS {
            thread::sleep(A_MOMENT);
            window.hears_what_is_posted();
        }

        window.says(Message::Net(Net::Around(neighbours.clone())));
        window.says(Message::Net(Net::Joined(joined.clone())));
        window.says(Message::Net(Net::Connect));

        for _ in 0..ROUNDS {
            thread::sleep(A_MOMENT);
            window.hears_what_is_posted();
            window.pictured(&renderer).unwrap();
        }

        let path = Path::new(INTO).join(format!("{look}-nfs-network.png"));
        let pixels = window.pictured(&renderer).unwrap();

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();

        let read_only = Files::new(folder.clone());
        let measure = Offscreen::<Files>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(read_only, &settings, measure);

        window.is_sized(960, 620);
        window.says(Message::Begun(Orders::default()));
        window.says(Message::Placed(Arc::new(places())));

        for _ in 0..ROUNDS {
            thread::sleep(A_MOMENT);
            window.hears_what_is_posted();
        }

        {
            let shown = Arc::make_mut(&mut window.app_mut().shown_mut().listing.folder);

            shown.owner = Some(other_owner);
            shown.write_access = WriteAccess::Denied;
        }

        window.says(Message::Net(Net::Around(neighbours.clone())));
        window.says(Message::Net(Net::Joined(joined.clone())));

        for _ in 0..ROUNDS {
            thread::sleep(A_MOMENT);
            window.hears_what_is_posted();
            window.pictured(&renderer).unwrap();
        }

        let path = Path::new(INTO).join(format!("{look}-nfs-read-only.png"));
        let pixels = window.pictured(&renderer).unwrap();

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fs::remove_dir_all(&scratch).unwrap();
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn how_deleting_goes_on_is_drawn() {
    const LONG: &str = "Recording of the meeting about the harbour, the boats and everything that \
                        was said about the weather afterwards, second part.mkv";

    let renderer = Renderer::open_to_draw().unwrap();
    let above = env::temp_dir().join(format!("vde-files-deleting-{}", process::id()));
    let folder = above.join("Pictures");

    fs::create_dir_all(INTO).unwrap();

    for name in ["Harbour", "Lisbon", "Rowing club", "Scans", "Winter"] {
        fs::create_dir_all(folder.join(name)).unwrap();
    }

    for name in ["Boat trip.mp4", "Map.pdf", "Notes.txt"] {
        fs::write(folder.join(name), vec![7; 400_000]).unwrap();
    }

    let several = || {
        ["Harbour", "Lisbon", "Scans"]
            .map(|name| folder.join(name))
            .to_vec()
    };
    let copies = || Work::Bring {
        paths: several(),
        into: folder.join("Winter"),
        way: Way::Copy,
        clash: Clash::KeepBoth,
    };
    let told = |done, whole, name: &str| Told {
        done,
        whole,
        name: name.to_owned(),
        gone: Vec::new(),
    };

    let states = || {
        vec![
            (
                "counting",
                Work::Delete(several()),
                told(1_240, 0, "IMG_2041.jpg"),
            ),
            (
                "counted",
                Work::Delete(several()),
                told(1_240, 8_310, "IMG_2041.jpg"),
            ),
            (
                "long",
                Work::Delete(vec![folder.join(LONG)]),
                told(7_911_240, 8_318_310, LONG),
            ),
            ("trash", Work::Bin(several()), told(1, 3, "Lisbon")),
            (
                "copying",
                copies(),
                told(1_210_000_000, 3_400_000_000, "IMG_2041.jpg"),
            ),
        ]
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

        settings.files.arranged = Arranged::List;
        settings.text.size = text;

        let pictured = |mut window: Offscreen<Files>, called: &str| {
            window.says(Message::Begun(Orders::default()));
            window.says(Message::Placed(Arc::new(places())));

            for _ in 0..ROUNDS {
                thread::sleep(A_MOMENT);
                window.hears_what_is_posted();
                window.pictured(&renderer).unwrap();
            }

            let path = Path::new(INTO).join(format!("{look}-deleting-{called}.png"));
            let pixels = window.pictured(&renderer).unwrap();

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        };
        let measure = || Offscreen::<Files>::measure_of(&renderer, &settings);

        for (called, work, told) in states() {
            let mut files = Files::new(folder.clone());
            let mut running = Running::of(1, work, None, Line::to(Desk::default().post()));

            running.began = Instant::now() - Duration::from_secs(4);
            running.told = Some(told);
            files.doing.running.push(running);

            let mut window = Offscreen::of(files, &settings, measure());

            window.is_sized(760, 420);
            pictured(window, called);
        }

        let mut window = Offscreen::of(Files::new(folder.clone()), &settings, measure());
        let mut running = Running::of(
            1,
            Work::Delete(several()),
            Some(Arc::new(vde_work::Going::new(|_| {}))),
            Line::to(Desk::default().post()),
        );

        running.began = Instant::now() - Duration::from_secs(4);
        window.is_sized(900, 560);
        window.stands_its_dialogs_apart();
        window.app_mut().doing.running.push(running);
        window.says(Message::Do(Deed::IsDone(
            1,
            Arc::new(Outcome {
                failed: ["Scans/2019/Passport.jpg", "Scans/2019/Contract.pdf"]
                    .map(|name| Trouble {
                        told: format!(
                            "could not delete /home/someone/Pictures/{name}: you do not have \
                             permission"
                        ),
                        why: Why::Denied,
                    })
                    .to_vec(),
                deleted: 8_306,
                stays: vec![folder.join("Scans")],
                ..Outcome::default()
            }),
        )));
        window.turns_to_its_dialog();
        pictured(window, "troubles");
    }

    fs::remove_dir_all(&above).unwrap();
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_send_to_menu_is_drawn_in_dark_light_and_large() {
    use vde_phones_client::{Device, DeviceKey, DeviceKind, Powers};
    use vde_toolkit::wayland::{Pointed, PointerButton};

    let renderer = Renderer::open_to_draw().unwrap();
    let scratch = env::temp_dir().join(format!("vde-files-send-to-{}", process::id()));

    fs::create_dir_all(INTO).unwrap();
    fs::create_dir_all(scratch.join("Vacation")).unwrap();
    fs::write(scratch.join("Budget 2027.ods"), vec![0; 12_000]).unwrap();
    fs::write(scratch.join("Photo.jpg"), vec![0; 64_000]).unwrap();

    let make = |byte: u8, name: &str, kind: DeviceKind, is_near: bool| Device {
        key: DeviceKey([byte; 32]),
        name: name.to_owned(),
        remote_name: name.to_owned(),
        kind,
        system: String::new(),
        version: String::new(),
        is_near,
        has_introduced: true,
        battery: None,
        may: Powers::DEFAULT_MAY,
        can: Powers::ALL,
        allows: Powers::ALL,
        sends_clipboard: false,
    };
    let devices = Arc::new(vec![
        make(1, "Fairphone 5", DeviceKind::Phone, true),
        make(2, "Studio Windows PC", DeviceKind::Computer, true),
        make(3, "Travel Laptop", DeviceKind::Laptop, false),
    ]);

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

        let measure = Offscreen::<Files>::measure_of(&renderer, &settings);
        let mut files = Files::new(scratch.clone());

        files.devices = Arc::clone(&devices);

        let mut window = Offscreen::of(files, &settings, measure);

        window.is_sized(960, if text > 1.0 { 820 } else { 660 });
        window.says(Message::Begun(Orders::default()));
        window.says(Message::Placed(Arc::new(places())));

        for _ in 0..ROUNDS {
            thread::sleep(A_MOMENT);
            window.hears_what_is_posted();
            window.pictured(&renderer).unwrap();
        }

        let (row_x, row_y) = if text > 1.0 {
            (460.0, 175.0)
        } else {
            (380.0, 135.0)
        };

        window.points(Pointed::Moved { x: row_x, y: row_y });
        window.points(Pointed::Pressed {
            button: PointerButton::Right,
            at: 1,
        });
        window.points(Pointed::Released {
            button: PointerButton::Right,
        });
        window.waits(Duration::from_millis(250));

        let path = Path::new(INTO).join(format!("{look}-files-send-to-menu.png"));
        let pixels = window.pictured(&renderer).unwrap();

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    let _ = fs::remove_dir_all(&scratch);
}

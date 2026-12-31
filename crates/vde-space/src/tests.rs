use std::{ffi::OsString, path::PathBuf};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_toolkit::{
    App, Desk, Heeded, Input,
    widgets::{Measure, Rect},
};

use crate::{
    app::{Message, SpaceApp},
    count::{DiskSpace, Folded, Node, Snapshot, Unreadable},
};

pub const GB: u64 = 1_000_000_000;

pub fn demo_snapshot(is_done: bool) -> Snapshot {
    let videos = Node {
        name: OsString::from("Videos"),
        shown: "Videos".to_owned(),
        bytes: 118_400_000_000,
        items: 1_240,
        is_folder: true,
        is_scanning: false,
        folded: Folded::default(),
        children: vec![
            Node {
                name: OsString::from("Harbour film"),
                shown: "Harbour film".to_owned(),
                bytes: 62_100_000_000,
                items: 410,
                is_folder: true,
                is_scanning: false,
                folded: Folded::default(),
                children: vec![
                    Node {
                        name: OsString::from("Raw footage"),
                        shown: "Raw footage".to_owned(),
                        bytes: 44_000_000_000,
                        items: 290,
                        is_folder: true,
                        is_scanning: false,
                        folded: Folded::default(),
                        children: Vec::new(),
                    },
                    Node {
                        name: OsString::from("Exports"),
                        shown: "Exports".to_owned(),
                        bytes: 18_100_000_000,
                        items: 120,
                        is_folder: true,
                        is_scanning: false,
                        folded: Folded::default(),
                        children: Vec::new(),
                    },
                ],
            },
            Node {
                name: OsString::from("Trip north"),
                shown: "Trip north".to_owned(),
                bytes: 34_200_000_000,
                items: 520,
                is_folder: true,
                is_scanning: false,
                folded: Folded::default(),
                children: Vec::new(),
            },
            Node {
                name: OsString::from("Archive"),
                shown: "Archive".to_owned(),
                bytes: 14_100_000_000,
                items: 210,
                is_folder: true,
                is_scanning: false,
                folded: Folded::default(),
                children: Vec::new(),
            },
            Node {
                name: OsString::from("Clips"),
                shown: "Clips".to_owned(),
                bytes: 8_000_000_000,
                items: 100,
                is_folder: true,
                is_scanning: false,
                folded: Folded::default(),
                children: Vec::new(),
            },
        ],
    };

    let projects = Node {
        name: OsString::from("Projects"),
        shown: "Projects".to_owned(),
        bytes: 58_600_000_000,
        items: 64_200,
        is_folder: true,
        is_scanning: false,
        folded: Folded::default(),
        children: vec![
            Node {
                name: OsString::from("vde-build"),
                shown: "vde-build".to_owned(),
                bytes: 38_400_000_000,
                items: 42_100,
                is_folder: true,
                is_scanning: false,
                folded: Folded::default(),
                children: Vec::new(),
            },
            Node {
                name: OsString::from("website"),
                shown: "website".to_owned(),
                bytes: 13_200_000_000,
                items: 15_300,
                is_folder: true,
                is_scanning: false,
                folded: Folded::default(),
                children: Vec::new(),
            },
            Node {
                name: OsString::from("notes"),
                shown: "notes".to_owned(),
                bytes: 7_000_000_000,
                items: 6_800,
                is_folder: true,
                is_scanning: false,
                folded: Folded::default(),
                children: Vec::new(),
            },
        ],
    };

    let games = Node {
        name: OsString::from("Games"),
        shown: "Games".to_owned(),
        bytes: if is_done {
            42_100_000_000
        } else {
            18_400_000_000
        },
        items: if is_done { 38_100 } else { 9_200 },
        is_folder: true,
        is_scanning: !is_done,
        folded: Folded::default(),
        children: if is_done {
            vec![
                Node {
                    name: OsString::from("Nordic"),
                    shown: "Nordic".to_owned(),
                    bytes: 25_000_000_000,
                    items: 22_000,
                    is_folder: true,
                    is_scanning: false,
                    folded: Folded::default(),
                    children: Vec::new(),
                },
                Node {
                    name: OsString::from("Harbor"),
                    shown: "Harbor".to_owned(),
                    bytes: 17_100_000_000,
                    items: 16_100,
                    is_folder: true,
                    is_scanning: false,
                    folded: Folded::default(),
                    children: Vec::new(),
                },
            ]
        } else {
            Vec::new()
        },
    };

    let photos = Node {
        name: OsString::from("Photos"),
        shown: "Photos".to_owned(),
        bytes: 21_800_000_000,
        items: 14_300,
        is_folder: true,
        is_scanning: false,
        folded: Folded::default(),
        children: vec![
            Node {
                name: OsString::from("2026"),
                shown: "2026".to_owned(),
                bytes: 13_800_000_000,
                items: 8_900,
                is_folder: true,
                is_scanning: false,
                folded: Folded::default(),
                children: Vec::new(),
            },
            Node {
                name: OsString::from("2025"),
                shown: "2025".to_owned(),
                bytes: 8_000_000_000,
                items: 5_400,
                is_folder: true,
                is_scanning: false,
                folded: Folded::default(),
                children: Vec::new(),
            },
        ],
    };

    let downloads = Node {
        name: OsString::from("Downloads"),
        shown: "Downloads".to_owned(),
        bytes: 12_400_000_000,
        items: 890,
        is_folder: true,
        is_scanning: false,
        folded: Folded::default(),
        children: Vec::new(),
    };

    let caches = Node {
        name: OsString::from("Caches"),
        shown: "Caches".to_owned(),
        bytes: 8_100_000_000,
        items: 6_080,
        is_folder: true,
        is_scanning: false,
        folded: Folded::default(),
        children: Vec::new(),
    };

    let (children, folded, bytes, items, scanning_at) = if is_done {
        (
            vec![videos, projects, games, photos, downloads, caches],
            Folded {
                count: 9,
                bytes: 2_400_000_000,
                items: 9,
            },
            263_800_000_000,
            124_810,
            None,
        )
    } else {
        (
            vec![
                Node {
                    bytes: 68_400_000_000,
                    children: vec![
                        Node {
                            name: OsString::from("Harbour film"),
                            shown: "Harbour film".to_owned(),
                            bytes: 42_000_000_000,
                            items: 410,
                            is_folder: true,
                            is_scanning: false,
                            folded: Folded::default(),
                            children: Vec::new(),
                        },
                        Node {
                            name: OsString::from("Trip north"),
                            shown: "Trip north".to_owned(),
                            bytes: 26_400_000_000,
                            items: 520,
                            is_folder: true,
                            is_scanning: false,
                            folded: Folded::default(),
                            children: Vec::new(),
                        },
                    ],
                    ..videos
                },
                Node {
                    bytes: 41_200_000_000,
                    children: vec![
                        Node {
                            name: OsString::from("vde-build"),
                            shown: "vde-build".to_owned(),
                            bytes: 29_000_000_000,
                            items: 31_000,
                            is_folder: true,
                            is_scanning: false,
                            folded: Folded::default(),
                            children: Vec::new(),
                        },
                        Node {
                            name: OsString::from("website"),
                            shown: "website".to_owned(),
                            bytes: 12_200_000_000,
                            items: 11_000,
                            is_folder: true,
                            is_scanning: false,
                            folded: Folded::default(),
                            children: Vec::new(),
                        },
                    ],
                    ..projects
                },
                Node {
                    bytes: 19_600_000_000,
                    children: vec![
                        Node {
                            name: OsString::from("2026"),
                            shown: "2026".to_owned(),
                            bytes: 12_600_000_000,
                            items: 8_900,
                            is_folder: true,
                            is_scanning: false,
                            folded: Folded::default(),
                            children: Vec::new(),
                        },
                        Node {
                            name: OsString::from("2025"),
                            shown: "2025".to_owned(),
                            bytes: 7_000_000_000,
                            items: 5_400,
                            is_folder: true,
                            is_scanning: false,
                            folded: Folded::default(),
                            children: Vec::new(),
                        },
                    ],
                    ..photos
                },
                Node {
                    bytes: 13_600_000_000,
                    ..downloads
                },
                games,
            ],
            Folded::default(),
            161_200_000_000,
            48_310,
            Some(PathBuf::from("Home/Games/Nordic/Assets")),
        )
    };

    Snapshot {
        root_path: PathBuf::from("/home/person"),
        root: Node {
            name: OsString::from("person"),
            shown: "Home".to_owned(),
            bytes,
            items,
            is_folder: true,
            is_scanning: !is_done,
            children,
            folded,
        },
        space: Some(DiskSpace {
            free: 482 * GB,
            whole: 1000 * GB,
        }),
        unreadable: Unreadable::default(),
        scanning_at,
        is_done,
        is_stopped: false,
    }
}

pub fn empty_snapshot() -> Snapshot {
    Snapshot {
        root_path: PathBuf::from("/home/person/Empty"),
        root: Node {
            name: OsString::from("Empty"),
            shown: "Empty".to_owned(),
            bytes: 0,
            items: 0,
            is_folder: true,
            is_scanning: false,
            children: Vec::new(),
            folded: Folded::default(),
        },
        space: Some(DiskSpace {
            free: 482 * GB,
            whole: 1000 * GB,
        }),
        unreadable: Unreadable::default(),
        scanning_at: None,
        is_done: true,
        is_stopped: false,
    }
}

fn app_with(snapshot: Snapshot) -> SpaceApp {
    let root = snapshot.root_path.clone();

    SpaceApp::imagined(root, PathBuf::from("/home/person"), snapshot)
}

#[test]
fn arrow_keys_move_selection_and_enter_drills_in_and_backspace_goes_up() {
    let mut app = app_with(demo_snapshot(true));
    let mut desk = Desk::default();
    let whole = Rect::new(0.0, 0.0, 920.0, 600.0);
    let measure = Measure::like(1.0, 8.0, 18.0);

    let strike = |app: &mut SpaceApp, key: Key, desk: &mut Desk<Message>| {
        let event = KeyEvent::pressed(key, Modifiers::NONE);

        app.hears(Input::Key(&event), whole, &measure, desk)
    };

    assert_eq!(strike(&mut app, Key::Down, &mut desk), Heeded::Anew);
    assert_eq!(app.selected, Some(0));

    assert_eq!(strike(&mut app, Key::Down, &mut desk), Heeded::Anew);
    assert_eq!(app.selected, Some(1));

    assert_eq!(strike(&mut app, Key::Up, &mut desk), Heeded::Anew);
    assert_eq!(app.selected, Some(0));

    assert_eq!(strike(&mut app, Key::Enter, &mut desk), Heeded::Anew);
    assert_eq!(app.trail, [OsString::from("Videos")]);
    assert_eq!(app.selected, Some(0));

    assert_eq!(strike(&mut app, Key::Backspace, &mut desk), Heeded::Anew);
    assert!(app.trail.is_empty());
    assert_eq!(app.selected, Some(0));
}

#[test]
fn putting_an_item_in_bin_removes_it_and_undo_restores_it() {
    let mut app = app_with(demo_snapshot(true));
    let mut desk = Desk::default();
    let before_bytes = app.snapshot.root.bytes;

    app.update(Message::Select(Some(0)), &mut desk);
    app.update(Message::BinSelected, &mut desk);

    assert!(app.undo.is_some());
    assert_eq!(app.snapshot.root.bytes, before_bytes - 118_400_000_000);
    assert_ne!(app.rows()[0].shown, "Videos");

    app.update(Message::Undo, &mut desk);

    assert!(app.undo.is_none());
    assert_eq!(app.snapshot.root.bytes, before_bytes);
    assert_eq!(app.rows()[0].shown, "Videos");
}

#[test]
fn escape_stops_an_active_scan_before_closing_the_window() {
    let mut app = app_with(demo_snapshot(false));
    let mut desk = Desk::default();
    let whole = Rect::new(0.0, 0.0, 920.0, 600.0);
    let measure = Measure::like(1.0, 8.0, 18.0);
    let esc = KeyEvent::pressed(Key::Escape, Modifiers::NONE);

    assert!(app.is_counting());
    assert_eq!(
        app.hears(Input::Key(&esc), whole, &measure, &mut desk),
        Heeded::Anew
    );
    assert!(!app.is_counting());
    assert!(app.snapshot.is_stopped);
}

#[test]
fn back_button_returns_to_previous_folder_in_history() {
    let mut app = app_with(demo_snapshot(true));
    let mut desk = Desk::default();

    app.update(Message::EnterRow(0), &mut desk);

    assert_eq!(app.trail, [OsString::from("Videos")]);

    app.update(Message::EnterRow(0), &mut desk);

    assert_eq!(
        app.trail,
        [OsString::from("Videos"), OsString::from("Harbour film")]
    );

    app.update(Message::Back, &mut desk);

    assert_eq!(app.trail, [OsString::from("Videos")]);
}

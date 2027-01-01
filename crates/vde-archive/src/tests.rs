mod guarded;

use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers, Picture, Pixels, Secret, Size};
use vde_packing::{Format, Kind, Level, Listed, Packing, Sort, Unwatched, pack_with};
use vde_toolkit::{App, Desk, Pick, Ticked, Wish};

use crate::{
    app::{
        ArchiveApp, DoneState, FaultKind, Launch, LockedState, Message, NewArchiveState,
        PreviewState, Stage, WorkingState,
    },
    prefs::{AtTheStart, Prefs},
    tree::{ArchiveTree, SortBy},
    words,
    worker::{ArchiveMeta, PreviewContent, SourceProbe, WorkProgress},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);

        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "vde-archive-test-{name}-{}-{number}",
            process::id()
        ));

        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn written(&self, name: &str, text: &str) -> PathBuf {
        let path = self.at(name);

        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry(name: &str, size: u64, runs: bool, is_locked: bool) -> Listed {
    Listed {
        name: PathBuf::from(name),
        size,
        packed_size: Some(size / 2),
        changed: Some(1_700_000_000),
        sort: if name.ends_with('/') {
            Sort::Folder
        } else {
            Sort::File
        },
        runs,
        is_locked,
    }
}

fn pump_until(app: &mut ArchiveApp, desk: &mut Desk<Message>, done: impl Fn(&ArchiveApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);

    while !done(app) {
        let left = deadline.saturating_duration_since(Instant::now());

        assert!(!left.is_zero(), "timed out waiting for archive state");

        if let Some(message) = desk.next_posted(left.min(Duration::from_millis(200))) {
            app.update(message, desk);
        }
    }
}

pub fn sample_thumb(width: i32, height: i32, sky: [u8; 3], ground: [u8; 3]) -> Picture {
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);

    for y in 0..height {
        for x in 0..width {
            let hill = (height * 2) / 3 + (((x as f32 / 14.0).sin() * 8.0) as i32);
            let rgb = if y > hill { ground } else { sky };

            bytes.extend_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        }
    }

    Picture::from(Pixels {
        size: Size { width, height },
        bytes,
    })
}

pub fn demo_harbour_app(inside: bool) -> ArchiveApp {
    let mut app = ArchiveApp::new(Launch::MadeUp);

    app.path = Some(PathBuf::from("/Downloads/Harbour trip.zip"));
    app.kind = Some(Kind::Zip);
    app.archive_bytes = 268 * 1024 * 1024;
    app.target_folder = PathBuf::from("/Downloads");
    app.free_bytes = 212 * 1024 * 1024 * 1024;
    app.stage = if inside { Stage::Inside } else { Stage::Card };

    let mut items = vec![
        entry(
            "Harbour trip/Clips/Leaving the quay.mp4",
            96 * 1024 * 1024,
            false,
            false,
        ),
        entry(
            "Harbour trip/Clips/Gulls.mp4",
            31 * 1024 * 1024,
            false,
            false,
        ),
        entry(
            "Harbour trip/Clips/Sunset from the boat.mp4",
            77 * 1024 * 1024,
            false,
            false,
        ),
        entry(
            "Harbour trip/Tickets/Ferry pass.pdf",
            2_100_000,
            false,
            false,
        ),
        entry("Harbour trip/Ferry times.pdf", 420 * 1024, false, false),
        entry("Harbour trip/Jetty at dusk.jpg", 3_400_000, false, false),
        entry(
            "Harbour trip/Notes for the boat.txt",
            3 * 1024,
            false,
            false,
        ),
        entry("Harbour trip/Packing list.ods", 18 * 1024, false, false),
    ];

    for i in 1..=47 {
        items.push(entry(
            &format!("Harbour trip/Photos/IMG_{i:04}.jpg"),
            1_500_000,
            false,
            false,
        ));
    }

    for i in 1..=8 {
        items.push(entry(
            &format!("Harbour trip/Tickets/receipt-{i}.txt"),
            12 * 1024,
            false,
            false,
        ));
    }

    app.tree.insert_batch(items);
    app.tree.expand_first_level();

    if inside {
        if let Some(clips) = app
            .tree
            .nodes
            .iter()
            .find(|node| node.name == "Clips")
            .map(|node| node.id)
        {
            app.tree.toggle_expand(clips);
            app.tree.toggle_tick(clips);
        }

        app.tree.rebuild_visible("");

        if let Some(jetty) = app
            .tree
            .visible
            .iter()
            .position(|row| app.tree.nodes[row.node_id].name == "Jetty at dusk.jpg")
        {
            app.chosen = vde_toolkit::Chosen::only(jetty);
        }
    } else {
        app.tree.rebuild_visible("");
        app.thumbs = vec![
            (
                PathBuf::from("Harbour trip/Photos/IMG_0001.jpg"),
                sample_thumb(78, 52, [92, 68, 128], [46, 36, 70]),
            ),
            (
                PathBuf::from("Harbour trip/Photos/IMG_0002.jpg"),
                sample_thumb(78, 52, [130, 165, 210], [64, 92, 128]),
            ),
            (
                PathBuf::from("Harbour trip/Photos/IMG_0003.jpg"),
                sample_thumb(78, 52, [34, 42, 74], [20, 24, 42]),
            ),
            (
                PathBuf::from("Harbour trip/Photos/IMG_0004.jpg"),
                sample_thumb(78, 52, [160, 180, 200], [95, 76, 86]),
            ),
        ];
    }

    app
}

pub fn demo_locked_app() -> ArchiveApp {
    let mut app = ArchiveApp::new(Launch::MadeUp);

    app.path = Some(PathBuf::from("/Downloads/Club accounts.7z"));
    app.kind = Some(Kind::SevenZip);
    app.archive_bytes = 4_600_000;
    app.target_folder = PathBuf::from("/Downloads");
    app.free_bytes = 212 * 1024 * 1024 * 1024;
    app.stage = Stage::Card;
    app.locked = Some(LockedState {
        names_hidden: true,
        secret: Secret::of("wrong-password"),
        show_password: false,
        is_wrong: true,
    });
    app
}

pub fn demo_warned_app() -> ArchiveApp {
    let mut app = ArchiveApp::new(Launch::MadeUp);

    app.path = Some(PathBuf::from("/Downloads/desk-setup.tar.gz"));
    app.kind = Some(Kind::TarGzip);
    app.archive_bytes = 14 * 1024 * 1024;
    app.target_folder = PathBuf::from("/Downloads");
    app.free_bytes = 212 * 1024 * 1024 * 1024;
    app.stage = Stage::Card;

    let mut items = vec![
        entry("install.sh", 16 * 1024, true, false),
        entry("fix-fonts", 42 * 1024, true, false),
    ];

    for i in 0..80 {
        items.push(entry(
            &format!("font-{i:03}.otf"),
            23 * 1024 * 1024,
            false,
            false,
        ));
    }

    app.tree.insert_batch(items);
    app.tree.rebuild_visible("");
    app
}

pub fn demo_new_archive_app() -> ArchiveApp {
    let mut app = ArchiveApp::new(Launch::MadeUp);

    app.stage = Stage::NewArchive;
    app.new_archive = Some(NewArchiveState {
        sources: vec![
            PathBuf::from("/Pictures/Harbour photos"),
            PathBuf::from("/Pictures/Ferries"),
            PathBuf::from("/Pictures/Notes.txt"),
        ],
        name: "Harbour photos".to_owned(),
        format: Format::Zip,
        level: Level::Normal,
        save_in: PathBuf::from("/Downloads"),
        password: Secret::default(),
        show_password: false,
        probe: SourceProbe {
            files: 186,
            bytes: 1_400_000_000,
            mostly_media: true,
        },
    });
    app
}

pub fn demo_working_app() -> ArchiveApp {
    let mut app = demo_harbour_app(false);

    app.stage = Stage::Working;
    app.working = Some(WorkingState {
        number: 1,
        title: words::unpacking_title("Harbour trip"),
        progress: Some(WorkProgress {
            done: 162 * 1024 * 1024,
            whole: 291 * 1024 * 1024,
            current: "Harbour trip / Clips / Sunset from the boat.mp4".to_owned(),
            started: Instant::now() - Duration::from_secs(5),
        }),
        stop: Arc::new(AtomicBool::new(false)),
        behind: Arc::new(AtomicBool::new(false)),
        return_stage: Stage::Card,
        needed: 291 * 1024 * 1024,
    });
    app
}

pub fn demo_done_app() -> ArchiveApp {
    let mut app = demo_harbour_app(false);

    app.stage = Stage::Done;
    app.done = Some(DoneState {
        is_unpack: true,
        result_path: PathBuf::from("/Downloads/Harbour trip (2)"),
        into: PathBuf::from("/Downloads"),
        files: 63,
        size: 0,
        left_out: 0,
        binned_archive: None,
        can_bin_archive: true,
    });
    app
}

pub fn demo_damaged_app() -> ArchiveApp {
    let mut app = ArchiveApp::new(Launch::MadeUp);

    app.path = Some(PathBuf::from("/Downloads/Slides from the course.zip"));
    app.kind = Some(Kind::Zip);
    app.archive_bytes = 38 * 1024 * 1024;
    app.stage = Stage::Fault;
    app.fault = Some(FaultKind::Damaged);
    app
}

pub fn demo_tested_app() -> ArchiveApp {
    let mut app = demo_harbour_app(false);

    app.stage = Stage::Tested;
    app.tested_files = 63;
    app
}

pub fn demo_preview_app() -> ArchiveApp {
    let mut app = demo_harbour_app(true);

    if let Some(notes) = app
        .tree
        .visible
        .iter()
        .position(|row| app.tree.nodes[row.node_id].name == "Notes for the boat.txt")
    {
        app.chosen = vde_toolkit::Chosen::only(notes);
    }

    app.preview = Some(PreviewState {
        id: 1,
        path: PathBuf::from("Harbour trip/Notes for the boat.txt"),
        name: "Notes for the boat.txt".to_owned(),
        loading: false,
        content: PreviewContent::Text(
            "07:15  Meet at the north quay\n07:30  Ferry to Outer Sound\n18:00  Last crossing back"
                .to_owned(),
        ),
    });
    app
}

#[test]
fn a_hundred_thousand_entries_load_sort_search_and_tick_smoothly() {
    let mut tree = ArchiveTree::new();
    let batch: Vec<Listed> = (0..100_000_u32)
        .map(|i| {
            entry(
                &format!("pkg/dir-{:03}/file-{i:06}.txt", i / 500),
                u64::from(i + 1),
                false,
                false,
            )
        })
        .collect();

    tree.insert_batch(batch);
    tree.expand_first_level();
    tree.rebuild_visible("");

    assert_eq!(tree.summary.file_count, 100_000);
    assert_eq!(tree.summary.single_top_folder.as_deref(), Some("pkg"));
    assert_eq!(tree.visible.len(), 201);

    let root = tree.roots[0];

    tree.toggle_tick(root);

    assert_eq!(tree.chosen_summary().0, 100_000);
    assert_eq!(tree.chosen_paths(), [PathBuf::from("pkg")]);

    let only_one = HashSet::from([PathBuf::from("pkg/dir-000/file-000004.txt")]);
    let a_folder = HashSet::from([PathBuf::from("pkg/dir-000")]);

    assert_eq!(tree.bytes_within(&only_one), 5);
    assert_eq!(tree.bytes_within(&a_folder), (1..=500).sum());

    let first_dir = tree.nodes[root].children[0];

    tree.toggle_tick(first_dir);

    assert_eq!(tree.nodes[root].tick, Ticked::Partly);
    assert_eq!(tree.chosen_summary().0, 99_500);

    tree.set_sort(SortBy::Size);

    assert_eq!(tree.sort_by, SortBy::Size);

    tree.rebuild_visible("file-099999");

    assert_eq!(tree.visible.len(), 1);
    assert_eq!(tree.nodes[tree.visible[0].node_id].name, "file-099999.txt");
    assert_eq!(tree.visible[0].parent_label.as_deref(), Some("pkg/dir-199"));
}

#[test]
fn a_very_large_listing_is_searched_and_sorted_apart_while_the_window_goes_on() {
    let mut app = ArchiveApp::new(Launch::MadeUp);
    let mut desk = Desk::default();
    let names = |app: &ArchiveApp| -> Vec<String> {
        app.tree
            .visible
            .iter()
            .map(|row| app.tree.nodes[row.node_id].name.clone())
            .collect()
    };

    app.stage = Stage::Inside;
    app.tree.insert_batch(
        (0..5_000_u32)
            .map(|number| entry(&format!("{number:04}"), u64::from(number), false, false))
            .collect(),
    );
    app.tree.rebuild_visible("");
    app.update(Message::Picked(Pick::Only(1)), &mut desk);
    app.update(Message::Sort(SortBy::Size), &mut desk);

    assert_eq!(names(&app)[0], "0000");

    pump_until(&mut app, &mut desk, |app| names(app)[0] == "4999");

    assert_eq!(app.chosen.stands_at(), Some(4_998));

    app.update(Message::SearchTyped("49".to_owned()), &mut desk);
    app.update(Message::SearchTyped("4990".to_owned()), &mut desk);

    assert_eq!(names(&app).len(), 5_000);

    pump_until(&mut app, &mut desk, |app| names(app).len() < 5_000);

    assert_eq!(names(&app), ["4990"]);
}

#[test]
fn what_is_read_at_the_start_decides_how_the_first_archive_is_shown() {
    let scratch = Scratch::new("start");
    let archive = scratch.written("a.zip", "");
    let mut app = ArchiveApp::new(Launch::Open {
        path: archive.clone(),
        inside: false,
    });
    let mut desk = Desk::default();

    let read = AtTheStart {
        prefs: Prefs {
            move_to_bin: true,
            open_inside: true,
        },
        folder: scratch.at("."),
    };

    app.update(Message::ReadAtTheStart(read), &mut desk);

    assert_eq!(app.stage, Stage::Inside);
    assert_eq!(app.path, Some(archive));
    assert!(app.prefs.move_to_bin);
}

#[test]
fn of_several_entries_of_one_name_the_one_that_is_unpacked_is_shown() {
    let of_sort = |name: &str, size, sort| Listed {
        sort,
        ..entry(name, size, false, false)
    };
    let mut tree = ArchiveTree::new();

    tree.insert_batch(vec![
        entry("in/tool", 10, false, false),
        entry("in/tool", 5000, true, false),
        entry("in/letter.txt", 9000, false, false),
        entry("in/letter.txt", 7, false, false),
        entry("in/kept", 30, false, false),
        of_sort("in/kept", 1, Sort::Link),
        of_sort("in/aim", 1, Sort::Link),
        of_sort("in/aim", 0, Sort::Other),
        entry("in/aim", 40, false, false),
        entry("in/sly", 60, false, false),
        entry("in/sly/run.sh", 80, false, false),
    ]);

    let node = |name: &str| tree.nodes.iter().find(|node| node.name == name).unwrap();

    assert!(node("tool").is_program);
    assert_eq!(node("tool").size, 5000);
    assert_eq!(node("letter.txt").size, 7);
    assert_eq!(node("kept").size, 30);
    assert_eq!(node("aim").size, 40);
    assert!(node("sly").is_folder);
    assert_eq!(node("sly").size, 80);
    assert_eq!(node("in").size, 5157);
    assert_eq!(node("in").file_count, 5);
    assert_eq!(tree.summary.unpacked_bytes, 5157);
    assert_eq!(tree.summary.file_count, 5);
    assert_eq!(tree.summary.documents, 1);
    assert_eq!(tree.warnings(1).programs, ["tool", "run.sh"]);
}

#[test]
fn a_program_stays_one_when_its_name_is_listed_again_without_the_right_to_run() {
    let mut tree = ArchiveTree::new();

    tree.insert_batch(vec![
        entry("tool", 5000, true, false),
        entry("tool", 1, false, false),
    ]);

    assert!(tree.nodes[0].is_program);
    assert_eq!(tree.warnings(1).programs, ["tool"]);
}

#[test]
fn warnings_fire_for_loose_files_high_growth_and_programs() {
    let app = demo_warned_app();
    let warnings = app.tree.warnings(app.archive_bytes);

    assert!(warnings.loose_count.is_some());
    assert!(warnings.growth_times.is_some_and(|times| times > 100));
    assert_eq!(warnings.programs, ["install.sh", "fix-fonts"]);

    let calm = demo_harbour_app(false);

    assert!(calm.tree.warnings(calm.archive_bytes).is_empty());
}

#[test]
fn opening_and_unpacking_a_real_archive_and_lazy_drag_out_work_end_to_end() {
    let scratch = Scratch::new("e2e");
    let src = scratch.at("trip");

    fs::create_dir_all(src.join("notes")).unwrap();
    fs::write(src.join("notes/plan.txt"), "bring a warm coat").unwrap();
    fs::write(src.join("map.txt"), "north shore").unwrap();

    let archive = scratch.at("trip.zip");

    pack_with(
        std::slice::from_ref(&src),
        &archive,
        &Packing {
            format: Format::Zip,
            level: Level::Fast,
            password: None,
            owner: None,
            watching: &Unwatched,
        },
    )
    .unwrap();

    let mut app = ArchiveApp::new(Launch::Open {
        path: archive.clone(),
        inside: false,
    });
    let mut desk = Desk::default();

    app.begin(&mut desk);
    pump_until(&mut app, &mut desk, |app| !app.scanning);

    assert_eq!(app.stage, Stage::Card);
    assert_eq!(app.tree.summary.file_count, 2);
    assert_eq!(app.tree.summary.single_top_folder.as_deref(), Some("trip"));

    app.update(Message::LookInside, &mut desk);

    assert_eq!(app.stage, Stage::Inside);

    let map_row = app
        .tree
        .visible
        .iter()
        .position(|row| app.tree.nodes[row.node_id].name == "map.txt")
        .unwrap();

    app.update(Message::Picked(Pick::Only(map_row)), &mut desk);

    assert!(app.carry_deferred(&mut desk));

    let carry = desk
        .wishes()
        .iter()
        .find_map(|wish| match wish {
            Wish::CarryLater(deferred) => Some(deferred),
            _ => None,
        })
        .expect("lazy drag carry wish");

    let extracted = (carry.make)();

    assert_eq!(extracted.len(), 1);
    assert_eq!(fs::read_to_string(&extracted[0]).unwrap(), "north shore");

    let out_dir = scratch.at("unpacked");

    fs::create_dir(&out_dir).unwrap();
    app.target_folder = out_dir.clone();
    app.free_bytes = 10_000_000_000;
    app.update(Message::UnpackAll, &mut desk);
    pump_until(&mut app, &mut desk, |app| app.stage == Stage::Done);

    assert_eq!(
        fs::read_to_string(out_dir.join("trip/notes/plan.txt")).unwrap(),
        "bring a warm coat"
    );

    crate::worker::cleanup_session_dir();
}

#[test]
fn locked_archive_keeps_password_in_memory_only_and_rejects_wrong_one() {
    let scratch = Scratch::new("locked-app");
    let file = scratch.at("secret.txt");

    fs::write(&file, "confidential notes for the club").unwrap();

    let archive = scratch.at("club.7z");
    let secret = Secret::of("correct-pass");

    pack_with(
        std::slice::from_ref(&file),
        &archive,
        &Packing {
            format: Format::SevenZip,
            level: Level::Fast,
            password: Some(&secret),
            owner: None,
            watching: &Unwatched,
        },
    )
    .unwrap();

    let mut app = ArchiveApp::new(Launch::Open {
        path: archive,
        inside: false,
    });
    let mut desk = Desk::default();

    app.begin(&mut desk);
    pump_until(&mut app, &mut desk, |app| !app.scanning);

    assert!(
        app.locked
            .as_ref()
            .is_some_and(|locked| locked.names_hidden)
    );

    app.update(Message::PasswordTyped(Secret::of("wrong")), &mut desk);
    app.update(Message::LookInside, &mut desk);
    pump_until(&mut app, &mut desk, |app| !app.scanning);

    assert!(app.locked.as_ref().is_some_and(|locked| locked.is_wrong));

    app.update(
        Message::PasswordTyped(Secret::of("correct-pass")),
        &mut desk,
    );
    app.update(Message::LookInside, &mut desk);
    pump_until(&mut app, &mut desk, |app| !app.scanning);

    assert_eq!(app.stage, Stage::Inside);
    assert_eq!(app.tree.summary.file_count, 1);
}

#[test]
fn keyboard_shortcuts_switch_modes_step_back_and_never_stop_active_work() {
    let mut app = demo_harbour_app(false);
    let mut desk = Desk::default();
    let measure = vde_toolkit::widgets::Measure::like(1.0, 8.0, 16.0);
    let whole = vde_toolkit::widgets::Rect::new(0.0, 0.0, 720.0, 560.0);

    app.hears(
        vde_toolkit::Input::Key(&KeyEvent::pressed(Key::Letter('l'), Modifiers::CONTROL)),
        whole,
        &measure,
        &mut desk,
    );

    assert_eq!(app.stage, Stage::Inside);

    app.hears(
        vde_toolkit::Input::Key(&KeyEvent::pressed(Key::Escape, Modifiers::NONE)),
        whole,
        &measure,
        &mut desk,
    );

    assert_eq!(app.stage, Stage::Card);

    let mut working = demo_working_app();

    working.hears(
        vde_toolkit::Input::Key(&KeyEvent::pressed(Key::Escape, Modifiers::NONE)),
        whole,
        &measure,
        &mut desk,
    );

    assert_eq!(working.stage, Stage::Working);
    assert!(
        !working
            .working
            .as_ref()
            .unwrap()
            .stop
            .load(Ordering::Relaxed)
    );
}

#[test]
fn scan_meta_and_empty_archive_states_render_cleanly() {
    let mut app = ArchiveApp::new(Launch::Empty);
    let mut desk = Desk::default();

    app.update(
        Message::ScanMeta(
            0,
            ArchiveMeta {
                kind: Kind::Zip,
                archive_bytes: 1024,
                free_bytes: 999_999,
            },
        ),
        &mut desk,
    );

    let _ = app.view();
    let _ = demo_harbour_app(false).view();
    let _ = demo_harbour_app(true).view();
    let _ = demo_locked_app().view();
    let _ = demo_warned_app().view();
    let _ = demo_new_archive_app().view();
    let _ = demo_working_app().view();
    let _ = demo_done_app().view();
    let _ = demo_damaged_app().view();
    let _ = demo_tested_app().view();
    let _ = demo_preview_app().view();

    assert_eq!(Path::new("/tmp/a.zip").file_name().unwrap(), "a.zip");
}

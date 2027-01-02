mod guarded;
mod shown;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use jiff::{civil::date, tz::TimeZone};
use vde_compress::Compress;
use vde_core::Secret;
use vde_packing::{Kind, Listed, Sort};
use vde_programs::Mimes;
use vde_toolkit::{Chosen, Desk};

use crate::{
    app::{
        Archive, ArchiveApp, Ended, FaultKind, Launch, LockedState, Message, PreviewState,
        WorkingState,
    },
    tree::Kinded,
    words,
    worker::{PreviewContent, Recent, WorkProgress},
};

pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);

        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "vde-archive-test-{name}-{}-{number}",
            process::id()
        ));

        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub fn written(&self, name: &str, text: &str) -> PathBuf {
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

pub fn entry(name: &str, size: u64) -> Listed {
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
        runs: false,
        is_locked: false,
    }
}

pub fn kinded(listed: Listed) -> Kinded {
    (listed, Arc::from("text/plain"))
}

pub fn pump_until(
    app: &mut ArchiveApp,
    desk: &mut Desk<Message>,
    done: impl Fn(&ArchiveApp) -> bool,
) {
    use vde_toolkit::App;

    let deadline = Instant::now() + Duration::from_secs(10);

    while !done(app) {
        let left = deadline.saturating_duration_since(Instant::now());

        assert!(!left.is_zero(), "timed out waiting for archive state");

        if let Some(message) = desk.next_posted(left.min(Duration::from_millis(200))) {
            app.update(message, desk);
        }
    }
}

pub fn is_read(app: &ArchiveApp) -> bool {
    !app.is_still_to_open()
        && !app.shown().scanning
        && app.shown().working.is_none()
        && !app.shown().is_arranging()
}

pub fn with(archive: Archive) -> ArchiveApp {
    let mut app = ArchiveApp::new(Launch::MadeUp);

    let tab = app.tabs.focused().id;

    app.downloads = PathBuf::from("/home/ines/Downloads");

    if let Some(named) = app.tabs.tab_mut(tab) {
        named.rename(&archive.title());
    }

    app.open.insert(tab, archive);
    app
}

fn of(name: &str, sizes: (u64, u64), day: (i16, i8, i8), time: (i8, i8), mimes: &Mimes) -> Kinded {
    let changed = date(day.0, day.1, day.2)
        .at(time.0, time.1, 0, 0)
        .to_zoned_datetime(TimeZone::system())
        .unwrap()
        .timestamp()
        .as_second();
    let listed = Listed {
        packed_size: Some(sizes.1),
        changed: Some(changed),
        ..entry(name, sizes.0)
    };

    (
        listed,
        Arc::from(mimes.of_a_name(name).unwrap_or("text/plain")),
    )
}

fn arranged(mut archive: Archive) -> Archive {
    let rows = archive
        .tree
        .arranging(&archive.folder, &archive.search)
        .rows(&Default::default())
        .unwrap();

    archive.tree.shown = rows.into();
    archive
}

pub fn lisbon() -> Archive {
    const KB: u64 = 1_000;
    const MB: u64 = 1_000_000;
    const LONG: &str =
        "Restaurants near the Miradouro da Graça that Inês and her brother told us about.txt";

    let mimes = Mimes::load();
    let mut archive = Archive::of(PathBuf::from("/home/ines/Downloads/Lisbon spring.zip"));
    let all = [
        (
            "Photos/Belém/Tower.jpg",
            (61 * MB, 59 * MB),
            (2026, 4, 17),
            (19, 20),
        ),
        (
            "Photos/Sintra/Palace.jpg",
            (88 * MB, 86 * MB),
            (2026, 4, 16),
            (18, 2),
        ),
        (
            "Photos/Breakfast on the terrace.jpg",
            (3_900 * KB, 3_900 * KB),
            (2026, 4, 14),
            (9, 8),
        ),
        (
            "Photos/Ferry to Cacilhas.jpg",
            (4_200 * KB, 4_100 * KB),
            (2026, 4, 15),
            (16, 41),
        ),
        (
            "Photos/Graça at dusk.jpg",
            (5_100 * KB, 5_000 * KB),
            (2026, 4, 15),
            (20, 12),
        ),
        (
            "Photos/Inês by the river.jpg",
            (4_400 * KB, 4_400 * KB),
            (2026, 4, 15),
            (17, 3),
        ),
        (
            "Photos/Tiles in the metro.jpg",
            (6_300 * KB, 6_200 * KB),
            (2026, 4, 13),
            (12, 27),
        ),
        (
            "Photos/Tram 28 on the hill.jpg",
            (4_700 * KB, 4_600 * KB),
            (2026, 4, 13),
            (15, 55),
        ),
        (
            "Photos/Viewpoints.png",
            (1_900 * KB, 1_800 * KB),
            (2026, 4, 12),
            (20, 30),
        ),
        (
            "Recordings/Fado.mp3",
            (6_400 * KB, 6_300 * KB),
            (2026, 4, 16),
            (23, 11),
        ),
        (
            "Tickets/Tram.pdf",
            (2_100 * KB, 1_800 * KB),
            (2026, 4, 9),
            (8, 30),
        ),
        (
            "Videos/Sunset from the ferry.mp4",
            (154 * MB, 153 * MB),
            (2026, 4, 18),
            (20, 47),
        ),
        ("Budget.ods", (38 * KB, 31 * KB), (2026, 4, 19), (10, 22)),
        (
            "Day by day.odt",
            (212 * KB, 198 * KB),
            (2026, 4, 19),
            (11, 40),
        ),
        (
            "Hotel booking.pdf",
            (640 * KB, 588 * KB),
            (2026, 3, 2),
            (17, 5),
        ),
        (
            "Map of Alfama.png",
            (4_800 * KB, 4_700 * KB),
            (2026, 4, 11),
            (9, 12),
        ),
        ("Packing list.txt", (2 * KB, KB), (2026, 4, 8), (22, 51)),
        (LONG, (3 * KB, KB), (2026, 4, 12), (14, 33)),
    ];

    archive.kind = Some(Kind::Zip);
    archive.archive_bytes = 429 * MB;
    archive.tree.insert_batch(
        all.into_iter()
            .map(|(name, sizes, day, time)| of(name, sizes, day, time, &mimes))
            .collect(),
    );
    arranged(archive)
}

pub fn photos() -> Archive {
    let mut archive = lisbon();

    archive.folder = PathBuf::from("Photos");
    archive.before = vec![PathBuf::new()];

    let mut archive = arranged(archive);

    archive.is_chosen_anew(Chosen::these([2, 3, 4, 7]));
    archive
}

pub fn found() -> Archive {
    let mut archive = lisbon();

    archive.search = "in".to_owned();
    arranged(archive)
}

pub fn extracting() -> Archive {
    let mut archive = lisbon();

    archive.working = Some(WorkingState {
        progress: Some(WorkProgress {
            done: 186_000_000,
            whole: 437_000_000,
            current: "Videos/Sunset from the ferry.mp4".to_owned(),
            started: Instant::now() - Duration::from_millis(9_200),
        }),
        ..WorkingState::begun(
            words::unpacking_to("Downloads"),
            Some(PathBuf::from("/home/ines/Downloads")),
        )
    });
    archive
}

pub fn extracted() -> Archive {
    let mut archive = lisbon();

    archive.ended = Some(Ended::Extracted {
        results: vec![PathBuf::from("/home/ines/Downloads/Lisbon spring")],
        into: PathBuf::from("/home/ines/Downloads"),
        files: 148,
        left_out: 0,
        binned: None,
    });
    archive
}

pub fn without_room() -> Archive {
    let mut archive = lisbon();

    archive.ended = Some(Ended::Failed(FaultKind::NoRoom {
        needed: 437_000_000,
        free: 91_000_000,
    }));
    archive
}

pub fn taxes() -> Archive {
    let mimes = Mimes::load();
    let mut archive = Archive::of(PathBuf::from("/home/ines/Documents/Tax papers.zip"));
    let all = [
        (
            "2024/All.pdf",
            (18_000_000, 17_000_000),
            (2025, 2, 4),
            (18, 20),
        ),
        (
            "2025/All.pdf",
            (21_000_000, 20_000_000),
            (2026, 2, 9),
            (19, 2),
        ),
        (
            "Bank statements.pdf",
            (3_100_000, 2_900_000),
            (2026, 2, 9),
            (18, 44),
        ),
        ("Insurance.pdf", (820_000, 790_000), (2026, 1, 11), (10, 15)),
        ("Overview.ods", (61_000, 52_000), (2026, 2, 9), (19, 10)),
        (
            "Payslips.pdf",
            (1_400_000, 1_300_000),
            (2026, 1, 2),
            (8, 31),
        ),
    ];

    archive.tree.insert_batch(
        all.into_iter()
            .map(|(name, sizes, day, time)| {
                let (listed, kind) = of(name, sizes, day, time, &mimes);

                (
                    Listed {
                        is_locked: true,
                        ..listed
                    },
                    kind,
                )
            })
            .collect(),
    );
    archive.archive_bytes = 42_000_000;
    archive.locked = Some(LockedState {
        typed: Secret::of("ten letters"),
        ..LockedState::default()
    });
    arranged(archive)
}

pub fn diary() -> Archive {
    let mut archive = Archive::of(PathBuf::from("/home/ines/Documents/Diary.7z"));

    archive.archive_bytes = 12_000_000;
    archive.locked = Some(LockedState {
        names_hidden: true,
        typed: Secret::of("sesame"),
        is_wrong: true,
        ..LockedState::default()
    });
    archive
}

pub fn damaged() -> Archive {
    let mut archive = Archive::of(PathBuf::from("/home/ines/Downloads/Slides.zip"));

    archive.archive_bytes = 38_000_000;
    archive.fault = Some(FaultKind::Damaged);
    archive
}

pub fn previewed() -> Archive {
    let mut archive = lisbon();
    let path = PathBuf::from("Packing list.txt");

    let place = archive.tree.place_of(&path).unwrap();

    archive.is_chosen_anew(Chosen::only(place));
    archive.preview = Some(PreviewState {
        id: 1,
        name: "Packing list.txt".to_owned(),
        path,
        loading: false,
        content: PreviewContent::Text(
            "Passport\nComfortable shoes\nRain jacket\nAdapter".to_owned(),
        ),
    });
    archive
}

pub fn nothing_open() -> ArchiveApp {
    let mut app = with(Archive::default());
    let recent = |path: &str, kind: &str, hours_ago: i64| Recent {
        path: Path::new("/home/ines").join(path),
        kind: Some(Arc::from(kind)),
        opened: Some(jiff::Timestamp::now() - jiff::SignedDuration::from_hours(hours_ago)),
    };

    app.recent = vec![
        recent("Downloads/Lisbon spring.zip", "application/zip", 0),
        recent("Documents/Diary.7z", "application/x-7z-compressed", 24),
        recent(
            "Backups/website-backup.tar.zst",
            "application/x-zstd-compressed-tar",
            24 * 4,
        ),
    ];
    app
}

pub fn new_archive() -> ArchiveApp {
    let mut app = with(Archive::default());

    app.compress = Some(Compress::of(
        ["Garden plans", "Beds", "Notes.txt"]
            .map(|name| Path::new("/home/ines/Documents").join(name))
            .to_vec(),
        PathBuf::from("/home/ines/Documents"),
        "Garden plans".to_owned(),
    ));
    app
}

#[test]
fn extracting_an_archive_exposes_a_polite_progress_bar_with_its_percentage() {
    use vde_toolkit::{Offscreen, config::Settings, widgets::Measure};

    let mut window = Offscreen::of(
        with(extracting()),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(920, 560);

    let root = window.heard();
    let mut nodes = Vec::new();

    root.each(&mut |node| nodes.push(node.clone()));

    let bar = nodes
        .iter()
        .find(|node| node.role == vde_toolkit::aloud::Role::ProgressBar)
        .expect("extracting archive exposes a ProgressBar");
    let amount = bar.amount.as_ref().expect("ProgressBar has Amount");

    assert!(amount.now > 0.0 && amount.now <= 100.0, "{amount:?}");
    assert_eq!(amount.least, 0.0);
    assert_eq!(amount.most, 100.0);
    assert_eq!(bar.speaks, None);
}

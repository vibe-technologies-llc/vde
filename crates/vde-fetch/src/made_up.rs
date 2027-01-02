use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use parking_lot::Mutex;
use vde_fetching::DownloadLimits;

use crate::{
    app::{FetchApp, Message},
    behind::Behind,
    fetches::{
        Checksum, Details, Download, Event, Fetches, Found, Held, Number, Server, Speeds, Stand,
        Told, Why, Wish,
    },
    prefs::Prefs,
    rpc::{Inside, Row, Served, Wanted},
};

const ISO: [(f32, f32); 8] = [
    (0.0, 0.14),
    (0.14, 0.225),
    (0.25, 0.33),
    (0.375, 0.47),
    (0.5, 0.584),
    (0.625, 0.69),
    (0.75, 0.815),
    (0.875, 0.94),
];
const FILM: [(f32, f32); 8] = [
    (0.0, 0.034),
    (0.125, 0.15),
    (0.25, 0.276),
    (0.375, 0.393),
    (0.5, 0.521),
    (0.625, 0.652),
    (0.75, 0.769),
    (0.875, 0.89),
];
const ATLAS: [(f32, f32); 11] = [
    (0.0, 0.07),
    (0.09, 0.12),
    (0.15, 0.17),
    (0.2, 0.29),
    (0.33, 0.35),
    (0.41, 0.48),
    (0.55, 0.57),
    (0.61, 0.66),
    (0.72, 0.74),
    (0.8, 0.84),
    (0.91, 0.96),
];
const STORM: [(f32, f32); 8] = [
    (0.0, 0.09),
    (0.125, 0.2),
    (0.25, 0.34),
    (0.375, 0.41),
    (0.5, 0.57),
    (0.625, 0.69),
    (0.75, 0.77),
    (0.875, 0.9),
];
const SPEEDS: [u64; 24] = [
    120, 150, 158, 176, 190, 196, 205, 212, 208, 216, 222, 214, 200, 176, 190, 206, 214, 220, 226,
    232, 236, 232, 238, 240,
];
const MEGA: u64 = 1_000_000;

#[derive(Default)]
pub struct MadeUp {
    pub wished: Mutex<Vec<Wish>>,
    pub served: Mutex<Vec<Row>>,
    pub insides: Mutex<HashMap<Number, Inside>>,
    pub added: Mutex<Vec<Wanted>>,
}

impl Fetches for MadeUp {
    fn wishes(&self, wish: Wish) {
        does(&mut self.served.lock(), &wish);
        self.wished.lock().push(wish);
    }

    fn link_of(&self, number: Number) -> Option<String> {
        Some(format!("https://mirror.kestrel.example/{number}"))
    }

    fn browsers(&self) -> Vec<String> {
        vec!["Firefox".to_owned()]
    }
}

impl Served for MadeUp {
    fn rows(&self) -> Vec<Row> {
        self.served.lock().clone()
    }

    fn inside(&self, number: Number) -> Option<Inside> {
        self.insides.lock().get(&number).cloned()
    }

    fn adds(&self, wanted: Wanted) -> Option<Number> {
        let mut served = self.served.lock();

        let number = served.iter().map(|row| row.number).max().unwrap_or(0) + 1;
        let name = wanted.name.clone().unwrap_or_else(|| wanted.source.name());
        let stand = if wanted.is_paused {
            Stand::Paused
        } else {
            Stand::Waiting
        };

        served.push(Row {
            limits: wanted.limits,
            is_torrent: wanted.source.is_torrent(),
            folder: Arc::from(wanted.folder.as_path()),
            ..row(number, &name, stand)
        });
        self.added.lock().push(wanted);
        Some(number)
    }

    fn limits(&self, number: Number, limits: DownloadLimits) {
        for row in self
            .served
            .lock()
            .iter_mut()
            .filter(|row| row.number == number)
        {
            row.limits = limits;
        }
    }
}

pub fn row(number: Number, name: &str, stand: Stand) -> Row {
    Row {
        number,
        key: 0x2089_b05e_0000_0000 + number * 0x0101,
        name: name.to_owned(),
        folder: Arc::from(Path::new("/home/ines/Downloads")),
        stand,
        size: Some(34_896_138),
        done: 901_120,
        down: 15_158,
        up: 0,
        is_torrent: false,
        limits: DownloadLimits::default(),
        error_code: 0,
    }
}

fn does(rows: &mut Vec<Row>, wish: &Wish) {
    match wish {
        Wish::Pause(numbers) => {
            for row in rows.iter_mut().filter(|row| numbers.contains(&row.number)) {
                row.stand = Stand::Paused;
                row.down = 0;
            }
        }

        Wish::GoOn(numbers) => {
            for row in rows.iter_mut().filter(|row| numbers.contains(&row.number)) {
                row.stand = Stand::Downloading;
            }
        }

        Wish::Remove { numbers, .. } => rows.retain(|row| !numbers.contains(&row.number)),

        Wish::Move(number, to) => {
            if let Some(at) = rows.iter().position(|row| row.number == *number) {
                let moved = rows.remove(at);

                rows.insert((*to).min(rows.len()), moved);
            }
        }

        _ => {}
    }
}

impl MadeUp {
    pub fn takes(&self) -> Vec<Wish> {
        std::mem::take(&mut self.wished.lock())
    }
}

pub fn app_with(told: Told) -> (FetchApp, Arc<MadeUp>) {
    let engine = Arc::new(MadeUp::default());
    let given = Arc::clone(&engine);

    let behind =
        Behind::begun(|_| Ok::<_, std::convert::Infallible>(given as Arc<dyn Fetches>)).unwrap();
    let prefs = Prefs {
        folder: Some(PathBuf::from("/home/ines/Downloads")),
        ..Prefs::default()
    };

    behind.hears(Event::Told(told));
    (FetchApp::new(behind, prefs, Vec::new()), engine)
}

pub fn download(number: Number, name: &str, size: u64, stand: Stand) -> Download {
    Download {
        number,
        name: name.to_owned(),
        folder: Arc::from(Path::new("/home/ines/Downloads")),
        done: if stand.is_finished() { size } else { 0 },
        stand,
        size: Some(size),
        speed: 0,
        time_left: None,
        parts: Arc::from([]),
        is_torrent: false,
        has_files: false,
        limits: Speeds::default(),
    }
}

fn runs(
    (number, name): (Number, &str),
    size: u64,
    parts: &[(f32, f32)],
    (percent, speed, left): (u64, u64, u64),
) -> Download {
    Download {
        done: size / 100 * percent + size / 1000,
        speed: speed * MEGA,
        time_left: Some(Duration::from_secs(left)),
        parts: Arc::from(parts),
        ..download(number, name, size, Stand::Downloading)
    }
}

pub fn failed(short: &str, about: &str) -> Stand {
    Stand::Failed(Why {
        short: short.to_owned(),
        about: about.to_owned(),
    })
}

fn finished(ago: u64) -> Stand {
    Stand::Finished {
        at: SystemTime::now() - Duration::from_secs(ago),
    }
}

fn in_folder(name: &str, download: Download) -> Download {
    Download {
        folder: Arc::from(Path::new("/home/ines").join(name)),
        ..download
    }
}

pub fn usual() -> Vec<Download> {
    const DAY: u64 = 86_400;

    vec![
        in_folder(
            "Disk images",
            runs(
                (1, "kestrel-26.12-desktop.iso"),
                4_700 * MEGA,
                &ISO,
                (62, 190, 9),
            ),
        ),
        in_folder(
            "Videos",
            runs(
                (2, "Lighthouse documentary, uncut.mp4"),
                12_400 * MEGA,
                &FILM,
                (18, 64, 170),
            ),
        ),
        Download {
            is_torrent: true,
            has_files: true,
            ..runs(
                (3, "Open Harbour Atlas 2027"),
                38_000 * MEGA,
                &ATLAS,
                (41, 22, 1000),
            )
        },
        download(4, "harbour-map-tiles.tar.zst", 2_100 * MEGA, Stand::Waiting),
        Download {
            stand: Stand::Paused,
            ..runs(
                (5, "Storm over the pier, raw.7z"),
                6_200 * MEGA,
                &STORM,
                (44, 0, 0),
            )
        },
        download(
            6,
            "Rowing club photos 2026.zip",
            840 * MEGA,
            Stand::NeedsSignIn {
                host: "members.rowingclub.example".to_owned(),
            },
        ),
        download(7, "Seagulls.mp3", 5_100_000, finished(0)),
        download(8, "Ferry timetable 2027.pdf", 1_200_000, finished(60)),
        download(9, "The boat builder.epub", 3_800_000, finished(DAY)),
        download(10, "tidepool_3.2_amd64.deb", 71 * MEGA, finished(2 * DAY)),
    ]
}

pub fn full() -> Vec<Download> {
    let mut all = usual();
    let long = [
        runs(
            (
                20,
                "Harbour festival 2026, all three days, second camera, colours corrected, with the speech of the mayor.mp4",
            ),
            118_000 * MEGA,
            &FILM,
            (42, 41, 1680),
        ),
        runs(
            (
                21,
                "north-sea-weather-stations-hourly-measurements-1951-2026-with-corrections-final-v4.7z",
            ),
            9_600 * MEGA,
            &FILM,
            (18, 18, 420),
        ),
        runs(
            (22, "港の朝の音 第二集 完全版.mp3"),
            212 * MEGA,
            &STORM,
            (44, 9, 13),
        ),
        download(
            23,
            "Rowing club photos from the summer of 2026, full size, before they were sorted.zip",
            8_400 * MEGA,
            failed(
                "Server not found",
                "There is no server called members.rowingclub.example.",
            ),
        ),
        download(
            24,
            "Statutes and minutes of the harbour association from its founding until today.pdf",
            320 * MEGA,
            Stand::Waiting,
        ),
        download(25, "kestrel-26.12-server.iso", 1_900 * MEGA, Stand::Waiting),
        download(26, "Lighthouse at dusk.jpg", 4_200_000, Stand::Waiting),
        download(
            27,
            "Knots, splices and everything else a deck hand should know by heart.epub",
            18 * MEGA,
            Stand::Waiting,
        ),
        download(
            28,
            "Tide tables 2027, every harbour between the two capes.ods",
            2_400_000,
            Stand::Waiting,
        ),
        download(29, "README.txt", 4_000, Stand::Waiting),
    ];

    all.splice(1..1, long);
    all
}

pub fn told(downloads: Vec<Download>) -> Told {
    Told {
        speed: downloads.iter().map(|download| download.speed).sum(),
        downloads: Arc::new(downloads.into_iter().map(Arc::new).collect()),
    }
}

pub fn many(count: u64) -> Told {
    told(
        (0..count)
            .map(|number| {
                download(
                    number,
                    &format!("survey-sheet-{number:05}.tar.zst"),
                    40 * MEGA,
                    Stand::Waiting,
                )
            })
            .collect(),
    )
}

pub fn atlas() -> Arc<[Held]> {
    let held = |path: &str, size: u64, is_wanted| Held {
        path: PathBuf::from(path),
        size: size * MEGA,
        done: 0,
        is_wanted,
        is_padding: false,
    };

    Arc::from([
        held("Maps/North coast.png", 11_200, true),
        held("Maps/South coast.png", 10_000, true),
        held("Films/Across the strait.mp4", 9_100, true),
        held(
            "Films/Harbours from the air, north coast and islands.mp4",
            7_600,
            false,
        ),
        held("Read me first.pdf", 4, true),
    ])
}

pub fn details(number: Number, has_files: bool) -> Event {
    let server = |host: &str, connections, speed| Server {
        host: host.to_owned(),
        connections,
        speed: speed * MEGA,
    };

    Event::Details(Details {
        number,
        host: if has_files {
            String::new()
        } else {
            "mirror.kestrel.example".to_owned()
        },
        speeds: SPEEDS.iter().map(|speed| speed * MEGA).collect(),
        servers: Arc::from([
            server("mirror.kestrel.example", 4, 98),
            server("north.mirrors.example", 3, 71),
            server("files.birch.example", 1, 21),
        ]),
        files: if has_files { atlas() } else { Arc::from([]) },
        checksum: Checksum::CheckedWhenFinished,
    })
}

pub fn found(name: &str, size: u64, files: Arc<[Held]>) -> Found {
    Found {
        name: name.to_owned(),
        size: Some(size * MEGA),
        is_torrent: !files.is_empty(),
        files,
        people: 14,
    }
}

pub fn says(link: &str, found: Found) -> Message {
    Message::Heard(Event::Found(link.to_owned(), Ok(found)))
}

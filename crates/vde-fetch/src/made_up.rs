mod shelved;

use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use parking_lot::Mutex;
use vde_fetching::DownloadLimits;

pub use self::shelved::Shelved;
use crate::{
    app::{FetchApp, Message},
    behind::Behind,
    fetches::{
        Checksum, Details, Download, Event, Fetches, Filling, Found, Held, Number, Pace, Peer,
        Server, Speeds, Stand, Told, Why, Wish,
    },
    prefs::Prefs,
    rpc::{Inside, Row, Served, Wanted},
};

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

    fn paces(&self, _long: Duration, count: usize) -> Vec<Pace> {
        paces((262, 4), count)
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
        up: 0,
        time_left: None,
        is_torrent: false,
        has_files: false,
        limits: Speeds::default(),
    }
}

fn runs(
    (number, name): (Number, &str),
    size: u64,
    (percent, speed, left): (u64, u64, u64),
) -> Download {
    Download {
        done: size / 100 * percent + size / 1000,
        speed: speed * MEGA,
        time_left: Some(Duration::from_secs(left)),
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
            runs((1, "kestrel-26.12-desktop.iso"), 4_700 * MEGA, (62, 190, 9)),
        ),
        in_folder(
            "Videos",
            runs(
                (2, "Lighthouse documentary, uncut.mp4"),
                12_400 * MEGA,
                (18, 64, 170),
            ),
        ),
        Download {
            is_torrent: true,
            has_files: true,
            up: 4_200_000,
            ..runs(
                (3, "Open Harbour Atlas 2027"),
                38_000 * MEGA,
                (41, 22, 1000),
            )
        },
        download(4, "harbour-map-tiles.tar.zst", 2_100 * MEGA, Stand::Waiting),
        Download {
            stand: Stand::Paused,
            ..runs((5, "Storm over the pier, raw.7z"), 6_200 * MEGA, (44, 0, 0))
        },
        download(
            6,
            "Rowing photos 2026.zip",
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
            (42, 41, 1680),
        ),
        runs(
            (
                21,
                "north-sea-weather-stations-hourly-measurements-1951-2026-with-corrections-final-v4.7z",
            ),
            9_600 * MEGA,
            (18, 18, 420),
        ),
        runs(
            (22, "港の朝の音 第二集 完全版.mp3"),
            212 * MEGA,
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

pub fn paces((down, up): (u64, u64), count: usize) -> Vec<Pace> {
    let waves = |at: usize, seed: f32| {
        let at = at as f32 / count as f32;

        0.88 + 0.24 * (at * 5.6 + seed).sin() + 0.04 * (at * 19.0 + seed).sin()
    };

    (0..count)
        .map(|at| Pace {
            down: ((down * MEGA) as f32 * waves(at, 3.9)) as u64,
            up: ((up * MEGA) as f32 * waves(at, 0.4)) as u64,
        })
        .collect()
}

pub fn told(downloads: Vec<Download>) -> Told {
    Told {
        up: downloads.iter().map(|download| download.up).sum(),
        lately: paces((262, 4), 22).into(),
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
    let held = |path: &str, (size, percent): (u64, u64), is_wanted| Held {
        path: PathBuf::from(path),
        size: size * MEGA,
        done: size * MEGA / 100 * percent,
        is_wanted,
        is_padding: false,
    };

    Arc::from([
        held("Maps/North coast, sheets 1 to 40.zip", (11_200, 61), true),
        held("Maps/South coast, sheets 41 to 92.zip", (10_000, 4), true),
        held("Films/Across the strait.mp4", (9_100, 78), true),
        held(
            "Films/Harbours from the air, north coast and islands.mp4",
            (7_600, 0),
            false,
        ),
        held("Read me first.pdf", (4, 100), true),
    ])
}

pub fn peers() -> Arc<[Peer]> {
    [
        ("81.2.69.0", "qBittorrent", 100, 9_200, 0),
        ("203.0.113.40", "Transmission", 100, 6_100, 0),
        ("198.51.100.7", "Downloads", 63, 4_400, 2_800),
        ("192.0.2.118", "qBittorrent", 100, 1_900, 0),
        ("203.0.113.91", "Deluge", 38, 400, 1_100),
        ("2001:db8:85a3::8a2e:370:7334", "", 12, 0, 300),
    ]
    .map(|(address, program, percent_held, down, up)| Peer {
        address: address.to_owned(),
        program: program.to_owned(),
        percent_held,
        down: down * 1000,
        up: up * 1000,
    })
    .into()
}

fn pieces(size: u64) -> (Vec<Range<u64>>, Vec<Filling>) {
    const PIECES: u64 = 343;

    let begins = |piece: u64| (u128::from(piece) * u128::from(size) / u128::from(PIECES)) as u64;
    let chance = |piece: u64| piece.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 57;

    let there = (0..PIECES)
        .filter(|piece| chance(*piece) < 52)
        .map(|piece| begins(piece)..begins(piece + 1))
        .collect();
    let filling = (0..PIECES)
        .filter(|piece| chance(*piece) >= 124)
        .map(|piece| Filling {
            at: begins(piece),
            until: begins(piece + 1),
            server: None,
        })
        .collect();

    (there, filling)
}

fn parts(size: u64) -> (Vec<Range<u64>>, Vec<Filling>) {
    const SERVERS: [usize; 8] = [0, 0, 1, 0, 1, 2, 0, 1];

    let eighth = size / SERVERS.len() as u64;
    let filled = [48, 54, 59, 58, 63, 67, 65, 60];

    SERVERS
        .into_iter()
        .zip(filled)
        .enumerate()
        .map(|(at, (server, percent))| {
            let start = at as u64 * eighth;
            let reached = start + eighth / 100 * percent;

            (
                start..reached,
                Filling {
                    at: reached,
                    until: start + eighth,
                    server: Some(server),
                },
            )
        })
        .unzip()
}

pub fn details(number: Number, has_files: bool) -> Event {
    let server = |host: &str, connections, speed| Server {
        host: host.to_owned(),
        connections,
        speed: speed * MEGA,
    };
    let size = usual()
        .into_iter()
        .find(|download| download.number == number)
        .and_then(|download| download.size)
        .unwrap_or_default();
    let (there, filling) = if has_files { pieces(size) } else { parts(size) };

    Event::Details(Details {
        number,
        host: if has_files {
            String::new()
        } else {
            "mirror.kestrel.example".to_owned()
        },
        last_minute: paces(if has_files { (22, 4) } else { (190, 0) }, 60).into(),
        there: there.into(),
        filling: filling.into(),
        servers: if has_files {
            Arc::from([])
        } else {
            Arc::from([
                server("mirror.kestrel.example", 4, 98),
                server("north.mirrors.example", 3, 71),
                server("files.birch.example", 1, 21),
            ])
        },
        peers: if has_files { peers() } else { Arc::from([]) },
        known_people: 14,
        sent: 6_100 * MEGA,
        files: if has_files { atlas() } else { Arc::from([]) },
        checksum: if has_files {
            Checksum::NotGiven
        } else {
            Checksum::CheckedWhenFinished
        },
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

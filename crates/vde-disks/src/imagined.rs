use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use vde_drives::{
    Disk, Free, Health, Holds, Kind, Part, Piece, Readings, Speed, Spot, Test, Verdict,
};

use crate::{
    bench::{Seen, Underway},
    history::History,
    measured::{Measured, Tested},
    tests::{GIGABYTE, readings, seen},
};

const MEGABYTE: u64 = 1_000_000;
const TERABYTE: u64 = 1000 * GIGABYTE;

struct Lies {
    name: &'static str,
    format: &'static str,
    at: &'static str,
    used: u64,
    size: u64,
    lock: Option<bool>,
}

fn lies(name: &'static str, format: &'static str, at: &'static str, used: u64, size: u64) -> Lies {
    Lies {
        name,
        format,
        at,
        used,
        size,
        lock: None,
    }
}

impl Lies {
    fn locked(self, is_open: bool) -> Self {
        Self {
            lock: Some(is_open),
            ..self
        }
    }
}

fn disk_of(
    key: &str,
    (name, kind, size): (&str, Kind, u64),
    all: Vec<Lies>,
    used: &mut HashMap<PathBuf, (u64, u64)>,
) -> Disk {
    let mut start = MEGABYTE;
    let mut pieces = Vec::new();

    for (place, lies) in all.into_iter().enumerate() {
        let holds = match (lies.format, lies.lock) {
            (_, Some(false)) => Holds::Locked,
            ("", None) => Holds::Nothing,
            ("swap", _) => Holds::Swap { is_used: true },
            (format, _) => Holds::Files(format.to_owned()),
        };
        let device = format!("{key}{}", place + 1);

        let mut part = Part::imagined(&device, place as u32 + 1, start, lies.size, holds)
            .identified_by(&format!("2f6a-{}", place + 1));

        part.label = lies.name.to_owned();
        part.is_encrypted = lies.lock.is_some();

        if !lies.at.is_empty() {
            part.at = vec![PathBuf::from(lies.at)];
        }

        if matches!(part.holds, Holds::Files(_)) {
            used.insert(part.device.clone(), (lies.used, lies.size));
        }

        start += lies.size;
        pieces.push(Piece::Part(Box::new(part)));
    }

    if size > start + GIGABYTE {
        pieces.push(Piece::Free(Free {
            start,
            size: size - start,
            is_inside: false,
        }));
    }

    let mut disk = Disk::imagined(key, name, kind, size, pieces);

    disk.serial = format!("SERIAL-{key}");
    disk
}

fn health(verdict: Verdict, warmth: f64, hours: u64, test: Test) -> Health {
    let mut health = Health::imagined(verdict);

    health.warmth = Some(warmth);
    health.worked = Some(Duration::from_secs(hours * 3600));
    health.test = test;
    health
}

pub fn drives(is_very_full: bool) -> Seen {
    let mut used = HashMap::new();
    let gigabytes = |many: u64| many * GIGABYTE;

    let of_norden = if is_very_full {
        vec![
            lies("Boot", "vfat", "/boot", 100 * MEGABYTE, gigabytes(1)),
            lies("System", "btrfs", "/", gigabytes(61), gigabytes(120)),
            lies(
                "Norðurljós – Ljósmyndasafn og kvikmyndir 2019–2026",
                "ext4",
                "/mnt/norðurljós-ljósmyndasafn",
                gigabytes(588),
                gigabytes(600),
            ),
            lies(
                "Заметки о путешествиях и морских картах",
                "ext4",
                "/mnt/notes",
                gigabytes(44),
                gigabytes(90),
            ),
            lies("Home", "btrfs", "/home", gigabytes(402), gigabytes(520)).locked(true),
            lies("Swap", "swap", "", 0, gigabytes(32)),
            lies(
                "Games",
                "ext4",
                "/mnt/games",
                gigabytes(186),
                gigabytes(200),
            ),
            lies("Windows", "ntfs", "", gigabytes(118), gigabytes(160)),
            lies(
                "Windows recovery environment",
                "ntfs",
                "",
                900 * MEGABYTE,
                1200 * MEGABYTE,
            ),
            lies("Vault", "", "", 0, gigabytes(80)).locked(false),
            lies(
                "Clipwright scratch and proxy files",
                "xfs",
                "/mnt/scratch",
                gigabytes(38),
                gigabytes(60),
            ),
            lies(
                "Photos",
                "exfat",
                "/mnt/photos",
                gigabytes(31),
                gigabytes(40),
            ),
            lies(
                "Backup of the old laptop",
                "ext4",
                "",
                gigabytes(22),
                gigabytes(30),
            ),
            lies("Test", "f2fs", "", 0, gigabytes(8)),
        ]
    } else {
        vec![
            lies("Boot", "vfat", "/boot", 100 * MEGABYTE, 500 * MEGABYTE),
            lies("System", "btrfs", "/", gigabytes(61), gigabytes(120)),
            lies("Home", "btrfs", "/home", gigabytes(540), gigabytes(900)).locked(true),
            lies("Swap", "swap", "", 0, gigabytes(32)),
            lies(
                "Games",
                "ext4",
                "/mnt/games",
                gigabytes(463),
                gigabytes(500),
            ),
            lies("Windows", "ntfs", "", gigabytes(171), gigabytes(250)),
            lies("Recovery", "ntfs", "", 900 * MEGABYTE, 1200 * MEGABYTE),
            lies(
                "Photos",
                "exfat",
                "/mnt/photos",
                gigabytes(38),
                gigabytes(120),
            ),
        ]
    };

    let mut norden = disk_of(
        "nvme0n1p",
        ("Norden M2", Kind::Nvme, 2 * TERABYTE),
        of_norden,
        &mut used,
    );
    let mut boreal = disk_of(
        "sda",
        ("Boreal Red", Kind::Spinning, 4 * TERABYTE),
        vec![
            lies(
                "Archive",
                "ext4",
                "/mnt/archive",
                gigabytes(1900),
                3 * TERABYTE,
            ),
            lies("Vault", "", "", 0, gigabytes(500)).locked(false),
        ],
        &mut used,
    );
    let mut kestrel = disk_of(
        "sdb",
        ("Kestrel S3", Kind::Solid, TERABYTE),
        vec![lies(
            "Projects",
            "ext4",
            "/mnt/projects",
            gigabytes(412),
            gigabytes(1000),
        )],
        &mut used,
    );

    norden.health = Some(health(Verdict::Good, 41.0, 8_412, Test::Passed));
    boreal.health = Some(health(Verdict::Failing, 47.0, 31_804, Test::Failed));
    kestrel.health = Some(health(Verdict::Good, 34.0, 1_902, Test::Never));

    if let Some(health) = &mut boreal.health {
        health.bad_sectors = 214;
    }

    let mut disks = vec![norden, boreal, kestrel];

    if is_very_full {
        disks.push(disk_of(
            "sdc",
            (
                "Harbour Professional Archive Drive 16",
                Kind::Spinning,
                16 * TERABYTE,
            ),
            vec![
                lies(
                    "Long-term archive",
                    "btrfs",
                    "/mnt/archive-2",
                    gigabytes(9100),
                    16 * TERABYTE,
                )
                .locked(true),
            ],
            &mut used,
        ));
    }

    disks.extend([
        disk_of(
            "sdd",
            ("Pocket", Kind::Stick, gigabytes(64)),
            vec![lies(
                "Transfer",
                "exfat",
                "/media/transfer",
                gigabytes(14),
                gigabytes(64),
            )],
            &mut used,
        ),
        disk_of(
            "sde",
            ("Camera card", Kind::Card, gigabytes(128)),
            vec![lies(
                "Pictures",
                "exfat",
                "/media/pictures",
                gigabytes(121),
                gigabytes(128),
            )],
            &mut used,
        ),
    ]);

    Seen {
        disks,
        used,
        ..seen()
    }
}

pub fn drive(name: &str) -> Disk {
    drives(false)
        .disks
        .into_iter()
        .find(|disk| disk.name == name)
        .unwrap()
}

pub fn blank_stick() -> Seen {
    let mut seen = drives(false);

    for disk in &mut seen.disks {
        if disk.name == "Pocket" {
            disk.pieces = vec![Piece::Free(Free {
                start: MEGABYTE,
                size: disk.size - MEGABYTE,
                is_inside: false,
            })];
        }
    }

    seen
}

pub fn with_a_closed_archive() -> Seen {
    let mut seen = drives(false);

    for disk in &mut seen.disks {
        for piece in &mut disk.pieces {
            if let Piece::Part(part) = piece
                && part.label == "Archive"
            {
                part.at.clear();
            }
        }
    }

    seen
}

pub fn readings_of(disk: &Disk) -> Readings {
    let is_failing = disk.name == "Boreal Red";

    Readings {
        life_used: Some(if is_failing { 71 } else { 2 }),
        spare: (!is_failing).then_some(100),
        was_written: Some(if is_failing {
            41_800 * GIGABYTE
        } else {
            18_600 * GIGABYTE
        }),
        was_read: Some(96_200 * GIGABYTE),
        errors: Some(if is_failing { 1_382 } else { 0 }),
        cut_off: Some(29),
        ..readings()
    }
}

pub fn past_of(disk: &Disk) -> History {
    const DAYS: u64 = 182;
    const EVERY: u64 = 7;
    const BEGINS_AT: f64 = 0.55;

    let now = readings_of(disk);
    let bad = disk.health.as_ref().map_or(0, |health| health.bad_sectors);
    let mut history = History::default();

    for day in (0..=DAYS).step_by(EVERY as usize) {
        let share = day as f64 / DAYS as f64;
        let risen = ((share - BEGINS_AT).max(0.0) / (1.0 - BEGINS_AT)).powf(1.7);
        let part = |all: u64, grown: f64| (all as f64 * (1.0 - grown * (1.0 - share))) as u64;
        let mut then = disk.clone();

        if let Some(health) = &mut then.health {
            health.bad_sectors = (bad as f64 * (0.07 + 0.93 * risen)) as u64;
            health.warmth = health
                .warmth
                .map(|warmth| warmth + (day as f64 * 0.9).sin() * 3.0);
            health.worked = health
                .worked
                .map(|worked| worked.mul_f64(0.87 + 0.13 * share));
        }

        history.learns(
            &then,
            &Readings {
                life_used: now.life_used.map(|used| used - (6.0 * (1.0 - share)) as u8),
                was_written: now.was_written.map(|all| part(all, 0.05)),
                was_read: now.was_read.map(|all| part(all, 0.09)),
                errors: now.errors.map(|all| (all as f64 * risen) as u64),
                cut_off: now.cut_off.map(|all| part(all, 0.1)),
                ..now.clone()
            },
            20_000 + day,
        );
    }

    history
}

fn speed_of(disk: &Disk, is_former: bool) -> Speed {
    const READS: u8 = 100;

    let is_spinning = disk.kind == Kind::Spinning;

    Speed {
        reads: (0..READS)
            .map(|number| {
                let at = f32::from(number) / f32::from(READS - 1);
                let fallen = f64::from(at).powf(1.5);
                let wave = (f64::from(number) * 0.7).sin();

                let bytes_a_second = if is_spinning {
                    let stumbles = match number {
                        70..75 => 0.42,
                        83..87 => 0.55,
                        _ => 1.0,
                    };

                    if is_former {
                        (188.0 - 88.0 * fallen + wave * 2.0) * 1e6
                    } else {
                        (184.0 - 92.0 * fallen + wave * 2.4) * 1e6 * stumbles
                    }
                } else {
                    3.42e9 - f64::from(at) * 4e8 + wave * 9e7
                };

                Spot { bytes_a_second, at }
            })
            .collect(),
        answers_after: Some(Duration::from_micros(if is_spinning { 14_000 } else { 74 })),
        writes_at: Some(if is_spinning { 151e6 } else { 1.86e9 }),
    }
}

pub fn measured() -> Measured {
    const DAY: u64 = 24 * 60 * 60;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut measured = Measured::default();

    for name in ["Norden M2", "Boreal Red", "Kestrel S3"] {
        let disk = drive(name);

        for (at, is_former) in [(now - 112 * DAY, true), (now, false)] {
            measured.gains(
                &disk,
                Tested {
                    speed: speed_of(&disk, is_former),
                    at,
                },
            );
        }
    }

    measured
}

pub fn writing(share: f32) -> Underway {
    let whole = 128 * GIGABYTE / 10;
    let samples = (share * 200.0) as u16;

    Underway {
        number: 1,
        disk: drive("Pocket").id().to_owned(),
        what: crate::words::doing_writes("Pocket", "aurora-44-live.iso"),
        share: Some(share),
        told: Some(((f64::from(share) * whole as f64) as u64, whole)),
        left: Some(Duration::from_secs(170)),
        can_be_stopped: true,
        is_an_image_written: true,
        pace: (0..samples)
            .map(|sample| {
                let wave = (f64::from(sample) * 0.35).sin() * 5e6;

                (f32::from(sample) / 200.0, 39e6 + wave)
            })
            .collect::<Vec<_>>()
            .into(),
    }
}

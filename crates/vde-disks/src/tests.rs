use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Duration};

use vde_core::{Key, KeyEvent, Modifiers, Secret, Stroke};
use vde_drives::{
    Abilities, Deed, Disk, Error, Format, Free, Health, Holds, Image, Kind, OwnErase, OwnErases,
    Part, Piece, Reading, Readings, Resizes, Speed, Spot, Table, Test, Unit, Verdict,
};
use vde_toolkit::{Offscreen, Stepping, config::Settings, widgets::Measure};

use crate::{
    app::{Disks, Message, Page},
    asking::{Asks, Erase, Erasing, Filling, Moving, OwnErasing, Place, Resizing},
    bench::{Errand, Finished, Outcome, Seen, Underway},
    history::History,
    sizing::{MEBIBYTE, Sizing},
};

pub const GIGABYTE: u64 = 1_000_000_000;
const MEGABYTE: u64 = 1_000_000;

fn format(name: &str, grows: Resizes, shrinks: Resizes) -> Format {
    Format {
        name: name.to_owned(),
        is_missing: None,
        is_checked: true,
        is_mended: true,
        grows,
        shrinks,
    }
}

fn with<T>(mut made: T, change: impl FnOnce(&mut T)) -> T {
    change(&mut made);
    made
}

fn health(verdict: Verdict, warmth: f64) -> Health {
    with(Health::imagined(verdict), |health| {
        health.warmth = Some(warmth);
        health.worked = Some(Duration::from_secs(8_412 * 3600));
        health.test = Test::Passed;
    })
}

fn files(format: &str) -> Holds {
    Holds::Files(format.to_owned())
}

pub fn closed(part: Part) -> Part {
    with(part, |part| part.at.clear())
}

fn of_the_machine() -> Disk {
    let boot = with(
        Part::imagined("a1", 1, MEGABYTE, 512 * MEGABYTE, files("vfat")),
        |boot| boot.at = vec![PathBuf::from("/boot/efi")],
    );
    let system = with(
        Part::imagined("a2", 2, 513 * MEGABYTE, 256 * GIGABYTE, files("btrfs")),
        |system| system.at = vec![PathBuf::from("/")],
    );
    let home = with(
        Part::imagined("a3", 3, 257 * GIGABYTE, 743 * GIGABYTE, files("btrfs")),
        |home| {
            home.label = "Home".to_owned();
            home.is_encrypted = true;
            home.at = vec![PathBuf::from("/home")];
        },
    );

    let pieces = [boot, system, home]
        .into_iter()
        .map(|part| Piece::Part(Box::new(part)))
        .collect();

    with(
        Disk::imagined("a", "Norden M2 1 TB", Kind::Nvme, 1000 * GIGABYTE, pieces),
        |disk| disk.health = Some(health(Verdict::Good, 36.0)),
    )
}

fn large() -> Disk {
    let archive = with(
        Part::imagined("b1", 1, MEGABYTE, 3000 * GIGABYTE, files("ext4")),
        |archive| {
            archive.label = "Archive".to_owned();
            archive.at = vec![PathBuf::from("/mnt/archive")];
        },
    );
    let vault = with(
        Part::imagined("b2", 2, 3001 * GIGABYTE, 500 * GIGABYTE, Holds::Locked),
        |vault| {
            vault.name = "Vault".to_owned();
            vault.is_encrypted = true;
        },
    );
    let free = Free {
        start: 3501 * GIGABYTE,
        size: 499 * GIGABYTE,
        is_inside: false,
    };

    let pieces = vec![
        Piece::Part(Box::new(archive)),
        Piece::Part(Box::new(vault)),
        Piece::Free(free),
    ];

    with(
        Disk::imagined("b", "Boreal 4 TB", Kind::Spinning, 4000 * GIGABYTE, pieces),
        |disk| {
            disk.health = Some(health(Verdict::Watch, 31.0));
            disk.own_erases = OwnErases {
                ways: vec![
                    OwnErase::Ata {
                        is_enhanced: false,
                        minutes: 410,
                    },
                    OwnErase::Ata {
                        is_enhanced: true,
                        minutes: 410,
                    },
                ],
                is_frozen: false,
            };
        },
    )
}

fn stick() -> Disk {
    let transfer = with(
        Part::imagined("c1", 1, MEGABYTE, 64 * GIGABYTE, files("exfat")),
        |transfer| transfer.label = "Transfer".to_owned(),
    );
    let pieces = vec![Piece::Part(Box::new(transfer))];

    with(
        Disk::imagined("c", "Pocket 64 GB", Kind::Stick, 64 * GIGABYTE, pieces),
        |disk| disk.table = Some(Table::Mbr),
    )
}

pub fn seen() -> Seen {
    Seen {
        is_reached: true,
        is_known: true,
        disks: vec![of_the_machine(), large(), stick()],
        jobs: Vec::new(),
        used: [
            ("a1", 120 * MEGABYTE, 512 * MEGABYTE),
            ("a2", 88 * GIGABYTE, 256 * GIGABYTE),
            ("a3", 261 * GIGABYTE, 743 * GIGABYTE),
            ("b1", 1900 * GIGABYTE, 3000 * GIGABYTE),
            ("c1", 14 * GIGABYTE, 64 * GIGABYTE),
        ]
        .into_iter()
        .map(|(device, used, whole)| (PathBuf::from("/imagined").join(device), (used, whole)))
        .collect::<HashMap<_, _>>(),
        abilities: Abilities {
            formats: vec![
                format("ext4", Resizes::Always, Resizes::WhileClosed),
                format("btrfs", Resizes::Always, Resizes::Always),
                format("exfat", Resizes::Never, Resizes::Never),
                format("vfat", Resizes::WhileClosed, Resizes::WhileClosed),
                format("ntfs", Resizes::WhileClosed, Resizes::WhileClosed),
                Format {
                    is_missing: Some("mkfs.xfs".to_owned()),
                    ..format("xfs", Resizes::Always, Resizes::Never)
                },
            ],
        },
    }
}

pub fn readings() -> Readings {
    let reading = |name: &str, value, unit| Reading {
        name: name.to_owned(),
        score: 100,
        worst: 100,
        threshold: 10,
        is_failing: false,
        value,
        unit,
    };

    Readings {
        life_used: Some(2),
        spare: Some(100),
        was_read: Some(31_400 * GIGABYTE),
        was_written: Some(18_700 * GIGABYTE),
        begun: Some(1_204),
        cut_off: Some(17),
        errors: Some(0),
        all: vec![
            reading("power-on-hours", 8_412 * 3600 * 1000, Unit::Milliseconds),
            reading("temperature-celsius-2", 309_150, Unit::Millikelvin),
            reading("reallocated-sector-count", 0, Unit::Sectors),
            reading("spin-up-time", 21, Unit::Milliseconds),
        ],
    }
}

pub fn speed() -> Speed {
    const READS: u8 = 48;

    Speed {
        reads: (0..READS)
            .map(|number| {
                let at = f32::from(number) / f32::from(READS - 1);
                let wave = (f64::from(number) * 0.7).sin() * 90e6;

                Spot {
                    bytes_a_second: 3.42e9 - f64::from(at) * 4e8 + wave,
                    at,
                }
            })
            .collect(),
        answers_after: Some(Duration::from_micros(74)),
        writes_at: Some(1.86e9),
    }
}

pub fn disk(name: &str) -> Disk {
    seen()
        .disks
        .into_iter()
        .find(|disk| disk.name.starts_with(name))
        .unwrap()
}

pub fn part_of(name: &str, number: usize) -> Part {
    disk(name).parts()[number].clone()
}

pub fn writing() -> Asks {
    Asks::Erases(Erasing {
        what: Erase::Image(
            Box::new(disk("Pocket")),
            PathBuf::from("/x/Win11_English_x64.iso"),
            Image::Disc,
        ),
        typed: String::new(),
    })
}

fn window() -> Offscreen<Disks> {
    let mut window = Offscreen::of(
        Disks::default(),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    window.says(Message::Seen(Arc::new(seen())));
    window
}

fn chosen(window: &Offscreen<Disks>) -> (String, u64) {
    let disk = window.app().disk().unwrap();
    let piece = window.app().piece(disk).unwrap();

    (disk.name.clone(), crate::view::start_of(piece))
}

fn pressed(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        on_a_latin_layout: None,
        modifiers: Modifiers::NONE,
        text: String::new(),
        shifted: None,
        stroke: Stroke::Press,
    }
}

#[test]
fn the_keys_walk_over_the_drives_and_over_what_is_on_them() {
    let mut window = window();

    assert_eq!(
        chosen(&window),
        ("Norden M2 1 TB".to_owned(), 257 * GIGABYTE)
    );

    window.types(&pressed(Key::Left));

    assert_eq!(chosen(&window).1, 513 * MEGABYTE);

    window.types(&pressed(Key::Down));
    window.types(&pressed(Key::Right));
    window.types(&pressed(Key::Right));
    window.types(&pressed(Key::Right));

    assert_eq!(chosen(&window), ("Boreal 4 TB".to_owned(), 3501 * GIGABYTE));

    window.types(&pressed(Key::Down));
    window.types(&pressed(Key::Down));

    assert_eq!(chosen(&window).0, "Pocket 64 GB");
}

#[test]
fn a_drive_that_is_taken_out_gives_way_to_another() {
    let mut window = window();
    let stick = disk("Pocket");

    window.says(Message::Chooses(stick.id().to_owned()));

    assert_eq!(chosen(&window).0, "Pocket 64 GB");

    let mut left = seen();

    left.disks.pop();
    window.says(Message::Seen(Arc::new(left)));

    assert_eq!(chosen(&window).0, "Norden M2 1 TB");
}

#[test]
fn nothing_is_erased_until_its_name_was_typed() {
    let seen = seen();
    let filling = |typed: &str| {
        Asks::Fills(Filling {
            typed: typed.to_owned(),
            ..Filling::of(Place::Part(Box::new(part_of("Pocket", 0))), &seen)
        })
    };

    assert!(!filling("").can_be_done(&seen));
    assert!(!filling("transfer").can_be_done(&seen));
    assert!(filling("Transfer").can_be_done(&seen));
    assert!(!writing().can_be_done(&seen));

    let Asks::Erases(erasing) = writing() else {
        unreachable!()
    };
    let is_meant = Asks::Erases(Erasing {
        typed: "Pocket 64 GB".to_owned(),
        ..erasing
    });

    assert!(is_meant.can_be_done(&seen));
}

#[test]
fn a_dialog_that_may_not_go_on_stays_open() {
    let mut window = window();

    window.says(Message::Asks(Box::new(writing())));
    window.says(Message::Does);

    assert!(window.app().asking.is_some());

    window.says(Message::NotNow);

    assert!(window.app().asking.is_none());
}

#[test]
fn a_passphrase_has_to_be_typed_twice_alike() {
    let seen = seen();
    let free = Free {
        start: 3501 * GIGABYTE,
        size: 499 * GIGABYTE,
        is_inside: false,
    };

    let filling = |first: &str, second: &str| {
        Asks::Fills(Filling {
            is_encrypted: true,
            passphrase: [Secret::of(first), Secret::of(second)],
            ..Filling::of(Place::Free(Box::new(disk("Boreal")), free), &seen)
        })
    };

    assert!(!filling("", "").can_be_done(&seen));
    assert!(!filling("harbour", "harbor").can_be_done(&seen));
    assert!(filling("harbour", "harbour").can_be_done(&seen));
}

#[test]
fn a_stick_is_offered_a_format_every_computer_reads_and_a_drive_one_of_linux() {
    let seen = seen();
    let free = Free {
        start: 0,
        size: GIGABYTE,
        is_inside: false,
    };

    assert_eq!(
        Filling::of(Place::Part(Box::new(part_of("Pocket", 0))), &seen).format,
        "exfat"
    );
    assert_eq!(
        Filling::of(Place::Free(Box::new(disk("Boreal")), free), &seen).format,
        "ext4"
    );
}

#[test]
fn a_part_is_resized_between_what_it_holds_and_what_is_free_behind_it() {
    let mut seen = seen();
    let archive = part_of("Boreal", 0);

    let resizing = Resizing::of(&archive, &seen);

    assert!(
        resizing.is_none(),
        "an open ext4 neither shrinks nor grows into another part"
    );

    let closed = closed(archive);
    let resizing = Resizing::of(&closed, &seen).unwrap();

    assert!(resizing.sizing.least > 1900 * GIGABYTE && resizing.sizing.least < 2200 * GIGABYTE);
    assert_eq!(resizing.sizing.most, closed.size);

    seen.disks[1].pieces.remove(1);
    seen.disks[1].pieces[1] = Piece::Free(Free {
        start: 3001 * GIGABYTE,
        size: 999 * GIGABYTE,
        is_inside: false,
    });

    let resizing = Resizing::of(&closed, &seen).unwrap();

    assert_eq!(resizing.sizing.most, 3999 * GIGABYTE);
}

#[test]
fn an_unlocked_part_is_never_offered_a_size_its_lock_alone_would_fill() {
    const HEAD: u64 = 16 << 20;

    let mut seen = seen();
    let unlocked = Part::imagined("e1", 1, MEGABYTE, 8 * GIGABYTE, files("ext4"));
    let unlocked = unlocked.unlocked_behind(HEAD);

    let of_unknown_use = Resizing::of(&unlocked, &seen).unwrap();

    assert!(of_unknown_use.sizing.least > HEAD);

    seen.used
        .insert(unlocked.device.clone(), (GIGABYTE, 8 * GIGABYTE));

    let of_known_use = Resizing::of(&unlocked, &seen).unwrap();

    assert!(of_known_use.sizing.least > HEAD + GIGABYTE);
}

#[test]
fn a_wrong_passphrase_is_asked_for_again() {
    let mut window = window();
    let vault = part_of("Boreal", 1);

    window.says(Message::Finished(Finished {
        errand: Errand::Does(Deed::Unlock(Box::new(vault), Secret::of("harbour"))),
        outcome: Arc::new(Outcome::Failed(Error::WrongPassphrase)),
    }));

    assert!(matches!(
        window.app().asking,
        Some(Asks::Unlocks { is_wrong: true, .. })
    ));
}

#[test]
fn a_drive_whose_life_is_used_up_is_worth_watching() {
    let mut window = window();
    let machine = disk("Norden");

    assert_eq!(window.app().verdict(&machine), Some(Verdict::Good));

    window.says(Message::Readings(
        machine.id().to_owned(),
        Readings {
            life_used: Some(100),
            ..readings()
        },
    ));

    assert_eq!(window.app().verdict(&machine), Some(Verdict::Watch));
}

#[test]
fn the_thorough_self_test_is_offered_beside_the_short_one_until_one_runs() {
    let mut window = window();

    window.is_sized(980, 1200);
    window.says(Message::Goes(Page::Health));

    let drawn = |window: &Offscreen<Disks>| format!("{:?}", window.shapes());
    let offered = drawn(&window);

    assert!(offered.contains("Run short test"));
    assert!(offered.contains("Run extended test"));

    let mut tested = seen();

    tested.disks[0].health.as_mut().unwrap().test = Test::Goes { left: 30 };
    window.says(Message::Seen(Arc::new(tested)));

    assert!(!drawn(&window).contains("Run extended test"));
    assert!(drawn(&window).contains("Self-test running, 70% complete"));
}

#[test]
fn what_changed_over_the_months_is_shown_once_it_is_known() {
    let mut window = window();
    let machine = disk("Norden");
    let mut history = History::default();

    history.learns(&machine, &readings(), 100);
    history.learns(
        &machine,
        &Readings {
            life_used: Some(6),
            ..readings()
        },
        250,
    );
    window.is_sized(980, 1200);
    window.says(Message::Readings(machine.id().to_owned(), readings()));
    window.says(Message::Goes(Page::Health));

    assert!(!format!("{:?}", window.shapes()).contains("Change in"));

    window.says(Message::Remembered(history));

    let drawn = format!("{:?}", window.shapes());

    assert!(drawn.contains("Change in 5 months"));
    assert!(drawn.contains("+4"));
}

#[test]
fn work_on_a_drive_is_shown_on_its_page_alone() {
    let mut window = window();
    let (machine, stick) = (disk("Norden"), disk("Pocket"));

    window.says(Message::Underway(vec![Underway {
        number: 7,
        disk: stick.id().to_owned(),
        what: "Writing".to_owned(),
        share: Some(0.4),
        told: None,
        left: None,
        can_be_stopped: true,
    }]));

    assert!(window.app().is_busy(&stick));
    assert!(!window.app().is_busy(&machine));
}

#[test]
fn escape_goes_back_from_the_numbers() {
    let mut window = window();

    window.says(Message::Goes(Page::Health));
    window.types(&pressed(Key::Escape));

    assert_eq!(window.app().page, Page::Drive);
}

#[test]
fn a_size_is_typed_as_it_is_written_and_stays_within_its_bounds() {
    let sizing = Sizing::of(500 * GIGABYTE, 200 * GIGABYTE, 743_213_000_000);

    assert_eq!(
        sizing.typed("743.21".to_owned()).size(),
        Some(743_213_000_000)
    );
    assert_eq!(sizing.typed("200".to_owned()).size(), Some(200 * GIGABYTE));
    assert_eq!(sizing.typed("100".to_owned()).size(), None);
    assert_eq!(sizing.typed("much".to_owned()).size(), None);

    let typed = sizing.typed("300".to_owned()).size().unwrap();

    assert!(typed.abs_diff(300 * GIGABYTE) < MEBIBYTE && typed.is_multiple_of(MEBIBYTE));
}

#[test]
fn the_side_buttons_go_back_to_the_drive_and_page_that_was_open() {
    let mut window = window();
    let shown = |window: &Offscreen<Disks>| {
        let app = window.app();

        (app.disk().unwrap().id().to_owned(), app.page)
    };

    let first = shown(&window);
    let other = window.app().seen.disks.last().unwrap().id().to_owned();

    window.says(Message::Goes(Page::Health));
    window.says(Message::Chooses(other.clone()));

    for (stepping, expected) in [
        (Stepping::Back, (first.0.clone(), Page::Health)),
        (Stepping::Back, first.clone()),
        (Stepping::Forward, (first.0.clone(), Page::Health)),
        (Stepping::Forward, (other, Page::Drive)),
    ] {
        window.says(Message::Steps(stepping));

        assert_eq!(shown(&window), expected);
    }
}

#[test]
fn a_part_is_moved_only_into_free_space_beside_it_and_never_on_the_drive_of_the_system() {
    let seen = seen();
    let boreal = disk("Boreal");
    let vault = part_of("Boreal", 1);

    assert!(Moving::of(&boreal, &part_of("Boreal", 0), None).is_none());
    assert!(Moving::of(&disk("Norden"), &part_of("Norden", 1), None).is_none());

    let moving = Moving::of(&boreal, &vault, None).unwrap();

    assert!(!Asks::Moves(moving.clone()).can_be_done(&seen));

    let moved = Asks::Moves(Moving {
        before: moving.before.typed("100".to_owned()),
        ..moving
    });

    assert!(moved.can_be_done(&seen));

    let Some(Errand::Moves { moving, .. }) = moved.errand() else {
        panic!("nothing is moved");
    };

    assert!(moving.to > vault.start + 99 * GIGABYTE);
    assert!(!moving.keeps_the_old_place_whole());
}

#[test]
fn a_drive_erases_itself_only_once_its_name_was_typed_and_where_nothing_blocks_it() {
    let seen = seen();
    let erasing = OwnErasing::of(&disk("Boreal")).unwrap();
    let typed = OwnErasing {
        typed: "Boreal 4 TB".to_owned(),
        ..erasing.clone()
    };
    let mut frozen = typed.clone();

    frozen.disk.own_erases.is_frozen = true;

    assert!(!Asks::ErasesItself(erasing).can_be_done(&seen));
    assert!(Asks::ErasesItself(typed).can_be_done(&seen));
    assert!(!Asks::ErasesItself(frozen).can_be_done(&seen));
    assert!(OwnErasing::of(&disk("Pocket")).is_none());
}

#[test]
fn a_move_that_was_cut_off_is_offered_to_be_finished_on_its_own_drive_alone() {
    let mut window = window();
    let boreal = disk("Boreal");
    let left = boreal
        .move_of(&part_of("Boreal", 1), 3101 * GIGABYTE)
        .unwrap();

    window.says(Message::MovesLeft(vec![left.clone()]));

    assert_eq!(window.app().move_left_on(&boreal), Some(&left));
    assert_eq!(window.app().move_left_on(&disk("Pocket")), None);
}

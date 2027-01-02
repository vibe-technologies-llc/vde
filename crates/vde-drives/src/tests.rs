use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use vde_core::Secret;
use vde_packing::Unwatched;
use zbus::{Connection, block_on};

use crate::{
    Deed, Disk, Done, Error, Fill, Free, Holds, Kind, OwnErase, Part, Piece, Result, Table, Test,
    Verdict, objects::read,
};

const MEBIBYTE: u64 = 1 << 20;

struct Bench {
    bus: Connection,
    stick: PathBuf,
}

impl Bench {
    fn of(stick: &str) -> Self {
        let said = fs::read_to_string("/proc/cmdline").unwrap();

        assert!(
            said.contains("vde.throwaway-drives"),
            "this empties drives and runs only where they were made for it"
        );

        Self {
            bus: block_on(Connection::system()).unwrap(),
            stick: PathBuf::from(stick),
        }
    }

    fn disks(&self) -> Vec<Disk> {
        Disk::all_in(&block_on(read(&self.bus)).unwrap())
    }

    fn disk(&self) -> Disk {
        self.disks()
            .into_iter()
            .find(|disk| disk.device == self.stick)
            .unwrap()
    }

    fn does(&self, deed: Deed) -> Result<Done> {
        let done = block_on(deed.done(&self.bus));

        thread::sleep(Duration::from_millis(400));
        done
    }

    fn free(&self) -> Free {
        self.disk()
            .pieces
            .iter()
            .find_map(|piece| match piece {
                Piece::Free(free) => Some(*free),
                Piece::Part(_) => None,
            })
            .unwrap()
    }

    fn part(&self, label: &str) -> Part {
        self.disk()
            .parts()
            .into_iter()
            .find(|part| part.label == label)
            .unwrap_or_else(|| panic!("{label} is not in {:#?}", self.disk()))
            .clone()
    }

    fn clears(&self, table: Table) {
        let disk = Box::new(self.disk());

        self.does(Deed::Clear {
            disk,
            table: Some(table),
            erases: false,
        })
        .unwrap();
    }

    fn makes(&self, name: &str, size: u64, format: &str, passphrase: Option<&str>) {
        let (disk, free) = (Box::new(self.disk()), self.free());

        self.does(Deed::Make {
            disk,
            free,
            size,
            fill: Fill {
                format: format.to_owned(),
                name: name.to_owned(),
                passphrase: passphrase.map(Secret::of),
                erases: false,
            },
        })
        .unwrap();
    }

    fn opens(&self, label: &str) -> PathBuf {
        match self.does(Deed::Open(Box::new(self.part(label)))).unwrap() {
            Done::Opened(at) => at,
            done => panic!("{label} is not opened: {done:?}"),
        }
    }

    fn resizes(&self, label: &str, size: u64, passphrase: Option<&str>) -> Result<Done> {
        self.does(Deed::Resize {
            part: Box::new(self.part(label)),
            size,
            passphrase: passphrase.map(Secret::of),
        })
    }
}

#[test]
fn a_part_is_made_filled_shrunk_grown_checked_renamed_and_removed() {
    let bench = Bench::of("/dev/sda");

    bench.clears(Table::Gpt);

    assert_eq!(bench.disk().table, Some(Table::Gpt));
    assert_eq!(bench.disk().pieces.len(), 1);

    bench.makes("Kept", 200 * MEBIBYTE, "ext4", None);

    let made = bench.part("Kept");

    assert_eq!(made.size, 200 * MEBIBYTE);
    assert_eq!(made.number, Some(1));
    assert_eq!(made.holds, Holds::Files("ext4".to_owned()));
    assert_eq!(bench.disk().pieces.len(), 2);

    let at = bench.opens("Kept");

    fs::write(at.join("letter"), "still here").unwrap();

    assert!(bench.part("Kept").used().unwrap().1 > 150 * MEBIBYTE);

    bench
        .does(Deed::Close(Box::new(bench.part("Kept"))))
        .unwrap();

    assert!(bench.part("Kept").at.is_empty());

    bench.resizes("Kept", 80 * MEBIBYTE, None).unwrap();

    assert_eq!(bench.part("Kept").size, 80 * MEBIBYTE);
    assert_eq!(
        bench
            .does(Deed::Check(Box::new(bench.part("Kept"))))
            .unwrap(),
        Done::Sound
    );

    bench.resizes("Kept", 300 * MEBIBYTE, None).unwrap();

    let at = bench.opens("Kept");

    assert_eq!(fs::read_to_string(at.join("letter")).unwrap(), "still here");
    assert!(bench.part("Kept").used().unwrap().1 > 250 * MEBIBYTE);

    bench
        .does(Deed::Close(Box::new(bench.part("Kept"))))
        .unwrap();
    bench
        .does(Deed::Rename(
            Box::new(bench.part("Kept")),
            "Letters".to_owned(),
        ))
        .unwrap();
    bench
        .does(Deed::Remove(Box::new(bench.part("Letters"))))
        .unwrap();

    assert!(bench.disk().parts().is_empty());
}

#[test]
fn an_encrypted_part_is_locked_unlocked_resized_and_given_another_passphrase() {
    let bench = Bench::of("/dev/sdb");

    bench.clears(Table::Gpt);
    bench.makes("Secret", 300 * MEBIBYTE, "ext4", Some("open sesame"));

    let part = bench.part("Secret");

    assert!(part.is_encrypted);
    assert_eq!(part.holds, Holds::Files("ext4".to_owned()));

    let at = bench.opens("Secret");

    fs::write(at.join("letter"), "still here").unwrap();
    bench
        .does(Deed::Lock(Box::new(bench.part("Secret"))))
        .unwrap();

    let locked = || bench.disk().parts()[0].clone();

    assert_eq!(locked().holds, Holds::Locked);
    assert!(matches!(
        bench.does(Deed::Unlock(Box::new(locked()), Secret::of("wrong"))),
        Err(Error::WrongPassphrase)
    ));

    bench
        .does(Deed::ChangePassphrase {
            part: Box::new(locked()),
            old: Secret::of("open sesame"),
            new: Secret::of("another"),
        })
        .unwrap();
    bench
        .does(Deed::Unlock(Box::new(locked()), Secret::of("another")))
        .unwrap();
    bench
        .does(Deed::Close(Box::new(bench.part("Secret"))))
        .unwrap();

    let before = bench.part("Secret");

    assert!(matches!(
        bench.resizes("Secret", before.head(), Some("another")),
        Err(Error::LeavesNoRoom { .. })
    ));
    assert_eq!(bench.part("Secret").size, before.size);

    bench
        .resizes("Secret", 200 * MEBIBYTE, Some("another"))
        .unwrap();
    bench
        .resizes("Secret", 400 * MEBIBYTE, Some("another"))
        .unwrap();

    let at = bench.opens("Secret");

    assert_eq!(fs::read_to_string(at.join("letter")).unwrap(), "still here");
    assert!(bench.part("Secret").used().unwrap().1 > 330 * MEBIBYTE);

    bench
        .does(Deed::BeginsAtStart(Box::new(bench.part("Secret")), true))
        .unwrap();

    assert!(bench.part("Secret").begins.unwrap().is_on);

    bench
        .does(Deed::BeginsAtStart(Box::new(bench.part("Secret")), false))
        .unwrap();

    assert!(!bench.part("Secret").begins.unwrap().is_on);
}

#[test]
fn an_older_table_holds_parts_within_a_part() {
    let bench = Bench::of("/dev/sdc");

    bench.clears(Table::Mbr);

    for name in ["ONE", "TWO", "THREE"] {
        bench.makes(name, 40 * MEBIBYTE, "vfat", None);
    }

    let disk = bench.disk();

    assert_eq!(disk.table, Some(Table::Mbr));
    assert_eq!(disk.parts().len(), 3);
    assert!(matches!(
        bench.does(Deed::Remove(Box::new(Part {
            at: vec![PathBuf::from("/")],
            ..bench.part("TWO")
        }))),
        Err(Error::OfTheMachine { .. })
    ));

    bench
        .does(Deed::Remove(Box::new(bench.part("TWO"))))
        .unwrap();

    assert_eq!(bench.free().size, 40 * MEBIBYTE);
}

#[test]
fn an_image_is_written_read_back_and_saved_as_it_was() {
    let bench = Bench::of("/dev/sdd");
    let folder = Path::new("/run/images");
    let (image, squeezed, saved) = (
        folder.join("small.img"),
        folder.join("small.img.gz"),
        folder.join("saved.img"),
    );

    fs::create_dir_all(folder).unwrap();

    let bytes: Vec<u8> = (0..9_000_001_u32)
        .flat_map(|number| number.wrapping_mul(2_654_435_761).to_le_bytes())
        .collect();

    fs::write(&image, &bytes).unwrap();
    Command::new("gzip")
        .args(["-1", "-k"])
        .arg(&image)
        .status()
        .unwrap();

    for from in [&image, &squeezed] {
        bench.clears(Table::Gpt);
        bench.disk().write(from, &Unwatched).unwrap();
        bench.disk().save(&saved, &Unwatched).unwrap();

        let back = fs::read(&saved).unwrap();

        assert_eq!(back.len() as u64, bench.disk().size);
        assert!(back[..bytes.len()] == bytes[..]);
    }

    let huge = folder.join("huge.img");

    File::create(&huge)
        .and_then(|mut file| {
            file.write_all(b"x")?;
            file.set_len(bench.disk().size + 1)
        })
        .unwrap();

    assert!(matches!(
        bench.disk().write(&huge, &Unwatched),
        Err(Error::TooLarge { .. })
    ));

    let opened = Instant::now();
    let speed = bench.disk().measure(&|_| true).unwrap();

    assert!(speed.reads.len() > 5 && speed.answers_after.is_some());
    assert!(opened.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_stick_is_taken_out_and_an_image_opened_and_closed() {
    let bench = Bench::of("/dev/sdg");

    bench.clears(Table::Gpt);
    bench.makes("STICK", 60 * MEBIBYTE, "vfat", None);
    bench.opens("STICK");

    let stick = bench.disk();

    assert_eq!(stick.kind, Kind::Stick);
    assert!(stick.is_plugged_in);

    let image = PathBuf::from("/run/opened.img");

    bench
        .does(Deed::Close(Box::new(bench.part("STICK"))))
        .and_then(|_| stick.save(&image, &Unwatched).map(|_| Done::Nothing))
        .unwrap();
    bench.does(Deed::OpenAnImage(image.clone())).unwrap();

    let opened = bench
        .disks()
        .into_iter()
        .find(|disk| disk.kind == Kind::Image(image.clone()))
        .unwrap();

    assert_eq!(opened.parts()[0].label, "STICK");

    bench.does(Deed::CloseTheImage(Box::new(opened))).unwrap();

    bench.does(Deed::TakeOut(Box::new(bench.disk()))).unwrap();

    assert!(!bench.disks().iter().any(|disk| disk.device == bench.stick));
}

#[test]
fn how_well_a_drive_is_and_what_it_counts_is_read() {
    let bench = Bench::of("/dev/nvme0n1");
    let disk = bench.disk();
    let health = disk.health.clone().unwrap();

    assert_eq!(disk.kind, Kind::Nvme);
    assert_eq!(health.verdict, Verdict::Good);
    assert!(health.warmth.is_some());
    assert_ne!(health.test, Test::Failed);

    bench
        .does(Deed::LookAtTheHealth(Box::new(disk.clone())))
        .unwrap();

    let readings = block_on(health.readings(&bench.bus, disk.drive.as_ref().unwrap())).unwrap();

    assert_eq!(readings.life_used, Some(0));
}

#[test]
fn a_part_is_moved_with_its_files_and_the_others_stay() {
    let bench = Bench::of("/dev/sde");

    bench.clears(Table::Gpt);
    bench.makes("First", 60 * MEBIBYTE, "ext4", None);
    bench.makes("Moved", 120 * MEBIBYTE, "ext4", None);

    for name in ["First", "Moved"] {
        let at = bench.opens(name);

        fs::write(at.join("letter"), name).unwrap();
        fs::write(at.join("much"), vec![name.len() as u8; 30 << 20]).unwrap();
    }

    let identity = |label: &str| {
        let part = bench.part(label);
        let said = Command::new("lsblk")
            .args(["-dno", "PARTUUID"])
            .arg(&part.device)
            .output()
            .unwrap();

        (part.start, String::from_utf8(said.stdout).unwrap())
    };
    let first = identity("First");
    let (from, uuid) = identity("Moved");

    for to in [from + 7 * MEBIBYTE, from + 300 * MEBIBYTE, from] {
        let disk = bench.disk();
        let moving = disk.move_of(&bench.part("Moved"), to).unwrap();

        disk.moves(&moving, &|_| Ok(()), &Unwatched).unwrap();

        assert_eq!(identity("Moved"), (to, uuid.clone()));
        assert_eq!(identity("First"), first);
        assert_eq!(
            bench
                .does(Deed::Check(Box::new(bench.part("Moved"))))
                .unwrap(),
            Done::Sound
        );
    }

    for name in ["First", "Moved"] {
        let at = bench.opens(name);

        assert_eq!(fs::read_to_string(at.join("letter")).unwrap(), name);
        assert_eq!(
            fs::read(at.join("much")).unwrap(),
            vec![name.len() as u8; 30 << 20]
        );
    }

    let speed = bench.disk().measure(&|_| true).unwrap();

    assert!(speed.writes_at.unwrap() > 0.0, "{speed:?}");
}

#[test]
fn an_nvme_drive_erases_itself_by_its_own_command() {
    let bench = Bench::of("/dev/nvme1n1");

    bench.clears(Table::Gpt);
    bench.makes("Gone", 60 * MEBIBYTE, "ext4", None);

    let disk = bench.disk();

    assert_eq!(disk.own_erases.ways.first(), Some(&OwnErase::NvmeFormat));

    bench
        .does(Deed::EraseItself(Box::new(disk), OwnErase::NvmeFormat))
        .unwrap();

    let disk = bench.disk();

    assert_eq!(disk.table, None, "{disk:#?}");
    assert_eq!(disk.parts()[0].holds, Holds::Nothing);
}

#[test]
fn a_disc_with_a_setup_that_cannot_be_split_gets_a_part_of_its_own_for_it() {
    const LONGEST: u64 = 100;

    let bench = Bench::of("/dev/sdf");
    let large = "installs ".repeat(40);
    let disc = disc_with(
        "packed",
        &[
            ("EFI/Boot/bootx64.efi", "starts"),
            ("sources/boot.wim", "begins"),
            ("sources/setup.exe", "sets up"),
            ("sources/install.esd", &large),
        ],
    );

    bench
        .disk()
        .fill_from_a_disc_where(LONGEST, &disc, &Unwatched)
        .unwrap();

    let starts = bench.opens("START");
    let setup = bench.opens("SETUP");
    let said = |at: &Path, name: &str| fs::read_to_string(at.join(name)).ok();

    assert_eq!(
        said(&starts, "EFI/Boot/bootx64.efi").as_deref(),
        Some("starts")
    );
    assert_eq!(said(&starts, "sources/boot.wim").as_deref(), Some("begins"));
    assert_eq!(said(&starts, "sources/setup.exe"), None);
    assert_eq!(
        said(&setup, "sources/install.esd").as_deref(),
        Some(large.as_str())
    );
    assert_eq!(
        said(&setup, "sources/setup.exe").as_deref(),
        Some("sets up")
    );
}

fn disc_with(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let (disc, at) = (
        PathBuf::from(format!("/run/{name}.iso")),
        PathBuf::from(format!("/run/{name}")),
    );
    let runs = |program: &str, words: &[&Path]| {
        let status = Command::new(program).args(words).status().unwrap();

        assert!(status.success(), "{program} {words:?}");
    };

    fs::create_dir_all(&at).unwrap();
    File::create(&disc)
        .and_then(|file| file.set_len(40 * MEBIBYTE))
        .unwrap();
    runs("mkfs.vfat", &[&disc]);
    runs("mount", &[Path::new("-oloop"), &disc, &at]);

    for (name, text) in files {
        let file = at.join(name);

        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    runs("umount", &[&at]);
    disc
}

#[test]
fn a_disc_that_starts_a_computer_is_put_onto_a_stick_file_by_file() {
    let bench = Bench::of("/dev/nvme0n1");
    let disc = disc_with(
        "setup",
        &[
            ("EFI/Boot/bootx64.efi", "starts"),
            ("sources/install.wim", "installs"),
        ],
    );
    let other = disc_with("songs", &[("song.txt", "la la")]);

    assert!(matches!(
        bench.disk().fill_from_a_disc(&other, &Unwatched),
        Err(Error::StartsNothing { .. })
    ));

    bench.disk().fill_from_a_disc(&disc, &Unwatched).unwrap();

    let at = bench.opens("START");
    let said = |name: &str| fs::read_to_string(at.join(name)).unwrap();

    assert_eq!(said("EFI/Boot/bootx64.efi"), "starts");
    assert_eq!(said("sources/install.wim"), "installs");

    bench
        .does(Deed::Close(Box::new(bench.part("START"))))
        .unwrap();

    assert!(
        !bench
            .disks()
            .iter()
            .any(|disk| matches!(&disk.kind, Kind::Image(image) if *image == disc))
    );
}

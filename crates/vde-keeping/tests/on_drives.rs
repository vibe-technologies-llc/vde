mod common;

use std::{
    env,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use common::{PASSWORD, all, is_whole, made, noise};
use vde_core::Secret;
use vde_keeping::{
    BackupOptions, BackupReport, Clock, Error, ExclusionReason, KdfParams, LocalStore, MemoryStore,
    ObjectPath, PruneOptions, Repository, RestoreOptions, Store,
};

const FORGOTTEN: &str = ".vde-keeping-snap-0123456789abcdef";

fn drives() -> Vec<PathBuf> {
    let drives =
        env::var_os("VDE_KEEPING_DRIVES").expect("the virtual machine says where they are");
    let drives: Vec<PathBuf> = fs::read_dir(drives)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();

    assert!(!drives.is_empty());
    drives
}

#[test]
#[ignore = "cargo xtask drives-test runs it on drives that are made up"]
fn a_store_on_every_kind_of_drive_keeps_thins_and_gives_back() {
    for drive in drives() {
        let (at, src) = (drive.join("store"), drive.join("src"));

        fs::create_dir(&src).unwrap();

        let (repository, _) = made(LocalStore::create(&at).unwrap());
        let odd = ObjectPath::parse("packs/ab/one").unwrap();
        let store = repository.store();

        store.put(&odd, b"first").unwrap();

        assert!(matches!(
            store.put(&odd, b"second"),
            Err(Error::ObjectExists { .. })
        ));
        assert_eq!(store.get_range(&odd, 0, 100).unwrap(), b"first");

        store.delete(&odd).unwrap();

        let keeps = |name: &str, seed| {
            fs::write(src.join(name), noise(seed, 3_000_000)).unwrap();
            repository.backup(&src, &all()).unwrap()
        };

        let first = keeps("a", 1);
        let last = keeps("a", 2);

        repository.forget_snapshot(first.snapshot_id).unwrap();
        repository
            .change_password(&Secret::of("another"), KdfParams::LEAST)
            .unwrap();

        let thinned = repository
            .prune(&PruneOptions {
                grace_period_secs: 0,
                ..PruneOptions::default()
            })
            .unwrap();

        assert!(!thinned.sweep.deleted_packs.is_empty());

        let again =
            Repository::open_with_password(LocalStore::open(&at).unwrap(), &Secret::of("another"))
                .unwrap();
        let back = drive.join("back");

        let report = again
            .restore_tree(last.snapshot_id, &back, &RestoreOptions::default())
            .unwrap();

        is_whole(&again);

        assert!(report.is_whole(), "{}: {report:?}", drive.display());
        assert_eq!(fs::read(back.join("a")).unwrap(), noise(2, 3_000_000));

        println!(
            "{}: whole, {} things could not be given back",
            drive.display(),
            report.lacking.len()
        );

        for folder in [back, at, src] {
            fs::remove_dir_all(folder).unwrap();
        }
    }
}

fn volume(what: &str, at: &Path) {
    let status = Command::new("btrfs")
        .args(["subvolume", what])
        .arg(at)
        .status()
        .unwrap();

    assert!(status.success());
}

fn frozen_ones(volume: &Path) -> usize {
    fs::read_dir(volume)
        .unwrap()
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();

            name.to_string_lossy().starts_with(".vde-keeping-snap-")
        })
        .count()
}

#[test]
#[ignore = "cargo xtask drives-test runs it on drives that are made up"]
fn a_folder_on_btrfs_is_kept_as_it_stood_at_one_moment() {
    let drive = drives()
        .into_iter()
        .find(|drive| drive.ends_with("btrfs"))
        .unwrap();
    let home = drive.join("home");
    let person = home.join("person");

    volume("create", &home);
    fs::create_dir(&person).unwrap();
    volume("create", &person.join("machines"));
    volume("create", &home.join(FORGOTTEN));
    fs::write(person.join("machines/disk"), b"left out").unwrap();
    fs::write(person.join("letter"), b"kept").unwrap();

    let repository =
        Repository::init_with_kdf(MemoryStore::new(), &Secret::of(PASSWORD), KdfParams::LEAST)
            .unwrap()
            .0;
    let options = BackupOptions {
        use_btrfs_snapshot: true,
        clock: Clock::default(),
        ..all()
    };

    let keeps = || -> BackupReport { repository.backup(&person, &options).unwrap() };

    let is_over = Arc::new(AtomicBool::new(false));
    let writer = {
        let (is_over, person) = (Arc::clone(&is_over), person.clone());

        thread::spawn(move || {
            let mut counted = 0_u64;

            while !is_over.load(Ordering::Relaxed) {
                counted += 1;
                fs::write(person.join("z-first"), counted.to_string()).unwrap();
                File::create(person.join("a-second"))
                    .unwrap()
                    .write_all(counted.to_string().as_bytes())
                    .unwrap();
            }
        })
    };
    let moments: Vec<BackupReport> = (0..20).map(|_| keeps()).collect();

    is_over.store(true, Ordering::Relaxed);
    writer.join().unwrap();

    for kept in &moments {
        let read = |name: &str| {
            let bytes = repository
                .read_file_range(kept.snapshot_id, Path::new(name), 0, 100)
                .unwrap_or_default();

            String::from_utf8(bytes).unwrap().parse::<u64>().ok()
        };

        assert!(kept.used_btrfs_snapshot);
        assert!(kept.changed_while_reading.is_empty());

        if let (Some(first), Some(second)) = (read("z-first"), read("a-second")) {
            assert!(first == second || first == second + 1, "{first} {second}");
        }

        assert!(kept.excluded.iter().any(|left_out| {
            left_out.path == Path::new("machines")
                && left_out.reason == ExclusionReason::OtherFilesystem
        }));
    }

    assert_eq!(frozen_ones(&home), 0);

    thread::sleep(std::time::Duration::from_secs(5));
    keeps();

    let quiet = keeps();

    assert_eq!(quiet.files_count, 3);
    assert_eq!(quiet.unchanged_files_count, 3);

    is_whole(&repository);
    volume("delete", &person.join("machines"));
    volume("delete", &home);
}

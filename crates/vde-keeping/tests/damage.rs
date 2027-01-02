mod common;

use std::{fs, io, os::unix::fs::PermissionsExt, path::Path, sync::mpsc, thread, time::Duration};

use common::{
    Asked, PASSWORD, Scratch, Watched, all, bytes, cut_off, failing, first, in_memory, is_whole,
    made, noise, spoils, whole,
};
use rustix::{
    fs::{CWD, FileType, Mode, mknodat},
    io::Errno,
};
use vde_core::Secret;
use vde_keeping::{
    BackupOptions, CheckOptions, Error, Exclusions, LocalStore, MemoryStore, ObjectPath,
    OverwritePolicy, PieceFault, Repository, RestoreFault, RestoreOptions, SampleCheck, SkipReason,
    Store, StructureIssue,
};

fn in_time(what: impl FnOnce() + Send + 'static) -> bool {
    let (done, heard) = mpsc::channel();

    thread::spawn(move || {
        what();

        let _ = done.send(());
    });
    heard.recv_timeout(Duration::from_secs(20)).is_ok()
}

#[test]
fn a_config_that_cannot_be_read_is_not_written_anew() {
    let store = MemoryStore::new();
    let _ = made(store.clone());
    let config = first(&store, "config");

    let before = bytes(&store, &config);

    let failing = Watched::new(store.clone(), |asked, path| {
        if asked == Asked::Get && path == "config" {
            Err(failing(Errno::IO))
        } else {
            Ok(())
        }
    });

    assert!(Repository::init(failing, &Secret::of("other")).is_err());
    assert_eq!(bytes(&store, &config), before);
}

#[test]
fn a_store_whose_config_is_lost_opens_by_its_keys_and_is_not_made_anew() {
    let scratch = Scratch::new("lost_config");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), b"here").unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    store.delete(&first(&store, "config")).unwrap();

    assert!(matches!(
        Repository::init(store.clone(), &Secret::of("other")),
        Err(Error::BackupsWithoutConfig)
    ));

    let opened = Repository::open_with_password(store.clone(), &Secret::of(PASSWORD)).unwrap();
    let report = opened.check(&whole()).unwrap();

    assert_eq!(report.structure_issues, [StructureIssue::UnreadableConfig]);

    opened.repair(&report, &[]).unwrap();
    is_whole(&opened);

    assert_eq!(
        opened
            .read_file_range(kept.snapshot_id, Path::new("a"), 0, 9)
            .unwrap(),
        b"here"
    );
}

#[test]
fn a_store_of_a_later_version_is_refused_and_not_guessed_at() {
    let store = MemoryStore::new();
    let _ = made(store.clone());
    let config = first(&store, "config");

    let mut later = bytes(&store, &config);

    later[8] = 2;
    store.replace(&config, later);

    assert!(matches!(
        Repository::open_with_password(store, &Secret::of(PASSWORD)),
        Err(Error::Malformed { .. })
    ));
}

#[test]
fn nothing_there_is_written_over() {
    let scratch = Scratch::new("over");
    let path = ObjectPath::parse("indexes/one").unwrap();
    let local = LocalStore::create(scratch.at("store")).unwrap();
    let memory = MemoryStore::new();

    for store in [&local as &dyn Store, &memory] {
        store.put(&path, b"first").unwrap();

        assert!(matches!(
            store.put(&path, b"second"),
            Err(Error::ObjectExists { .. })
        ));
        assert_eq!(store.get_range(&path, 0, 99).unwrap(), b"first");
        assert_eq!(store.list("").unwrap().len(), 1);
    }
}

#[test]
fn one_spoilt_key_does_not_lock_out_the_other() {
    let store = MemoryStore::new();
    let (_, recovery) = made(store.clone());

    for key in store.list("keys/").unwrap() {
        for at in [3, 40, 60, 100, 170] {
            let copy = store.copy();

            spoils(&copy, &key.path, at);

            let by_password =
                Repository::open_with_password(copy.clone(), &Secret::of(PASSWORD)).is_ok();
            let by_recovery_key = Repository::open_with_recovery_key(copy, &recovery).is_ok();

            assert!(by_password || by_recovery_key, "{} at {at}", key.path);
        }
    }
}

#[test]
fn one_spoilt_index_does_not_hide_what_the_packs_say_themselves() {
    let scratch = Scratch::new("index");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), b"here").unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    spoils(&store, &first(&store, "indexes/"), 60);

    assert_eq!(
        repository
            .read_file_range(kept.snapshot_id, Path::new("a"), 0, 9)
            .unwrap(),
        b"here"
    );

    let report = repository.check(&whole()).unwrap();

    repository.repair(&report, &[]).unwrap();

    assert!(!report.is_ok());
}

#[test]
fn one_spoilt_backup_does_not_hide_the_others() {
    let scratch = Scratch::new("snapshot");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), b"here").unwrap();
    repository.backup(&scratch.src(), &all()).unwrap();
    repository.backup(&scratch.src(), &all()).unwrap();
    spoils(&store, &first(&store, "snapshots/"), 60);

    assert_eq!(repository.list_snapshots().unwrap().len(), 1);
    assert!(matches!(
        repository.prune(&vde_keeping::PruneOptions::default()),
        Err(Error::UnreadableSnapshot { .. })
    ));
}

#[test]
fn one_file_that_cannot_be_read_does_not_stop_the_backup() {
    let scratch = Scratch::new("unreadable");
    let (repository, _) = in_memory();
    let closed = fs::Permissions::from_mode(0o000);

    fs::write(scratch.at("src/locked"), b"x").unwrap();
    fs::write(scratch.at("src/photo"), b"photo").unwrap();
    fs::create_dir(scratch.at("src/closed")).unwrap();
    fs::set_permissions(scratch.at("src/locked"), closed.clone()).unwrap();
    fs::set_permissions(scratch.at("src/closed"), closed).unwrap();

    let report = repository.backup(&scratch.src(), &all()).unwrap();
    let skipped: Vec<_> = report
        .skipped
        .iter()
        .map(|entry| (entry.path.to_str().unwrap(), entry.reason))
        .collect();
    let reason = SkipReason::Unreadable {
        kind: io::ErrorKind::PermissionDenied,
    };
    let snapshot = repository.get_snapshot(report.snapshot_id).unwrap();

    assert_eq!(skipped, [("closed", reason), ("locked", reason)]);
    assert_eq!(snapshot.summary.unreadable_count, 2);
    assert_eq!(report.files_count, 1);
}

#[test]
fn a_restore_that_fails_leaves_the_file_that_was_there() {
    let scratch = Scratch::new("halfway");
    let (repository, store) = in_memory();
    let there = scratch.at("there");

    fs::write(scratch.at("src/a"), noise(1, 3_000_000)).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    spoils(&store, &first(&store, "packs/"), 2_500_000);
    fs::write(&there, b"the newest version").unwrap();

    let report = repository
        .restore_file(
            kept.snapshot_id,
            Path::new("a"),
            &there,
            &RestoreOptions {
                overwrite: OverwritePolicy::Overwrite,
                ..RestoreOptions::default()
            },
        )
        .unwrap();

    assert_eq!(report.failed[0].fault, RestoreFault::DamagedInStore);
    assert_eq!(fs::read(&there).unwrap(), b"the newest version");
    assert_eq!(fs::read_dir(scratch.at("")).unwrap().count(), 2);
}

#[test]
fn one_spoilt_file_does_not_stop_the_rest_from_coming_back() {
    let scratch = Scratch::new("rest");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), noise(6, 400_000)).unwrap();
    fs::write(scratch.at("src/b"), noise(7, 400_000)).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    spoils(&store, &first(&store, "packs/"), 100);

    let report = repository
        .restore_tree(
            kept.snapshot_id,
            &scratch.at("back"),
            &RestoreOptions::default(),
        )
        .unwrap();
    let back = ["a", "b"].map(|name| scratch.at("back").join(name).exists());

    assert!(!report.is_whole());
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.files_restored, 1);
    assert_ne!(back[0], back[1]);
}

#[test]
fn a_piece_that_is_gone_is_carried_over_again_and_heals_the_older_backup() {
    let scratch = Scratch::new("gone");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), b"still on the computer").unwrap();

    let older = repository.backup(&scratch.src(), &all()).unwrap();

    store.delete(&first(&store, "packs/")).unwrap();

    let report = repository.check(&CheckOptions::default()).unwrap();

    assert!(
        report
            .damaged_pieces
            .iter()
            .all(|piece| piece.fault == PieceFault::Missing)
    );
    assert!(!report.damaged_pieces.is_empty());

    repository.backup(&scratch.src(), &all()).unwrap();

    assert_eq!(
        repository
            .read_file_range(older.snapshot_id, Path::new("a"), 0, 99)
            .unwrap(),
        b"still on the computer"
    );

    is_whole(&repository);
}

#[test]
fn a_bit_spoilt_in_any_object_is_noticed() {
    let scratch = Scratch::new("bits");
    let (repository, store) = in_memory();
    let mut unnoticed = Vec::new();

    fs::write(scratch.at("src/a"), noise(5, 9000)).unwrap();
    repository.backup(&scratch.src(), &all()).unwrap();
    is_whole(&repository);

    let is_unnoticed = || {
        repository
            .check(&whole())
            .is_ok_and(|report| report.is_ok() && report.cut_off_objects == 0)
    };

    for (path, whole_bytes) in store.objects() {
        let places = 150.min(whole_bytes.len());

        for at in (0..places).map(|place| place * whole_bytes.len() / places) {
            spoils(&store, &path, at);

            if is_unnoticed() {
                unnoticed.push(format!("{path} at {at}"));
            }

            store.replace(&path, whole_bytes.clone());
        }

        for length in [0, 1, whole_bytes.len() / 2, whole_bytes.len() - 1] {
            store.replace(&path, whole_bytes[..length].to_vec());

            if is_unnoticed() {
                unnoticed.push(format!("{path} cut to {length}"));
            }
        }

        store.replace(&path, whole_bytes);
    }

    assert!(unnoticed.is_empty(), "{unnoticed:?}");
}

#[test]
fn what_is_spoilt_is_named_and_mended_from_the_files_on_the_computer() {
    let scratch = Scratch::new("mended");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/large"), noise(1, 700_000)).unwrap();
    fs::write(scratch.at("src/small"), b"alpha ".repeat(100)).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    spoils(&store, &first(&store, "packs/"), 300_000);

    let report = repository.check(&whole()).unwrap();
    let damaged = &report.damaged_pieces[0];

    assert_eq!(report.damaged_pieces.len(), 1);
    assert_eq!(damaged.affected_files[0].path, Path::new("large"));
    assert!(matches!(damaged.fault, PieceFault::Damaged { .. }));
    assert!(matches!(
        report.structure_issues[..],
        [StructureIssue::DamagedPack { .. }]
    ));

    let repaired = repository
        .repair(&report, &[(kept.snapshot_id, scratch.src())])
        .unwrap();

    assert_eq!(repaired.repaired_pieces, [damaged.piece_id]);
    assert!(repaired.unrepairable_pieces.is_empty());
    assert_eq!(
        repository
            .read_file_range(kept.snapshot_id, Path::new("large"), 0, 700_000)
            .unwrap(),
        noise(1, 700_000)
    );

    repository
        .sweep_retired(&vde_keeping::PruneOptions {
            clock: vde_keeping::Clock::standing_at(i64::MAX / 2),
            ..vde_keeping::PruneOptions::default()
        })
        .unwrap();
    is_whole(&repository);
}

#[test]
fn a_moment_in_which_the_drive_does_not_answer_costs_no_pack() {
    let scratch = Scratch::new("moment");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), noise(1, 300_000)).unwrap();
    repository.backup(&scratch.src(), &all()).unwrap();

    let busy = Watched::new(store.clone(), |asked, path| {
        if asked == Asked::Get && path.starts_with("packs/") {
            Err(cut_off(path))
        } else {
            Ok(())
        }
    });
    let hindered = Repository::open_with_password(busy, &Secret::of(PASSWORD)).unwrap();

    assert!(hindered.check(&whole()).is_err());
    assert_eq!(store.list("packs/").unwrap().len(), 1);

    is_whole(&repository);
}

#[test]
fn a_pipe_where_a_file_is_looked_for_does_not_hold_the_run_up() {
    assert!(in_time(|| {
        let scratch = Scratch::new("pipe");
        let (repository, _) = in_memory();

        fs::create_dir(scratch.at("src/d")).unwrap();

        for name in ["src/CACHEDIR.TAG", "src/d/CACHEDIR.TAG", "src/d/config"] {
            mknodat(
                CWD,
                scratch.at(name),
                FileType::Fifo,
                Mode::from_raw_mode(0o600),
                0,
            )
            .unwrap();
        }

        let report = repository
            .backup(
                &scratch.src(),
                &BackupOptions {
                    exclusions: Exclusions::with_defaults(),
                    ..all()
                },
            )
            .unwrap();

        assert_eq!(report.dirs_count, 2);
    }));
}

#[test]
fn a_sample_is_drawn_whatever_the_seed() {
    assert!(in_time(|| {
        let scratch = Scratch::new("seed");
        let (repository, _) = in_memory();

        for name in 0..5 {
            fs::write(scratch.at(&format!("src/{name}")), b"x").unwrap();
        }

        let kept = repository.backup(&scratch.src(), &all()).unwrap();

        for seed in [0, 1, 0x9e37_79b9_7f4a_7c15, u64::MAX] {
            let report = repository
                .check(&CheckOptions {
                    sample: Some(SampleCheck {
                        snapshot_id: kept.snapshot_id,
                        source_root: scratch.src(),
                        sample_count: 3,
                        seed,
                    }),
                    ..CheckOptions::default()
                })
                .unwrap();

            assert_eq!(report.sample_results.len(), 3);
            assert!(report.is_ok());
        }
    }));
}

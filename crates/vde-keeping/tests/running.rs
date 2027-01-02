mod common;

use std::{
    fs::{self, File},
    io::Write,
    iter,
    os::unix::fs::{FileExt, MetadataExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use common::{PASSWORD, Scratch, all, first, in_memory, is_whole, made, noise, sets_times};
use jiff::tz::TimeZone;
use vde_core::Secret;
use vde_keeping::{
    BackupOptions, BuiltInRule, CheckOptions, Clock, ContentCheck, DropReason, Error,
    ExclusionReason, Exclusions, KdfParams, KeepReason, LocalStore, MemoryStore, PruneOptions,
    RecoveryKey, RecoveryKeyFault, Repository, RetentionAction, RetentionPolicy, RotationSchedule,
    SampleCheck, SampleOutcome, SampleResult, SkipReason, Store,
};

const HOUR: i64 = 3_600_000_000_000;
const NOW: i64 = 1_800_000_000_000_000_000;

fn with_defaults() -> BackupOptions {
    BackupOptions {
        exclusions: Exclusions::with_defaults(),
        ..all()
    }
}

fn settles() {
    thread::sleep(Duration::from_millis(3100));
}

#[test]
fn a_folder_of_very_many_files_closes_no_store_and_is_kept_whole() {
    const FILES: usize = 80_000;

    let scratch = Scratch::new("many");
    let (repository, store) = in_memory();

    for number in 0..FILES {
        File::create(scratch.at(&format!("src/a-name-of-some-length-{number:06}"))).unwrap();
    }

    let kept = repository.backup(&scratch.src(), &all()).unwrap();
    let listed = repository
        .list_dir(kept.snapshot_id, Path::new(""))
        .unwrap();

    assert_eq!((kept.files_count as usize, listed.len()), (FILES, FILES));

    is_whole(&repository);

    fs::write(scratch.at("src/a-name-of-some-length-040000"), b"x").unwrap();

    let before = store.list("packs/").unwrap().len();
    let again = repository.backup(&scratch.src(), &all()).unwrap();

    assert_eq!(store.list("packs/").unwrap().len(), before + 1);
    assert!(again.new_stored_bytes * 20 < kept.new_stored_bytes * 21);
}

#[test]
fn what_did_not_change_is_not_read_and_what_did_is() {
    let scratch = Scratch::new("unchanged");
    let (repository, _) = in_memory();
    let mut large = noise(1, 6_000_000);

    fs::write(scratch.at("src/large"), &large).unwrap();
    fs::write(scratch.at("src/small"), b"static").unwrap();
    settles();

    let first = repository.backup(&scratch.src(), &all()).unwrap();
    let second = repository.backup(&scratch.src(), &all()).unwrap();

    assert_eq!(first.unchanged_files_count, 0);
    assert_eq!(second.parent, Some(first.snapshot_id));
    assert_eq!(second.unchanged_files_count, 2);
    assert_eq!(second.new_stored_bytes, 0);

    large[3_000_000] ^= 0xff;
    fs::write(scratch.at("src/large"), &large).unwrap();

    let third = repository.backup(&scratch.src(), &all()).unwrap();

    assert_eq!(third.unchanged_files_count, 1);
    assert!(third.new_stored_bytes < 2_500_000);
    assert_eq!(
        repository
            .read_file_range(third.snapshot_id, Path::new("large"), 0, large.len())
            .unwrap(),
        large
    );
}

#[test]
fn a_change_in_the_same_tick_or_with_its_time_set_back_is_found() {
    let scratch = Scratch::new("same_tick");
    let (repository, _) = in_memory();
    let file = scratch.at("src/a");
    let read = |snapshot| {
        repository
            .read_file_range(snapshot, Path::new("a"), 0, 99)
            .unwrap()
    };

    for round in 0..20_u8 {
        fs::write(&file, [b'a', round]).unwrap();
        repository.backup(&scratch.src(), &all()).unwrap();

        let time = fs::metadata(&file).unwrap();

        File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .write_all_at(&[b'b', round], 0)
            .unwrap();
        sets_times(
            &file,
            (time.atime(), time.atime_nsec()),
            (time.mtime(), time.mtime_nsec()),
        );

        let kept = repository.backup(&scratch.src(), &all()).unwrap();

        assert_eq!(read(kept.snapshot_id), [b'b', round]);
    }

    settles();
    repository.backup(&scratch.src(), &all()).unwrap();

    let time = fs::metadata(&file).unwrap();

    fs::write(&file, b"zz").unwrap();
    sets_times(
        &file,
        (time.atime(), time.atime_nsec()),
        (time.mtime(), time.mtime_nsec()),
    );

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    assert_eq!(read(kept.snapshot_id), b"zz");
}

#[test]
fn another_file_put_in_the_place_of_one_is_read() {
    let scratch = Scratch::new("in_its_place");
    let (repository, _) = in_memory();
    let (one, other) = (scratch.at("src/a"), scratch.at("other"));

    fs::write(&one, b"one").unwrap();
    fs::write(&other, b"two").unwrap();

    for file in [&one, &other] {
        sets_times(file, (1_700_000_000, 0), (1_700_000_000, 0));
    }

    settles();
    repository.backup(&scratch.src(), &all()).unwrap();
    fs::rename(&other, &one).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    assert_eq!(
        repository
            .read_file_range(kept.snapshot_id, Path::new("a"), 0, 9)
            .unwrap(),
        b"two"
    );
}

#[test]
fn opening_a_file_does_not_make_the_next_run_write() {
    let scratch = Scratch::new("opened");
    let (repository, _) = in_memory();

    fs::create_dir(scratch.at("src/d")).unwrap();

    for name in 0..50 {
        fs::write(scratch.at(&format!("src/d/{name}")), b"x").unwrap();
    }

    settles();
    repository.backup(&scratch.src(), &all()).unwrap();

    let day = 2_000_000_000;

    rustix::fs::utimensat(
        rustix::fs::CWD,
        scratch.at("src/d"),
        &rustix::fs::Timestamps {
            last_access: rustix::fs::Timespec {
                tv_sec: day,
                tv_nsec: 5,
            },
            last_modification: rustix::fs::Timespec {
                tv_sec: 0,
                tv_nsec: rustix::fs::UTIME_OMIT,
            },
        },
        rustix::fs::AtFlags::empty(),
    )
    .unwrap();
    fs::read_dir(scratch.at("src")).unwrap().count();

    let again = repository.backup(&scratch.src(), &all()).unwrap();

    assert!(again.new_stored_bytes <= 64 << 10);

    let last = repository.backup(&scratch.src(), &all()).unwrap();

    assert_eq!(last.new_stored_bytes, 0);
}

#[test]
fn a_file_changing_while_it_is_read_is_tried_again_and_marked() {
    let scratch = Scratch::new("changing");
    let (repository, _) = in_memory();
    let path = scratch.at("src/churn");
    let is_over = Arc::new(AtomicBool::new(false));

    fs::write(&path, vec![0; 8 << 20]).unwrap();

    let writer = {
        let is_over = Arc::clone(&is_over);

        let mut file = File::options().append(true).open(&path).unwrap();

        thread::spawn(move || {
            while !is_over.load(Ordering::Relaxed) {
                file.write_all(&[1]).unwrap();
                thread::sleep(Duration::from_micros(100));
            }
        })
    };
    let begun = Instant::now();
    let marked = iter::repeat(())
        .take_while(|()| begun.elapsed() < Duration::from_secs(60))
        .find_map(|()| {
            let report = repository.backup(&scratch.src(), &all()).unwrap();

            (!report.changed_while_reading.is_empty()).then_some(report)
        });

    is_over.store(true, Ordering::Relaxed);
    writer.join().unwrap();

    let marked = marked.expect("the file was read before it grew");
    let about = repository
        .stat_entry(marked.snapshot_id, Path::new("churn"))
        .unwrap();

    assert_eq!(marked.changed_while_reading, [PathBuf::from("churn")]);
    assert!(about.changed_while_reading);

    is_whole(&repository);
}

#[test]
fn a_run_that_changed_little_adds_little() {
    let scratch = Scratch::new("little");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), noise(8, 4_300_000)).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    assert!(kept.new_stored_bytes < 4_600_000);

    let before: u64 = store.list("").unwrap().iter().map(|info| info.size).sum();

    fs::write(scratch.at("src/note"), b"a word").unwrap();
    repository.backup(&scratch.src(), &all()).unwrap();

    let after: u64 = store.list("").unwrap().iter().map(|info| info.size).sum();

    assert!(after - before <= 80 << 10, "{}", after - before);
}

#[test]
fn sizes_of_packs_are_few_and_padding_takes_a_few_per_cent() {
    let scratch = Scratch::new("padding");

    for length in [70_000, 200_000, 1_000_000, 3_000_000, 20_000_000] {
        let (repository, store) = in_memory();

        fs::write(scratch.at("src/a"), noise(length as u64, length)).unwrap();
        repository.backup(&scratch.src(), &all()).unwrap();

        let packs = store.list("packs/").unwrap();
        let stored: u64 = packs.iter().map(|info| info.size).sum();

        assert!(
            stored as usize <= length * 110 / 100 + (2 << 10),
            "{length}"
        );

        for info in packs {
            let steps = info.size.ilog2() - 4;

            assert_eq!(info.size % (1 << steps), 0, "{}", info.size);
        }
    }
}

#[test]
fn what_is_left_out_is_told_with_its_reason() {
    let scratch = Scratch::new("left_out");
    let (repository, _) = in_memory();

    for folder in [
        ".cache",
        "app/node_modules",
        "crate/target",
        "shooting/target",
        ".local/share/Trash",
        ".config/app/Cache",
        "letters/Cache",
        "tagged",
        "docs",
        "builds",
    ] {
        fs::create_dir_all(scratch.src().join(folder)).unwrap();
        fs::write(scratch.src().join(folder).join("a.txt"), b"1").unwrap();
    }

    fs::write(scratch.at("src/crate/Cargo.toml"), b"").unwrap();
    fs::write(
        scratch.at("src/tagged/CACHEDIR.TAG"),
        b"Signature: 8a477f597d28d172789f06886806bc55\n",
    )
    .unwrap();
    fs::write(scratch.at("src/docs/debug.log"), b"ignored").unwrap();
    fs::write(scratch.at("src/docs/important.log"), b"kept").unwrap();

    let mut exclusions = Exclusions::with_defaults();

    for pattern in ["*.log", "!important.log", "/builds/"] {
        exclusions.add_pattern(pattern).unwrap();
    }

    assert!(matches!(
        exclusions.add_pattern("a[b"),
        Err(Error::InvalidPattern { .. })
    ));

    let report = repository
        .backup(
            &scratch.src(),
            &BackupOptions {
                exclusions,
                ..all()
            },
        )
        .unwrap();
    let mut left_out: Vec<_> = report
        .excluded
        .iter()
        .map(|entry| (entry.path.to_str().unwrap(), entry.reason.clone()))
        .collect();
    let by_rule = |pattern: &str| ExclusionReason::UserRule {
        pattern: pattern.to_owned(),
    };

    left_out.sort_by_key(|(path, _)| *path);

    assert_eq!(
        left_out,
        [
            (".cache", ExclusionReason::BuiltIn(BuiltInRule::Cache)),
            (
                ".config/app/Cache",
                ExclusionReason::BuiltIn(BuiltInRule::AppCache)
            ),
            (
                ".local/share/Trash",
                ExclusionReason::BuiltIn(BuiltInRule::Trash)
            ),
            (
                "app/node_modules",
                ExclusionReason::BuiltIn(BuiltInRule::NodeModules)
            ),
            ("builds", by_rule("/builds/")),
            (
                "crate/target",
                ExclusionReason::BuiltIn(BuiltInRule::Target)
            ),
            ("docs/debug.log", by_rule("*.log")),
            ("tagged", ExclusionReason::CacheDirTag),
        ]
    );
    assert_eq!(
        repository
            .list_dir(report.snapshot_id, Path::new("docs"))
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn a_store_inside_what_is_kept_is_left_out_of_itself() {
    let scratch = Scratch::new("inside");
    let (repository, _) = made(LocalStore::create(scratch.at("src/store")).unwrap());

    fs::write(scratch.at("src/a"), b"x").unwrap();

    for options in [with_defaults(), all()] {
        let kept = repository.backup(&scratch.src(), &options).unwrap();

        assert_eq!(
            kept.excluded[0].reason,
            ExclusionReason::BuiltIn(BuiltInRule::BackupStore)
        );
        assert_eq!(kept.files_count, 1);
    }
}

#[test]
fn folders_deeper_than_can_be_read_back_are_told_of_and_the_rest_is_kept() {
    let scratch = Scratch::new("deep");
    let (repository, _) = in_memory();
    let mut folder = File::open(scratch.src()).unwrap();

    for _ in 0..510 {
        rustix::fs::mkdirat(&folder, "d", rustix::fs::Mode::RWXU).unwrap();
        folder = rustix::fs::openat(
            &folder,
            "d",
            rustix::fs::OFlags::DIRECTORY,
            rustix::fs::Mode::empty(),
        )
        .unwrap()
        .into();
    }

    fs::write(scratch.at("src/a"), b"x").unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    assert_eq!(kept.skipped.len(), 1);
    assert_eq!(kept.skipped[0].reason, SkipReason::TooDeep);

    is_whole(&repository);

    let back = repository
        .restore_tree(
            kept.snapshot_id,
            &scratch.at("back"),
            &vde_keeping::RestoreOptions::default(),
        )
        .unwrap();

    assert_eq!(back.dirs_restored, 500);
}

#[test]
fn another_password_changes_one_small_object_and_the_old_one_opens_nothing() {
    let scratch = Scratch::new("password");
    let store = MemoryStore::new();
    let (old, new) = (Secret::of(PASSWORD), Secret::of("another"));
    let (repository, recovery) = made(store.clone());

    fs::write(scratch.at("src/photo"), b"pixels").unwrap();
    repository.backup(&scratch.src(), &all()).unwrap();

    let apart_from_keys = || {
        store
            .objects()
            .into_iter()
            .filter(|(path, _)| !path.as_str().starts_with("keys/"))
            .collect::<Vec<_>>()
    };
    let before = apart_from_keys();

    repository
        .change_password(&new, KdfParams::default())
        .unwrap();

    assert_eq!(apart_from_keys(), before);
    assert_eq!(store.list("keys/").unwrap().len(), 2);
    assert!(matches!(
        Repository::open_with_password(store.clone(), &old),
        Err(Error::WrongCredentials)
    ));
    assert!(Repository::open_with_password(store.clone(), &new).is_ok());
    assert!(Repository::open_with_recovery_key(store.clone(), &recovery).is_ok());
    assert!(matches!(
        repository.change_password(
            &new,
            KdfParams {
                memory_kib: 1024,
                passes: 1,
                lanes: 1
            }
        ),
        Err(Error::InvalidKdfParams { .. })
    ));

    let (added, another) = repository.add_recovery_key().unwrap();

    assert!(Repository::open_with_recovery_key(store.clone(), &another).is_ok());

    repository.remove_key_slot(added).unwrap();

    assert!(matches!(
        Repository::open_with_recovery_key(store.clone(), &another),
        Err(Error::WrongCredentials)
    ));

    let refused = store
        .list("keys/")
        .unwrap()
        .iter()
        .map(|info| {
            let name = &info.path.as_str()["keys/".len()..][..32];

            repository.remove_key_slot(vde_keeping::SlotId::from_hex(name).unwrap())
        })
        .filter(Result::is_err)
        .count();

    assert_eq!(refused, 1);
}

#[test]
fn a_recovery_key_may_be_typed_loosely_and_every_wrong_letter_is_noticed() {
    let key = made(MemoryStore::new()).1;
    let text = key.printable();
    let loosely = text
        .to_lowercase()
        .replace('-', " ")
        .replace('0', "o")
        .replace('1', "l");

    assert!(RecoveryKey::parse(&loosely).unwrap() == key);

    for (at, letter) in text.char_indices().filter(|(_, letter)| *letter != '-') {
        let mut typed = text.to_string();
        let other = if letter == '2' { "3" } else { "2" };

        typed.replace_range(at..=at, other);

        assert!(RecoveryKey::parse(&typed).is_err(), "letter {at}");
    }

    assert!(matches!(
        RecoveryKey::parse("SHORT"),
        Err(Error::InvalidRecoveryKey {
            reason: RecoveryKeyFault::WrongLength { .. }
        })
    ));
}

#[test]
fn two_stores_of_the_same_files_and_password_show_nothing_in_common() {
    let scratch = Scratch::new("in_common");

    fs::write(scratch.at("src/known"), noise(1, 3_000_000)).unwrap();

    let stores = [(); 2].map(|()| {
        let (repository, store) = in_memory();

        repository.backup(&scratch.src(), &all()).unwrap();
        store
    });
    let windows = |store: &MemoryStore| {
        store
            .objects()
            .into_values()
            .flat_map(|bytes| {
                bytes
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .skip(2)
                    .map(|part| u128::from_le_bytes(*part))
                    .collect::<Vec<_>>()
            })
            .filter(|part| *part != 0)
            .collect::<std::collections::HashSet<u128>>()
    };

    assert!(windows(&stores[0]).is_disjoint(&windows(&stores[1])));
}

#[test]
fn what_one_computer_keeps_does_not_push_out_what_another_keeps() {
    let scratch = Scratch::new("computers");
    let (repository, _) = in_memory();

    fs::write(scratch.at("src/a"), b"x").unwrap();

    for day in 0..3 {
        for (hour, host) in [(0, "laptop"), (6, "desktop")] {
            repository
                .backup(
                    &scratch.src(),
                    &BackupOptions {
                        clock: Clock::standing_at(NOW + (day * 24 + hour) * HOUR),
                        hostname: Some(host.into()),
                        ..all()
                    },
                )
                .unwrap();
        }
    }

    let plan = |policy: RetentionPolicy| {
        repository
            .plan_retention_at(&policy, &TimeZone::UTC, NOW + 80 * HOUR)
            .unwrap()
            .into_iter()
            .map(|decision| decision.action)
            .collect::<Vec<_>>()
    };
    let is_kept = |action: &&RetentionAction| matches!(action, RetentionAction::Keep(_));

    let by_day = plan(RetentionPolicy {
        keep_daily: 3,
        ..RetentionPolicy::default()
    });
    let one_each = plan(RetentionPolicy {
        keep_last: 1,
        ..RetentionPolicy::default()
    });

    assert_eq!(by_day.iter().filter(is_kept).count(), 6);
    assert_eq!(one_each.iter().filter(is_kept).count(), 2);
}

#[test]
fn a_policy_that_says_nothing_throws_nothing_away_and_one_of_size_drops_the_oldest() {
    let scratch = Scratch::new("policy");
    let (repository, store) = in_memory();

    for round in 0..3 {
        fs::write(scratch.at("src/a"), noise(round, 300_000)).unwrap();
        repository
            .backup(
                &scratch.src(),
                &BackupOptions {
                    clock: Clock::standing_at(NOW + round as i64 * HOUR),
                    ..all()
                },
            )
            .unwrap();
    }

    let plan = |max_total_bytes| {
        repository
            .plan_retention_at(
                &RetentionPolicy {
                    max_total_bytes,
                    ..RetentionPolicy::default()
                },
                &TimeZone::UTC,
                NOW + 5 * HOUR,
            )
            .unwrap()
    };
    let drops = |limit| {
        plan(Some(limit))
            .iter()
            .filter(|decision| {
                matches!(
                    decision.action,
                    RetentionAction::Drop(DropReason::ExceedsSizeLimit { .. })
                )
            })
            .count()
    };

    for decision in plan(None) {
        assert!(matches!(
            decision.action,
            RetentionAction::Keep(reasons) if reasons.contains(&KeepReason::NoLimitOfTime)
        ));
    }

    assert_eq!([1_000_000, 700_000, 400_000, 1].map(drops), [0, 1, 2, 2]);

    for decision in plan(Some(700_000)) {
        if matches!(decision.action, RetentionAction::Drop(_)) {
            repository.forget_snapshot(decision.snapshot_id).unwrap();
        }
    }

    let thinning = PruneOptions {
        grace_period_secs: 0,
        clock: Clock::standing_at(NOW + 6 * HOUR),
        ..PruneOptions::default()
    };

    repository.prune(&thinning).unwrap();

    let left: u64 = store
        .list("packs/")
        .unwrap()
        .iter()
        .map(|info| info.size)
        .sum();

    assert!(left < 700_000, "{left}");

    is_whole(&repository);
}

#[test]
fn many_small_runs_are_joined_into_few_packs_and_indexes() {
    let scratch = Scratch::new("joined");
    let (repository, store) = in_memory();
    let count = |folder: &str| store.list(folder).unwrap().len();

    for round in 0..40 {
        fs::write(scratch.at(&format!("src/{round}")), noise(round, 5000)).unwrap();
        repository.backup(&scratch.src(), &all()).unwrap();
    }

    assert_eq!((count("packs/"), count("indexes/")), (40, 40));

    let thinning = |hours| PruneOptions {
        clock: Clock::standing_at(now() + hours * HOUR),
        ..PruneOptions::default()
    };

    repository.prune(&thinning(0)).unwrap();
    repository.prune(&thinning(25)).unwrap();

    assert_eq!(count("retiring/"), 0);
    assert!(count("packs/") <= 2, "{}", count("packs/"));
    assert!(count("indexes/") <= 3, "{}", count("indexes/"));

    is_whole(&repository);

    let settled = store.objects();

    repository.prune(&thinning(50)).unwrap();

    assert_eq!(store.objects(), settled);
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64
}

#[test]
fn a_check_by_turns_reaches_every_piece_and_a_sample_compares_with_the_originals() {
    let scratch = Scratch::new("turns");
    let (repository, store) = in_memory();

    for name in 0..8 {
        fs::write(
            scratch.at(&format!("src/{name}")),
            noise(name + 1, 5_000_000),
        )
        .unwrap();
    }

    settles();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();
    let schedule = RotationSchedule {
        cycle_days: 28,
        interval_days: 7,
    };
    let verified = |content| {
        let report = repository
            .check(&CheckOptions {
                content,
                ..CheckOptions::default()
            })
            .unwrap();

        assert!(report.is_ok());
        report.pieces_verified
    };

    let by_turns: usize = (0..4)
        .map(|turn| verified(schedule.for_epoch_days(turn * 7)))
        .sum();

    assert_eq!(by_turns, verified(ContentCheck::All));

    common::spoils(&store, &first(&store, "packs/"), 2_000_000);

    let sampled = || {
        let report = repository
            .check(&CheckOptions {
                sample: Some(SampleCheck {
                    snapshot_id: kept.snapshot_id,
                    source_root: scratch.src(),
                    sample_count: 8,
                    seed: 42,
                }),
                ..CheckOptions::default()
            })
            .unwrap();

        assert!(!report.is_ok());
        report.sample_results
    };
    let with = |samples: &[SampleResult], outcome| -> Vec<PathBuf> {
        samples
            .iter()
            .filter(|sample| sample.outcome == outcome)
            .map(|sample| sample.path.clone())
            .collect()
    };

    let before = sampled();
    let damaged = with(&before, SampleOutcome::DamagedInStore);
    let matched = with(&before, SampleOutcome::Matched);

    assert_eq!((damaged.len(), matched.len()), (1, 7));

    fs::write(scratch.src().join(&matched[0]), b"modified").unwrap();

    let after = sampled();

    assert_eq!(with(&after, SampleOutcome::DamagedInStore), damaged);
    assert_eq!(
        with(&after, SampleOutcome::OriginalChangedOrMissing),
        matched[..1]
    );
    assert_eq!(with(&after, SampleOutcome::Matched).len(), 6);
}

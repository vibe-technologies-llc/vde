mod common;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env, fs,
    path::Path,
    sync::Arc,
    thread,
};

use common::{Asked, PASSWORD, Scratch, Watched, all, in_memory, is_whole, made, noise};
use parking_lot::{Condvar, Mutex};
use vde_core::Secret;
use vde_keeping::{
    BackupOptions, Clock, MemoryStore, ObjectInfo, ObjectPath, PruneOptions, RecoveryKey,
    Repository, Result, SnapshotId, Store,
};

const HOUR: i64 = 3_600_000_000_000;
const NOW: i64 = 1_800_000_000_000_000_000;

fn at(now: i64) -> BackupOptions {
    BackupOptions {
        clock: Clock::standing_at(now),
        ..all()
    }
}

fn thinning(now: i64, grace_hours: u64) -> PruneOptions {
    PruneOptions {
        grace_period_secs: grace_hours * 3600,
        clock: Clock::standing_at(now),
        ..PruneOptions::default()
    }
}

fn beside(
    store: &MemoryStore,
    happens: impl Fn(Asked, &str) -> bool + Send + Sync + 'static,
    does: impl Fn(Repository<MemoryStore>) + Send + Sync + 'static,
) -> Repository<Watched> {
    let (inner, is_done) = (store.clone(), Mutex::new(false));
    let password = Secret::of(PASSWORD);

    let watched = Watched::new(store.clone(), move |asked, path| {
        if happens(asked, path) && !std::mem::replace(&mut *is_done.lock(), true) {
            does(Repository::open_with_password(inner.clone(), &Secret::of(PASSWORD)).unwrap());
        }

        Ok(())
    });

    Repository::open_with_password(watched, &password).unwrap()
}

#[test]
fn a_run_longer_than_its_claim_loses_nothing() {
    for moment in ["snapshots/", "packs/", "indexes/"] {
        let scratch = Scratch::new(&format!("longer_{}", moment.trim_end_matches('/')));
        let (repository, store) = in_memory();

        fs::write(scratch.at("src/old"), noise(1, 300_000)).unwrap();

        let first = repository.backup(&scratch.src(), &at(NOW)).unwrap();

        fs::create_dir(scratch.at("other")).unwrap();
        fs::write(scratch.at("other/same"), noise(1, 300_000)).unwrap();
        fs::write(scratch.at("other/z-new"), noise(2, 300_000)).unwrap();

        let long = beside(
            &store,
            move |asked, path| asked == Asked::Put && path.starts_with(moment),
            move |other| {
                other.forget_snapshot(first.snapshot_id).unwrap();

                for hours in [100, 200, 300] {
                    other.prune(&thinning(NOW + hours * HOUR, 24)).unwrap();
                }
            },
        );
        let kept = long
            .backup(&scratch.at("other"), &at(NOW + HOUR))
            .unwrap()
            .snapshot_id;

        assert_eq!(
            long.read_file_range(kept, Path::new("same"), 0, 300_000)
                .unwrap(),
            noise(1, 300_000)
        );

        is_whole(&long);
    }
}

#[test]
fn what_a_run_found_there_is_not_thinned_out_before_it_is_done() {
    let scratch = Scratch::new("found_there");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/old"), noise(1, 300_000)).unwrap();

    let first = repository.backup(&scratch.src(), &at(NOW)).unwrap();

    repository.forget_snapshot(first.snapshot_id).unwrap();
    repository.mark_retiring(&thinning(NOW, 24)).unwrap();

    let running = beside(
        &store,
        |asked, path| asked == Asked::Put && path.starts_with("snapshots/"),
        |other| {
            let report = other.sweep_retired(&thinning(NOW + 30 * HOUR, 24)).unwrap();

            assert!(report.deleted_packs.is_empty() || report.deferred_retirements.is_empty());
        },
    );
    let kept = running
        .backup(&scratch.src(), &at(NOW + 29 * HOUR))
        .unwrap();

    assert!(
        kept.new_stored_bytes > 300_000,
        "what goes is not relied on"
    );

    repository
        .sweep_retired(&thinning(NOW + 60 * HOUR, 24))
        .unwrap();

    assert_eq!(store.list("packs/").unwrap().len(), 1);

    is_whole(&repository);
}

#[test]
fn a_dead_run_holds_thinning_up_for_three_days_and_no_longer() {
    let scratch = Scratch::new("dead_run");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), noise(1, 100_000)).unwrap();

    let first = repository.backup(&scratch.src(), &at(NOW)).unwrap();

    let dying = Watched::new(store.clone(), |asked, path| {
        if asked == Asked::Put && path.starts_with("snapshots/") || asked == Asked::Delete {
            Err(common::cut_off(path))
        } else {
            Ok(())
        }
    });

    let failed = Repository::open_with_password(dying, &Secret::of(PASSWORD))
        .unwrap()
        .backup(&scratch.src(), &at(NOW));

    assert!(failed.is_err());
    assert_eq!(store.list("claims/").unwrap().len(), 1);

    repository.forget_snapshot(first.snapshot_id).unwrap();

    let early = repository
        .mark_retiring(&thinning(NOW + 71 * HOUR, 24))
        .unwrap();
    let late = repository
        .mark_retiring(&thinning(NOW + 73 * HOUR, 24))
        .unwrap();

    assert_eq!((early.active_claims_seen, early.retire_id), (1, None));
    assert_eq!(late.expired_claims_cleaned, 1);
    assert_eq!(late.retired_packs.len(), 1);
}

struct Behind {
    inner: MemoryStore,
    earlier: BTreeMap<ObjectPath, Vec<u8>>,
    looks_at_claims: Mutex<usize>,
}

impl Store for Behind {
    fn put(&self, path: &ObjectPath, data: &[u8]) -> Result<()> {
        self.inner.put(path, data)
    }

    fn get_range(&self, path: &ObjectPath, offset: u64, len: usize) -> Result<Vec<u8>> {
        self.inner.get_range(path, offset, len)
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectInfo>> {
        let mut looks = self.looks_at_claims.lock();

        *looks += usize::from(prefix == "claims/");

        if *looks > 1 {
            return self.inner.list(prefix);
        }

        let earlier = MemoryStore::new();

        for (path, bytes) in &self.earlier {
            earlier.replace(path, bytes.clone());
        }

        earlier.list(prefix)
    }

    fn delete(&self, path: &ObjectPath) -> Result<()> {
        self.inner.delete(path)
    }
}

#[test]
fn a_claim_listed_but_gone_means_that_its_backup_may_not_be_listed_yet() {
    let scratch = Scratch::new("listed_but_gone");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/old"), noise(1, 300_000)).unwrap();

    let first = repository.backup(&scratch.src(), &at(NOW)).unwrap();

    repository.forget_snapshot(first.snapshot_id).unwrap();

    let marked = store.copy();

    Repository::open_with_password(marked.clone(), &Secret::of(PASSWORD))
        .unwrap()
        .mark_retiring(&thinning(NOW, 24))
        .unwrap();

    let retirement = common::first(&marked, "retiring/");
    let said = common::bytes(&marked, &retirement);
    let earlier = Arc::new(Mutex::new(BTreeMap::new()));

    let running = {
        let (inner, earlier) = (store.clone(), Arc::clone(&earlier));

        beside(
            &store,
            |asked, path| asked == Asked::Put && path.starts_with("snapshots/"),
            move |_| {
                inner.replace(&retirement, said.clone());
                *earlier.lock() = inner.objects();
            },
        )
    };
    let kept = running.backup(&scratch.src(), &at(NOW)).unwrap();

    assert!(
        kept.new_stored_bytes < 300_000,
        "it builds on what is there"
    );

    let behind = Behind {
        inner: store.clone(),
        earlier: earlier.lock().clone(),
        looks_at_claims: Mutex::new(0),
    };

    Repository::open_with_password(behind, &Secret::of(PASSWORD))
        .unwrap()
        .sweep_retired(&thinning(NOW + 30 * HOUR, 24))
        .unwrap();
    is_whole(&repository);
}

#[derive(Default)]
struct Turns {
    state: Mutex<TurnState>,
    changed: Condvar,
}

#[derive(Default)]
struct TurnState {
    waiting: BTreeSet<usize>,
    running: usize,
    next: Option<usize>,
    chance: u64,
    cut_off: BTreeSet<usize>,
    clocks: HashMap<usize, i64>,
    slept: usize,
    died: usize,
}

impl TurnState {
    fn draws(&mut self, below: u64) -> u64 {
        self.chance = self.chance.wrapping_add(0x9e37_79b9_7f4a_7c15);

        let mixed = (self.chance ^ (self.chance >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);

        (mixed ^ (mixed >> 31)) % below
    }

    fn picks(&mut self) {
        if self.running == 0 && self.next.is_none() && !self.waiting.is_empty() {
            let at = self.draws(self.waiting.len() as u64) as usize;

            self.next = self.waiting.iter().nth(at).copied();
        }
    }
}

impl Turns {
    fn waits(&self, who: usize) -> bool {
        let mut state = self.state.lock();

        state.running -= 1;
        state.waiting.insert(who);
        state.picks();
        self.changed.notify_all();

        while state.next != Some(who) {
            self.changed.wait(&mut state);
        }

        state.next = None;
        state.waiting.remove(&who);
        state.running += 1;

        for clock in state.clocks.values_mut() {
            *clock += HOUR / 60;
        }

        if state.draws(150) == 0 {
            let hours = 24 * state.draws(9) as i64;

            for clock in state.clocks.values_mut() {
                *clock += hours * HOUR;
            }

            state.slept += 1;
        }

        if state.draws(400) == 0 {
            state.cut_off.insert(who);
            state.died += 1;
        }

        !state.cut_off.contains(&who)
    }

    fn leaves(&self) {
        let mut state = self.state.lock();

        state.running -= 1;
        state.picks();
        self.changed.notify_all();
    }
}

type View = BTreeMap<ObjectPath, Vec<u8>>;

struct Shared {
    now: View,
    earlier: Vec<View>,
}

#[derive(Clone)]
struct Seat {
    who: usize,
    shared: Arc<Mutex<Shared>>,
    turns: Arc<Turns>,
    seen: Arc<Mutex<usize>>,
    lags: bool,
}

impl Seat {
    fn acts<T>(&self, acts: impl FnOnce(&mut Shared) -> Result<T>) -> Result<T> {
        if !self.turns.waits(self.who) {
            return Err(common::cut_off("computer"));
        }

        acts(&mut self.shared.lock())
    }
}

impl Store for Seat {
    fn put(&self, path: &ObjectPath, data: &[u8]) -> Result<()> {
        self.acts(|shared| {
            if shared.now.contains_key(path) {
                return Err(vde_keeping::Error::ObjectExists {
                    path: path.to_string(),
                });
            }

            let before = shared.now.clone();

            shared.earlier.push(before);
            shared.now.insert(path.clone(), data.to_vec());
            Ok(())
        })
    }

    fn get_range(&self, path: &ObjectPath, offset: u64, len: usize) -> Result<Vec<u8>> {
        self.acts(|shared| {
            let bytes = shared
                .now
                .get(path)
                .ok_or_else(|| vde_keeping::Error::ObjectNotFound {
                    path: path.to_string(),
                })?;
            let start = (offset as usize).min(bytes.len());

            Ok(bytes[start..start.saturating_add(len).min(bytes.len())].to_vec())
        })
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectInfo>> {
        const FURTHEST_BEHIND: usize = 6;

        let behind = if self.lags {
            self.turns.state.lock().draws(FURTHEST_BEHIND as u64) as usize
        } else {
            0
        };

        self.acts(|shared| {
            let newest = shared.earlier.len();
            let mut seen = self.seen.lock();

            *seen = newest.saturating_sub(behind).max(*seen);

            let view = shared.earlier.get(*seen).unwrap_or(&shared.now);

            Ok(view
                .iter()
                .filter(|(path, _)| path.as_str().starts_with(prefix))
                .map(|(path, bytes)| ObjectInfo {
                    path: path.clone(),
                    size: bytes.len() as u64,
                })
                .collect())
        })
    }

    fn delete(&self, path: &ObjectPath) -> Result<()> {
        self.acts(|shared| {
            let before = shared.now.clone();

            shared.earlier.push(before);
            shared.now.remove(path);
            Ok(())
        })
    }
}

fn plays(seed: u64, lags: bool, scratch: &Scratch, recovery: &RecoveryKey, begun: &View) -> Play {
    const COMPUTERS: usize = 4;
    const ROUNDS: u64 = 3;

    let turns = Arc::new(Turns::default());
    let shared = Arc::new(Mutex::new(Shared {
        now: begun.clone(),
        earlier: Vec::new(),
    }));
    let told = Told::default();

    {
        let mut state = turns.state.lock();

        state.chance = seed;
        state.running = COMPUTERS;

        for who in 0..COMPUTERS {
            let wrong_by = state.draws(49) as i64 - 24;

            state.clocks.insert(who, NOW + wrong_by * HOUR);
        }
    }

    thread::scope(|scope| {
        for who in 0..COMPUTERS {
            let (turns, told) = (Arc::clone(&turns), &told);
            let seat = Seat {
                who,
                shared: Arc::clone(&shared),
                turns: Arc::clone(&turns),
                seen: Arc::default(),
                lags,
            };

            scope.spawn(move || {
                let passing = Arc::clone(&turns);
                let clock = Clock::told_by(move |_| passing.state.lock().clocks[&who]);
                let _ = computer(&seat, recovery, scratch, &clock, ROUNDS, told);

                turns.leaves();
            });
        }
    });

    let state = turns.state.lock();
    let now = shared.lock().now.clone();
    let forgotten = told.forgotten.into_inner();
    let kept = told
        .kept
        .into_inner()
        .into_iter()
        .filter(|(id, _)| !forgotten.contains(id))
        .collect();

    Play {
        now,
        kept,
        slept: state.slept,
        died: state.died,
    }
}

#[derive(Default)]
struct Told {
    kept: Mutex<Vec<(SnapshotId, u64)>>,
    forgotten: Mutex<BTreeSet<SnapshotId>>,
}

struct Play {
    now: View,
    kept: Vec<(SnapshotId, u64)>,
    slept: usize,
    died: usize,
}

fn computer(
    seat: &Seat,
    recovery: &RecoveryKey,
    scratch: &Scratch,
    clock: &Clock,
    rounds: u64,
    Told { kept, forgotten }: &Told,
) -> Result<()> {
    let draws = |below| seat.turns.state.lock().draws(below);
    let repository = Repository::open_with_recovery_key(seat.clone(), recovery)?;

    for _ in 0..rounds {
        if seat.who < 2 {
            let set = draws(SETS);
            let report = repository.backup(
                &scratch.at(&format!("set-{set}")),
                &BackupOptions {
                    threads: 1,
                    hostname: Some(format!("computer-{}", seat.who).into_bytes()),
                    clock: clock.clone(),
                    ..all()
                },
            )?;

            kept.lock().push((report.snapshot_id, set));
        } else {
            let options = PruneOptions {
                clock: clock.clone(),
                ..PruneOptions::default()
            };

            for (id, _) in repository.list_snapshots()? {
                if draws(2) == 0 {
                    forgotten.lock().insert(id);
                    repository.forget_snapshot(id)?;
                }
            }

            repository.mark_retiring(&options)?;

            {
                let mut state = seat.turns.state.lock();

                let clock = state.clocks.get_mut(&seat.who).unwrap();

                *clock += 26 * HOUR;
            }

            repository.sweep_retired(&options)?;
        }
    }

    Ok(())
}

const SETS: u64 = 4;

#[test]
fn whatever_the_order_of_several_computers_no_backup_loses_a_piece() {
    let scratch = Scratch::new(&format!("interleaved-{}", std::process::id()));
    let tries = env::var("VDE_KEEPING_TRIES").map_or(60, |tries| tries.parse().unwrap());
    let seed = env::var("VDE_KEEPING_SEED").map_or_else(
        |_| u64::from(std::process::id()) << 20,
        |seed| seed.parse().unwrap(),
    );
    let store = MemoryStore::new();
    let (repository, recovery) = made(store.clone());

    println!("seed {seed}");

    for set in 0..SETS {
        fs::create_dir(scratch.at(&format!("set-{set}"))).unwrap();

        for part in set..set + 3 {
            let path = scratch.at(&format!("set-{set}/part-{}", part % SETS));

            fs::write(path, noise(part % SETS, 20_000)).unwrap();
        }
    }

    for set in 0..SETS {
        repository
            .backup(&scratch.at(&format!("set-{set}")), &at(NOW - 24 * HOUR))
            .unwrap();
    }

    let begun = store.objects();
    let (mut checked, mut slept, mut died, mut deleted) = (0, 0, 0, 0);

    for seed in seed..seed + tries {
        let play = plays(seed, seed % 2 == 0, &scratch, &recovery, &begun);
        let after = MemoryStore::new();

        for (path, bytes) in &play.now {
            after.replace(path, bytes.clone());
        }

        let repository = Repository::open_with_recovery_key(after, &recovery).unwrap();
        let report = repository.check(&common::whole()).unwrap();

        assert!(report.is_ok(), "seed {seed}: {report:?}");

        for (snapshot, set) in &play.kept {
            for part in *set..set + 3 {
                let name = format!("part-{}", part % SETS);
                let read = repository
                    .read_file_range(*snapshot, Path::new(&name), 0, 1 << 20)
                    .unwrap_or_else(|error| panic!("seed {seed}: {name}: {error}"));

                assert_eq!(read, noise(part % SETS, 20_000), "seed {seed}: {name}");

                checked += 1;
            }
        }

        let is_a_pack = |path: &&ObjectPath| path.as_str().starts_with("packs/");

        slept += play.slept;
        died += play.died;
        deleted += begun
            .keys()
            .filter(is_a_pack)
            .filter(|path| !play.now.contains_key(path))
            .count();
    }

    println!("{checked} files read, {slept} sleeps, {died} deaths, {deleted} packs deleted");

    assert!(checked > 0 && slept > 0 && died > 0 && deleted > 0);
}

#[test]
fn a_run_whose_claim_is_never_listed_gives_up_and_keeps_nothing() {
    let scratch = Scratch::new("never_listed");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), noise(1, 100_000)).unwrap();
    drop(repository);

    let hiding = Hiding {
        inner: store.clone(),
        prefix: "claims/",
    };
    let failed = Repository::open_with_password(hiding, &Secret::of(PASSWORD))
        .unwrap()
        .backup(&scratch.src(), &at(NOW));

    assert!(matches!(failed, Err(vde_keeping::Error::ClaimNotListed)));
    assert!(store.list("snapshots/").unwrap().is_empty());
    assert!(store.list("claims/").unwrap().is_empty());
}

#[test]
fn a_run_whose_backup_is_not_listed_yet_leaves_its_claim_standing() {
    let scratch = Scratch::new("listed_late");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), noise(1, 100_000)).unwrap();
    drop(repository);

    let hiding = Hiding {
        inner: store.clone(),
        prefix: "snapshots/",
    };
    let done = Repository::open_with_password(hiding, &Secret::of(PASSWORD))
        .unwrap()
        .backup(&scratch.src(), &at(NOW));

    assert!(done.is_ok());
    assert_eq!(store.list("snapshots/").unwrap().len(), 1);
    assert_eq!(store.list("claims/").unwrap().len(), 1);
}

#[test]
fn an_older_backup_that_goes_while_it_is_looked_for_is_passed_over() {
    let scratch = Scratch::new("parent_gone");
    let (repository, store) = in_memory();

    fs::write(scratch.at("src/a"), noise(1, 100_000)).unwrap();

    repository.backup(&scratch.src(), &at(NOW)).unwrap();

    let gone = common::first(&store, "snapshots/");

    let watched = Watched::new(store.clone(), {
        let store = store.clone();

        move |asked, path| {
            if asked == Asked::Get && path == gone.as_str() {
                let _ = store.delete(&gone);
            }

            Ok(())
        }
    });
    let second = Repository::open_with_password(watched, &Secret::of(PASSWORD))
        .unwrap()
        .backup(&scratch.src(), &at(NOW + HOUR))
        .unwrap();

    assert_eq!(second.parent, None);
}

struct Hiding {
    inner: MemoryStore,
    prefix: &'static str,
}

impl Store for Hiding {
    fn put(&self, path: &ObjectPath, data: &[u8]) -> Result<()> {
        self.inner.put(path, data)
    }

    fn get_range(&self, path: &ObjectPath, offset: u64, len: usize) -> Result<Vec<u8>> {
        self.inner.get_range(path, offset, len)
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectInfo>> {
        if prefix == self.prefix {
            return Ok(Vec::new());
        }

        self.inner.list(prefix)
    }

    fn delete(&self, path: &ObjectPath) -> Result<()> {
        self.inner.delete(path)
    }
}

mod common;

use std::{
    collections::{HashMap, HashSet},
    env, fs, io,
    path::{Path, PathBuf},
    process,
    sync::Arc,
    thread::{self, ThreadId},
};

use common::{PASSWORD, all, is_whole, made, noise};
use parking_lot::Mutex;
use rustix::io::Errno;
use vde_core::Secret;
use vde_keeping::{
    Clock, DiskStep, Error, KdfParams, LocalStore, ObjectInfo, ObjectPath, PruneOptions,
    RecoveryKey, Repository, SnapshotId, Store, StructureIssue,
};

const FOUR_DAYS: i64 = 4 * 24 * 3_600_000_000_000;
const WAYS_TO_LOSE: u64 = 4;

struct Shelf(PathBuf);

impl Shelf {
    fn new(name: &str) -> Self {
        let shelf = Self(env::temp_dir().join(format!("vde-keeping-{}-{name}", process::id())));

        let _ = fs::remove_dir_all(&shelf.0);

        fs::create_dir_all(&shelf.0).unwrap();
        shelf
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone)]
enum Unsure {
    Folder(String),
    Name { path: String, has_contents: bool },
    Gone { path: String, bytes: Vec<u8> },
}

#[derive(Default)]
struct Disk {
    steps: usize,
    cut_at: usize,
    unsure: HashMap<String, Vec<Unsure>>,
    written: HashMap<ThreadId, (String, bool)>,
    without_their_size: HashSet<String>,
}

fn above(path: &str) -> String {
    path.rsplit_once('/')
        .map_or(".", |(above, _)| above)
        .to_owned()
}

impl Disk {
    fn steps(&mut self, root: &Path, step: DiskStep, path: &str) -> io::Result<()> {
        self.steps += 1;

        if self.steps > self.cut_at {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "the power is gone",
            ));
        }

        let writer = thread::current().id();

        match step {
            DiskStep::CreateDir if !root.join(path).exists() => self
                .unsure
                .entry(above(path))
                .or_default()
                .push(Unsure::Folder(path.to_owned())),

            DiskStep::CreateDir => {}

            DiskStep::SyncDir => {
                self.unsure.remove(path);
            }

            DiskStep::CreateTemp | DiskStep::WriteTemp => {
                self.written.insert(writer, (path.to_owned(), false));
            }

            DiskStep::SyncTemp => {
                self.written.insert(writer, (path.to_owned(), true));
            }

            DiskStep::Rename => {
                let has_contents = self.written.remove(&writer).is_some_and(|(_, lasts)| lasts);

                self.without_their_size.insert(path.to_owned());

                self.unsure
                    .entry(above(path))
                    .or_default()
                    .push(Unsure::Name {
                        path: path.to_owned(),
                        has_contents,
                    });
            }

            DiskStep::SyncNamed => {
                self.without_their_size.remove(path);
            }

            DiskStep::Unlink => {
                if let Ok(bytes) = fs::read(root.join(path)) {
                    self.unsure
                        .entry(above(path))
                        .or_default()
                        .push(Unsure::Gone {
                            path: path.to_owned(),
                            bytes,
                        });
                }
            }
        }

        Ok(())
    }

    fn loses(&self, root: &Path, way: u64) {
        let mut chance = way;

        let mut is_lost = || {
            chance = chance
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);

            match way {
                0 => false,
                1 => true,
                _ => chance >> 40 & 1 == 1,
            }
        };

        for (written, lasts) in self.written.values() {
            if !lasts && root.join(written).exists() {
                fs::write(root.join(written), b"torn").unwrap();
            }
        }

        for named in &self.without_their_size {
            if root.join(named).exists() {
                fs::write(root.join(named), b"").unwrap();
            }
        }

        for unsure in self.unsure.values().flatten() {
            match unsure {
                Unsure::Folder(path) if is_lost() => {
                    let _ = fs::remove_dir_all(root.join(path));
                }

                Unsure::Name { path, .. } if is_lost() => {
                    let _ = fs::remove_file(root.join(path));
                }

                Unsure::Name {
                    path,
                    has_contents: false,
                } => {
                    let length = fs::metadata(root.join(path)).map_or(0, |about| about.len());
                    let _ = fs::write(root.join(path), vec![0; length as usize]);
                }

                Unsure::Gone { path, bytes } if is_lost() && !root.join(path).exists() => {
                    fs::write(root.join(path), bytes).unwrap();
                }

                _ => {}
            }
        }
    }
}

fn copied(from: &Path, to: &Path) {
    let _ = fs::remove_dir_all(to);

    fs::create_dir_all(to).unwrap();

    for entry in fs::read_dir(from).unwrap().flatten() {
        let (one, other) = (entry.path(), to.join(entry.file_name()));

        if one.is_dir() {
            copied(&one, &other);
        } else {
            fs::copy(one, other).unwrap();
        }
    }
}

fn watched(root: &Path, cut_at: usize) -> (LocalStore, Arc<Mutex<Disk>>) {
    let disk = Arc::new(Mutex::new(Disk {
        cut_at,
        ..Disk::default()
    }));
    let (heard, place) = (Arc::clone(&disk), root.to_path_buf());

    let store = LocalStore::open(root)
        .unwrap()
        .with_hook(Arc::new(move |step, path| {
            heard.lock().steps(&place, step, path.to_str().unwrap())
        }));

    (store, disk)
}

fn at_every_step(
    shelf: &Shelf,
    before: &Path,
    does: impl Fn(LocalStore) -> bool,
    then: impl Fn(&Path, &str),
) {
    let (there, after) = (shelf.at("there"), shelf.at("after"));
    let mut steps = 0;
    let mut seen = HashSet::new();

    loop {
        copied(before, &there);

        let (store, disk) = watched(&there, steps);
        let is_done = does(store);
        let disk = disk.lock();

        let ways = if disk.unsure.is_empty() && disk.written.is_empty() {
            1
        } else {
            WAYS_TO_LOSE
        };

        for way in 0..ways {
            copied(&there, &after);
            disk.loses(&after, way);
            then(&after, &format!("cut after step {steps}, way {way}"));
        }

        seen.extend(disk.unsure.keys().cloned());

        if disk.steps <= steps {
            assert!(is_done, "nothing was in the way");

            break;
        }

        steps += 1;
    }

    assert!(steps > 5, "only {steps} steps were cut");
    assert!(!seen.is_empty(), "nothing was ever unsure");
}

struct Kept {
    shelf: Shelf,
    recovery: RecoveryKey,
    earlier: SnapshotId,
    forgotten: SnapshotId,
}

impl Kept {
    fn new(name: &str) -> Self {
        let shelf = Shelf::new(name);
        let src = shelf.at("src");
        let (repository, recovery) = made(LocalStore::create(shelf.at("store")).unwrap());

        fs::create_dir(&src).unwrap();
        fs::write(src.join("gone"), noise(1, 200_000)).unwrap();
        fs::write(src.join("stays"), noise(2, 150_000)).unwrap();

        let forgotten = repository.backup(&src, &all()).unwrap().snapshot_id;

        fs::remove_file(src.join("gone")).unwrap();
        fs::write(src.join("photo"), b"the only copy").unwrap();

        let earlier = repository.backup(&src, &all()).unwrap().snapshot_id;

        fs::write(src.join("new"), noise(3, 200_000)).unwrap();
        fs::create_dir(src.join("folder")).unwrap();
        fs::write(src.join("folder/note"), b"written later").unwrap();

        Self {
            shelf,
            recovery,
            earlier,
            forgotten,
        }
    }

    fn opened(&self, root: &Path) -> Repository<LocalStore> {
        Repository::open_with_recovery_key(LocalStore::open(root).unwrap(), &self.recovery).unwrap()
    }

    fn is_all_there(&self, root: &Path, when: &str) {
        let repository = self.opened(root);
        let read = |snapshot, name: &str| {
            repository
                .read_file_range(snapshot, Path::new(name), 0, 1 << 20)
                .unwrap_or_else(|error| panic!("{when}: {name}: {error}"))
        };

        is_whole_or_mended(&repository, root, when);

        assert_eq!(read(self.earlier, "photo"), b"the only copy", "{when}");
        assert_eq!(read(self.earlier, "stays"), noise(2, 150_000), "{when}");

        let next = repository
            .backup(&self.shelf.at("src"), &all())
            .unwrap_or_else(|error| panic!("{when}: {error}"))
            .snapshot_id;

        assert_eq!(read(next, "folder/note"), b"written later", "{when}");
        assert_eq!(read(next, "new"), noise(3, 200_000), "{when}");

        is_whole(&repository);
    }

    fn is_tidied(&self, root: &Path, when: &str) {
        let repository = self.opened(root);

        for left in names_without_a_size(root) {
            common::sets_times(&left, (1, 0), (1, 0));
        }

        for days in 1..4 {
            repository.prune(&thinning(days)).unwrap();
        }

        let report = is_whole(&repository);

        assert_eq!(report.unindexed_packs, 0, "{when}");
        assert!(
            repository.store().list("claims/").unwrap().is_empty(),
            "{when}"
        );
        assert!(
            repository.store().list("retiring/").unwrap().is_empty(),
            "{when}"
        );
    }
}

fn names_without_a_size(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .unwrap()
        .flatten()
        .flat_map(|entry| {
            let about = entry.metadata().unwrap();

            if about.is_dir() {
                names_without_a_size(&entry.path())
            } else if about.len() == 0 {
                vec![entry.path()]
            } else {
                Vec::new()
            }
        })
        .collect()
}

fn is_whole_or_mended(repository: &Repository<LocalStore>, root: &Path, when: &str) {
    let report = repository.check(&common::whole()).unwrap();

    if names_without_a_size(root).is_empty() {
        assert!(report.is_ok(), "{when}: {report:?}");

        return;
    }

    assert!(report.damaged_pieces.is_empty(), "{when}: {report:?}");

    for issue in &report.structure_issues {
        if let StructureIssue::UnreadableSnapshot { snapshot_id } = *issue {
            repository.forget_snapshot(snapshot_id).unwrap();
        }
    }

    repository.repair(&report, &[]).unwrap();
    is_whole(repository);
}

fn thinning(rounds: i64) -> PruneOptions {
    PruneOptions {
        clock: Clock::standing_at(now() + rounds * FOUR_DAYS),
        ..PruneOptions::default()
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64
}

#[test]
fn a_first_run_cut_off_at_any_step_is_gone_on_with() {
    let shelf = Shelf::new("first_run");
    let src = shelf.at("src");
    let (_, recovery) = made(LocalStore::create(shelf.at("store")).unwrap());
    let opened = |store| Repository::open_with_recovery_key(store, &recovery).unwrap();

    fs::create_dir(&src).unwrap();
    fs::write(src.join("photo"), noise(1, 200_000)).unwrap();
    fs::write(src.join("note"), b"a note").unwrap();

    at_every_step(
        &shelf,
        &shelf.at("store"),
        |store| opened(store).backup(&src, &all()).is_ok(),
        |root, when| {
            let repository = opened(LocalStore::open(root).unwrap());

            is_whole_or_mended(&repository, root, when);

            let kept = repository.backup(&src, &all()).unwrap().snapshot_id;
            let photo = repository.read_file_range(kept, Path::new("photo"), 0, 1 << 20);

            assert_eq!(photo.unwrap(), noise(1, 200_000), "{when}");

            is_whole(&repository);
        },
    );
}

#[test]
fn a_later_run_cut_off_at_any_step_leaves_the_earlier_ones_whole() {
    let kept = Kept::new("later_run");

    at_every_step(
        &kept.shelf,
        &kept.shelf.at("store"),
        |store| {
            Repository::open_with_recovery_key(store, &kept.recovery)
                .unwrap()
                .backup(&kept.shelf.at("src"), &all())
                .is_ok()
        },
        |root, when| {
            kept.is_all_there(root, when);
            kept.is_tidied(root, when);
        },
    );
}

#[test]
fn a_thinning_cut_off_at_any_step_takes_nothing_that_is_needed() {
    let kept = Kept::new("thinning");

    kept.opened(&kept.shelf.at("store"))
        .forget_snapshot(kept.forgotten)
        .unwrap();

    at_every_step(
        &kept.shelf,
        &kept.shelf.at("store"),
        |store| {
            let repository = Repository::open_with_recovery_key(store, &kept.recovery).unwrap();

            (1..3).all(|round| repository.prune(&thinning(round)).is_ok())
        },
        |root, when| {
            kept.is_all_there(root, when);
            kept.is_tidied(root, when);
        },
    );
}

#[test]
fn a_change_of_password_cut_off_at_any_step_locks_nobody_out() {
    let kept = Kept::new("password");
    let (old, new) = (Secret::of(PASSWORD), Secret::of("another"));

    at_every_step(
        &kept.shelf,
        &kept.shelf.at("store"),
        |store| {
            Repository::open_with_recovery_key(store, &kept.recovery)
                .unwrap()
                .change_password(&new, KdfParams::LEAST)
                .is_ok()
        },
        |root, when| {
            let opens = |password| {
                Repository::open_with_password(LocalStore::open(root).unwrap(), password)
            };

            assert!(opens(&old).is_ok() || opens(&new).is_ok(), "{when}");

            is_whole_or_mended(&kept.opened(root), root, when);
        },
    );
}

#[test]
fn a_store_cut_off_while_it_is_made_is_either_there_or_can_be_made_again() {
    let shelf = Shelf::new("made");
    let password = Secret::of(PASSWORD);
    let makes = |store| Repository::init_with_kdf(store, &password, KdfParams::LEAST);

    fs::create_dir(shelf.at("store")).unwrap();

    at_every_step(
        &shelf,
        &shelf.at("store"),
        |store| makes(store).is_ok(),
        |root, when| {
            let store = || LocalStore::open(root).unwrap();

            match makes(store()) {
                Ok((_, recovery)) => {
                    is_whole(&Repository::open_with_recovery_key(store(), &recovery).unwrap());
                }

                Err(Error::AlreadyInitialized) => is_whole_or_mended(
                    &Repository::open_with_password(store(), &password).unwrap(),
                    root,
                    when,
                ),

                Err(error) => panic!("{when}: {error}"),
            }
        },
    );
}

#[test]
fn what_a_cut_off_run_left_lying_is_cleared_a_day_later_and_not_before() {
    let shelf = Shelf::new("left_lying");
    let store = LocalStore::create(shelf.at("store")).unwrap();
    let path = ObjectPath::parse("packs/ab/one").unwrap();

    store.put(&path, b"whole").unwrap();

    let (old, fresh) = (
        shelf.at("store/packs/ab/.tmp.old"),
        shelf.at("store/packs/ab/.tmp.fresh"),
    );

    fs::create_dir(shelf.at("store/keys")).unwrap();

    let without_its_size = shelf.at("store/packs/ab/two");
    let a_key = shelf.at("store/keys/one.key");

    for left in [&old, &fresh, &without_its_size, &a_key] {
        fs::write(left, b"").unwrap();
    }

    for old in [&old, &without_its_size, &a_key] {
        common::sets_times(old, (1, 0), (now() / 1_000_000_000 - 90_000, 0));
    }

    assert_eq!(store.clear_unfinished().unwrap(), 2);
    assert!(!old.exists() && !without_its_size.exists());
    assert!(fresh.exists() && a_key.exists());

    fs::remove_file(a_key).unwrap();

    assert_eq!(
        store.list("").unwrap(),
        [ObjectInfo {
            path: path.clone(),
            size: 5
        }]
    );
}

#[test]
fn a_store_whose_drive_is_not_there_is_not_made_up() {
    let shelf = Shelf::new("unplugged");

    assert!(matches!(
        LocalStore::open(shelf.at("drive/store")),
        Err(Error::StoreNotFound { .. })
    ));
    assert!(!shelf.at("drive").exists());

    let store = LocalStore::create(shelf.at("drive/store")).unwrap();

    fs::remove_dir_all(shelf.at("drive")).unwrap();

    assert!(
        store
            .put(&ObjectPath::parse("config").unwrap(), b"x")
            .is_err()
    );
    assert!(!shelf.at("drive").exists());
}

#[test]
fn a_full_drive_fails_plainly_and_harms_no_earlier_backup() {
    let kept = Kept::new("full");
    let store = kept.shelf.at("store");
    let full = LocalStore::open(&store)
        .unwrap()
        .with_hook(Arc::new(|step, path| {
            if step == DiskStep::WriteTemp && path.starts_with("packs") {
                Err(Errno::NOSPC.into())
            } else {
                Ok(())
            }
        }));

    let repository = Repository::open_with_recovery_key(full, &kept.recovery).unwrap();

    let failed = repository.backup(&kept.shelf.at("src"), &all());

    assert!(matches!(
        failed,
        Err(Error::StoreIo { source, .. }) if source.kind() == io::ErrorKind::StorageFull
    ));
    assert!(repository.store().list("claims/").unwrap().is_empty());

    kept.is_all_there(&store, "after a full drive");
}

use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use rustix::{fs::syncfs, process::geteuid};
use serde::{Deserialize, Serialize};
use vde_core::Secret;
use vde_packing::{Format, Level, Skips};

use crate::{
    about::Allowed,
    bin::{Bin, Binned},
    copiers::{Copiers, Job},
    copying::{
        Clash, Going, Keeps, another_name, brought, brought_from, checked_name, is_there, weight_of,
    },
    deleting::{self, Ended},
    error::{Error, Result},
    folder::name_of,
    held::{Held, Owner, Spot, settled_past_the_links_of_others, trusted_by_the_machine},
    mounts::{self, Mounts},
    packed::{self, Made},
    said,
    trouble::{Trouble, Why},
    words,
};

const EVERY_MODE: u32 = 0o7777;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Way {
    Copy,
    Move,
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Work {
    Bring {
        #[serde(with = "said::paths")]
        paths: Vec<PathBuf>,
        #[serde(with = "said::path")]
        into: PathBuf,
        way: Way,
        clash: Clash,
    },
    Bin(#[serde(with = "said::paths")] Vec<PathBuf>),
    PutBack(#[serde(with = "said::paths")] Vec<PathBuf>),
    Delete(#[serde(with = "said::paths")] Vec<PathBuf>),
    Rename {
        #[serde(with = "said::path")]
        path: PathBuf,
        name: OsString,
    },
    RenameAll(Vec<NewName>),
    MakeAFolder(#[serde(with = "said::path")] PathBuf),
    MakeAFile(#[serde(with = "said::path")] PathBuf),
    Keep {
        #[serde(with = "said::path")]
        into: PathBuf,
        name: OsString,
        #[serde(with = "said::bytes")]
        holds: Arc<[u8]>,
    },
    Allow {
        #[serde(with = "said::paths")]
        paths: Vec<PathBuf>,
        allowed: Vec<Allowed>,
        goes_inside: bool,
    },
    Unpack {
        #[serde(with = "said::path")]
        archive: PathBuf,
        #[serde(with = "said::path")]
        into: PathBuf,
        #[serde(with = "said::secret")]
        password: Option<Secret>,
    },
    Pack {
        #[serde(with = "said::paths")]
        paths: Vec<PathBuf>,
        #[serde(with = "said::path")]
        into: PathBuf,
        name: OsString,
        how: How,
    },
    Undo(Vec<Done>),
    DoAgain(Vec<Done>),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct How {
    pub format: Format,
    pub level: Level,
    #[serde(with = "said::secret")]
    pub password: Option<Secret>,
    pub hides_names: bool,
    pub skips: Skips,
    pub largest_part: Option<u64>,
    pub bins_the_originals: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct NewName {
    #[serde(with = "said::path")]
    pub path: PathBuf,
    pub name: OsString,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Done {
    Made(#[serde(with = "said::path")] PathBuf),
    Moved {
        #[serde(with = "said::path")]
        from: PathBuf,
        #[serde(with = "said::path")]
        to: PathBuf,
    },
    Emptied {
        #[serde(with = "said::path")]
        path: PathBuf,
        mode: u32,
    },
    MadeAgain {
        #[serde(with = "said::path")]
        path: PathBuf,
        mode: u32,
    },
    Binned(Binned),
    Allowed {
        #[serde(with = "said::path")]
        path: PathBuf,
        mode: u32,
        owner: u32,
        group: u32,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Outcome {
    pub done: Vec<Done>,
    #[serde(with = "said::paths")]
    pub shows: Vec<PathBuf>,
    pub failed: Vec<Trouble>,
    pub deleted: u64,
    #[serde(with = "said::paths")]
    pub stays: Vec<PathBuf>,
}

struct Worker<'a> {
    is_the_machine: bool,
    trusts: Option<Vec<u32>>,
    bin: &'a Bin,
    going: &'a Going,
    outcome: Outcome,
    copiers: Option<Copiers>,
    on_their_way: HashSet<PathBuf>,
}

impl Work {
    pub fn going_on(&self, name: &str) -> String {
        match self {
            Self::Bring { way: Way::Copy, .. } => words::copying(name),
            Self::Bring { way: Way::Move, .. } => words::moving(name),
            Self::Bring { way: Way::Link, .. } => words::linking(name),
            Self::Bin(_) => words::binning(name),
            Self::PutBack(_) => words::putting_back(name),
            Self::Delete(_) => words::deleting(name),
            Self::Rename { .. } | Self::RenameAll(_) => words::renaming(name),
            Self::MakeAFolder(_) | Self::MakeAFile(_) | Self::Keep { .. } => words::making(name),
            Self::Allow { .. } => words::changing_allowed(name),
            Self::Unpack { .. } => words::unpacking(name),
            Self::Pack { .. } => words::packing(name),
            Self::Undo(_) => words::undoing(name),
            Self::DoAgain(_) => words::doing_again(name),
        }
    }

    pub fn touches(&self) -> Vec<&Path> {
        match self {
            Self::Bring { paths, into, .. } | Self::Pack { paths, into, .. } => {
                paths.iter().chain([into]).map(PathBuf::as_path).collect()
            }

            Self::Bin(paths)
            | Self::PutBack(paths)
            | Self::Delete(paths)
            | Self::Allow { paths, .. } => paths.iter().map(PathBuf::as_path).collect(),

            Self::Rename { path, .. } | Self::MakeAFolder(path) | Self::MakeAFile(path) => {
                vec![path]
            }

            Self::Keep { into, .. } => vec![into],
            Self::RenameAll(names) => names.iter().map(|named| named.path.as_path()).collect(),
            Self::Unpack { archive, into, .. } => vec![archive, into],

            Self::Undo(done) | Self::DoAgain(done) => done.iter().flat_map(Done::touches).collect(),
        }
    }

    pub fn empties(&self) -> &[PathBuf] {
        match self {
            Self::Bin(paths) | Self::PutBack(paths) | Self::Delete(paths) => paths,
            _ => &[],
        }
    }

    pub fn clashes(&self) -> Vec<PathBuf> {
        match self {
            Self::Bring { paths, into, .. } => paths
                .iter()
                .filter_map(|path| Some((path, into.join(path.file_name()?))))
                .filter(|(path, to)| is_there(to) && !is_the_same(path, to))
                .map(|(_, to)| to)
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn done_by(self, bin: &Bin, going: &Going) -> Outcome {
        let trusts = trusted_by_the_machine().map(|trusted| trusted.to_vec());

        self.done_trusting(bin, going, trusts)
    }

    fn done_trusting(self, bin: &Bin, going: &Going, trusts: Option<Vec<u32>>) -> Outcome {
        let mut worker = Worker {
            is_the_machine: geteuid().is_root(),
            trusts,
            bin,
            going,
            outcome: Outcome::default(),
            copiers: None,
            on_their_way: HashSet::new(),
        };

        match self {
            Self::Bring {
                paths,
                into,
                way,
                clash,
            } => worker.bring_all(&paths, &into, way, clash),

            Self::Bin(paths) => worker.each(&paths, Worker::throw_away),
            Self::PutBack(paths) => worker.each(&paths, Worker::put_back),
            Self::Delete(paths) => worker.delete(&paths),
            Self::Undo(done) | Self::DoAgain(done) => worker.undo(done),

            Self::Unpack {
                archive,
                into,
                password,
            } => worker.unpack(&archive, &into, password.as_ref()),

            Self::Pack {
                paths,
                into,
                name,
                how,
            } => worker.pack(&paths, &into, &name, &how),

            Self::Allow {
                paths,
                allowed,
                goes_inside,
            } => {
                for path in paths {
                    worker.allow(&path, &allowed, goes_inside);
                }
            }

            Self::Rename { path, name } => {
                let renamed = worker.rename(&path, &name);

                worker.note(renamed);
            }

            Self::RenameAll(names) => worker.rename_all(names),

            Self::MakeAFolder(path) => {
                let made = worker.make(&path, Spot::makes_a_folder);

                worker.note(made);
            }

            Self::MakeAFile(path) => {
                let made = worker.make(&path, Spot::makes_a_file);

                worker.note(made);
            }

            Self::Keep { into, name, holds } => {
                let kept = worker.keep(&into, &name, &holds);

                worker.note(kept);
            }
        }

        worker.outcome
    }
}

impl How {
    pub fn of(format: Format) -> Self {
        Self {
            format,
            level: Level::Normal,
            password: None,
            hides_names: false,
            skips: Skips::default(),
            largest_part: None,
            bins_the_originals: false,
        }
    }
}

impl Done {
    fn touches(&self) -> Vec<&Path> {
        match self {
            Self::Moved { from, to } => vec![from, to],
            Self::Binned(Binned { file, was_at }) => vec![file, was_at],

            Self::Made(path)
            | Self::Emptied { path, .. }
            | Self::MadeAgain { path, .. }
            | Self::Allowed { path, .. } => vec![path],
        }
    }
}

impl Worker<'_> {
    fn note(&mut self, done: Result<()>) {
        if let Err(error) = done
            && !matches!(error, Error::Stopped)
        {
            self.outcome.failed.push(error.into());
        }
    }

    fn each(&mut self, paths: &[PathBuf], done: fn(&mut Self, &Path) -> Result<()>) {
        self.going.expect(paths.len() as u64);

        for path in paths {
            if self.going.is_stopped() {
                break;
            }

            self.going.at(path.file_name().unwrap_or_default());

            let done = done(self, path);

            if done.is_ok() {
                self.going.is_rid_of(path);
            }

            self.note(done);
            self.going.advance(1);
        }
    }

    fn throw_away(&mut self, path: &Path) -> Result<()> {
        let binned = match &self.trusts {
            Some(_) => self.bin.take_from(path, &self.settled(path)?)?,
            None => self.bin.take(path)?,
        };

        self.outcome.done.push(Done::Binned(binned));
        Ok(())
    }

    fn put_back(&mut self, path: &Path) -> Result<()> {
        let about = self.bin.about(path)?;
        let to = self.put_where_it_was(&Binned {
            file: path.to_path_buf(),
            was_at: about.was_at,
        })?;

        self.outcome.done.push(Done::Made(to));
        Ok(())
    }

    fn put_where_it_was(&self, binned: &Binned) -> Result<PathBuf> {
        let Some(trusted) = &self.trusts else {
            return self.bin.put_back(binned);
        };

        self.bin.put_back_into(binned, |folder| {
            settled_past_the_links_of_others(folder, trusted, true)
                .map_err(|source| Error::settling(folder, source))
        })
    }

    fn settled_whole(&self, path: &Path) -> Result<PathBuf> {
        match &self.trusts {
            Some(trusted) => settled_past_the_links_of_others(path, trusted, false),
            None => fs::canonicalize(path),
        }
        .map_err(|source| Error::settling(path, source))
    }

    fn settled(&self, path: &Path) -> Result<PathBuf> {
        match (path.parent(), path.file_name()) {
            (Some(folder), Some(name)) => Ok(self.settled_whole(folder)?.join(name)),
            _ => Ok(path.to_path_buf()),
        }
    }

    fn spot(&self, path: &Path) -> Result<Spot> {
        Spot::at(&self.settled(path)?).map_err(|source| Error::written(path, source))
    }

    fn delete(&mut self, paths: &[PathBuf]) {
        const MOST_HANDS: usize = 4;

        let hands = paths
            .first()
            .and_then(|path| path.parent())
            .map_or(1, |folder| {
                Mounts::now().hands_for(paths, folder, mounts::spins)
            })
            .min(MOST_HANDS);

        let Ended {
            deleted,
            stays,
            failed,
        } = deleting::deleted(paths, hands, (self.bin, self.going), |folder| {
            self.settled_whole(folder)
        });

        self.outcome.deleted = deleted;
        self.outcome.stays = stays;
        self.outcome
            .failed
            .extend(failed.into_iter().map(Trouble::from));
    }

    fn rename(&mut self, path: &Path, name: &OsString) -> Result<()> {
        checked_name(name)?;

        let to = path.with_file_name(name);

        self.rename_there(path, &to)?;
        self.outcome.shows.push(to);
        Ok(())
    }

    fn rename_all(&mut self, names: Vec<NewName>) {
        self.going.expect(names.len() as u64);

        let mut waiting = HashMap::new();
        let mut order = Vec::new();

        for NewName { path, name } in names {
            if path.file_name() == Some(name.as_os_str()) {
                self.going.advance(1);
            } else if let Err(error) = checked_name(&name) {
                self.note(Err(error));
                self.going.advance(1);
            } else {
                waiting.insert(path.clone(), path.with_file_name(name));
                order.push(path);
            }
        }

        for first in order {
            if self.going.is_stopped() {
                break;
            }

            let mut chain = Vec::new();
            let mut next = first.clone();

            while let Some(to) = waiting.remove(&next) {
                chain.push((next, to.clone()));
                next = to;
            }

            if chain.len() > 1 && next == first {
                self.rename_in_a_ring(&chain);
            } else {
                self.rename_from_the_end(&chain);
            }

            self.going.advance(chain.len() as u64);
        }
    }

    fn rename_from_the_end(&mut self, chain: &[(PathBuf, PathBuf)]) {
        for (from, to) in chain.iter().rev() {
            self.going.at(from.file_name().unwrap_or_default());

            let renamed = self.rename_there(from, to);

            if renamed.is_ok() {
                self.outcome.shows.push(to.clone());
            }

            self.note(renamed);
        }
    }

    fn rename_in_a_ring(&mut self, ring: &[(PathBuf, PathBuf)]) {
        const ASIDE: &str = ".renaming";

        let Some(((first, first_to), others)) = ring.split_first() else {
            return;
        };
        let aside = another_name(first.parent().unwrap_or(Path::new("/")), OsStr::new(ASIDE));

        let before = self.outcome.done.len();
        let renamed = self
            .rename_there(first, &aside)
            .and_then(|()| {
                others
                    .iter()
                    .rev()
                    .try_for_each(|(from, to)| self.rename_there(from, to))
            })
            .and_then(|()| self.rename_there(&aside, first_to));

        if renamed.is_ok() {
            self.outcome
                .shows
                .extend(ring.iter().map(|(_, to)| to.clone()));
        } else {
            let is_kept = self.take_back(before);

            self.note(is_kept);
        }

        self.note(renamed);
    }

    fn take_back(&mut self, since: usize) -> Result<()> {
        while self.outcome.done.len() > since {
            if let Some(Done::Moved { from, to }) = self.outcome.done.last() {
                self.spot(to)?
                    .moves_to(&self.spot(from)?)
                    .map_err(|source| Error::written(from, source))?;
            }

            self.outcome.done.pop();
        }

        Ok(())
    }

    fn rename_there(&mut self, from: &Path, to: &Path) -> Result<()> {
        self.spot(from)?
            .moves_to(&self.spot(to)?)
            .map_err(|source| Error::written(to, source))?;
        self.outcome.done.push(Done::Moved {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
        });
        Ok(())
    }

    fn make(&mut self, wanted: &Path, made: impl FnOnce(&Spot) -> io::Result<File>) -> Result<()> {
        let name = wanted.file_name().unwrap_or_default();

        checked_name(name)?;

        let path = if is_there(wanted) {
            another_name(wanted.parent().unwrap_or(Path::new("/")), name)
        } else {
            wanted.to_path_buf()
        };

        let there = self.spot(&path)?;

        made(&there)
            .and_then(|made| Held::from(&made))
            .map_err(|source| Error::written(&path, source))
            .map(|made| self.give_to_the_folder(&there, &made))?;
        self.outcome.shows.push(path.clone());
        self.outcome.done.push(Done::Made(path));
        Ok(())
    }

    fn keep(&mut self, into: &Path, name: &OsStr, holds: &[u8]) -> Result<()> {
        checked_name(name)?;

        self.make(&into.join(name), |there| {
            let mut file = there.makes_a_file()?;

            if let Err(error) = file.write_all(holds) {
                let _ = there.removes_the_file();

                return Err(error);
            }

            Ok(file)
        })
    }

    fn unpack(&mut self, archive: &Path, into: &Path, password: Option<&Secret>) {
        let unpacked = self.settled_whole(into).and_then(|folder| {
            let owner = self.owner_for(&folder);

            packed::unpacked(archive, (into, &folder), password, owner, self.going)
        });

        self.keep_what_was_made(unpacked);
    }

    fn pack(&mut self, paths: &[PathBuf], into: &Path, name: &OsStr, how: &How) {
        let packed = self.settled_whole(into).and_then(|folder| {
            let owner = self.owner_for(&folder);

            packed::packed(paths, (into, &folder), name, how, owner, self.going)
        });
        let left_out = packed
            .as_ref()
            .ok()
            .map(|made| made.left_out.clone())
            .filter(|_| how.bins_the_originals);

        self.keep_what_was_made(packed);

        if let Some(left_out) = left_out {
            self.bin_the_originals(paths, into, &left_out);
        }
    }

    fn bin_the_originals(&mut self, paths: &[PathBuf], into: &Path, left_out: &[PathBuf]) {
        for path in paths {
            let name = path.file_name().unwrap_or_default();

            let stays = if is_within(into, path) {
                Some(words::original_holds_the_archive(name_of(path)))
            } else if left_out.iter().any(|left| left.starts_with(name)) {
                Some(words::original_is_not_whole(name_of(path)))
            } else {
                None
            };

            match stays {
                Some(told) => self.outcome.failed.push(Trouble {
                    told,
                    why: Why::Other,
                    at: None,
                }),

                None => {
                    let binned = self.throw_away(path);

                    self.note(binned);
                }
            }
        }
    }

    fn owner_for(&self, folder: &Path) -> Option<vde_packing::Owner> {
        match self.owner_like(Held::new(folder).and_then(|folder| folder.about())) {
            Owner::These { person, group } => Some(vde_packing::Owner { person, group }),
            Owner::WhoeverCopies | Owner::AsBefore => None,
        }
    }

    fn keep_what_was_made(&mut self, made: Result<Made>) {
        let Made { paths, left_out } = match made {
            Ok(made) => made,
            Err(error) => return self.note(Err(error)),
        };

        if let Some(path) = paths.first()
            && !left_out.is_empty()
        {
            let name = path.file_name().unwrap_or_default().to_string_lossy();

            self.outcome.failed.push(Trouble {
                told: words::left_out(left_out.len() as u64, name),
                why: Why::Other,
                at: None,
            });
        }

        self.outcome.shows.extend_from_slice(&paths);
        self.outcome.done.extend(paths.into_iter().map(Done::Made));
    }

    fn bring_all(&mut self, paths: &[PathBuf], into: &Path, way: Way, clash: Clash) {
        let going = self.going;

        match way {
            Way::Link => self.bring_each(paths, into, way, clash),

            Way::Move => {
                let leaving: Vec<&PathBuf> = paths
                    .iter()
                    .filter(|path| !is_on_the_same_drive(path, into))
                    .collect();

                let weight = leaving
                    .iter()
                    .map(|path| weight_of(path, &|| !going.is_stopped()));

                going.expect(weight.sum());

                if leaving.is_empty() {
                    self.bring_each(paths, into, way, clash);
                } else {
                    self.bring_each_by_several(paths, into, way, clash);
                }
            }

            Way::Copy => {
                let is_over = AtomicBool::new(false);
                let is_wanted = || !going.is_stopped() && !is_over.load(Ordering::Relaxed);

                thread::scope(|both| {
                    both.spawn(|| {
                        let weight = paths.iter().map(|path| weight_of(path, &is_wanted)).sum();

                        if is_wanted() {
                            going.expect(weight);
                        }
                    });
                    self.bring_each_by_several(paths, into, way, clash);
                    is_over.store(true, Ordering::Relaxed);
                });
            }
        }
    }

    fn bring_each_by_several(&mut self, paths: &[PathBuf], into: &Path, way: Way, clash: Clash) {
        let going = self.going;
        let hands = Mounts::now().hands_for(paths, into, mounts::spins);

        thread::scope(|scope| {
            self.copiers = (hands > 1).then(|| Copiers::begin(scope, hands, going));
            self.bring_each(paths, into, way, clash);
            self.settle();
            self.copiers = None;
        });
    }

    fn settle(&mut self) {
        let Some(copiers) = &self.copiers else {
            return;
        };

        for ended in copiers.settled() {
            self.outcome
                .failed
                .extend(ended.failed.into_iter().map(Trouble::from));

            match ended.done {
                Ok(()) => {
                    self.outcome.done.push(Done::Made(ended.to.clone()));
                    self.outcome.shows.push(ended.to);
                }

                Err(error) => self.note(Err(error)),
            }
        }

        self.on_their_way.clear();
    }

    fn settle_what_goes_to(&mut self, to: &Path) {
        if self.on_their_way.contains(to) {
            self.settle();
        }
    }

    fn free_name(&mut self, into: &Path, name: &OsStr) -> PathBuf {
        let free = another_name(into, name);

        if !self.on_their_way.contains(&free) {
            return free;
        }

        self.settle();
        another_name(into, name)
    }

    fn bring_each(&mut self, paths: &[PathBuf], into: &Path, way: Way, clash: Clash) {
        for path in paths {
            if self.going.is_stopped() {
                break;
            }

            let brought = self.bring(path, into, way, clash);

            self.note(brought);
        }
    }

    fn bring(&mut self, path: &Path, into: &Path, way: Way, clash: Clash) -> Result<()> {
        let name = path.file_name().ok_or_else(|| Error::NotAFile {
            path: path.to_path_buf(),
        })?;
        let mut to = into.join(name);

        if way != Way::Link && is_within(into, path) {
            return Err(Error::IntoItself {
                path: path.to_path_buf(),
            });
        }

        self.settle_what_goes_to(&to);

        let is_where_it_was = is_the_same(path, &to);
        let mut overwrites = false;
        let mut aside = None;

        if is_where_it_was && way == Way::Move {
            return Ok(());
        }

        if is_there(&to) {
            match clash {
                _ if is_where_it_was => to = self.free_name(into, name),
                Clash::KeepBoth => to = self.free_name(into, name),

                _ if way != Way::Link && is_a_folder(path) && is_a_folder(&to) => {
                    return self.merge(path, &to, way, clash);
                }

                Clash::Skip => return Ok(()),

                Clash::Replace => {
                    let there = self.settled(&to)?;

                    if let Err(error) = self.throw_away(&there) {
                        return Err(match error {
                            Error::NotBinned { path: at, .. } => Error::NotReplaced {
                                at,
                                by: path.to_path_buf(),
                                into: into.to_path_buf(),
                            },
                            error => error,
                        });
                    }
                }

                Clash::ReplaceForGood => {
                    overwrites = !is_a_folder(&to) && !is_a_folder(path);

                    if !overwrites {
                        aside = Some(self.puts_aside(&to)?);
                    }
                }
            }
        }

        self.going.at(name);

        let Some(aside) = aside else {
            return self.lands(path, to, way, overwrites, self.copiers.is_some());
        };

        match self.lands(path, to.clone(), way, overwrites, false) {
            Ok(()) => aside
                .removes_it_all()
                .map_err(|source| Error::written(aside.path(), source)),

            Err(error) => {
                let there = self.spot(&to)?;
                let _ = there.removes_it_all();

                aside
                    .moves_to(&there)
                    .map_err(|source| Error::written(aside.path(), source))?;
                Err(error)
            }
        }
    }

    fn puts_aside(&self, path: &Path) -> Result<Spot> {
        let mut name = OsString::from(".");

        name.push(path.file_name().unwrap_or_default());
        name.push(".replaced");

        let aside = another_name(path.parent().unwrap_or(Path::new("/")), &name);
        let aside = self.spot(&aside)?;

        self.spot(path)?
            .moves_to(&aside)
            .map_err(|source| Error::written(path, source))?;
        Ok(aside)
    }

    fn lands(
        &mut self,
        path: &Path,
        to: PathBuf,
        way: Way,
        overwrites: bool,
        may_go_on_beside: bool,
    ) -> Result<()> {
        let there = self.spot(&to)?;

        match way {
            Way::Copy => {
                let keeps = Keeps {
                    owner: self.owner_like(there.folder().metadata()),
                    everything: false,
                };

                if let Some(copiers) = self.copiers.as_ref().filter(|_| may_go_on_beside)
                    && !is_a_folder(path)
                {
                    self.on_their_way.insert(to.clone());
                    return copiers.takes(Job::Whole {
                        from: path.to_path_buf(),
                        to,
                        overwrites,
                        keeps,
                    });
                }

                self.settle();

                let mut failed = Vec::new();

                let done = brought(
                    path,
                    &to,
                    (overwrites, keeps),
                    (self.going, self.copiers.as_ref()),
                    &mut failed,
                );

                self.outcome
                    .failed
                    .extend(failed.into_iter().map(Trouble::from));
                done?;
                self.outcome.done.push(Done::Made(to.clone()));
            }

            Way::Move => self.move_there(path, &to, overwrites)?,

            Way::Link => {
                let link = there
                    .makes_a_link(path)
                    .map_err(|source| Error::written(&to, source))?;

                self.give_to_the_folder(&there, &link);
                self.outcome.done.push(Done::Made(to.clone()));
            }
        }

        self.outcome.shows.push(to);
        Ok(())
    }

    fn owner_like(&self, folder: io::Result<fs::Metadata>) -> Owner {
        match folder {
            Ok(about) if self.is_the_machine => Owner::These {
                person: about.uid(),
                group: about.gid(),
            },
            _ => Owner::WhoeverCopies,
        }
    }

    fn give_to_the_folder(&self, there: &Spot, made: &Held) {
        if let Ok(about) = made.about() {
            let _ = self
                .owner_like(there.folder().metadata())
                .takes(made, &about);
        }
    }

    fn move_there(&mut self, from: &Path, to: &Path, overwrites: bool) -> Result<()> {
        let (source, there) = (self.spot(from)?, self.spot(to)?);

        let done = if overwrites {
            source.moves_over(&there)
        } else {
            source.moves_to(&there)
        };

        match done {
            Ok(()) => {}

            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                self.move_across(&source, to, overwrites)?;
            }

            Err(source) => return Err(Error::written(to, source)),
        }

        self.outcome.done.push(Done::Moved {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
        });
        Ok(())
    }

    fn move_across(&mut self, from: &Spot, to: &Path, overwrites: bool) -> Result<()> {
        let keeps = Keeps {
            owner: if self.is_the_machine {
                Owner::AsBefore
            } else {
                Owner::WhoeverCopies
            },
            everything: true,
        };
        let mut failed = Vec::new();

        self.settle();
        brought_from(
            from,
            to,
            (overwrites, keeps),
            (self.going, self.copiers.as_ref()),
            &mut failed,
        )?;

        if let Some(first) = failed.pop() {
            let _ = self.spot(to).map(|there| there.removes_it_all());

            self.outcome
                .failed
                .extend(failed.into_iter().map(Trouble::from));
            return Err(first);
        }

        File::open(to.parent().unwrap_or(to))
            .and_then(|folder| Ok(syncfs(folder)?))
            .map_err(|source| Error::written(to, source))?;
        from.removes_it_all()
            .map_err(|source| Error::written(from.path(), source))
    }

    fn merge(&mut self, from: &Path, into: &Path, way: Way, clash: Clash) -> Result<()> {
        let entries: Vec<PathBuf> = fs::read_dir(from)
            .map_err(|source| Error::read(from, source))?
            .flatten()
            .map(|entry| entry.path())
            .collect();

        for path in entries {
            self.going.goes_on()?;

            let brought = self.bring(&path, into, way, clash);

            self.note(brought);
        }

        if way == Way::Move {
            let emptied = self.spot(from)?;
            let mode = emptied
                .held()
                .and_then(|folder| folder.about())
                .map(|about| about.permissions().mode() & EVERY_MODE);

            if let Ok(mode) = mode
                && emptied.removes_the_empty_folder().is_ok()
            {
                self.outcome.done.push(Done::Emptied {
                    path: from.to_path_buf(),
                    mode,
                });
            }
        }

        self.outcome.shows.push(into.to_path_buf());
        Ok(())
    }

    fn allow(&mut self, path: &Path, allowed: &[Allowed], goes_inside: bool) {
        let held = self.settled_whole(path).and_then(|path| {
            let held = Held::new(&path).map_err(|source| Error::read(&path, source))?;

            Ok((path, held))
        });

        match held {
            Ok((path, held)) => self.allow_all((&path, held), allowed, goes_inside),
            Err(error) => self.note(Err(error)),
        }
    }

    fn allow_all(&mut self, (path, held): (&Path, Held), allowed: &[Allowed], goes_inside: bool) {
        if self.going.is_stopped() {
            return;
        }

        self.going.expect(1);
        self.going.at(path.file_name().unwrap_or_default());

        let done = self.allow_one((path, &held), allowed);

        self.note(done);
        self.going.advance(1);

        if !goes_inside || !held.about().is_ok_and(|about| about.is_dir()) {
            return;
        }

        let names: Vec<OsString> = match held.entries() {
            Ok(entries) => entries
                .flatten()
                .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_symlink()))
                .map(|entry| entry.file_name())
                .collect(),
            Err(source) => return self.note(Err(Error::read(path, source))),
        };

        for name in names {
            let path = path.join(&name);

            match held.within(&name) {
                Ok(within) => self.allow_all((&path, within), allowed, goes_inside),
                Err(source) => self.note(Err(Error::read(&path, source))),
            }
        }
    }

    fn allow_one(&mut self, (path, held): (&Path, &Held), allowed: &[Allowed]) -> Result<()> {
        let about = held.about().map_err(|source| Error::read(path, source))?;
        let before = about.permissions().mode() & EVERY_MODE;

        let mode = allowed.iter().fold(before, |mode, allowed| {
            allowed.applied(mode, about.is_dir())
        });
        let group = allowed.iter().find_map(|allowed| match allowed {
            Allowed::Group(group) => Some(*group),
            _ => None,
        });
        let owner = allowed.iter().find_map(|allowed| match allowed {
            Allowed::Owner(owner) => Some(*owner),
            _ => None,
        });

        let owners = (owner.unwrap_or(about.uid()), group.unwrap_or(about.gid()));

        self.allow_as((path, held), mode, owners)
    }

    fn allow_as(
        &mut self,
        (path, held): (&Path, &Held),
        mode: u32,
        owners: (u32, u32),
    ) -> Result<()> {
        let about = held.about().map_err(|source| Error::read(path, source))?;
        let before = about.permissions().mode() & EVERY_MODE;

        let owned = (about.uid(), about.gid());
        let another = |now: u32, before: u32| (now != before).then_some(now);

        if owners != owned {
            let (owner, group) = (another(owners.0, owned.0), another(owners.1, owned.1));

            held.give(owner, group)
                .map_err(|source| Error::written(path, source))?;
        }

        if mode != before || owners != owned {
            held.allow(mode)
                .map_err(|source| Error::written(path, source))?;
            self.outcome.done.push(Done::Allowed {
                path: path.to_path_buf(),
                mode: before,
                owner: owned.0,
                group: owned.1,
            });
        }

        Ok(())
    }

    fn undo(&mut self, done: Vec<Done>) {
        self.going.expect(done.len() as u64);

        for done in done.into_iter().rev() {
            let undone = match done {
                Done::Made(path) => self.throw_away(&path),
                Done::Binned(binned) => self.put_where_it_was(&binned).map(|to| {
                    self.outcome.shows.push(to.clone());
                    self.outcome.done.push(Done::Made(to));
                }),
                Done::Allowed {
                    path,
                    mode,
                    owner,
                    group,
                } => Held::new(&path)
                    .map_err(|source| Error::read(&path, source))
                    .and_then(|held| self.allow_as((&path, &held), mode, (owner, group))),
                Done::Emptied { path, mode } => self.spot(&path).and_then(|there| {
                    there
                        .makes_a_folder()
                        .and_then(|folder| Held::from(&folder)?.allow(mode))
                        .map_err(|source| Error::written(&path, source))
                        .map(|()| self.outcome.done.push(Done::MadeAgain { path, mode }))
                }),
                Done::MadeAgain { path, mode } => self.spot(&path).and_then(|there| {
                    there
                        .removes_the_empty_folder()
                        .map_err(|source| Error::written(&path, source))
                        .map(|()| self.outcome.done.push(Done::Emptied { path, mode }))
                }),
                Done::Moved { from, to } => self.move_there(&to, &from, false).map(|()| {
                    self.outcome.shows.push(from);
                }),
            };

            self.note(undone);
            self.going.advance(1);
        }
    }
}

fn is_a_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|about| about.is_dir())
}

pub fn is_on_the_same_drive(path: &Path, into: &Path) -> bool {
    let drive_of = |about: io::Result<fs::Metadata>| about.ok().map(|about| about.dev());

    drive_of(fs::symlink_metadata(path)) == drive_of(fs::metadata(into))
}

fn is_the_same(one: &Path, other: &Path) -> bool {
    let known = |path| {
        fs::symlink_metadata(path)
            .ok()
            .map(|about| (about.dev(), about.ino()))
    };

    one == other || known(one).is_some_and(|one| known(other) == Some(one))
}

fn is_within(folder: &Path, path: &Path) -> bool {
    let whole = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());

    is_a_folder(path) && whole(folder).starts_with(whole(path))
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        ffi::OsString,
        fs,
        os::unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::{PermissionsExt, symlink},
        },
        path::PathBuf,
        sync::Arc,
        thread,
    };

    use super::{Allowed, Bin, Clash, Done, Going, NewName, Outcome, Way, Work};
    use crate::{
        about::{May, Whose},
        bin::Binned,
        copying::checked_name,
        error::Error,
        scratch::Scratch,
        trouble::Why,
    };

    struct Desk {
        scratch: Scratch,
        bin: Bin,
    }

    impl Desk {
        fn new(name: &str) -> Self {
            let scratch = Scratch::new(name);

            for (file, said) in [
                ("from/a.txt", "a"),
                ("from/b/c.txt", "c"),
                ("from/b/d.txt", "d"),
                ("into/a.txt", "old"),
                ("into/b/c.txt", "old"),
            ] {
                let path = scratch.at(file);

                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, said).unwrap();
            }

            Self {
                bin: Bin::at(scratch.at("Trash")),
                scratch,
            }
        }

        fn does(&self, work: Work) -> Outcome {
            work.done_by(&self.bin, &Going::new(|_| {}))
        }

        fn brings(&self, way: Way, clash: Clash) -> Outcome {
            self.does(Work::Bring {
                paths: vec![self.scratch.at("from/a.txt"), self.scratch.at("from/b")],
                into: self.scratch.at("into"),
                way,
                clash,
            })
        }

        fn undoes(&self, outcome: Outcome) -> Outcome {
            let undone = self.does(Work::Undo(outcome.done));

            assert!(undone.failed.is_empty(), "{:?}", undone.failed);
            undone
        }

        fn everything(&self) -> BTreeMap<PathBuf, Option<String>> {
            let mut found = BTreeMap::new();
            let mut ahead = vec![self.scratch.at("from"), self.scratch.at("into")];

            while let Some(path) = ahead.pop() {
                if let Ok(within) = fs::read_dir(&path) {
                    ahead.extend(within.map(|entry| entry.unwrap().path()));
                }

                let said = fs::read_to_string(&path).ok();

                found.insert(path, said);
            }

            found
        }

        fn said(&self, file: &str) -> Option<String> {
            fs::read_to_string(self.scratch.at(file)).ok()
        }
    }

    #[test]
    fn copies_beside_what_was_there_already_are_named_anew_and_undone() {
        let desk = Desk::new("both");
        let outcome = desk.brings(Way::Copy, Clash::KeepBoth);

        assert!(outcome.failed.is_empty());
        assert_eq!(desk.said("into/a.txt").as_deref(), Some("old"));
        assert_eq!(desk.said("into/a (2).txt").as_deref(), Some("a"));
        assert_eq!(desk.said("into/b (2)/d.txt").as_deref(), Some("d"));

        desk.undoes(outcome);

        assert_eq!(desk.said("into/a (2).txt"), None);
        assert_eq!(desk.said("from/a.txt").as_deref(), Some("a"));
    }

    #[test]
    fn files_copied_side_by_side_never_take_each_others_names() {
        let desk = Desk::new("side-by-side");

        for (file, said) in [
            ("from/a (2).txt", "second"),
            ("from/b/a.txt", "deeper"),
            ("from/b/e.txt", "e"),
        ] {
            fs::write(desk.scratch.at(file), said).unwrap();
        }

        let outcome = desk.does(Work::Bring {
            paths: [
                "from/a (2).txt",
                "from/a.txt",
                "from/b/a.txt",
                "from/b/e.txt",
            ]
            .map(|file| desk.scratch.at(file))
            .to_vec(),
            into: desk.scratch.at("into"),
            way: Way::Copy,
            clash: Clash::KeepBoth,
        });

        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        assert_eq!(
            ["a.txt", "a (2).txt", "a (3).txt", "a (4).txt", "e.txt"]
                .map(|file| desk.said(&format!("into/{file}")).unwrap()),
            ["old", "second", "a", "deeper", "e"]
        );
        assert_eq!(outcome.shows.len(), 4);
        assert_eq!(outcome.done.len(), 4);

        desk.undoes(outcome);

        assert_eq!(desk.said("into/a (4).txt"), None);
        assert_eq!(desk.said("into/a.txt").as_deref(), Some("old"));
    }

    #[test]
    fn what_is_replaced_is_in_the_bin_and_comes_back() {
        let desk = Desk::new("replace");
        let outcome = desk.brings(Way::Move, Clash::Replace);

        assert!(outcome.failed.is_empty());
        assert_eq!(desk.said("into/a.txt").as_deref(), Some("a"));
        assert_eq!(desk.said("into/b/c.txt").as_deref(), Some("c"));
        assert_eq!(desk.said("into/b/d.txt").as_deref(), Some("d"));
        assert!(!desk.scratch.at("from/b").exists());
        assert!(!desk.scratch.at("from/a.txt").exists());

        desk.undoes(outcome);

        assert_eq!(desk.said("into/a.txt").as_deref(), Some("old"));
        assert_eq!(desk.said("into/b/c.txt").as_deref(), Some("old"));
        assert_eq!(desk.said("from/b/d.txt").as_deref(), Some("d"));
    }

    #[test]
    fn what_was_undone_is_done_again_and_undone_again_whatever_it_was() {
        for (way, clash) in [
            (Way::Copy, Clash::KeepBoth),
            (Way::Copy, Clash::Replace),
            (Way::Move, Clash::KeepBoth),
            (Way::Move, Clash::Replace),
            (Way::Link, Clash::KeepBoth),
        ] {
            let desk = Desk::new("again");
            let before = desk.everything();
            let mut outcome = desk.brings(way, clash);
            let after = desk.everything();

            assert_ne!(before, after);

            for _ in 0..2 {
                outcome = desk.undoes(outcome);

                assert_eq!(desk.everything(), before, "{way:?} {clash:?}");

                outcome = desk.does(Work::DoAgain(outcome.done));

                assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
                assert_eq!(desk.everything(), after, "{way:?} {clash:?}");
            }
        }
    }

    #[test]
    fn nothing_is_replaced_for_good_unless_that_is_asked_for() {
        let desk = Desk::new("no-bin");

        fs::write(desk.scratch.at("Trash"), "no folder").unwrap();

        let outcome = desk.brings(Way::Copy, Clash::Replace);
        let not_replaced: Vec<_> = outcome
            .failed
            .iter()
            .map(|trouble| trouble.why.clone())
            .collect();

        assert_eq!(
            not_replaced,
            [
                Why::NotReplaced {
                    by: desk.scratch.at("from/a.txt"),
                    into: desk.scratch.at("into"),
                },
                Why::NotReplaced {
                    by: desk.scratch.at("from/b/c.txt"),
                    into: desk.scratch.at("into/b"),
                },
            ]
        );
        assert_eq!(desk.said("into/a.txt").as_deref(), Some("old"));

        let outcome = desk.brings(Way::Copy, Clash::ReplaceForGood);

        assert!(outcome.failed.is_empty());
        assert_eq!(desk.said("into/a.txt").as_deref(), Some("a"));
        assert_eq!(desk.said("into/b/c.txt").as_deref(), Some("c"));
    }

    #[test]
    fn what_is_replaced_for_good_is_back_if_the_new_one_does_not_arrive() {
        for way in [Way::Copy, Way::Move] {
            let desk = Desk::new("replaced-in-vain");
            let bring = |path: &str| {
                desk.does(Work::Bring {
                    paths: vec![desk.scratch.at(path)],
                    into: desk.scratch.at("into"),
                    way,
                    clash: Clash::ReplaceForGood,
                })
            };
            let all_in = || {
                let mut names: Vec<_> = fs::read_dir(desk.scratch.at("into"))
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name())
                    .collect();

                names.sort();
                names
            };
            let before = all_in();

            fs::create_dir(desk.scratch.at("other")).unwrap();
            fs::write(desk.scratch.at("into/b/b"), "inside").unwrap();

            assert_eq!(bring("into/b/b").failed.len(), 1, "{way:?}");
            assert_eq!(desk.said("into/b/b").as_deref(), Some("inside"));
            assert_eq!(desk.said("into/b/c.txt").as_deref(), Some("old"));
            assert_eq!(all_in(), before);

            fs::write(desk.scratch.at("other/b"), "a file now").unwrap();

            assert!(bring("other/b").failed.is_empty(), "{way:?}");
            assert_eq!(desk.said("into/b").as_deref(), Some("a file now"));
            assert_eq!(all_in(), before);
        }
    }

    #[test]
    fn what_is_skipped_stays_and_only_what_was_missing_comes() {
        let desk = Desk::new("skip");

        assert!(desk.brings(Way::Copy, Clash::Skip).failed.is_empty());
        assert_eq!(desk.said("into/a.txt").as_deref(), Some("old"));
        assert_eq!(desk.said("into/b/c.txt").as_deref(), Some("old"));
        assert_eq!(desk.said("into/b/d.txt").as_deref(), Some("d"));
    }

    #[test]
    fn a_folder_is_never_brought_into_itself_and_a_file_never_replaces_itself() {
        let desk = Desk::new("itself");
        let bring = |path: &str, into: PathBuf, way| {
            desk.does(Work::Bring {
                paths: vec![desk.scratch.at(path)],
                into,
                way,
                clash: Clash::Replace,
            })
        };

        symlink(desk.scratch.at("from"), desk.scratch.at("same")).unwrap();

        assert_eq!(
            bring("from", desk.scratch.at("from/b"), Way::Copy)
                .failed
                .len(),
            1
        );
        assert!(
            bring("from/a.txt", desk.scratch.at("same"), Way::Copy)
                .failed
                .is_empty()
        );
        assert_eq!(desk.said("from/a.txt").as_deref(), Some("a"));
        assert_eq!(desk.said("from/a (2).txt").as_deref(), Some("a"));

        bring("from/a.txt", desk.scratch.at("from"), Way::Move);

        assert_eq!(desk.said("from/a.txt").as_deref(), Some("a"));
    }

    #[test]
    fn a_copy_keeps_who_may_run_it_when_it_was_changed_and_where_it_points() {
        let desk = Desk::new("same");
        let file = desk.scratch.at("from/b/d.txt");

        fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
        symlink("nowhere", desk.scratch.at("from/b/link")).unwrap();
        desk.brings(Way::Copy, Clash::Skip);

        let copy = desk.scratch.at("into/b/d.txt");
        let about = |path| fs::metadata(path).unwrap();

        assert_eq!(about(&copy).permissions().mode() & 0o777, 0o750);
        assert_eq!(
            about(&copy).modified().unwrap(),
            about(&file).modified().unwrap()
        );
        assert_eq!(
            fs::read_link(desk.scratch.at("into/b/link")).unwrap(),
            PathBuf::from("nowhere")
        );
    }

    #[test]
    fn work_that_is_stopped_leaves_nothing_half_done() {
        let desk = Desk::new("stopped");
        let going = Arc::new(Going::new(|_| {}));

        going.stop();
        Work::Bring {
            paths: vec![desk.scratch.at("from/b")],
            into: desk.scratch.at("Empty"),
            way: Way::Copy,
            clash: Clash::Replace,
        }
        .done_by(&desk.bin, &going);

        assert!(!desk.scratch.at("Empty").exists());
        assert_eq!(fs::read_dir(desk.scratch.at("into")).unwrap().count(), 2);
    }

    #[test]
    fn one_stop_ends_all_that_is_copied_at_once_and_leaves_nothing_half_done() {
        const MANY: usize = 3000;

        let desk = Desk::new("stopped-midway");
        let many = desk.scratch.at("many");
        let into = desk.scratch.at("empty");
        let going = Going::new(|_| {});

        fs::create_dir(&many).unwrap();
        fs::create_dir(&into).unwrap();

        for number in 0..MANY {
            fs::write(many.join(number.to_string()), "a").unwrap();
        }

        let outcome = thread::scope(|scope| {
            scope.spawn(|| {
                while fs::read_dir(&into).unwrap().next().is_none() {
                    thread::yield_now();
                }

                going.stop();
            });
            Work::Bring {
                paths: vec![many],
                into: into.clone(),
                way: Way::Copy,
                clash: Clash::Skip,
            }
            .done_by(&desk.bin, &going)
        });

        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        assert!(outcome.done.is_empty());
        assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
    }

    #[test]
    fn what_cannot_be_read_is_told_and_the_rest_still_comes() {
        let desk = Desk::new("told");

        fs::set_permissions(
            desk.scratch.at("from/b/c.txt"),
            fs::Permissions::from_mode(0o0),
        )
        .unwrap();

        let outcome = desk.brings(Way::Copy, Clash::KeepBoth);

        assert_eq!(outcome.failed.len(), 1);
        assert_eq!(desk.said("into/b (2)/d.txt").as_deref(), Some("d"));
        assert!(!desk.scratch.at("into/b (2)/c.txt").exists());
    }

    #[test]
    fn what_is_allowed_goes_inside_and_comes_back() {
        let desk = Desk::new("allow");
        let mode_of = |file: &str| {
            fs::metadata(desk.scratch.at(file))
                .unwrap()
                .permissions()
                .mode()
                & 0o777
        };
        let before = (mode_of("from/b"), mode_of("from/b/c.txt"));
        let outcome = desk.does(Work::Allow {
            paths: vec![desk.scratch.at("from/b")],
            allowed: vec![
                Allowed::To(Whose::Group, May::Nothing),
                Allowed::To(Whose::Others, May::Nothing),
            ],
            goes_inside: true,
        });

        assert_eq!((mode_of("from/b"), mode_of("from/b/c.txt")), (0o700, 0o600));

        desk.undoes(outcome);

        assert_eq!((mode_of("from/b"), mode_of("from/b/c.txt")), before);
    }

    #[test]
    fn a_name_is_changed_unless_it_is_taken_or_none() {
        let desk = Desk::new("rename");
        let rename = |name: &str| {
            desk.does(Work::Rename {
                path: desk.scratch.at("from/a.txt"),
                name: name.into(),
            })
            .failed
            .len()
        };

        assert_eq!(rename("b"), 1);
        assert_eq!(rename("x/y"), 1);
        assert_eq!(rename(".."), 1);
        assert_eq!(rename("new.txt"), 0);
        assert_eq!(desk.said("from/new.txt").as_deref(), Some("a"));
    }

    fn names(desk: &Desk, all: &[(&str, &str)]) -> Work {
        Work::RenameAll(
            all.iter()
                .map(|(file, name)| NewName {
                    path: desk.scratch.at("from").join(file),
                    name: (*name).into(),
                })
                .collect(),
        )
    }

    #[test]
    fn many_names_are_changed_at_once_even_when_they_are_passed_on_or_swapped() {
        let desk = Desk::new("rename-all");

        for file in ["1", "2", "3", "x", "y", "z"] {
            fs::write(desk.scratch.at("from").join(file), file).unwrap();
        }

        let before = desk.everything();
        let outcome = desk.does(names(
            &desk,
            &[
                ("1", "2"),
                ("2", "3"),
                ("3", "4"),
                ("x", "y"),
                ("y", "z"),
                ("z", "x"),
                ("a.txt", "a.txt"),
            ],
        ));
        let after = desk.everything();

        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        assert_eq!(outcome.shows.len(), 6);
        assert_eq!(
            ["1", "2", "3", "4", "x", "y", "z"].map(|file| desk.said(&format!("from/{file}"))),
            [
                None,
                Some("1"),
                Some("2"),
                Some("3"),
                Some("z"),
                Some("x"),
                Some("y")
            ]
            .map(|said| said.map(str::to_owned))
        );

        let undone = desk.undoes(outcome);

        assert_eq!(desk.everything(), before);

        desk.undoes(undone);

        assert_eq!(desk.everything(), after);
    }

    #[test]
    fn of_many_names_one_that_is_taken_or_none_leaves_its_file_as_it_was() {
        let desk = Desk::new("rename-all-taken");

        for file in ["1", "2", "3"] {
            fs::write(desk.scratch.at("from").join(file), file).unwrap();
        }

        let outcome = desk.does(names(
            &desk,
            &[("1", "same"), ("2", "same"), ("3", "a/b"), ("a.txt", "b")],
        ));

        assert_eq!(outcome.failed.len(), 3);
        assert_eq!(desk.said("from/same").as_deref(), Some("1"));
        assert_eq!(desk.said("from/2").as_deref(), Some("2"));
        assert_eq!(desk.said("from/3").as_deref(), Some("3"));
        assert_eq!(desk.said("from/a.txt").as_deref(), Some("a"));
    }

    #[test]
    fn non_utf8_file_is_doubled_and_renamed_with_its_raw_bytes() {
        let desk = Desk::new("work-non-utf8");
        let name = OsString::from_vec(vec![b'f', 0xfe, b'.', b't', b'x', b't']);

        let path = desk.scratch.at("from").join(&name);

        fs::write(&path, "raw").unwrap();

        let doubled = desk.does(Work::Bring {
            paths: vec![path.clone()],
            into: desk.scratch.at("from"),
            way: Way::Copy,
            clash: Clash::KeepBoth,
        });

        assert!(doubled.failed.is_empty());

        let copy = desk
            .scratch
            .at("from")
            .join(OsString::from_vec(b"f\xfe (2).txt".to_vec()));

        assert_eq!(fs::read_to_string(&copy).unwrap(), "raw");

        let renamed_to = OsString::from_vec(b"g\xfe.txt".to_vec());
        let renamed = desk.does(Work::Rename {
            path: copy.clone(),
            name: renamed_to.clone(),
        });

        assert!(renamed.failed.is_empty());
        assert!(!copy.exists());
        assert_eq!(
            fs::read_to_string(desk.scratch.at("from").join(&renamed_to)).unwrap(),
            "raw"
        );
    }

    #[test]
    fn a_name_that_is_too_long_is_refused_before_anything_is_touched() {
        let desk = Desk::new("too-long");
        let too_long = OsString::from("a".repeat(256));
        let invalid = OsString::from("x/y");

        assert!(matches!(
            checked_name(&too_long),
            Err(Error::TooLong { .. })
        ));
        assert!(matches!(
            checked_name(&invalid),
            Err(Error::NotAName { .. })
        ));

        let renamed = desk.does(Work::Rename {
            path: desk.scratch.at("from/a.txt"),
            name: too_long.clone(),
        });
        let made_file = desk.does(Work::MakeAFile(desk.scratch.at("from").join(&too_long)));
        let made_folder = desk.does(Work::MakeAFolder(desk.scratch.at("from").join(&too_long)));

        for outcome in [renamed, made_file, made_folder] {
            assert_eq!(outcome.failed.len(), 1);
            assert_eq!(outcome.failed[0].why, Why::TooLong);
            assert!(outcome.done.is_empty());
        }

        assert_eq!(desk.said("from/a.txt").as_deref(), Some("a"));
        assert_eq!(
            desk.scratch
                .at("from")
                .read_dir()
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .filter(|name| name.as_bytes().len() > 255)
                .count(),
            0
        );
    }

    #[test]
    fn what_is_kept_takes_a_free_name_and_is_undone() {
        let desk = Desk::new("kept");
        let keeps = |name: &str| Work::Keep {
            into: desk.scratch.at("into"),
            name: name.into(),
            holds: Arc::from(*b"new"),
        };

        let kept = desk.does(keeps("a.txt"));

        assert!(kept.failed.is_empty(), "{:?}", kept.failed);
        assert_eq!(kept.shows, [desk.scratch.at("into/a (2).txt")]);
        assert_eq!(desk.said("into/a.txt").as_deref(), Some("old"));
        assert_eq!(desk.said("into/a (2).txt").as_deref(), Some("new"));

        desk.undoes(kept);

        assert_eq!(desk.said("into/a (2).txt"), None);
        assert_eq!(desk.does(keeps("../a.txt")).failed.len(), 1);
    }

    #[test]
    fn what_the_machine_puts_somewhere_goes_through_no_link_of_another_person() {
        let scratch = Scratch::new("theirs");
        let kept = fs::canonicalize(scratch.at(".")).unwrap();
        let bin = Bin::at(scratch.at("Trash"));

        fs::create_dir_all(kept.join("elsewhere")).unwrap();
        fs::create_dir_all(kept.join("theirs")).unwrap();
        fs::write(kept.join("elsewhere/old"), "old").unwrap();
        fs::write(kept.join("a"), "a").unwrap();
        symlink(kept.join("elsewhere"), kept.join("theirs/way")).unwrap();

        let way = kept.join("theirs/way");
        let puts = |way_taken: Way| Work::Bring {
            paths: vec![kept.join("a")],
            into: way.clone(),
            way: way_taken,
            clash: Clash::ReplaceForGood,
        };

        let works = || {
            [
                puts(Way::Copy),
                puts(Way::Link),
                puts(Way::Move),
                Work::MakeAFolder(way.join("folder")),
                Work::MakeAFile(way.join("file")),
                Work::Rename {
                    path: way.join("old"),
                    name: "new".into(),
                },
                Work::Pack {
                    paths: vec![kept.join("Trash")],
                    into: way.clone(),
                    name: "packed.zip".into(),
                    how: super::How::of(vde_packing::Format::Zip),
                },
                Work::Unpack {
                    archive: kept.join("a"),
                    into: way.clone(),
                    password: None,
                },
            ]
        };
        let listed = || {
            let mut names: Vec<_> = fs::read_dir(kept.join("elsewhere"))
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();

            names.sort();
            names
        };

        fs::create_dir_all(kept.join("Trash")).unwrap();

        for work in works() {
            let told = format!("{work:?}");
            let outcome = work.done_trusting(&bin, &Going::new(|_| {}), Some(Vec::new()));

            assert!(outcome.done.is_empty(), "{told}");
            assert!(
                outcome.failed[0].told.contains(&way.display().to_string()),
                "{told}: {}",
                outcome.failed[0].told
            );
            assert_eq!(listed(), ["old"], "{told}");
            assert!(kept.join("a").is_file(), "{told}");
        }

        fs::write(kept.join("binned"), "binned").unwrap();

        let binned = Binned {
            was_at: way.join("binned"),
            ..bin.take(&kept.join("binned")).unwrap()
        };
        let undone = Work::Undo(vec![Done::Binned(binned.clone())]).done_trusting(
            &bin,
            &Going::new(|_| {}),
            Some(Vec::new()),
        );

        assert!(undone.done.is_empty());
        assert!(binned.file.is_file());
        assert_eq!(listed(), ["old"]);

        let own = Some(vec![rustix::process::getuid().as_raw()]);

        for work in works().into_iter().skip(3).take(2) {
            let outcome = work.done_trusting(&bin, &Going::new(|_| {}), own.clone());

            assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        }

        assert_eq!(listed(), ["file", "folder", "old"]);
    }

    #[test]
    fn what_the_machine_takes_away_or_changes_is_reached_through_no_link_of_another_person() {
        let scratch = Scratch::new("theirs-taken");
        let kept = fs::canonicalize(scratch.at(".")).unwrap();
        let bin = Bin::at(kept.join("Trash"));
        let way = kept.join("theirs/way");

        fs::create_dir_all(kept.join("elsewhere/folder")).unwrap();
        fs::create_dir_all(kept.join("theirs")).unwrap();
        fs::create_dir_all(kept.join("into/folder")).unwrap();
        fs::create_dir_all(kept.join("Trash")).unwrap();
        fs::write(kept.join("elsewhere/old"), "old").unwrap();
        fs::write(kept.join("elsewhere/folder/inner"), "inner").unwrap();
        fs::set_permissions(
            kept.join("elsewhere/old"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        symlink(kept.join("elsewhere"), &way).unwrap();

        let allows = |path: PathBuf| Work::Allow {
            paths: vec![path],
            allowed: vec![Allowed::To(Whose::Others, May::Change)],
            goes_inside: true,
        };
        let moves = |name: &str| Work::Bring {
            paths: vec![way.join(name)],
            into: kept.join("into"),
            way: Way::Move,
            clash: Clash::KeepBoth,
        };

        let works = || {
            [
                Work::Delete(vec![way.join("old")]),
                Work::Delete(vec![way.join("folder")]),
                Work::Bin(vec![way.join("old")]),
                Work::Undo(vec![Done::Made(way.join("old"))]),
                allows(way.join("old")),
                allows(way.clone()),
                moves("old"),
                moves("folder"),
            ]
        };

        for work in works() {
            let told = format!("{work:?}");
            let outcome = work.done_trusting(&bin, &Going::new(|_| {}), Some(Vec::new()));
            let about = fs::metadata(kept.join("elsewhere/old")).unwrap();

            assert!(outcome.done.is_empty(), "{told}");
            assert!(
                outcome.failed[0].told.contains(&way.display().to_string()),
                "{told}: {}",
                outcome.failed[0].told
            );
            assert_eq!(about.permissions().mode() & 0o777, 0o600, "{told}");
            assert!(kept.join("elsewhere/folder/inner").is_file(), "{told}");
        }

        let own = Some(vec![rustix::process::getuid().as_raw()]);

        for work in [allows(way.join("old")), moves("old")] {
            let outcome = work.done_trusting(&bin, &Going::new(|_| {}), own.clone());

            assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        }

        for work in [
            Work::Bin(vec![way.join("folder/inner")]),
            Work::Delete(vec![way.join("folder"), way.clone()]),
        ] {
            let outcome = work.done_trusting(&bin, &Going::new(|_| {}), own.clone());

            assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        }

        assert!(kept.join("into/old").is_file());
        assert!(kept.join("Trash/files/inner").is_file());
        assert!(!kept.join("elsewhere/folder").exists());
        assert!(!way.is_symlink());
        assert!(kept.join("elsewhere").is_dir());
    }
}

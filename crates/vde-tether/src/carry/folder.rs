#[cfg(test)]
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::{
    collections::{HashMap, hash_map::Entry as MapEntry},
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use super::{Destination, Item, ItemKind, Landing, Reached, system};
use crate::{
    TransferId,
    names::{fit_path, folded, numbered},
};

const ENDING: &str = "vde-part";
const ALL: &str = "all";
const NOW: &str = "now.";
const MOST_OF_ONE_NAME: u32 = 10_000;
const WINDOWS_PATH_LIMIT: usize = 240;
const WINDOWS_MIN_BUDGET: usize = 120;
const UNIX_PATH_BUDGET: usize = 3_500;

#[derive(Debug)]
pub struct IntoFolder {
    folder: PathBuf,
    hidden: PathBuf,
    windows_names: bool,
    path_budget: usize,
    laid: Laid,
}

#[derive(Debug, Default)]
struct Laid {
    folders: HashMap<PathBuf, HashMap<String, Entry>>,
    #[cfg(test)]
    listings: Option<Arc<AtomicUsize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    name: String,
    is_folder: bool,
}

impl IntoFolder {
    pub fn new(folder: impl Into<PathBuf>, transfer: TransferId) -> Self {
        let folder = folder.into();
        let windows_names = system::uses_windows_names(&folder);

        Self::with_rules(folder, transfer, windows_names)
    }

    pub(crate) fn with_rules(folder: PathBuf, transfer: TransferId, windows_names: bool) -> Self {
        let hidden = folder.join(format!(".{transfer}.{ENDING}"));
        let path_budget = path_budget(&folder, windows_names);

        Self {
            folder,
            hidden,
            windows_names,
            path_budget,
            laid: Laid::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn count_listings(&mut self, listings: Arc<AtomicUsize>) {
        self.laid.listings = Some(listings);
    }

    pub fn room(folder: &Path) -> io::Result<u64> {
        system::free_room(folder)
    }

    pub fn has_begun(&self) -> bool {
        system::fs_path(&self.hidden).exists()
    }

    pub fn sweep(folder: &Path, older_than: Duration) -> io::Result<()> {
        let now = SystemTime::now();

        for entry in fs::read_dir(system::fs_path(folder))? {
            let entry = entry?;
            let name = entry.file_name();
            let is_half_a_transfer = name.to_str().is_some_and(|name| {
                name.strip_prefix('.')
                    .and_then(|name| name.strip_suffix(ENDING)?.strip_suffix('.'))
                    .is_some_and(|id| id.bytes().all(|letter| letter.is_ascii_hexdigit()))
            });

            if !is_half_a_transfer || !system::is_plain_dir_entry(&entry)? {
                continue;
            }

            let about = fs::symlink_metadata(system::fs_path(&entry.path()))?;
            let is_old = now
                .duration_since(about.modified()?)
                .is_ok_and(|age| age > older_than);

            if is_old {
                fs::remove_dir_all(system::fs_path(&entry.path()))?;
            }
        }

        Ok(())
    }

    fn all(&self) -> PathBuf {
        self.hidden.join(ALL)
    }

    fn now(&self, index: u32) -> PathBuf {
        self.hidden.join(format!("{NOW}{index}"))
    }

    fn begun(&self) -> io::Result<Option<u32>> {
        let mut first = None;

        for entry in fs::read_dir(system::fs_path(&self.hidden))? {
            let index = entry?
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix(NOW)?.parse::<u32>().ok());

            first = match (first, index) {
                (Some(first), Some(index)) => Some(index.min(first)),
                (first, index) => first.or(index),
            };
        }

        Ok(first)
    }

    fn key_of(&self, name: &str) -> String {
        if self.windows_names {
            folded(name)
        } else {
            name.to_owned()
        }
    }

    fn ensure_dir(&mut self, parent: &Path, name: &str) -> io::Result<PathBuf> {
        let mut candidate = name.to_owned();

        for number in 2..MOST_OF_ONE_NAME {
            let key = self.key_of(&candidate);

            if let Some(existing) = self.laid.of(parent, self.windows_names)?.get(&key) {
                if existing.is_folder {
                    return Ok(parent.join(&existing.name));
                }

                candidate = numbered(name, number);
                continue;
            }

            let target = parent.join(&candidate);

            match fs::create_dir(system::fs_path(&target)) {
                Ok(()) => {
                    self.laid.record(parent, key, candidate, true);
                    self.laid.mark_empty(&target);
                    return Ok(target);
                }

                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let is_folder = system::is_plain_dir(&target).unwrap_or(false);

                    self.laid.record(parent, key, candidate, is_folder);

                    if is_folder {
                        return Ok(target);
                    }

                    candidate = numbered(name, number);
                }

                Err(error) => return Err(error),
            }
        }

        Err(io::ErrorKind::AlreadyExists.into())
    }

    fn place_file(&mut self, from: &Path, folder: &Path, name: &str) -> io::Result<String> {
        let mut free = name.to_owned();

        for number in 2..MOST_OF_ONE_NAME {
            let key = self.key_of(&free);

            if self.laid.of(folder, self.windows_names)?.contains_key(&key) {
                free = numbered(name, number);
                continue;
            }

            if system::rename_if_free(from, &folder.join(&free))? {
                self.laid.record(folder, key, free.clone(), false);
                return Ok(free);
            }

            self.laid.record(folder, key, free, false);
            free = numbered(name, number);
        }

        Err(io::ErrorKind::AlreadyExists.into())
    }
}

impl Laid {
    fn clear(&mut self) {
        self.folders.clear();
    }

    fn mark_empty(&mut self, folder: &Path) {
        self.folders.entry(folder.to_path_buf()).or_default();
    }

    fn record(&mut self, folder: &Path, key: String, name: String, is_folder: bool) {
        self.folders
            .entry(folder.to_path_buf())
            .or_default()
            .insert(key, Entry { name, is_folder });
    }

    fn of(&mut self, folder: &Path, windows_names: bool) -> io::Result<&HashMap<String, Entry>> {
        match self.folders.entry(folder.to_path_buf()) {
            MapEntry::Occupied(found) => Ok(found.into_mut()),

            MapEntry::Vacant(slot) => {
                #[cfg(test)]
                if let Some(listings) = &self.listings {
                    listings.fetch_add(1, Ordering::Relaxed);
                }

                let mut entries = HashMap::new();

                for entry in fs::read_dir(system::fs_path(folder))? {
                    let entry = entry?;
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let is_folder = system::is_plain_dir_entry(&entry)?;
                    let key = if windows_names {
                        folded(&name)
                    } else {
                        name.clone()
                    };

                    entries.entry(key).or_insert(Entry { name, is_folder });
                }

                Ok(slot.insert(entries))
            }
        }
    }
}

impl Destination for IntoFolder {
    fn reached(&mut self) -> io::Result<Reached> {
        fs::create_dir_all(system::fs_path(&self.folder))?;
        system::make_hidden_dir(&self.hidden)?;

        if !system::is_plain_dir(&self.hidden)? {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let all = self.all();

        let Some(index) = self.begun()? else {
            if let Ok(about) = fs::symlink_metadata(system::fs_path(&all)) {
                if system::is_plain_dir(&all)? {
                    fs::remove_dir_all(system::fs_path(&all))?;
                } else if about.is_dir() {
                    fs::remove_dir(system::fs_path(&all))?;
                } else {
                    fs::remove_file(system::fs_path(&all))?;
                }
            }

            system::make_private_dir(&all)?;
            self.laid.clear();
            self.laid.mark_empty(&all);
            File::create(system::fs_path(&self.now(0)))?;
            return Ok(Reached::default());
        };

        if !system::is_plain_dir(&all)? {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let offset = fs::metadata(system::fs_path(&self.now(index)))?.len();

        Ok(Reached {
            index,
            offset,
            bytes: bytes_below(&all)? + offset,
        })
    }

    fn begin(&mut self, index: u32, _: &Item) -> io::Result<Box<dyn Landing>> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(system::fs_path(&self.now(index)))?;

        Ok(Box::new(file))
    }

    fn ended(&mut self, index: u32, item: &Item, landing: Box<dyn Landing>) -> io::Result<()> {
        let fitted = fit_path(
            &item.path,
            item.kind == ItemKind::Folder,
            self.windows_names,
            self.path_budget,
        );
        let Some((name, above)) = fitted.split_last() else {
            return Err(io::ErrorKind::InvalidFilename.into());
        };
        let now = self.now(index);
        let mut folder = self.all();

        drop(landing);

        for part in above {
            folder = self.ensure_dir(&folder, part)?;
        }

        File::create(system::fs_path(&self.now(index + 1)))?;

        if item.kind == ItemKind::Folder {
            self.ensure_dir(&folder, name)?;
            return fs::remove_file(system::fs_path(&now));
        }

        if let Some(modified) = item.modified {
            let _ = File::options()
                .write(true)
                .open(system::fs_path(&now))?
                .set_modified(modified);
        }

        self.place_file(&now, &folder, name).map(|_| ())
    }

    fn finish(&mut self) -> io::Result<Vec<String>> {
        let mut inside = fs::read_dir(system::fs_path(&self.all()))?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<Vec<_>>>()?;
        let mut names = Vec::new();

        inside.sort();

        for name in inside {
            names.push(moved(&self.all().join(&name), &self.folder, &name)?);
        }

        self.laid.clear();
        fs::remove_dir_all(system::fs_path(&self.hidden))?;
        Ok(names)
    }

    fn abandon(&mut self) -> io::Result<()> {
        self.laid.clear();

        match fs::remove_dir_all(system::fs_path(&self.hidden)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        }
    }
}

fn path_budget(folder: &Path, windows_names: bool) -> usize {
    if !windows_names {
        return UNIX_PATH_BUDGET;
    }

    let root_len = std::path::absolute(folder)
        .unwrap_or_else(|_| folder.to_path_buf())
        .to_string_lossy()
        .len();

    WINDOWS_PATH_LIMIT
        .saturating_sub(root_len + 1)
        .max(WINDOWS_MIN_BUDGET)
}

fn moved(from: &Path, folder: &Path, name: &str) -> io::Result<String> {
    let mut free = name.to_owned();

    for number in 2..MOST_OF_ONE_NAME {
        if system::rename_if_free(from, &folder.join(&free))? {
            return Ok(free);
        }

        free = numbered(name, number);
    }

    Err(io::ErrorKind::AlreadyExists.into())
}

fn bytes_below(folder: &Path) -> io::Result<u64> {
    let mut bytes = 0;

    for entry in fs::read_dir(system::fs_path(folder))? {
        let entry = entry?;
        let path = entry.path();

        if system::is_plain_dir_entry(&entry)? {
            bytes += bytes_below(&path)?;
        } else {
            let about = fs::symlink_metadata(system::fs_path(&path))?;

            if about.file_type().is_file() {
                bytes += about.len();
            }
        }
    }

    Ok(bytes)
}

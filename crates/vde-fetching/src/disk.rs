use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{FileExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};

use rustix::{
    fs::{CWD, FallocateFlags, OFlags, RenameFlags},
    io::Errno,
};
use serde::{Deserialize, Serialize};

use crate::{Address, Clash, Reason, http::Head, names::with_number, parts::Spans};

pub(crate) const SMALL: u64 = 1024 * 1024;
const HELD_IN_MEMORY: i64 = 0x0102_1994;
const MOST_NUMBERS: u32 = 10_000;
const LONGEST_JOURNAL: u64 = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Version {
    tag: Option<String>,
    changed: Option<String>,
}

pub(crate) struct Target {
    pub(crate) path: PathBuf,
    pub(crate) file: Arc<File>,
}

pub(crate) struct Journal {
    file: File,
    path: PathBuf,
    length: u64,
    size: u64,
    versions: Vec<(Address, Version)>,
}

pub(crate) struct Recovered {
    pub(crate) target: Target,
    pub(crate) journal: Journal,
    pub(crate) done: Spans,
}

#[derive(Debug)]
pub(crate) enum CannotOpen {
    Taken(PathBuf),
    Reason(Reason),
}

#[derive(Debug, Deserialize, Serialize)]
enum Note {
    Begin { size: u64 },
    Version(Address, Version),
    Done(Vec<(u64, u64)>),
}

impl Version {
    pub(crate) fn of(head: &Head) -> Self {
        Self {
            tag: head.get("etag").map(str::to_owned),
            changed: head.get("last-modified").map(str::to_owned),
        }
    }

    pub(crate) const fn from_modified(changed: String) -> Self {
        Self {
            tag: None,
            changed: Some(changed),
        }
    }

    pub(crate) fn condition(&self) -> Option<String> {
        self.tag
            .clone()
            .filter(|tag| tag.starts_with('"') && tag.len() > 2)
            .or_else(|| self.changed.clone())
    }

    pub(crate) fn fits(&self, other: &Self) -> bool {
        match (&self.tag, &other.tag) {
            (Some(one), Some(other)) => one == other,
            _ => match (&self.changed, &other.changed) {
                (Some(one), Some(other)) => one == other,
                _ => true,
            },
        }
    }
}

impl Target {
    pub(crate) fn open(wanted: &Path, clash: Clash) -> Result<Self, CannotOpen> {
        let folder = folder_of(wanted);

        std::fs::create_dir_all(&folder)
            .map_err(|trouble| CannotOpen::Reason(disk_reason(&folder, &trouble, 0)))?;

        for number in 0..MOST_NUMBERS {
            let path = if number == 0 {
                wanted.to_owned()
            } else {
                with_number(wanted, number)
            };

            if clash != Clash::Replace && path.symlink_metadata().is_ok() {
                if clash == Clash::Ask {
                    return Err(CannotOpen::Taken(path));
                }

                continue;
            }

            let made = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .custom_flags(OFlags::NOFOLLOW.bits() as i32)
                .open(unfinished(&path));

            match made {
                Ok(file) => {
                    return Ok(Self {
                        path,
                        file: Arc::new(file),
                    });
                }

                Err(trouble) if trouble.kind() == io::ErrorKind::AlreadyExists => {}

                Err(trouble) => {
                    return Err(CannotOpen::Reason(disk_reason(&path, &trouble, 0)));
                }
            }
        }

        Err(CannotOpen::Taken(wanted.to_owned()))
    }

    pub(crate) fn make_room(&self, size: u64) -> Result<(), Reason> {
        has_room(&self.path, size)?;

        let is_in_memory =
            rustix::fs::fstatfs(&*self.file).is_ok_and(|stat| stat.f_type == HELD_IN_MEMORY);

        if is_in_memory {
            return Ok(());
        }

        match rustix::fs::fallocate(&*self.file, FallocateFlags::empty(), 0, size) {
            Ok(()) => Ok(()),
            Err(Errno::OPNOTSUPP | Errno::NOSYS | Errno::INVAL) => self
                .file
                .set_len(size)
                .map_err(|trouble| disk_reason(&self.path, &trouble, size)),
            Err(trouble) => Err(disk_reason(&self.path, &trouble.into(), size)),
        }
    }

    pub(crate) fn write(&self, bytes: &[u8], at: u64) -> Result<(), Reason> {
        self.file
            .write_all_at(bytes, at)
            .map_err(|trouble| disk_reason(&self.path, &trouble, bytes.len() as u64))
    }

    pub(crate) fn settle(&self) -> Result<(), Reason> {
        self.file
            .sync_data()
            .map_err(|trouble| disk_reason(&self.path, &trouble, 0))
    }

    pub(crate) fn finish(&self, clash: Clash) -> Result<PathBuf, Reason> {
        moved_into_place(&self.path, clash)
    }

    pub(crate) fn give_up(&self) {
        forget_unfinished(&self.path);
    }
}

impl Journal {
    pub(crate) fn begin(
        target: &Target,
        size: u64,
        versions: Vec<(Address, Version)>,
        done: &Spans,
    ) -> Result<Self, Reason> {
        let path = journal_of(&target.path);
        let refused = |trouble: io::Error| disk_reason(&path, &trouble, 0);
        let fresh = path.with_extension("new");

        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(OFlags::NOFOLLOW.bits() as i32)
            .open(&fresh)
            .map_err(refused)?;
        let mut journal = Self {
            file,
            path: path.clone(),
            length: 0,
            size,
            versions: versions.clone(),
        };

        journal.append(&Note::Begin { size })?;

        for (address, version) in versions {
            journal.append(&Note::Version(address, version))?;
        }

        journal.append(&Note::Done(done.pairs()))?;
        journal.file.sync_data().map_err(refused)?;
        std::fs::rename(&fresh, &path).map_err(refused)?;
        sync_folder(&path);

        Ok(journal)
    }

    pub(crate) fn recover(path: &Path) -> Option<Recovered> {
        let journal_path = journal_of(path);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OFlags::NOFOLLOW.bits() as i32)
            .open(unfinished(path))
            .ok()?;
        let mut journal = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OFlags::NOFOLLOW.bits() as i32)
            .open(&journal_path)
            .ok()?;
        let mut bytes = Vec::new();

        journal.read_to_end(&mut bytes).ok()?;

        let (notes, length) = read_notes(&bytes);
        let mut notes = notes.into_iter();

        let Some(Note::Begin { size }) = notes.next() else {
            return None;
        };
        let mut versions = Vec::new();
        let mut done = Spans::default();

        for note in notes {
            match note {
                Note::Begin { .. } => return None,
                Note::Version(address, version) => versions.push((address, version)),
                Note::Done(pairs) => done = Spans::from_pairs(&pairs),
            }
        }

        let reaches = done.ranges().last().map_or(0, |span| span.end);

        if reaches > size || file.metadata().ok()?.len() < reaches {
            return None;
        }

        journal.set_len(length).ok()?;

        Some(Recovered {
            target: Target {
                path: path.to_owned(),
                file: Arc::new(file),
            },
            journal: Self {
                file: journal,
                path: journal_path,
                length,
                size,
                versions,
            },
            done,
        })
    }

    pub(crate) const fn size(&self) -> u64 {
        self.size
    }

    pub(crate) fn version(&self, address: &Address) -> Option<&Version> {
        self.versions
            .iter()
            .rev()
            .find(|(known, _)| known == address)
            .map(|(_, version)| version)
    }

    pub(crate) fn know(&mut self, address: Address, version: Version) -> Result<(), Reason> {
        self.append(&Note::Version(address.clone(), version.clone()))?;
        self.versions.push((address, version));

        Ok(())
    }

    pub(crate) fn note(&mut self, target: &Target, done: &Spans) -> Result<(), Reason> {
        target.settle()?;

        if self.length > LONGEST_JOURNAL {
            *self = Self::begin(target, self.size, self.versions.clone(), done)?;

            return Ok(());
        }

        self.append(&Note::Done(done.pairs()))?;
        self.file
            .sync_data()
            .map_err(|trouble| disk_reason(&self.path, &trouble, 0))
    }

    fn append(&mut self, note: &Note) -> Result<(), Reason> {
        let body = postcard::to_stdvec(note).unwrap_or_default();
        let mut row = Vec::with_capacity(body.len() + 8);

        row.extend_from_slice(&(body.len() as u32).to_le_bytes());
        row.extend_from_slice(&crc32fast::hash(&body).to_le_bytes());
        row.extend_from_slice(&body);
        self.file
            .write_all_at(&row, self.length)
            .map_err(|trouble| disk_reason(&self.path, &trouble, row.len() as u64))?;
        self.length += row.len() as u64;

        Ok(())
    }
}

pub(crate) fn has_room(path: &Path, size: u64) -> Result<(), Reason> {
    match free_space(path) {
        Some(free) if free < size => Err(Reason::DiskFull {
            folder: folder_of(path),
            needed: size,
            free,
        }),
        _ => Ok(()),
    }
}

pub(crate) fn reserve(wanted: &Path, clash: Clash, is_folder: bool) -> Result<PathBuf, CannotOpen> {
    if !is_folder {
        return Target::open(wanted, clash).map(|target| target.path);
    }

    let folder = folder_of(wanted);

    std::fs::create_dir_all(&folder)
        .map_err(|trouble| CannotOpen::Reason(disk_reason(&folder, &trouble, 0)))?;

    for number in 0..MOST_NUMBERS {
        let path = if number == 0 {
            wanted.to_owned()
        } else {
            with_number(wanted, number)
        };

        if path.symlink_metadata().is_ok() {
            if clash == Clash::Ask {
                return Err(CannotOpen::Taken(path));
            }

            continue;
        }

        match std::fs::create_dir(unfinished(&path)) {
            Ok(()) => return Ok(path),
            Err(trouble) if trouble.kind() == io::ErrorKind::AlreadyExists => {}
            Err(trouble) => return Err(CannotOpen::Reason(disk_reason(&path, &trouble, 0))),
        }
    }

    Err(CannotOpen::Taken(wanted.to_owned()))
}

pub(crate) fn moved_into_place(path: &Path, clash: Clash) -> Result<PathBuf, Reason> {
    let from = unfinished(path);

    for number in 0..MOST_NUMBERS {
        let to = if number == 0 {
            path.to_owned()
        } else {
            with_number(path, number)
        };

        match moved(&from, &to, clash == Clash::Replace) {
            Ok(()) => {
                let _ = std::fs::remove_file(journal_of(path));

                return Ok(to);
            }

            Err(trouble) if trouble.kind() == io::ErrorKind::AlreadyExists => {}
            Err(trouble) => return Err(disk_reason(&to, &trouble, 0)),
        }
    }

    Err(Reason::NotWritable {
        path: path.to_owned(),
    })
}

pub(crate) fn unfinished(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(OsString::from).unwrap_or_default();

    name.push(".part");
    path.with_file_name(name)
}

pub(crate) fn forget_unfinished(path: &Path) {
    for left in [unfinished(path), journal_of(path)] {
        let _ = std::fs::remove_file(left);
    }
}

pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    const FOR_ONESELF: u32 = 0o600;

    let fresh = path.with_extension("new");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(FOR_ONESELF)
        .open(&fresh)?;

    file.write_all(bytes)?;
    file.sync_data()?;
    std::fs::rename(&fresh, path)?;
    sync_folder(path);

    Ok(())
}

pub(crate) fn settle_all(paths: &[PathBuf]) {
    const ONE_BY_ONE: usize = 4;

    if paths.len() <= ONE_BY_ONE {
        for path in paths {
            if let Ok(file) = File::open(path) {
                let _ = file.sync_data();
            }
        }

        return;
    }

    let mut folders: Vec<PathBuf> = paths.iter().map(|path| folder_of(path)).collect();

    folders.sort_unstable();
    folders.dedup();

    for folder in folders {
        if let Ok(folder) = File::open(folder) {
            let _ = rustix::fs::syncfs(&folder);
        }
    }
}

pub(crate) fn disk_reason(path: &Path, trouble: &io::Error, needed: u64) -> Reason {
    match trouble.raw_os_error().map(Errno::from_raw_os_error) {
        Some(Errno::NOSPC | Errno::DQUOT | Errno::FBIG) => Reason::DiskFull {
            folder: folder_of(path),
            needed,
            free: free_space(path).unwrap_or_default(),
        },

        Some(Errno::ACCESS | Errno::PERM | Errno::ROFS | Errno::ISDIR | Errno::LOOP) => {
            Reason::NotWritable {
                path: path.to_owned(),
            }
        }

        Some(Errno::NOENT | Errno::NOTDIR) => Reason::FolderMissing {
            folder: folder_of(path),
        },
        other => Reason::DiskTrouble {
            path: path.to_owned(),
            code: other.map_or(0, Errno::raw_os_error),
        },
    }
}

fn folder_of(path: &Path) -> PathBuf {
    path.parent().unwrap_or(Path::new("/")).to_owned()
}

pub(crate) fn journal_of(path: &Path) -> PathBuf {
    let mut name = OsString::from(".");

    name.push(path.file_name().unwrap_or_default());
    name.push(".part-journal");
    path.with_file_name(name)
}

fn sync_folder(path: &Path) {
    if let Ok(folder) = File::open(folder_of(path)) {
        let _ = folder.sync_all();
    }
}

fn free_space(path: &Path) -> Option<u64> {
    rustix::fs::statvfs(folder_of(path))
        .ok()
        .map(|stat| stat.f_bavail.saturating_mul(stat.f_frsize))
}

fn moved(from: &Path, to: &Path, replaces: bool) -> io::Result<()> {
    if replaces {
        return std::fs::rename(from, to);
    }

    match rustix::fs::renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),

        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            if to.symlink_metadata().is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }

            std::fs::rename(from, to)
        }

        Err(trouble) => Err(trouble.into()),
    }
}

fn read_notes(bytes: &[u8]) -> (Vec<Note>, u64) {
    let mut notes = Vec::new();
    let mut at = 0;

    while let Some(head) = bytes.get(at..at + 8) {
        let (length, sum) = head.split_at(4);
        let number = |four: &[u8]| {
            four.iter()
                .rev()
                .fold(0_u32, |number, byte| (number << 8) | u32::from(*byte))
        };

        let Some(body) = bytes.get(at + 8..(at + 8).saturating_add(number(length) as usize)) else {
            break;
        };

        if crc32fast::hash(body) != number(sum) {
            break;
        }

        let Ok(note) = postcard::from_bytes(body) else {
            break;
        };

        notes.push(note);
        at += 8 + body.len();
    }

    (notes, at as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("fetching-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);

        std::fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    #[test]
    fn a_journal_cut_anywhere_never_tells_more_than_was_written() {
        let folder = folder("journal");
        let path = folder.join("x.iso");
        let target = Target::open(&path, Clash::AddNumber).expect("a target");

        target.make_room(1000).expect("room");
        target.file.set_len(1000).expect("a length");

        let mut journal =
            Journal::begin(&target, 1000, Vec::new(), &Spans::default()).expect("a journal");

        for end in [100, 400, 900] {
            journal
                .note(&target, &Spans::from_pairs(&[(0, end)]))
                .expect("a note");
        }

        let whole = std::fs::read(journal_of(&path)).expect("the journal");
        let mut before = 0;

        for length in 0..=whole.len() {
            std::fs::write(journal_of(&path), &whole[..length]).expect("a cut journal");

            let done = Journal::recover(&path).map_or(0, |found| found.done.total());

            assert!([0, 100, 400, 900].contains(&done) && done >= before);

            before = done;
        }

        assert_eq!(before, 900);

        let mut flipped = whole.clone();

        let last = flipped.len() - 1;

        flipped[last] ^= 1;
        std::fs::write(journal_of(&path), flipped).expect("a broken journal");

        assert_eq!(
            Journal::recover(&path).map(|found| found.done.total()),
            Some(400)
        );

        std::fs::remove_dir_all(folder).expect("removed");
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number_and_is_never_overwritten() {
        let folder = folder("names");
        let path = folder.join("x.txt");

        std::fs::write(&path, "mine").expect("a file");

        let target = Target::open(&path, Clash::AddNumber).expect("a target");

        assert_eq!(target.path, folder.join("x (1).txt"));

        std::fs::write(&target.path, "came meanwhile").expect("a file");
        target.write(b"new", 0).expect("written");

        let kept = target.finish(Clash::AddNumber).expect("finished");

        assert_eq!(std::fs::read(kept).expect("the file"), b"new");
        assert_eq!(std::fs::read(&path).expect("the file"), b"mine");
        assert_eq!(
            std::fs::read(&target.path).expect("the file"),
            b"came meanwhile"
        );
        assert!(matches!(
            Target::open(&path, Clash::Ask),
            Err(CannotOpen::Taken(_))
        ));

        std::fs::remove_dir_all(folder).expect("removed");
    }

    #[test]
    fn a_link_planted_in_the_folder_is_not_followed() {
        let folder = folder("links");
        let outside = folder.join("outside");

        std::os::unix::fs::symlink(&outside, folder.join("x.part")).expect("a link");

        let target = Target::open(&folder.join("x"), Clash::AddNumber).expect("a target");

        target.write(b"new", 0).expect("written");

        assert!(!outside.exists());

        std::fs::remove_dir_all(folder).expect("removed");
    }

    #[test]
    fn a_journal_keeps_working_when_a_wrong_piece_is_taken_out() {
        let folder = folder("journal-pieces");
        let path = folder.join("x.iso");
        let address = Address::read("http://a.example/x.iso").expect("an address");
        let target = Target::open(&path, Clash::AddNumber).expect("a target");

        target.make_room(1000).expect("room");
        target.file.set_len(1000).expect("a length");

        let mut journal = Journal::begin(
            &target,
            1000,
            vec![(address.clone(), Version::default())],
            &Spans::from_pairs(&[(0, 1000)]),
        )
        .expect("a journal");
        let mut done = Spans::from_pairs(&[(0, 1000)]);

        done.remove(250..500);
        journal.note(&target, &done).expect("a note");

        let recovered = Journal::recover(&path).expect("recovered");

        assert_eq!(recovered.journal.size(), 1000);
        assert_eq!(
            recovered.journal.version(&address),
            Some(&Version::default())
        );
        assert_eq!(recovered.done.ranges(), [0..250, 500..1000]);

        std::fs::remove_dir_all(folder).expect("removed");
    }
}

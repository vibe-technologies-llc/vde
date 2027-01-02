use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, FileTimes, Metadata, Permissions},
    io::{self, Read, Write},
    iter, mem,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{FileExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    fs::{
        OFlags, SeekFrom, XattrFlags, copy_file_range, fgetxattr, fgetxattr_query, flistxattr,
        flistxattr_query, fsetxattr, ioctl_ficlone, seek,
    },
    io::Errno,
};
use serde::{Deserialize, Serialize};

use crate::{
    copiers::{Copiers, Job},
    error::{Error, Result},
    held::{Held, Owner, Spot, opened, without_links_above, without_others_links_above},
    said,
};

const PART: &str = ".vde-part-";
pub(crate) const LONGEST_NAME: usize = 255;
const LONGEST_ENDING: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Clash {
    KeepBoth,
    Replace,
    ReplaceForGood,
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keeps {
    pub owner: Owner,
    pub everything: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Told {
    pub done: u64,
    pub whole: u64,
    pub name: String,
    #[serde(with = "said::paths")]
    pub gone: Vec<PathBuf>,
}

pub struct Going {
    is_stopped: AtomicBool,
    large_in_turn: Mutex<()>,
    done: AtomicU64,
    whole: AtomicU64,
    name: Mutex<String>,
    gone: Mutex<Vec<PathBuf>>,
    said_at: Mutex<Instant>,
    says: Box<dyn Fn(Told) + Send + Sync>,
}

impl Going {
    pub fn new(says: impl Fn(Told) + Send + Sync + 'static) -> Self {
        Self {
            is_stopped: AtomicBool::new(false),
            large_in_turn: Mutex::default(),
            done: AtomicU64::new(0),
            whole: AtomicU64::new(0),
            name: Mutex::default(),
            gone: Mutex::default(),
            said_at: Mutex::new(Instant::now()),
            says: Box::new(says),
        }
    }

    pub fn stop(&self) {
        self.is_stopped.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.is_stopped.load(Ordering::Relaxed)
    }

    pub fn goes_on(&self) -> Result<()> {
        if self.is_stopped() {
            Err(Error::Stopped)
        } else {
            Ok(())
        }
    }

    pub fn expect(&self, bytes: u64) {
        self.whole.fetch_add(bytes, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn whole(&self) -> u64 {
        self.whole.load(Ordering::Relaxed)
    }

    pub fn at(&self, name: &OsStr) {
        *self.name.lock() = name.to_string_lossy().into_owned();
        self.advance(0);
    }

    pub fn advance(&self, bytes: u64) {
        const EVERY: Duration = Duration::from_millis(120);

        self.done.fetch_add(bytes, Ordering::Relaxed);

        let mut said_at = self.said_at.lock();

        if said_at.elapsed() >= EVERY {
            *said_at = Instant::now();
            drop(said_at);
            self.tells(
                self.done.load(Ordering::Relaxed),
                self.whole.load(Ordering::Relaxed),
                self.name.lock().clone(),
            );
        }
    }

    pub(crate) fn is_rid_of(&self, path: &Path) {
        self.gone.lock().push(path.to_path_buf());
    }

    pub(crate) fn tells(&self, done: u64, whole: u64, name: String) {
        (self.says)(Told {
            done,
            whole,
            name,
            gone: mem::take(&mut *self.gone.lock()),
        });
    }
}

struct Folder {
    from: PathBuf,
    to: PathBuf,
    about: Metadata,
}

impl Folder {
    fn dressed(&self, source: &File, into: &File, keeps: Keeps) -> Result<()> {
        dress(source, into, &self.about, keeps)
            .map_err(|source| Error::written(&self.to, source))?;

        let _ = Held::from(into).and_then(|held| keeps.owner.takes(&held, &self.about));
        Ok(())
    }

    fn dressed_later(&self, keeps: Keeps) -> Result<()> {
        let source = opened(&self.from, OFlags::RDONLY | OFlags::DIRECTORY)
            .map_err(|source| Error::read(&self.from, source))?;
        let into = opened(&self.to, OFlags::RDONLY | OFlags::DIRECTORY)
            .map_err(|source| Error::written(&self.to, source))?;

        self.dressed(&source, &into, keeps)
    }
}

pub fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub fn weight_of(path: &Path, is_wanted: &impl Fn() -> bool) -> u64 {
    let Ok(about) = fs::symlink_metadata(path) else {
        return 0;
    };

    if !about.is_dir() || !is_wanted() {
        return about.len().max(1);
    }

    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| weight_of(&entry.path(), is_wanted))
        .sum::<u64>()
        + 1
}

pub fn another_name(folder: &Path, name: &OsStr) -> PathBuf {
    let is_a_folder = fs::symlink_metadata(folder.join(name)).is_ok_and(|about| about.is_dir());

    numbered_names(name, is_a_folder, LONGEST_NAME)
        .map(|candidate| folder.join(candidate))
        .find(|path| !is_there(path))
        .unwrap_or_else(|| folder.join(name))
}

pub(crate) fn fitted_name(name: &OsStr, is_a_folder: bool, longest: usize) -> OsString {
    let bytes = name.as_bytes();

    if bytes.len() <= longest {
        return name.to_os_string();
    }

    let (stem, ending) = split_name(bytes, is_a_folder, longest);

    let kept = shortened(stem, longest.saturating_sub(ending.len()));
    let mut fitted = Vec::with_capacity(kept.len() + ending.len());

    fitted.extend_from_slice(kept);
    fitted.extend_from_slice(ending);
    OsString::from_vec(fitted)
}

pub fn names_to_try(name: &OsStr, is_a_folder: bool) -> impl Iterator<Item = OsString> {
    iter::once(fitted_name(name, is_a_folder, LONGEST_NAME)).chain(numbered_names(
        name,
        is_a_folder,
        LONGEST_NAME,
    ))
}

pub(crate) fn numbered_names(
    name: &OsStr,
    is_a_folder: bool,
    longest: usize,
) -> impl Iterator<Item = OsString> {
    let (stem, ending) = split_name(name.as_bytes(), is_a_folder, longest);

    let (stem, ending) = (stem.to_vec(), ending.to_vec());

    (2_u32..).map(move |number| {
        let suffix = format!(" ({number})");
        let room = longest.saturating_sub(suffix.len() + ending.len());
        let kept = shortened(&stem, room);

        let mut built = Vec::with_capacity(kept.len() + suffix.len() + ending.len());

        built.extend_from_slice(kept);
        built.extend_from_slice(suffix.as_bytes());
        built.extend_from_slice(&ending);
        OsString::from_vec(built)
    })
}

pub fn parted_name(name: &OsStr, is_a_folder: bool) -> (&OsStr, &OsStr) {
    let (stem, ending) = split_name(name.as_bytes(), is_a_folder, LONGEST_NAME);

    (OsStr::from_bytes(stem), OsStr::from_bytes(ending))
}

fn split_name(bytes: &[u8], is_a_folder: bool, longest: usize) -> (&[u8], &[u8]) {
    const DOUBLE: &[u8] = b".tar.";

    if is_a_folder {
        return (bytes, &[]);
    }

    let most = LONGEST_ENDING.min(longest / 2);
    let fits = |at: &usize| *at > 0 && bytes.len() - *at <= most;
    let cut = bytes
        .windows(DOUBLE.len())
        .position(|part| part == DOUBLE)
        .filter(fits)
        .or_else(|| bytes.iter().rposition(|byte| *byte == b'.').filter(fits))
        .unwrap_or(bytes.len());

    (&bytes[..cut], &bytes[cut..])
}

fn shortened(bytes: &[u8], limit: usize) -> &[u8] {
    if bytes.len() <= limit {
        return bytes;
    }

    let mut kept = 0;

    for chunk in bytes.utf8_chunks() {
        let valid = chunk.valid();

        if kept + valid.len() > limit {
            let mut end = limit - kept;

            while !valid.is_char_boundary(end) {
                end -= 1;
            }

            return &bytes[..kept + end];
        }

        kept += valid.len();

        let invalid = chunk.invalid();

        if kept + invalid.len() > limit {
            return &bytes[..limit];
        }

        kept += invalid.len();
    }

    &bytes[..kept]
}

pub fn moved_past_no_links(from: &Path, to: &Path) -> io::Result<()> {
    Spot::at(from)?.moves_to(&Spot::at(to)?)
}

pub(crate) fn brought(
    from: &Path,
    to: &Path,
    (overwrites, keeps): (bool, Keeps),
    (going, copiers): (&Going, Option<&Copiers>),
    failed: &mut Vec<Error>,
) -> Result<()> {
    let from = without_links_above(from)
        .and_then(|settled| Spot::at(&settled))
        .map_err(|source| Error::read(from, source))?;

    brought_from(&from, to, (overwrites, keeps), (going, copiers), failed)
}

pub(crate) fn brought_from(
    from: &Spot,
    to: &Path,
    (overwrites, keeps): (bool, Keeps),
    (going, copiers): (&Going, Option<&Copiers>),
    failed: &mut Vec<Error>,
) -> Result<()> {
    let settled = without_others_links_above(to).map_err(|source| Error::settling(to, source))?;
    let to = &Spot::at(&settled).map_err(|source| Error::written(&settled, source))?;

    let part = to.beside(part_in(settled.parent().unwrap_or(Path::new("/"))));
    let mut unfinished = Vec::new();

    let mut copied = copied(
        from,
        &part,
        keeps,
        (going, copiers),
        &mut unfinished,
        failed,
    );

    if let Some(copiers) = copiers {
        copied = all_in(copiers, copied, unfinished, keeps, failed);
    }

    let brought = copied.and_then(|()| {
        if overwrites {
            part.moves_over(to)
        } else {
            part.moves_to(to)
        }
        .map_err(|source| Error::written(to.path(), source))
    });

    if brought.is_err() {
        let _ = part.removes_it_all();
    }

    brought
}

fn all_in(
    copiers: &Copiers,
    walked: Result<()>,
    mut unfinished: Vec<Folder>,
    keeps: Keeps,
    failed: &mut Vec<Error>,
) -> Result<()> {
    let mut ending = None;

    for ended in copiers.settled() {
        failed.extend(ended.failed);

        match ended.done {
            Err(Error::Stopped) | Ok(()) => {}
            Err(error) if error.ends_it_all() => ending = Some(error),
            Err(error) => failed.push(error),
        }
    }

    if let Some(error) = ending {
        return Err(error);
    }

    walked?;

    let outermost = unfinished.pop();

    for folder in unfinished {
        if let Err(error) = folder.dressed_later(keeps) {
            failed.push(error);
        }
    }

    outermost.map_or(Ok(()), |folder| folder.dressed_later(keeps))
}

pub(crate) fn copied_alone(
    from: &Spot,
    to: &Spot,
    keeps: Keeps,
    going: &Going,
    failed: &mut Vec<Error>,
) -> Result<()> {
    copied(from, to, keeps, (going, None), &mut Vec::new(), failed)
}

fn copied(
    from: &Spot,
    to: &Spot,
    keeps: Keeps,
    (going, copiers): (&Going, Option<&Copiers>),
    unfinished: &mut Vec<Folder>,
    failed: &mut Vec<Error>,
) -> Result<()> {
    let unread = |source| Error::read(from.path(), source);
    let unwritten = |source| Error::written(to.path(), source);

    going.goes_on()?;
    going.at(from.name());

    let about = from.held().and_then(|held| held.about()).map_err(unread)?;
    let kind = about.file_type();

    if kind.is_dir() {
        return copied_folder(from, to, keeps, (going, copiers), unfinished, failed);
    }

    if kind.is_symlink() {
        let aim = from.held().and_then(|held| held.aim()).map_err(unread)?;
        let link = to.makes_a_link(&aim).map_err(unwritten)?;

        let _ = keeps.owner.takes(&link, &about);

        going.advance(about.len().max(1));
        Ok(())
    } else if kind.is_file() {
        let poured = pour(from, to, about.len(), keeps, going);

        if poured.is_err() {
            let _ = to.removes_the_file();
        }

        poured
    } else {
        Err(Error::NotAFile {
            path: from.path().to_path_buf(),
        })
    }
}

fn copied_folder(
    from: &Spot,
    to: &Spot,
    keeps: Keeps,
    (going, copiers): (&Going, Option<&Copiers>),
    unfinished: &mut Vec<Folder>,
    failed: &mut Vec<Error>,
) -> Result<()> {
    let unread = |source| Error::read(from.path(), source);
    let unwritten = |source| Error::written(to.path(), source);

    let source = from
        .opened(OFlags::RDONLY | OFlags::DIRECTORY)
        .map(Arc::new)
        .map_err(unread)?;
    let about = source.metadata().map_err(unread)?;
    let entries: Vec<(OsString, bool)> = Held::from(&source)
        .and_then(|held| held.entries())
        .and_then(|entries| {
            entries
                .map(|entry| {
                    let entry = entry?;
                    let is_a_folder = entry.file_type().map_or(true, |kind| kind.is_dir());

                    Ok((entry.file_name(), is_a_folder))
                })
                .collect()
        })
        .map_err(unread)?;
    let into = to.makes_a_folder().map(Arc::new).map_err(unwritten)?;

    going.advance(1);

    for (name, is_a_folder) in entries {
        let (from, to) = (
            Spot::within(&source, from.path().join(&name)),
            Spot::within(&into, to.path().join(&name)),
        );

        let done = match copiers {
            Some(copiers) if !is_a_folder => {
                going.goes_on()?;
                copiers.takes(Job::Within { from, to, keeps })
            }

            _ => copied(&from, &to, keeps, (going, copiers), unfinished, failed),
        };

        match done {
            Err(error) if error.ends_it_all() => return Err(error),
            Err(error) => failed.push(error),
            Ok(()) => {}
        }
    }

    let folder = Folder {
        from: from.path().to_path_buf(),
        to: to.path().to_path_buf(),
        about,
    };

    if copiers.is_some() {
        unfinished.push(folder);
        Ok(())
    } else {
        folder.dressed(&source, &into, keeps)
    }
}

pub fn gone(path: &Path) -> io::Result<()> {
    Spot::at(path)?.removes_it_all()
}

pub(crate) fn part_in(folder: &Path) -> PathBuf {
    static NUMBER: AtomicU64 = AtomicU64::new(0);

    let pid = process::id();

    loop {
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!("{PART}{pid}-{number}"));

        if !is_there(&path) {
            return path;
        }
    }
}

pub fn is_a_part(name: &OsStr) -> bool {
    is_a_part_of(name, is_one_of_ours)
}

pub(crate) fn is_a_part_of(name: &OsStr, is_ours: impl FnOnce(u32) -> bool) -> bool {
    part_owner(name).is_some_and(is_ours)
}

fn part_owner(name: &OsStr) -> Option<u32> {
    let rest = name.to_str()?.strip_prefix(PART)?;
    let (pid, number) = rest.split_once('-')?;

    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    pid.parse::<u32>().ok().filter(|pid| *pid > 0)
}

fn is_one_of_ours(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .is_some_and(|comm| is_our_comm(&comm))
}

fn is_our_comm(comm: &str) -> bool {
    comm.starts_with("vde-")
}

fn pour(from: &Spot, to: &Spot, length: u64, keeps: Keeps, going: &Going) -> Result<()> {
    const LARGE: u64 = 1 << 20;

    let _in_turn = (length > LARGE).then(|| going.large_in_turn.lock());

    let mut source = from
        .opened(OFlags::RDONLY | OFlags::NONBLOCK)
        .map_err(|source| Error::read(from.path(), source))?;
    let about = source
        .metadata()
        .map_err(|source| Error::read(from.path(), source))?;

    if !about.is_file() {
        return Err(Error::NotAFile {
            path: from.path().to_path_buf(),
        });
    }

    let mut into = to
        .makes_a_file_of_ones_own()
        .map_err(|source| Error::written(to.path(), source))?;

    if ioctl_ficlone(&into, &source).is_ok() {
        going.advance(about.len().max(1));
    } else {
        pour_by_the_piece(
            (from.path(), &mut source),
            (to.path(), &mut into),
            about.len(),
            going,
        )?;

        if about.len() == 0 {
            going.advance(1);
        }
    }

    dress(&source, &into, &about, keeps).map_err(|source| Error::written(to.path(), source))?;

    let _ = Held::from(&into).and_then(|held| keeps.owner.takes(&held, &about));
    Ok(())
}

fn pour_by_the_piece(
    (from, source): (&Path, &mut File),
    (to, into): (&Path, &mut File),
    known_len: u64,
    going: &Going,
) -> Result<()> {
    pour_pieces((from, source), (to, into), known_len, true, going)
}

fn pour_pieces(
    (from, source): (&Path, &mut File),
    (to, into): (&Path, &mut File),
    known_len: u64,
    mut is_by_the_kernel: bool,
    going: &Going,
) -> Result<()> {
    if known_len == 0 {
        return pour_plain((from, source), (to, into), is_by_the_kernel, going);
    }

    let mut held = Vec::new();
    let mut pos: u64 = 0;

    loop {
        going.goes_on()?;

        let data_at = match seek(&*source, SeekFrom::Data(pos)) {
            Ok(data_at) => data_at,

            Err(Errno::INVAL | Errno::NOTSUP | Errno::NOSYS | Errno::SPIPE) => {
                if pos > 0 {
                    seek(&*source, SeekFrom::Start(pos))
                        .map_err(|errno| Error::read(from, errno.into()))?;
                    seek(&*into, SeekFrom::Start(pos))
                        .map_err(|errno| Error::written(to, errno.into()))?;
                }

                return pour_plain((from, source), (to, into), is_by_the_kernel, going);
            }

            Err(Errno::NXIO) => break,
            Err(errno) => return Err(Error::read(from, errno.into())),
        };

        if data_at > pos {
            going.advance(data_at - pos);
            pos = data_at;
        }

        let hole_at = match seek(&*source, SeekFrom::Hole(pos)) {
            Ok(hole_at) => hole_at,

            Err(Errno::INVAL | Errno::NOTSUP | Errno::NOSYS | Errno::SPIPE) => {
                seek(&*source, SeekFrom::Start(pos))
                    .map_err(|errno| Error::read(from, errno.into()))?;
                seek(&*into, SeekFrom::Start(pos))
                    .map_err(|errno| Error::written(to, errno.into()))?;
                return pour_plain((from, source), (to, into), is_by_the_kernel, going);
            }

            Err(Errno::NXIO) => break,
            Err(errno) => return Err(Error::read(from, errno.into())),
        };

        if hole_at <= pos {
            seek(&*source, SeekFrom::Start(pos))
                .map_err(|errno| Error::read(from, errno.into()))?;
            seek(&*into, SeekFrom::Start(pos)).map_err(|errno| Error::written(to, errno.into()))?;
            return pour_plain((from, source), (to, into), is_by_the_kernel, going);
        }

        let reached = pour_range(
            (from, source),
            (to, into),
            (pos, hole_at),
            (&mut is_by_the_kernel, &mut held),
            going,
        )?;

        if reached < hole_at {
            return into
                .set_len(reached)
                .map_err(|source| Error::written(to, source));
        }

        pos = reached;
    }

    let end = seek(&*source, SeekFrom::End(0)).map_err(|errno| Error::read(from, errno.into()))?;

    if end > pos {
        going.advance(end - pos);
    }

    into.set_len(end)
        .map_err(|source| Error::written(to, source))
}

fn pour_range(
    (from, source): (&Path, &File),
    (to, into): (&Path, &File),
    (start, end): (u64, u64),
    (is_by_the_kernel, held): (&mut bool, &mut Vec<u8>),
    going: &Going,
) -> Result<u64> {
    const PIECE: usize = 8 << 20;
    const BY_HAND: usize = 1 << 20;

    let mut at = start;

    while at < end {
        going.goes_on()?;

        let left = usize::try_from(end - at).unwrap_or(usize::MAX);
        let poured = if *is_by_the_kernel {
            let (mut src_at, mut dst_at) = (at, at);

            match copy_file_range(
                source,
                Some(&mut src_at),
                into,
                Some(&mut dst_at),
                left.min(PIECE),
            ) {
                Err(Errno::XDEV | Errno::INVAL | Errno::NOSYS | Errno::NOTSUP | Errno::PERM)
                | Ok(0) => {
                    *is_by_the_kernel = false;
                    continue;
                }

                Err(Errno::INTR) => continue,
                poured => poured.map_err(|source| Error::written(to, source.into()))?,
            }
        } else {
            let want = left.min(BY_HAND);

            if held.len() < want {
                held.resize(want, 0);
            }

            match source.read_at(&mut held[..want], at) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(Error::read(from, error)),
                Ok(0) => return Ok(at),

                Ok(read) => {
                    into.write_all_at(&held[..read], at)
                        .map_err(|source| Error::written(to, source))?;
                    read
                }
            }
        };

        at += poured as u64;
        going.advance(poured as u64);
    }

    Ok(at)
}

fn pour_plain(
    (from, source): (&Path, &mut File),
    (to, into): (&Path, &mut File),
    mut is_by_the_kernel: bool,
    going: &Going,
) -> Result<()> {
    const PIECE: usize = 8 << 20;
    const BY_HAND: usize = 1 << 20;

    let mut held = if is_by_the_kernel {
        Vec::new()
    } else {
        vec![0; BY_HAND]
    };

    loop {
        going.goes_on()?;

        let poured = if is_by_the_kernel {
            match copy_file_range(&*source, None, &*into, None, PIECE) {
                Err(Errno::XDEV | Errno::INVAL | Errno::NOSYS | Errno::NOTSUP | Errno::PERM) => {
                    is_by_the_kernel = false;
                    held.resize(BY_HAND, 0);
                    continue;
                }

                Err(Errno::INTR) => continue,
                poured => poured.map_err(|source| Error::written(to, source.into()))?,
            }
        } else {
            match source.read(&mut held) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(Error::read(from, error)),

                Ok(read) => {
                    into.write_all(&held[..read])
                        .map_err(|source| Error::written(to, source))?;
                    read
                }
            }
        };

        if poured == 0 && is_by_the_kernel && held.is_empty() {
            is_by_the_kernel = false;
            held.resize(BY_HAND, 0);
        } else if poured == 0 {
            return Ok(());
        }

        going.advance(poured as u64);
    }
}

fn dress(from: &File, to: &File, about: &Metadata, keeps: Keeps) -> io::Result<()> {
    const OF_A_FILE: u32 = 0o777;

    let mut times = FileTimes::new();

    if let Ok(changed) = about.modified() {
        times = times.set_modified(changed);
    }

    if let Ok(read) = about.accessed() {
        times = times.set_accessed(read);
    }

    let _ = to.set_permissions(Permissions::from_mode(
        about.permissions().mode() & OF_A_FILE,
    ));

    for name in names_of_attributes(from, keeps) {
        let kept =
            held_as(from, &name).and_then(|held| fsetxattr(to, &*name, &held, XattrFlags::empty()));

        match kept {
            Err(errno) if keeps.everything && is_a_loss(&name, errno) => return Err(errno.into()),
            _ => {}
        }
    }

    let _ = to.set_times(times);

    Ok(())
}

pub(crate) fn is_a_loss(name: &str, errno: Errno) -> bool {
    let is_of_the_machine = ["security.", "trusted."]
        .iter()
        .any(|kind| name.starts_with(kind));

    !is_of_the_machine && !matches!(errno, Errno::NOTSUP | Errno::NODATA)
}

pub(crate) fn held_as(file: &File, name: &str) -> rustix::io::Result<Vec<u8>> {
    let mut held = vec![0; fgetxattr_query(file, name)?];

    let length = fgetxattr(file, name, &mut held)?;

    held.truncate(length);
    Ok(held)
}

pub(crate) fn names_of_attributes(file: &File, keeps: Keeps) -> Vec<String> {
    const OF_THE_PERSON: &str = "user.";

    let mut held = match flistxattr_query(file) {
        Ok(length) => vec![0_u8; length],
        Err(_) => return Vec::new(),
    };

    match flistxattr(file, &mut held) {
        Ok(length) => held[..length]
            .split(|byte| *byte == 0)
            .filter_map(|name| std::str::from_utf8(name).ok())
            .filter(|name| !name.is_empty())
            .filter(|name| keeps.everything || name.starts_with(OF_THE_PERSON))
            .map(str::to_owned)
            .collect(),
        Err(_) => Vec::new(),
    }
}

pub fn checked_name(name: &OsStr) -> Result<()> {
    let bytes = name.as_bytes();

    if bytes.is_empty()
        || bytes.contains(&b'/')
        || bytes.contains(&0)
        || matches!(bytes, b"." | b"..")
    {
        return Err(Error::NotAName {
            name: name.to_os_string(),
        });
    }

    if bytes.len() > LONGEST_NAME {
        return Err(Error::TooLong {
            name: name.to_os_string(),
        });
    }

    Ok(())
}

pub fn is_a_name(name: &OsStr) -> bool {
    checked_name(name).is_ok()
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::{OsStr, OsString},
        fs::{self, File},
        os::unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::{FileExt, MetadataExt, PermissionsExt, symlink},
        },
        path::Path,
        thread,
    };

    use rustix::fs::{SeekFrom, XattrFlags, fgetxattr, fsetxattr, seek};

    use super::{
        Copiers, Going, Keeps, another_name, brought, is_a_part_of, is_our_comm,
        moved_past_no_links, part_in, part_owner, pour_pieces,
    };
    use crate::{error::Error, held::Owner, scratch::Scratch};

    fn make_sparse(path: &Path) {
        const MIB: u64 = 1 << 20;

        let file = File::create(path).unwrap();

        file.write_all_at(&[0x5a; 4096], MIB).unwrap();
        file.write_all_at(&[0xa5; 4096], 2 * MIB).unwrap();
        file.set_len(3 * MIB).unwrap();
    }

    fn filesystem_keeps_holes(path: &Path) -> bool {
        let file = File::open(path).unwrap();
        let meta = file.metadata().unwrap();

        seek(&file, SeekFrom::Data(0)).is_ok() && meta.blocks() * 512 < meta.len()
    }

    #[test]
    fn what_is_put_in_place_goes_past_no_link_on_the_way() {
        let scratch = Scratch::new("past-no-links");
        let [real, link] = ["real", "link"].map(|name| scratch.at(name));

        fs::create_dir(&real).unwrap();
        fs::write(scratch.at("a"), "a").unwrap();
        symlink(&real, &link).unwrap();

        assert!(moved_past_no_links(&scratch.at("a"), &link.join("a")).is_err());

        moved_past_no_links(&scratch.at("a"), &real.join("a")).unwrap();

        assert_eq!(fs::read_to_string(real.join("a")).unwrap(), "a");

        fs::write(scratch.at("a"), "b").unwrap();

        assert_eq!(
            moved_past_no_links(&scratch.at("a"), &real.join("a"))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::AlreadyExists
        );
    }

    #[test]
    fn sparse_file_keeps_its_holes_and_bytes_when_poured() {
        let scratch = Scratch::new("sparse-holes");
        let from = scratch.at("from");

        make_sparse(&from);

        let keeps_holes = filesystem_keeps_holes(&from);

        if !keeps_holes {
            eprintln!("skipping sparse blocks check: scratch filesystem knows no holes");
        }

        let expected = fs::read(&from).unwrap();
        let src_blocks = fs::metadata(&from).unwrap().blocks();

        for (label, by_the_kernel) in [("kernel", true), ("hand", false)] {
            let to = scratch.at(label);
            let mut source = File::open(&from).unwrap();
            let mut into = File::create(&to).unwrap();
            let going = Going::new(|_| {});

            going.expect(expected.len() as u64);
            pour_pieces(
                (&from, &mut source),
                (&to, &mut into),
                expected.len() as u64,
                by_the_kernel,
                &going,
            )
            .unwrap();
            drop((source, into));

            assert_eq!(fs::read(&to).unwrap(), expected);
            assert_eq!(going.done(), going.whole());

            if keeps_holes {
                assert!(
                    fs::metadata(&to).unwrap().blocks() <= src_blocks,
                    "{label}: copy took {} blocks, source took {src_blocks}",
                    fs::metadata(&to).unwrap().blocks()
                );
            }
        }
    }

    #[test]
    fn empty_file_and_hole_only_file_keep_length_blocks_and_progress() {
        const TWO_MIB: u64 = 2 << 20;

        let scratch = Scratch::new("empty-and-hole-only");
        let empty = scratch.at("empty");
        let hole_only = scratch.at("hole-only");

        File::create(&empty).unwrap();
        File::create(&hole_only).unwrap().set_len(TWO_MIB).unwrap();

        let probe = scratch.at("probe");

        make_sparse(&probe);

        let keeps_holes = filesystem_keeps_holes(&probe);

        if !keeps_holes {
            eprintln!("skipping sparse blocks check: scratch filesystem knows no holes");
        }

        for (label, by_the_kernel) in [("kernel", true), ("hand", false)] {
            let empty_to = scratch.at(&format!("empty-{label}"));
            let mut source = File::open(&empty).unwrap();
            let mut into = File::create(&empty_to).unwrap();

            pour_pieces(
                (&empty, &mut source),
                (&empty_to, &mut into),
                0,
                by_the_kernel,
                &Going::new(|_| {}),
            )
            .unwrap();
            drop((source, into));

            assert_eq!(fs::metadata(&empty_to).unwrap().len(), 0);

            let hole_to = scratch.at(&format!("hole-{label}"));
            let mut source = File::open(&hole_only).unwrap();
            let mut into = File::create(&hole_to).unwrap();
            let going = Going::new(|_| {});

            going.expect(TWO_MIB);
            pour_pieces(
                (&hole_only, &mut source),
                (&hole_to, &mut into),
                TWO_MIB,
                by_the_kernel,
                &going,
            )
            .unwrap();
            drop((source, into));

            assert_eq!(fs::metadata(&hole_to).unwrap().len(), TWO_MIB);
            assert!(fs::read(&hole_to).unwrap().iter().all(|byte| *byte == 0));
            assert_eq!(going.done(), going.whole());

            if keeps_holes {
                assert!(
                    fs::metadata(&hole_to).unwrap().blocks()
                        <= fs::metadata(&hole_only).unwrap().blocks()
                );
            }
        }
    }

    #[test]
    fn zero_length_proc_file_and_changing_sizes_still_copy() {
        let scratch = Scratch::new("proc-and-size-change");
        let proc_version = Path::new("/proc/version");
        let keeps = Keeps {
            owner: Owner::WhoeverCopies,
            everything: false,
        };

        if proc_version.exists() {
            let to = scratch.at("version");
            let going = Going::new(|_| {});

            going.expect(1);
            brought(
                proc_version,
                &to,
                (false, keeps),
                (&going, None),
                &mut Vec::new(),
            )
            .unwrap();

            let copied = fs::read_to_string(&to).unwrap();

            assert!(!copied.is_empty());
            assert_eq!(copied, fs::read_to_string(proc_version).unwrap());
        }

        let smaller_than_said = Path::new("/sys/class/net/lo/mtu");

        if smaller_than_said.exists() {
            let to = scratch.at("mtu");

            brought(
                smaller_than_said,
                &to,
                (false, keeps),
                (&Going::new(|_| {}), None),
                &mut Vec::new(),
            )
            .unwrap();

            assert_eq!(fs::read(&to).unwrap(), fs::read(smaller_than_said).unwrap());
        }

        let grown = scratch.at("grown");
        let grown_to = scratch.at("grown-to");

        fs::write(&grown, b"hello world").unwrap();

        let mut source = File::open(&grown).unwrap();
        let mut into = File::create(&grown_to).unwrap();

        pour_pieces(
            (&grown, &mut source),
            (&grown_to, &mut into),
            5,
            true,
            &Going::new(|_| {}),
        )
        .unwrap();
        drop((source, into));

        assert_eq!(fs::read(&grown_to).unwrap(), b"hello world");

        let shrunk = scratch.at("shrunk");
        let shrunk_to = scratch.at("shrunk-to");

        fs::write(&shrunk, b"tiny").unwrap();

        let mut source = File::open(&shrunk).unwrap();
        let mut into = File::create(&shrunk_to).unwrap();

        pour_pieces(
            (&shrunk, &mut source),
            (&shrunk_to, &mut into),
            1 << 20,
            true,
            &Going::new(|_| {}),
        )
        .unwrap();
        drop((source, into));

        assert_eq!(fs::read(&shrunk_to).unwrap(), b"tiny");
    }

    #[test]
    fn a_folder_copied_by_several_at_once_arrives_as_it_was() {
        const FOLDERS: usize = 6;
        const FILES: usize = 40;

        let scratch = Scratch::new("several");
        let (from, to) = (scratch.at("from"), scratch.at("to"));

        for folder in 0..FOLDERS {
            let folder = from.join(format!("{folder}/deeper"));

            fs::create_dir_all(&folder).unwrap();

            for file in 0..FILES {
                fs::write(folder.join(file.to_string()), file.to_string().repeat(file)).unwrap();
            }
        }

        make_sparse(&from.join("0/holes"));
        symlink("nowhere", from.join("1/link")).unwrap();
        fs::set_permissions(from.join("2/deeper/3"), fs::Permissions::from_mode(0o751)).unwrap();
        fs::write(from.join("3/secret"), "secret").unwrap();
        fs::set_permissions(from.join("3/secret"), fs::Permissions::from_mode(0o0)).unwrap();
        fs::set_permissions(from.join("4/deeper"), fs::Permissions::from_mode(0o500)).unwrap();

        let keeps = Keeps {
            owner: Owner::WhoeverCopies,
            everything: false,
        };
        let going = Going::new(|_| {});
        let mut failed = Vec::new();

        thread::scope(|scope| {
            let copiers = Copiers::begin(scope, 4, &going);

            brought(
                &from,
                &to,
                (false, keeps),
                (&going, Some(&copiers)),
                &mut failed,
            )
            .unwrap();
        });

        let may_read_all = File::open(from.join("3/secret")).is_ok();

        assert_eq!(failed.len(), usize::from(!may_read_all), "{failed:?}");
        assert_eq!(to.join("3/secret").exists(), may_read_all);

        for folder in 0..FOLDERS {
            for file in 0..FILES {
                let name = format!("{folder}/deeper/{file}");

                assert_eq!(
                    fs::read(to.join(&name)).unwrap(),
                    fs::read(from.join(&name)).unwrap()
                );
            }
        }

        for name in [".", "0", "0/holes", "4/deeper", "2/deeper/3", "5/deeper"] {
            let [was, is] = [&from, &to].map(|root| fs::metadata(root.join(name)).unwrap());

            assert_eq!(is.modified().unwrap(), was.modified().unwrap(), "{name}");
            assert_eq!(is.permissions(), was.permissions(), "{name}");
        }

        assert_eq!(
            fs::read(to.join("0/holes")).unwrap(),
            fs::read(from.join("0/holes")).unwrap()
        );
        assert_eq!(
            fs::read_link(to.join("1/link")).unwrap(),
            Path::new("nowhere")
        );

        for root in [&from, &to] {
            fs::set_permissions(root.join("4/deeper"), fs::Permissions::from_mode(0o700)).unwrap();
        }
    }

    #[test]
    fn a_folder_that_is_stopped_while_several_copy_it_leaves_nothing() {
        let scratch = Scratch::new("several-stopped");
        let (from, into) = (scratch.at("from"), scratch.at("into"));

        fs::create_dir_all(&from).unwrap();
        fs::create_dir(&into).unwrap();

        for file in 0..200 {
            fs::write(from.join(file.to_string()), "x").unwrap();
        }

        let keeps = Keeps {
            owner: Owner::WhoeverCopies,
            everything: false,
        };
        let going = Going::new(|_| {});

        thread::scope(|scope| {
            let copiers = Copiers::begin(scope, 4, &going);

            going.stop();

            assert!(matches!(
                brought(
                    &from,
                    &into.join("from"),
                    (false, keeps),
                    (&going, Some(&copiers)),
                    &mut Vec::new(),
                ),
                Err(Error::Stopped)
            ));
        });

        assert_eq!(fs::read_dir(into).unwrap().count(), 0);
    }

    #[test]
    fn non_utf8_names_keep_their_bytes_when_doubled() {
        let scratch = Scratch::new("non-utf8-doubled");
        let name = OsString::from_vec(vec![b'a', 0xff, b'.', b't', b'a', b'r', b'.', b'g', b'z']);

        fs::write(scratch.at(".").join(&name), "x").unwrap();

        let doubled = another_name(&scratch.at("."), &name);

        assert_eq!(doubled.file_name().unwrap().as_bytes(), b"a\xff (2).tar.gz");
    }

    #[test]
    fn longest_names_shorten_the_stem_without_splitting_utf8_or_losing_the_ending() {
        let scratch = Scratch::new("long-doubled");

        let ascii = OsString::from(format!("{}.tar.gz", "a".repeat(248)));
        let two_byte = OsString::from(format!("{}a.txt", "é".repeat(125)));
        let three_byte = OsString::from(format!("{}ab.txt", "漢".repeat(83)));
        let long_ending = OsString::from(format!("1.{}", "b".repeat(253)));

        for (name, ending) in [
            (&ascii, ".tar.gz"),
            (&two_byte, ".txt"),
            (&three_byte, ".txt"),
            (&long_ending, ""),
        ] {
            assert_eq!(name.as_bytes().len(), 255);

            let path = scratch.at(".").join(name);

            fs::write(&path, "x").unwrap();

            let doubled = another_name(&scratch.at("."), name);
            let doubled_name = doubled.file_name().unwrap();
            let text = doubled_name.to_str().expect("valid UTF-8");

            assert!(doubled_name.as_bytes().len() <= 255);
            assert!(text.ends_with(&format!(" (2){ending}")), "{text}");

            fs::write(&doubled, "y").unwrap();
        }
    }

    #[test]
    fn what_goes_to_another_drive_takes_the_rights_of_single_people_along() {
        const NAME: &str = "system.posix_acl_access";
        const SOMEONE_READS: [u8; 44] = [
            2, 0, 0, 0, 1, 0, 6, 0, 255, 255, 255, 255, 2, 0, 4, 0, 1, 0, 0, 0, 4, 0, 4, 0, 255,
            255, 255, 255, 16, 0, 4, 0, 255, 255, 255, 255, 32, 0, 0, 0, 255, 255, 255, 255,
        ];

        let scratch = Scratch::new("rights");
        let (from, to) = (scratch.at("from"), scratch.at("to"));

        fs::write(&from, "a").unwrap();

        let file = File::open(&from).unwrap();

        if fsetxattr(&file, NAME, &SOMEONE_READS, XattrFlags::empty()).is_err() {
            return;
        }

        let keeps = Keeps {
            owner: Owner::WhoeverCopies,
            everything: true,
        };

        brought(
            &from,
            &to,
            (false, keeps),
            (&Going::new(|_| {}), None),
            &mut Vec::new(),
        )
        .unwrap();

        let mut held = [0; 44];

        assert_eq!(
            fgetxattr(File::open(to).unwrap(), NAME, &mut held),
            Ok(SOMEONE_READS.len())
        );
        assert_eq!(held, SOMEONE_READS);
    }

    #[test]
    fn only_living_parts_of_our_processes_count_as_parts() {
        assert_eq!(part_owner(OsStr::new(".vde-part-42-0")), Some(42));
        assert_eq!(part_owner(OsStr::new(".vde-part-0-0")), None);
        assert_eq!(part_owner(OsStr::new(".vde-part-42-")), None);
        assert_eq!(part_owner(OsStr::new(".vde-part-42-x")), None);
        assert_eq!(part_owner(OsStr::new(".vde-part-x-0")), None);
        assert_eq!(part_owner(OsStr::new("plain.txt")), None);

        assert!(is_our_comm("vde-files\n"));
        assert!(is_our_comm("vde-helper\n"));
        assert!(!is_our_comm("vde_work-test\n"));
        assert!(!is_our_comm("bash\n"));

        assert!(is_a_part_of(OsStr::new(".vde-part-42-0"), |pid| pid == 42));
        assert!(!is_a_part_of(OsStr::new(".vde-part-42-0"), |pid| pid == 99));
        assert!(!is_a_part_of(OsStr::new(".vde-part-not-a-pid"), |_| true));
    }

    #[test]
    fn part_names_skip_leftovers_already_in_the_folder() {
        let scratch = Scratch::new("part-skip");
        let first = part_in(&scratch.at("."));

        fs::write(&first, "leftover").unwrap();

        let second = part_in(&scratch.at("."));

        assert_ne!(first, second);
        assert!(first.exists());
    }
}

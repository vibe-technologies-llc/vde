use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    hash::{BuildHasher, RandomState},
    io::{self, Read},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
};

use rustix::fs::{Gid, OFlags, Uid};
use serde::{Deserialize, Serialize};
use vde_core::Secret;

use crate::{
    apart::{Heard, Job, Outlet, Teller, Told},
    error::{Error, Result},
    kind::Kind,
    names::{Splits, name_without_ending, placed},
    plain::{Plain, Stored},
    seven,
    streams::squeezed,
    tar::{Sparse, TarEntry, TarReader, TarSort, is_unsupported_sparse, validate_sparse},
    tree::{Limits, PIECE, Tree, Unpacked, Why, discard},
    watching::{Followed, Unwatched, Watching},
    whole::Whole,
    zipped,
};

const RUNS: u32 = 0o111;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub person: u32,
    pub group: u32,
}

#[derive(Clone, Copy)]
pub struct Reading<'a> {
    pub owner: Option<Owner>,
    pub password: Option<&'a Secret>,
    pub limits: Limits,
    pub watching: &'a dyn Watching,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Sort {
    File,
    Folder,
    Link,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: PathBuf,
    pub size: u64,
    pub packed_size: Option<u64>,
    pub changed: Option<i64>,
    pub sort: Sort,
    pub runs: bool,
    pub is_locked: bool,
}

struct PouredImage<'a> {
    heard: Heard<'a>,
    has_ended: bool,
}

#[derive(Default)]
struct SizesInATar {
    hashes: RandomState,
    held: HashMap<u64, u64>,
}

pub(crate) struct SparseReader<'a, R> {
    inner: &'a mut R,
    sparse: Sparse,
    extent_at: usize,
    offset: u64,
    extent_done: u64,
}

impl Owner {
    pub(crate) fn ids(self) -> (Option<Uid>, Option<Gid>) {
        (
            Some(Uid::from_raw(self.person)),
            Some(Gid::from_raw(self.group)),
        )
    }
}

impl SizesInATar {
    fn of(&mut self, entry: &TarEntry) -> u64 {
        let key = |name: &[u8]| {
            let place = placed(name, Splits::AtSlashes).ok().flatten()?;

            Some(self.hashes.hash_one(place))
        };
        let Some(place) = key(&entry.name) else {
            return entry.size;
        };

        match entry.sort {
            TarSort::File => {
                self.held.insert(place, entry.size);
                entry.size
            }

            TarSort::HardLink => {
                let taken = key(&entry.link)
                    .filter(|target| *target != place)
                    .and_then(|target| self.held.get(&target).copied());

                let before = match taken {
                    Some(size) => self.held.insert(place, size),
                    None => self.held.get(&place).copied(),
                };

                before.map_or(entry.size, |before| taken.unwrap_or(before))
            }

            TarSort::Folder | TarSort::Link | TarSort::Device => entry.size,
        }
    }
}

impl Default for Reading<'_> {
    fn default() -> Self {
        Self {
            owner: None,
            password: None,
            limits: Limits::default(),
            watching: &Unwatched,
        }
    }
}

impl<'a, R> SparseReader<'a, R> {
    pub(crate) fn new(inner: &'a mut R, sparse: Sparse) -> Self {
        Self {
            inner,
            sparse,
            extent_at: 0,
            offset: 0,
            extent_done: 0,
        }
    }
}

impl<R: Read> Read for SparseReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() || self.offset >= self.sparse.real_size {
            return Ok(0);
        }

        while let Some(extent) = self.sparse.extents.get(self.extent_at) {
            if self.offset < extent.offset {
                let hole = extent.offset - self.offset;
                let count = usize::try_from(hole)
                    .unwrap_or(usize::MAX)
                    .min(buffer.len());

                buffer[..count].fill(0);
                self.offset += count as u64;
                return Ok(count);
            }

            let left = extent.length - self.extent_done;

            if left == 0 {
                self.extent_at += 1;
                self.extent_done = 0;
                continue;
            }

            let wanted = usize::try_from(left)
                .unwrap_or(usize::MAX)
                .min(buffer.len());
            let read = self.inner.read(&mut buffer[..wanted])?;

            if read == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }

            self.offset += read as u64;
            self.extent_done += read as u64;
            return Ok(read);
        }

        let tail = self.sparse.real_size - self.offset;
        let count = usize::try_from(tail)
            .unwrap_or(usize::MAX)
            .min(buffer.len());

        buffer[..count].fill(0);
        self.offset += count as u64;
        Ok(count)
    }
}

impl Read for PouredImage<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.has_ended || buffer.is_empty() {
            return Ok(0);
        }

        let read = self.heard.reads(buffer).map_err(io::Error::other)?;

        if read == 0 {
            match self.heard.next().map_err(io::Error::other)? {
                Told::Done(_) => self.has_ended = true,
                _ => return Err(io::Error::other(self.heard.garbled())),
            }
        }

        Ok(read)
    }
}

pub fn list(path: &Path, reading: &Reading) -> Result<Vec<Listed>> {
    let mut all = Vec::new();

    list_each(path, reading, &mut |entry| {
        all.push(entry);
        true
    })?;
    Ok(all)
}

pub fn list_each(
    path: &Path,
    reading: &Reading,
    each: &mut dyn FnMut(Listed) -> bool,
) -> Result<()> {
    list_each_of(Whole::at(path)?, path, reading, each)
}

pub fn list_each_in(
    file: File,
    path: &Path,
    reading: &Reading,
    each: &mut dyn FnMut(Listed) -> bool,
) -> Result<()> {
    list_each_of(alone(file, path)?, path, reading, each)
}

pub(crate) fn list_each_of(
    file: Whole,
    path: &Path,
    reading: &Reading,
    each: &mut dyn FnMut(Listed) -> bool,
) -> Result<()> {
    let (file, kind) = told_of(file, path)?;
    let splits = match kind {
        Kind::Zip | Kind::SevenZip => Splits::AtBothSlashes,
        _ => Splits::AtSlashes,
    };
    let mut named = 0_u64;
    let mut refused = None;

    let each = &mut |mut entry: Listed| {
        let raw = entry.name.as_os_str().as_bytes();

        named = named.saturating_add(raw.len() as u64);

        if named > reading.limits.longest_names {
            refused = Some(Error::TooMany {
                path: path.to_path_buf(),
                most: reading.limits.most_entries,
            });
            return false;
        }

        match placed(raw, splits) {
            Ok(Some(place)) => {
                entry.name = place;
                each(entry)
            }

            Ok(None) if entry.sort == Sort::Folder => true,

            Ok(None) | Err(_) => {
                refused = Some(Error::UnsafeName {
                    path: path.to_path_buf(),
                    name: String::from_utf8_lossy(raw).into_owned(),
                });
                false
            }
        }
    };

    let listed = match kind {
        Kind::Zip => zipped::list_each(path, file, reading, each),
        Kind::SevenZip => seven::list_each(path, file, reading, each),

        Kind::Tar | Kind::TarGzip | Kind::TarXz | Kind::TarZstd | Kind::TarBzip2 => {
            listed_tar(path, file, kind, reading, each)
        }

        Kind::Gzip | Kind::Xz | Kind::Zstd | Kind::Bzip2 => {
            listed_alone(path, file, kind, reading, each)
        }

        Kind::Rar => Err(Error::Rar {
            path: path.to_path_buf(),
        }),
    };

    listed
        .and_then(|()| refused.map_or(Ok(()), Err))
        .map_err(|error| unless_stopped(error, reading.watching))
}

pub fn unpack(path: &Path, into: &Path, reading: &Reading) -> Result<Unpacked> {
    unpack_matching(path, into, reading, None)
}

pub fn unpack_chosen(
    path: &Path,
    into: &Path,
    reading: &Reading,
    chosen: &[PathBuf],
) -> Result<Unpacked> {
    unpack_matching(path, into, reading, Some(chosen))
}

pub fn read_entries(
    path: &Path,
    wanted: &dyn Fn(&Path) -> bool,
    reading: &Reading,
    most_per_file: u64,
    most_total: u64,
) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    read_entries_of(
        Whole::at(path)?,
        path,
        wanted,
        reading,
        most_per_file,
        most_total,
    )
}

pub fn read_entries_in(
    file: File,
    path: &Path,
    wanted: &dyn Fn(&Path) -> bool,
    reading: &Reading,
    most_per_file: u64,
    most_total: u64,
) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    read_entries_of(
        alone(file, path)?,
        path,
        wanted,
        reading,
        most_per_file,
        most_total,
    )
}

pub(crate) fn read_entries_of(
    file: Whole,
    path: &Path,
    wanted: &dyn Fn(&Path) -> bool,
    reading: &Reading,
    most_per_file: u64,
    most_total: u64,
) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    let (file, kind) = told_of(file, path)?;

    let read = match kind {
        Kind::Zip => zipped::read_entries(path, file, wanted, reading, most_per_file, most_total),

        Kind::SevenZip => {
            seven::read_entries(path, file, wanted, reading, most_per_file, most_total)
        }

        Kind::Tar | Kind::TarGzip | Kind::TarXz | Kind::TarZstd | Kind::TarBzip2 => {
            read_tar_entries(path, file, kind, wanted, reading, most_per_file, most_total)
        }

        Kind::Gzip | Kind::Xz | Kind::Zstd | Kind::Bzip2 => {
            read_alone_entry(path, file, kind, wanted, reading, most_per_file, most_total)
        }

        Kind::Rar => Err(Error::Rar {
            path: path.to_path_buf(),
        }),
    };

    read.map_err(|error| unless_stopped(error, reading.watching))
}

pub fn test(path: &Path, reading: &Reading) -> Result<u64> {
    let file = Whole::at(path)?;

    let checked = Heard::asking(
        path,
        (&file, None),
        (reading.password, reading.limits),
        reading.watching,
        Job::Test,
    )
    .and_then(|mut heard| match heard.next()? {
        Told::Done(files) => Ok(files),
        _ => Err(heard.garbled()),
    });

    checked.map_err(|error| unless_stopped(error, reading.watching))
}

pub fn poured_from<'a>(path: &Path, watching: &'a dyn Watching) -> Result<Box<dyn Read + 'a>> {
    let file = Whole::at(path)?;
    let mut heard = Heard::asking(
        path,
        (&file, None),
        (None, Limits::default()),
        watching,
        Job::Pour,
    )?;

    match heard.next()? {
        Told::Begins => Ok(Box::new(PouredImage {
            heard,
            has_ended: false,
        })),
        _ => Err(heard.garbled()),
    }
}

pub(crate) fn tested(file: Whole, path: &Path, reading: &Reading) -> Result<u64> {
    let (file, kind) = told_of(file, path)?;

    match kind {
        Kind::Zip => zipped::test(path, file, reading),
        Kind::SevenZip => seven::test(path, file, reading),

        Kind::Tar | Kind::TarGzip | Kind::TarXz | Kind::TarZstd | Kind::TarBzip2 => {
            test_tar(path, file, kind, reading)
        }

        Kind::Gzip | Kind::Xz | Kind::Zstd | Kind::Bzip2 => test_alone(path, file, kind, reading),

        Kind::Rar => Err(Error::Rar {
            path: path.to_path_buf(),
        }),
    }
}

pub(crate) fn pours_out(
    mut file: Whole,
    path: &Path,
    watching: &dyn Watching,
    outlet: &Outlet,
) -> Result<()> {
    let kind = Kind::of_the_file(&mut file).map_err(|source| Error::read(path, source))?;
    let followed = Followed::counting(file, watching);

    let squeeze = match kind {
        None => None,
        Some(kind @ (Kind::Gzip | Kind::Xz | Kind::Zstd | Kind::Bzip2)) => kind.squeeze(),
        Some(_) => return Err(Error::holds_files(path)),
    };

    let mut image: Box<dyn Read + '_> = match squeeze {
        Some(squeeze) => {
            squeezed(squeeze, followed).map_err(|source| Error::damaged(path, source))?
        }

        None => Box::new(followed),
    };

    outlet.say(&Told::Begins);

    let mut piece = vec![0; PIECE];

    loop {
        match image.read(&mut piece) {
            Ok(0) => break,
            Ok(read) => outlet.piece(&piece[..read])?,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(Error::damaged(path, error)),
        }
    }

    outlet.say(&Told::Ends);
    Ok(())
}

pub(crate) fn tells_the_entries(
    file: Whole,
    path: &Path,
    reading: &Reading,
    chosen: Option<&[OsString]>,
    outlet: &Outlet,
) -> Result<()> {
    let (file, kind) = told_of(file, path)?;
    let mut teller = Teller::new(outlet);
    let is_chosen = |place: &Path| {
        chosen.is_some_and(|chosen| chosen.iter().any(|wanted| place.starts_with(wanted)))
    };
    let wanted: Option<&dyn Fn(&Path) -> bool> = chosen.map(|_| &is_chosen as _);

    match kind {
        Kind::Zip => zipped::unpack(&mut teller, path, file, reading, wanted),
        Kind::SevenZip => seven::unpack(&mut teller, path, file, reading, wanted),

        Kind::Tar | Kind::TarGzip | Kind::TarXz | Kind::TarZstd | Kind::TarBzip2 => {
            unpack_tar(&mut teller, path, file, kind, reading, wanted)
        }

        Kind::Gzip | Kind::Xz | Kind::Zstd | Kind::Bzip2 => {
            unpack_alone(&mut teller, path, file, kind, reading, wanted)
        }

        Kind::Rar => Err(Error::Rar {
            path: path.to_path_buf(),
        }),
    }
}

pub fn opened(path: &Path) -> Result<File> {
    let failed = |source| Error::read(path, source);
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::NONBLOCK.bits().cast_signed())
        .open(path)
        .map_err(failed)?;

    if !file.metadata().map_err(failed)?.is_file() {
        return Err(Error::not_an_archive(path));
    }

    Ok(file)
}

fn alone(file: File, path: &Path) -> Result<Whole> {
    Whole::of(vec![file]).map_err(|source| Error::read(path, source))
}

pub(crate) fn told_of(mut file: Whole, path: &Path) -> Result<(Whole, Kind)> {
    let kind = Kind::of_the_file(&mut file)
        .map_err(|source| Error::read(path, source))?
        .ok_or_else(|| Error::not_an_archive(path))?;

    Ok((file, kind))
}

pub(crate) fn unsqueezed<'a>(
    path: &Path,
    file: Whole,
    kind: Kind,
    watching: &'a dyn Watching,
) -> Result<Box<dyn Read + 'a>> {
    let whole = file.length();
    let followed = Followed::counting(file, watching);

    watching.expect(whole);

    match kind.squeeze() {
        Some(squeeze) => squeezed(squeeze, followed).map_err(|source| Error::damaged(path, source)),
        None => Ok(Box::new(io::BufReader::with_capacity(PIECE, followed))),
    }
}

fn unpack_matching(
    path: &Path,
    into: &Path,
    reading: &Reading,
    chosen: Option<&[PathBuf]>,
) -> Result<Unpacked> {
    let file = Whole::at(path)?;

    let asks = || {
        let job = Job::Unpack {
            chosen: chosen.map(|chosen| {
                chosen
                    .iter()
                    .map(|place| place.as_os_str().to_os_string())
                    .collect()
            }),
        };

        Heard::asking(
            path,
            (&file, None),
            (reading.password, reading.limits),
            reading.watching,
            job,
        )
    };

    unpacked_by(asks, path, into, reading, chosen)
}

pub(crate) fn unpacked_by<'a>(
    asks: impl FnOnce() -> Result<Heard<'a>>,
    path: &Path,
    into: &Path,
    reading: &Reading<'a>,
    chosen: Option<&[PathBuf]>,
) -> Result<Unpacked> {
    fs::create_dir(into).map_err(|source| Error::written(into, source))?;

    let unpacked = Tree::new(path, into, reading).and_then(|mut tree| {
        made_as_told(&mut tree, &mut asks()?, chosen)?;
        tree.finish()
    });

    if unpacked.is_err() {
        discard(into);
    }

    unpacked.map_err(|error| unless_stopped(error, reading.watching))
}

fn made_as_told(tree: &mut Tree, heard: &mut Heard, chosen: Option<&[PathBuf]>) -> Result<()> {
    loop {
        tree.goes_on()?;

        let told = heard.next()?;
        let asked_for = |heard: &Heard, raw: &[u8]| {
            let place = heard.place(raw)?;

            if chosen.is_some_and(|chosen| !chosen.iter().any(|wanted| place.starts_with(wanted))) {
                return Err(heard.garbled());
            }

            Ok(place)
        };

        match told {
            Told::Folder { place, changed } => {
                tree.folder(&asked_for(heard, &place)?, changed)?;
            }

            Told::File {
                place,
                changed,
                runs,
            } => {
                let place = asked_for(heard, &place)?;

                tree.file(&place, changed, runs, heard)?;
            }

            Told::Sparse {
                place,
                changed,
                runs,
                sparse,
            } => {
                let place = asked_for(heard, &place)?;
                let stored = sparse
                    .extents
                    .iter()
                    .try_fold(0_u64, |stored, extent| stored.checked_add(extent.length))
                    .ok_or_else(|| heard.garbled())?;
                let sparse = validate_sparse(sparse.real_size, stored, sparse.extents)
                    .map_err(|_| heard.garbled())?;

                tree.sparse_file(&place, changed, runs, &sparse, heard)?;
            }

            Told::Link {
                place,
                target,
                changed,
            } => {
                tree.link(asked_for(heard, &place)?, target, changed)?;
            }

            Told::HardLink { place, target } => {
                let place = asked_for(heard, &place)?;
                let target = target.map(|target| heard.place(&target)).transpose()?;

                tree.hard_link(&place, target.as_deref())?;
            }

            Told::LeftOut { place, why } => {
                tree.leave_out(&asked_for(heard, &place)?, why)?;
            }

            Told::Done(_) => return Ok(()),
            _ => return Err(heard.garbled()),
        }
    }
}

fn unless_stopped(error: Error, watching: &dyn Watching) -> Error {
    if watching.is_stopped() {
        Error::Stopped
    } else {
        error
    }
}

fn tar_fault(path: &Path, source: io::Error) -> Error {
    if is_unsupported_sparse(&source) {
        return Error::Sparse {
            path: path.to_path_buf(),
            name: String::new(),
        };
    }

    Error::damaged(path, source)
}

fn unpack_tar(
    tree: &mut Teller,
    path: &Path,
    file: Whole,
    kind: Kind,
    reading: &Reading,
    wanted: Option<&dyn Fn(&Path) -> bool>,
) -> Result<()> {
    if kind == Kind::Tar {
        return tells_a_tar(tree, path, Plain::over(file, reading.watching), wanted);
    }

    tells_a_tar(
        tree,
        path,
        unsqueezed(path, file, kind, reading.watching)?,
        wanted,
    )
}

fn tells_a_tar(
    tree: &mut Teller,
    path: &Path,
    source: impl Stored,
    wanted: Option<&dyn Fn(&Path) -> bool>,
) -> Result<()> {
    let damaged = |source| tar_fault(path, source);
    let mut tar = TarReader::new(source);

    while let Some(entry) = tar.next_entry().map_err(damaged)? {
        let unsafe_name = || Error::UnsafeName {
            path: path.to_path_buf(),
            name: String::from_utf8_lossy(&entry.name).into_owned(),
        };
        let Some(place) = placed(&entry.name, Splits::AtSlashes).map_err(|_| unsafe_name())? else {
            if entry.sort == TarSort::Folder {
                continue;
            }

            return Err(unsafe_name());
        };

        if wanted.is_some_and(|pred| !pred(&place)) {
            continue;
        }

        let changed = Some(entry.changed);

        match entry.sort {
            TarSort::Folder => tree.folder(&place, changed)?,

            TarSort::File => {
                let runs = entry.mode & RUNS != 0;

                if let Some(within) = tar.lends().map_err(damaged)? {
                    tree.stored_file(&place, changed, runs, entry.sparse, within)?;
                } else if let Some(sparse) = entry.sparse {
                    tree.sparse_file(&place, changed, runs, &sparse, &mut tar, &damaged)?;
                } else {
                    tree.file(&place, changed, runs, &mut tar, &damaged)?;
                }
            }

            TarSort::Link => tree.link(place, entry.link, changed)?,

            TarSort::HardLink => {
                let target = placed(&entry.link, Splits::AtSlashes).ok().flatten();

                tree.hard_link(&place, target.as_deref())?;
            }

            TarSort::Device => tree.leave_out(&place, Why::Device)?,
        }
    }

    tar.drain().map_err(damaged)
}

fn unpack_alone(
    tree: &mut Teller,
    path: &Path,
    file: Whole,
    kind: Kind,
    reading: &Reading,
    wanted: Option<&dyn Fn(&Path) -> bool>,
) -> Result<()> {
    let changed = file.changed();
    let name = name_without_ending(path.file_name().unwrap_or_default());
    let place = Path::new(&name);

    if wanted.is_some_and(|pred| !pred(place)) {
        return Ok(());
    }

    let mut source = unsqueezed(path, file, kind, reading.watching)?;

    tree.file(place, changed, false, &mut source, &|source| {
        Error::damaged(path, source)
    })
}

fn listed_tar(
    path: &Path,
    file: Whole,
    kind: Kind,
    reading: &Reading,
    each: &mut dyn FnMut(Listed) -> bool,
) -> Result<()> {
    let damaged = |source| tar_fault(path, source);
    let mut tar = TarReader::new(unsqueezed(path, file, kind, reading.watching)?);
    let mut seen = 0_u64;
    let mut sizes = SizesInATar::default();

    while let Some(entry) = tar.next_entry().map_err(damaged)? {
        if seen >= reading.limits.most_entries {
            return Err(Error::TooMany {
                path: path.to_path_buf(),
                most: reading.limits.most_entries,
            });
        }

        seen += 1;

        let keep_going = each(Listed {
            name: PathBuf::from(OsStr::from_bytes(&entry.name)),
            size: sizes.of(&entry),
            packed_size: (kind == Kind::Tar).then_some(entry.stored_size),
            changed: Some(entry.changed),
            sort: match entry.sort {
                TarSort::File | TarSort::HardLink => Sort::File,
                TarSort::Folder => Sort::Folder,
                TarSort::Link => Sort::Link,
                TarSort::Device => Sort::Other,
            },
            runs: entry.mode & RUNS != 0,
            is_locked: false,
        });

        if !keep_going {
            return Ok(());
        }
    }

    tar.drain().map_err(damaged)
}

fn listed_alone(
    path: &Path,
    file: Whole,
    kind: Kind,
    reading: &Reading,
    each: &mut dyn FnMut(Listed) -> bool,
) -> Result<()> {
    const HONEST_GROWTH: u64 = 32;

    let changed = file.changed();
    let packed_size = file.length();
    let name = name_without_ending(path.file_name().unwrap_or_default());
    let most = packed_size
        .saturating_mul(HONEST_GROWTH)
        .max(reading.limits.most_measured);
    let mut source = unsqueezed(path, file, kind, reading.watching)?.take(most);
    let size =
        io::copy(&mut source, &mut io::sink()).map_err(|source| Error::damaged(path, source))?;

    let _ = each(Listed {
        name: PathBuf::from(name),
        size,
        packed_size: Some(packed_size),
        changed,
        sort: Sort::File,
        runs: false,
        is_locked: false,
    });
    Ok(())
}

fn read_tar_entries(
    path: &Path,
    file: Whole,
    kind: Kind,
    wanted: &dyn Fn(&Path) -> bool,
    reading: &Reading,
    most_per_file: u64,
    most_total: u64,
) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    let damaged = |source| tar_fault(path, source);
    let mut tar = TarReader::new(unsqueezed(path, file, kind, reading.watching)?);
    let mut left_total = most_total;
    let mut found = Vec::new();
    let mut seen = 0_u64;

    while let Some(entry) = tar.next_entry().map_err(damaged)? {
        if reading.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        if seen >= reading.limits.most_entries {
            return Err(Error::TooMany {
                path: path.to_path_buf(),
                most: reading.limits.most_entries,
            });
        }

        seen += 1;

        if entry.sort != TarSort::File {
            continue;
        }

        let Ok(Some(place)) = placed(&entry.name, Splits::AtSlashes) else {
            continue;
        };

        if !wanted(&place) {
            continue;
        }

        let cap = most_per_file.min(left_total);

        if cap == 0 {
            break;
        }

        let mut bytes = Vec::new();

        if let Some(sparse) = entry.sparse {
            SparseReader::new(&mut tar, sparse)
                .take(cap)
                .read_to_end(&mut bytes)
                .map_err(damaged)?;
        } else {
            (&mut tar)
                .take(cap)
                .read_to_end(&mut bytes)
                .map_err(damaged)?;
        }

        left_total = left_total.saturating_sub(bytes.len() as u64);
        found.push((place, bytes));

        if left_total == 0 {
            break;
        }
    }

    Ok(found)
}

fn read_alone_entry(
    path: &Path,
    file: Whole,
    kind: Kind,
    wanted: &dyn Fn(&Path) -> bool,
    reading: &Reading,
    most_per_file: u64,
    most_total: u64,
) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    let name = PathBuf::from(name_without_ending(path.file_name().unwrap_or_default()));

    if !wanted(&name) {
        return Ok(Vec::new());
    }

    let cap = most_per_file.min(most_total);
    let source = unsqueezed(path, file, kind, reading.watching)?;
    let mut bytes = Vec::new();

    source
        .take(cap)
        .read_to_end(&mut bytes)
        .map_err(|source| Error::damaged(path, source))?;

    Ok(vec![(name, bytes)])
}

fn test_tar(path: &Path, file: Whole, kind: Kind, reading: &Reading) -> Result<u64> {
    let damaged = |source| tar_fault(path, source);
    let mut tar = TarReader::new(unsqueezed(path, file, kind, reading.watching)?);
    let mut entries = 0_u64;
    let mut files = 0_u64;
    let mut scratch = vec![0; PIECE];

    while let Some(entry) = tar.next_entry().map_err(damaged)? {
        if reading.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        if entries >= reading.limits.most_entries {
            return Err(Error::TooMany {
                path: path.to_path_buf(),
                most: reading.limits.most_entries,
            });
        }

        entries += 1;

        let unsafe_name = || Error::UnsafeName {
            path: path.to_path_buf(),
            name: String::from_utf8_lossy(&entry.name).into_owned(),
        };
        let place = placed(&entry.name, Splits::AtSlashes).map_err(|_| unsafe_name())?;

        if place.is_none() && entry.sort != TarSort::Folder {
            return Err(unsafe_name());
        }

        if entry.sort == TarSort::File {
            loop {
                if reading.watching.is_stopped() {
                    return Err(Error::Stopped);
                }

                let read = tar.read(&mut scratch).map_err(damaged)?;

                if read == 0 {
                    break;
                }
            }

            files += 1;
        }
    }

    tar.drain().map_err(damaged)?;
    Ok(files)
}

fn test_alone(path: &Path, file: Whole, kind: Kind, reading: &Reading) -> Result<u64> {
    let mut source = unsqueezed(path, file, kind, reading.watching)?;
    let mut scratch = vec![0; PIECE];

    loop {
        if reading.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let read = source
            .read(&mut scratch)
            .map_err(|source| Error::damaged(path, source))?;

        if read == 0 {
            break;
        }
    }

    Ok(1)
}

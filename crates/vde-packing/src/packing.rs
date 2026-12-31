use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Seek, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

use bzip2::{Compression as BzipLevel, write::BzEncoder};
use flate2::{Compression, write::GzEncoder};
use jiff::{Timestamp, tz::TimeZone};
use lzma_rust2::{XzOptions, XzWriter};
use rustix::{
    fs::{CWD, Gid, Mode, OFlags, ResolveFlags, fchown, openat2},
    io::Errno,
};
use serde::{Deserialize, Serialize};
use sevenz_rust2::{
    ArchiveEntry, ArchiveReader, ArchiveWriter, EntryDecision, NtTime, Password,
    encoder_options::{AesEncoderOptions, Lzma2Options},
};
use vde_core::Secret;
use zip::{
    AesMode, CompressionMethod, ZipArchive, ZipWriter, result::ZipError, write::FullFileOptions,
};

use crate::{
    error::{Error, Result},
    kind::Kind,
    names::{Splits, decoded, placed},
    tar::{TarEntry, TarReader, TarSort, TarWriter},
    tree::{LeftOut, MOST_MEMORY, PIECE, Why},
    unpacking::{Owner, Reading, told, unsqueezed},
    watching::{Followed, HeldUp, Unwatched, Watching},
    zipped::{Zipped, end_of_the_directory, prove_the_password, zip_fault},
};

const LINK_MODE: u32 = 0o120_000;
const FOLDER_MODE: u32 = 0o040_000;
const FILE_MODE: u32 = 0o100_000;
const EVERY_PERMISSION: u32 = 0o777;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Format {
    Zip,
    TarGzip,
    TarXz,
    SevenZip,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Level {
    Fast,
    #[default]
    Normal,
    Small,
}

#[derive(Clone, Copy)]
pub struct Packing<'a> {
    pub format: Format,
    pub level: Level,
    pub password: Option<&'a Secret>,
    pub owner: Option<Owner>,
    pub watching: &'a dyn Watching,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Add {
        sources: Vec<PathBuf>,
        into: PathBuf,
    },
    Remove(Vec<PathBuf>),
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    NewFolder(PathBuf),
}

#[derive(Debug)]
enum What {
    Folder,
    File,
    Link(Vec<u8>),
}

#[derive(Debug)]
struct Item {
    path: PathBuf,
    name: Vec<u8>,
    what: What,
    size: u64,
    mode: u32,
    changed: i64,
}

struct Gathered<'a> {
    items: Vec<Item>,
    left_out: Vec<LeftOut>,
    made: (u64, u64),
    watching: &'a dyn Watching,
}

struct Source<'a> {
    file: File,
    left: u64,
    fault: Option<Fault>,
    watching: &'a dyn Watching,
}

enum Fault {
    Changed,
    Read(io::Error),
}

struct Plan {
    removed: Vec<PathBuf>,
    renames: Vec<(PathBuf, PathBuf)>,
    new_folders: Vec<PathBuf>,
    additions: Vec<(Vec<PathBuf>, PathBuf)>,
}

#[derive(Default)]
struct Places(HashSet<Vec<u8>>);

struct Member {
    place: PathBuf,
    target: Option<PathBuf>,
}

#[derive(Default)]
struct HardLinks {
    files: HashMap<PathBuf, PathBuf>,
    heirs: HashMap<PathBuf, Heir>,
}

struct Heir {
    was: PathBuf,
    name: PathBuf,
}

struct EditJob<'a> {
    archive: &'a Path,
    to: &'a Path,
    plan: &'a Plan,
    reading: &'a Reading<'a>,
    level: Level,
}

impl Format {
    pub const ALL: [Self; 4] = [Self::Zip, Self::TarGzip, Self::TarXz, Self::SevenZip];

    pub const fn ending(self) -> &'static str {
        match self {
            Self::Zip => ".zip",
            Self::TarGzip => ".tar.gz",
            Self::TarXz => ".tar.xz",
            Self::SevenZip => ".7z",
        }
    }

    pub const fn supports_password(self) -> bool {
        matches!(self, Self::Zip | Self::SevenZip)
    }
}

impl Default for Packing<'_> {
    fn default() -> Self {
        Self {
            format: Format::Zip,
            level: Level::Normal,
            password: None,
            owner: None,
            watching: &Unwatched,
        }
    }
}

impl Level {
    const fn zip_level(self) -> i64 {
        match self {
            Self::Fast => 1,
            Self::Normal => 6,
            Self::Small => 9,
        }
    }

    const fn gzip(self) -> Compression {
        match self {
            Self::Fast => Compression::fast(),
            Self::Normal => Compression::new(6),
            Self::Small => Compression::best(),
        }
    }

    const fn xz_preset(self) -> u32 {
        match self {
            Self::Fast => 1,
            Self::Normal => 6,
            Self::Small => 9,
        }
    }

    const fn bzip2(self) -> BzipLevel {
        match self {
            Self::Fast => BzipLevel::fast(),
            Self::Normal => BzipLevel::new(6),
            Self::Small => BzipLevel::best(),
        }
    }

    const fn seven_level(self) -> u32 {
        match self {
            Self::Fast => 1,
            Self::Normal => 5,
            Self::Small => 9,
        }
    }
}

impl Plan {
    fn of(archive: &Path, changes: &[Change], splits: Splits) -> Result<Self> {
        let mut plan = Self {
            removed: Vec::new(),
            renames: Vec::new(),
            new_folders: Vec::new(),
            additions: Vec::new(),
        };
        let inside = |said: &Path| {
            placed(said.as_os_str().as_bytes(), splits)
                .ok()
                .flatten()
                .ok_or_else(|| Error::UnsafeName {
                    path: archive.to_path_buf(),
                    name: said.to_string_lossy().into_owned(),
                })
        };

        for change in changes {
            match change {
                Change::Remove(paths) => plan.removed.extend(paths.iter().cloned()),
                Change::Rename { from, to } => plan.renames.push((from.clone(), inside(to)?)),
                Change::NewFolder(folder) => plan.new_folders.push(inside(folder)?),

                Change::Add { sources, into } => {
                    let into = if into.as_os_str().is_empty() {
                        PathBuf::new()
                    } else {
                        inside(into)?
                    };

                    plan.additions.push((sources.clone(), into));
                }
            }
        }

        Ok(plan)
    }

    fn is_removed(&self, place: &Path) -> bool {
        self.removed
            .iter()
            .any(|removed| place == removed || place.starts_with(removed))
    }

    fn renamed(&self, place: &Path) -> Option<PathBuf> {
        let mut current = place.to_path_buf();
        let mut changed = false;

        for (from, to) in &self.renames {
            if current == *from {
                current = to.clone();
                changed = true;
            } else if let Ok(rest) = current.strip_prefix(from) {
                current = to.join(rest);
                changed = true;
            }
        }

        changed.then_some(current)
    }

    fn final_place(&self, place: &Path) -> PathBuf {
        self.renamed(place).unwrap_or_else(|| place.to_path_buf())
    }

    fn places_after<'a>(
        &self,
        archive: &Path,
        before: impl Iterator<Item = &'a Path>,
    ) -> Result<Places> {
        let mut staying = Places::default();
        let mut moved = Places::default();

        for place in before.filter(|place| !self.is_removed(place)) {
            match self.renamed(place) {
                Some(renamed) => moved.hold(&renamed),
                None => staying.hold(place),
            }
        }

        let taken = |name: &Path| Error::NameTaken {
            path: archive.to_path_buf(),
            name: name.to_path_buf(),
        };

        if let Some((_, to)) = self.renames.iter().find(|(_, to)| staying.holds(to)) {
            return Err(taken(to));
        }

        staying.0.extend(moved.0);

        if let Some(folder) = self.new_folders.iter().find(|folder| staying.holds(folder)) {
            return Err(taken(folder));
        }

        for folder in &self.new_folders {
            staying.hold(folder);
        }

        for (_, into) in &self.additions {
            staying.hold(into);
        }

        Ok(staying)
    }
}

impl Places {
    fn hold(&mut self, place: &Path) {
        for held in place.ancestors() {
            let held = held.as_os_str().as_bytes();

            if !held.is_empty() {
                self.0.insert(held.to_vec());
            }
        }
    }

    fn holds(&self, place: &Path) -> bool {
        self.0.contains(place.as_os_str().as_bytes())
    }
}

impl HardLinks {
    fn of(members: &[Member], plan: &Plan) -> Self {
        let mut links = Self::default();

        for member in members {
            let Some(target) = &member.target else {
                continue;
            };
            let file = links.files.get(target).unwrap_or(target).clone();

            if plan.is_removed(&file) && !plan.is_removed(&member.place) {
                links.heirs.entry(file.clone()).or_insert_with(|| Heir {
                    was: member.place.clone(),
                    name: plan.final_place(&member.place),
                });
            }

            links.files.insert(member.place.clone(), file);
        }

        links
    }
}

impl Gathered<'_> {
    fn take(&mut self, path: PathBuf, name: Vec<u8>) -> Result<()> {
        if self.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let read = |source| Error::read(&path, source);
        let about = fs::symlink_metadata(&path).map_err(read)?;

        if (about.dev(), about.ino()) == self.made {
            return Ok(());
        }

        let kind = about.file_type();
        let what = if kind.is_dir() {
            What::Folder
        } else if kind.is_file() {
            What::File
        } else if kind.is_symlink() {
            What::Link(
                fs::read_link(&path)
                    .map_err(read)?
                    .into_os_string()
                    .into_vec(),
            )
        } else {
            self.left_out.push(LeftOut {
                name: PathBuf::from(OsString::from_vec(name)),
                why: Why::Device,
            });
            return Ok(());
        };
        let is_folder = matches!(what, What::Folder);

        self.items.push(Item {
            size: if matches!(what, What::File) {
                about.len()
            } else {
                0
            },
            mode: about.permissions().mode() & EVERY_PERMISSION,
            changed: about.mtime(),
            what,
            name: name.clone(),
            path: path.clone(),
        });

        if is_folder {
            let mut inside = fs::read_dir(&path)
                .and_then(|entries| {
                    entries
                        .map(|entry| entry.map(|entry| entry.file_name()))
                        .collect::<io::Result<Vec<OsString>>>()
                })
                .map_err(|source| Error::read(&path, source))?;

            inside.sort();

            for child in inside {
                let name = [name.as_slice(), b"/", child.as_bytes()].concat();

                self.take(path.join(child), name)?;
            }
        }

        Ok(())
    }
}

impl<'a> Source<'a> {
    fn of(item: &Item, watching: &'a dyn Watching) -> Result<Self> {
        let failed = |source| Error::read(&item.path, source);
        let file = File::from(
            openat2(
                CWD,
                &item.path,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
                ResolveFlags::NO_SYMLINKS,
            )
            .map_err(|errno| failed(errno.into()))?,
        );

        if !file.metadata().map_err(failed)?.is_file() {
            return Err(Error::Changed {
                path: item.path.clone(),
            });
        }

        watching.at(item.path.file_name().unwrap_or_default());

        Ok(Self {
            file,
            left: item.size,
            fault: None,
            watching,
        })
    }

    fn blame(self, path: &Path, to: &Path, otherwise: io::Error) -> Error {
        match self.fault {
            Some(Fault::Changed) => Error::Changed {
                path: path.to_path_buf(),
            },
            Some(Fault::Read(source)) => Error::read(path, source),
            None => Error::written(to, otherwise),
        }
    }
}

impl Read for Source<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.watching.is_stopped() {
            return Err(io::Error::other(HeldUp));
        }

        let wanted = usize::try_from(self.left)
            .unwrap_or(usize::MAX)
            .min(buffer.len());

        if wanted == 0 {
            return Ok(0);
        }

        match self.file.read(&mut buffer[..wanted]) {
            Ok(0) => {
                self.fault = Some(Fault::Changed);
                Err(io::ErrorKind::UnexpectedEof.into())
            }

            Ok(read) => {
                self.left -= read as u64;
                self.watching.advance(read as u64);
                Ok(read)
            }

            Err(error) if error.kind() == io::ErrorKind::Interrupted => Err(error),

            Err(error) => {
                let kind = error.kind();

                self.fault = Some(Fault::Read(error));
                Err(kind.into())
            }
        }
    }
}

pub fn pack(
    sources: &[PathBuf],
    to: &Path,
    format: Format,
    owner: Option<Owner>,
    watching: &dyn Watching,
) -> Result<Vec<LeftOut>> {
    pack_with(
        sources,
        to,
        &Packing {
            format,
            level: Level::Normal,
            password: None,
            owner,
            watching,
        },
    )
}

pub fn pack_with(sources: &[PathBuf], to: &Path, packing: &Packing) -> Result<Vec<LeftOut>> {
    if packing.password.is_some() && !packing.format.supports_password() {
        return Err(Error::PasswordNotSupported {
            format: packing.format,
        });
    }

    let written = |source| Error::written(to, source);
    let made = File::create_new(to).map_err(written)?;

    let given = match packing.owner.map(Owner::ids) {
        Some((person, group)) => {
            fchown(&made, person, group).map_err(|errno| written(errno.into()))
        }

        None => Ok(()),
    };
    let packed = given.and_then(|()| packed_into(made, sources, to, packing));

    if packed.is_err() {
        let _ = fs::remove_file(to);
    }

    packed.map_err(|error| {
        if packing.watching.is_stopped() {
            Error::Stopped
        } else {
            error
        }
    })
}

pub fn edit(
    archive: &Path,
    to: &Path,
    changes: &[Change],
    reading: &Reading,
    level: Level,
) -> Result<Vec<LeftOut>> {
    let (file, kind) = told(archive)?;

    if !kind.can_edit() {
        return Err(Error::CannotEdit {
            path: archive.to_path_buf(),
        });
    }

    let splits = match kind {
        Kind::Zip | Kind::SevenZip => Splits::AtBothSlashes,
        _ => Splits::AtSlashes,
    };
    let plan = Plan::of(archive, changes, splits)?;
    let about = file
        .metadata()
        .map_err(|source| Error::read(archive, source))?;

    let written = |source| Error::written(to, source);
    let made = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)
        .map_err(written)?;

    let job = EditJob {
        archive,
        to,
        plan: &plan,
        reading,
        level,
    };
    let edited = made.try_clone().map_err(written).and_then(|kept| {
        let left_out = match kind {
            Kind::Zip => edit_zip(&job, file, made),
            Kind::SevenZip => edit_seven(&job, file, made),

            Kind::Tar | Kind::TarGzip | Kind::TarXz | Kind::TarBzip2 => {
                edit_tar(&job, file, kind, made)
            }

            _ => Err(Error::CannotEdit {
                path: archive.to_path_buf(),
            }),
        }?;

        kept_as_it_was(&kept, &about, reading.owner).map_err(written)?;
        Ok(left_out)
    });

    if edited.is_err() {
        let _ = fs::remove_file(to);
    }

    edited.map_err(|error| {
        if reading.watching.is_stopped() {
            Error::Stopped
        } else {
            error
        }
    })
}

fn kept_as_it_was(made: &File, before: &fs::Metadata, owner: Option<Owner>) -> io::Result<()> {
    match owner.map(Owner::ids) {
        Some((person, group)) => fchown(made, person, group)?,

        None => match fchown(made, None, Some(Gid::from_raw(before.gid()))) {
            Ok(()) | Err(Errno::PERM) => {}
            Err(errno) => return Err(errno.into()),
        },
    }

    made.set_permissions(fs::Permissions::from_mode(before.mode() & EVERY_PERMISSION))?;
    made.sync_all()
}

fn packed_into(
    made: File,
    sources: &[PathBuf],
    to: &Path,
    packing: &Packing,
) -> Result<Vec<LeftOut>> {
    let written = |source| Error::written(to, source);
    let about = made.metadata().map_err(written)?;
    let mut gathered = Gathered {
        items: Vec::new(),
        left_out: Vec::new(),
        made: (about.dev(), about.ino()),
        watching: packing.watching,
    };
    let mut taken = HashSet::new();

    for source in sources {
        let (path, name) = without_links_above(source)?;
        let name = free_name(&name, &mut taken);

        gathered.take(path, name)?;
    }

    packing
        .watching
        .expect(gathered.items.iter().map(|item| item.size).sum());

    let items = &gathered.items;

    match packing.format {
        Format::Zip => write_zip(items, made, to, packing)?,
        Format::SevenZip => write_seven(items, made, to, packing)?,

        Format::TarGzip => {
            let squeezed = GzEncoder::new(BufWriter::new(made), packing.level.gzip());

            write_tar(items, TarWriter::new(squeezed), to, packing.watching)?
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }

        Format::TarXz => {
            let squeezed = XzWriter::new(
                BufWriter::new(made),
                XzOptions::with_preset(packing.level.xz_preset()),
            )
            .map_err(written)?;

            write_tar(items, TarWriter::new(squeezed), to, packing.watching)?
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }
    }

    Ok(gathered.left_out)
}

fn gather_additions(
    made: &File,
    to: &Path,
    plan: &Plan,
    existing: &mut Places,
    watching: &dyn Watching,
) -> Result<(Vec<Item>, Vec<LeftOut>)> {
    let about = made
        .metadata()
        .map_err(|source| Error::written(to, source))?;
    let mut gathered = Gathered {
        items: Vec::new(),
        left_out: Vec::new(),
        made: (about.dev(), about.ino()),
        watching,
    };

    for (sources, into) in &plan.additions {
        for source in sources {
            let (path, name) = without_links_above(source)?;
            let free = free_name(into.join(name).as_os_str(), &mut existing.0);

            gathered.take(path, free)?;
        }
    }

    Ok((gathered.items, gathered.left_out))
}

fn edit_zip(job: &EditJob<'_>, mut file: File, made: File) -> Result<Vec<LeftOut>> {
    const MARKED_AS_UTF8: u16 = 1 << 11;

    let (archive, to, plan, reading) = (job.archive, job.to, job.plan, job.reading);

    let entries = end_of_the_directory(&mut file)
        .and_then(|entries| file.seek(io::SeekFrom::Start(0)).map(|_| entries))
        .map_err(|source| Error::read(archive, source))?;

    if entries.is_some_and(|entries| entries > reading.limits.most_entries) {
        return Err(Error::TooMany {
            path: archive.to_path_buf(),
            most: reading.limits.most_entries,
        });
    }

    let mut src: Zipped =
        ZipArchive::new(BufReader::new(Followed::stoppable(file, reading.watching)))
            .map_err(|source| zip_fault(archive, source))?;
    let mut members = Vec::new();
    let mut is_locked = false;

    for at in 0..src.len() {
        let entry = src
            .by_index_raw(at)
            .map_err(|source| zip_fault(archive, source))?;
        let is_marked = entry.flags().as_u16() & MARKED_AS_UTF8 != 0;

        let name = decoded(entry.name_raw(), is_marked);
        let is_folder = name.ends_with(['/', '\\']);
        let unsafe_name = || Error::UnsafeName {
            path: archive.to_path_buf(),
            name: name.clone(),
        };

        is_locked |= entry.encrypted();

        let Some(place) =
            placed(name.as_bytes(), Splits::AtBothSlashes).map_err(|_| unsafe_name())?
        else {
            if is_folder {
                continue;
            }

            return Err(unsafe_name());
        };

        members.push((at, place, is_folder));
    }

    let before = members.iter().map(|(_, place, _)| place.as_path());
    let mut existing = plan.places_after(archive, before)?;
    let keep: Vec<_> = members
        .into_iter()
        .filter(|(_, place, _)| !plan.is_removed(place))
        .map(|(at, place, is_folder)| (at, plan.renamed(&place), is_folder))
        .collect();
    let (items, left_out) = gather_additions(&made, to, plan, &mut existing, reading.watching)?;
    let password = if is_locked && !items.is_empty() {
        Some(prove_the_password(archive, &mut src, reading)?)
    } else {
        None
    };
    let comment: Box<[u8]> = src.comment().into();

    if password.is_some() {
        let mut writer = ZipWriter::new_stream(BufWriter::new(made));

        writer
            .set_raw_comment(comment)
            .map_err(|source| zip_not_written(to, source))?;
        write_zip_edits(job, &mut src, &mut writer, &keep, &items, password)?;
        writer
            .finish()
            .map_err(|source| zip_not_written(to, source))?
            .into_inner()
            .flush()
            .map_err(|source| Error::written(to, source))?;
    } else {
        let mut writer = ZipWriter::new(BufWriter::new(made));

        writer
            .set_raw_comment(comment)
            .map_err(|source| zip_not_written(to, source))?;
        write_zip_edits(job, &mut src, &mut writer, &keep, &items, None)?;
        writer
            .finish()
            .map_err(|source| zip_not_written(to, source))?
            .flush()
            .map_err(|source| Error::written(to, source))?;
    }

    Ok(left_out)
}

fn write_zip_edits<R: Read + Seek, W: Write + Seek>(
    job: &EditJob<'_>,
    src: &mut ZipArchive<R>,
    writer: &mut ZipWriter<W>,
    keep: &[(usize, Option<PathBuf>, bool)],
    items: &[Item],
    password: Option<&Secret>,
) -> Result<()> {
    let (to, plan, reading) = (job.to, job.plan, job.reading);
    let fault = |source| zip_not_written(to, source);

    for (at, renamed, is_folder) in keep {
        if reading.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let raw = src
            .by_index_raw(*at)
            .map_err(|source| zip_not_written(to, source))?;

        match renamed {
            Some(new_place) => {
                let mut new_name = new_place.to_string_lossy().into_owned();

                if *is_folder && !new_name.ends_with('/') {
                    new_name.push('/');
                }

                writer.raw_copy_file_rename(raw, new_name).map_err(fault)?;
            }

            None => writer.raw_copy_file(raw).map_err(fault)?,
        }
    }

    for folder in &plan.new_folders {
        let mut name = folder.to_string_lossy().into_owned();

        if !name.ends_with('/') {
            name.push('/');
        }

        let options = FullFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o755);

        writer.add_directory(name, options).map_err(fault)?;
    }

    write_zip_items(writer, items, to, job.level, password, reading.watching)
}

fn members_of_a_tar(job: &EditJob<'_>, kind: Kind) -> Result<Vec<Member>> {
    let (archive, reading) = (job.archive, job.reading);
    let damaged = |source| Error::damaged(archive, source);
    let (file, _) = told(archive)?;

    let mut tar = TarReader::new(unsqueezed(archive, file, kind, reading.watching)?);
    let mut members = Vec::new();

    while let Some(entry) = tar.next_entry().map_err(damaged)? {
        if members.len() as u64 >= reading.limits.most_entries {
            return Err(Error::TooMany {
                path: archive.to_path_buf(),
                most: reading.limits.most_entries,
            });
        }

        let Ok(Some(place)) = placed(&entry.name, Splits::AtSlashes) else {
            continue;
        };
        let target = (entry.sort == TarSort::HardLink)
            .then(|| placed(&entry.link, Splits::AtSlashes).ok().flatten())
            .flatten();

        members.push(Member { place, target });
    }

    Ok(members)
}

fn edit_tar(job: &EditJob<'_>, file: File, kind: Kind, made: File) -> Result<Vec<LeftOut>> {
    let (archive, to, plan, reading, level) =
        (job.archive, job.to, job.plan, job.reading, job.level);
    let written = |source| Error::written(to, source);
    let members = members_of_a_tar(job, kind)?;
    let before = members.iter().map(|member| member.place.as_path());

    let mut existing = plan.places_after(archive, before)?;
    let links = HardLinks::of(&members, plan);
    let (items, left_out) = gather_additions(&made, to, plan, &mut existing, reading.watching)?;

    let run = |writer: &mut dyn Write| -> Result<()> {
        let mut tar_out = TarWriter::new(writer);
        let damaged = |source| Error::damaged(archive, source);
        let mut tar_in = TarReader::new(unsqueezed(archive, file, kind, reading.watching)?);
        let mut piece = vec![0; PIECE];

        while let Some(entry) = tar_in.next_entry().map_err(damaged)? {
            if reading.watching.is_stopped() {
                return Err(Error::Stopped);
            }

            let unsafe_name = || Error::UnsafeName {
                path: archive.to_path_buf(),
                name: String::from_utf8_lossy(&entry.name).into_owned(),
            };
            let Some(place) = placed(&entry.name, Splits::AtSlashes).map_err(|_| unsafe_name())?
            else {
                if entry.sort == TarSort::Folder {
                    continue;
                }

                return Err(unsafe_name());
            };

            let final_place = if plan.is_removed(&place) {
                match links.heirs.get(&place) {
                    Some(heir) => heir.name.clone(),
                    None => continue,
                }
            } else {
                plan.final_place(&place)
            };
            let mut link = entry.link.clone();

            if let Some(target) = links.files.get(&place) {
                let target = if plan.is_removed(target) {
                    match links.heirs.get(target) {
                        Some(heir) if heir.was == place => continue,
                        Some(heir) => heir.name.clone(),
                        None => target.clone(),
                    }
                } else {
                    plan.final_place(target)
                };

                link = target.into_os_string().into_vec();
            }

            let mut out_name = final_place.into_os_string().into_vec();

            if entry.sort == TarSort::Folder {
                out_name.push(b'/');
            }

            let size = if entry.sort == TarSort::File {
                entry.size
            } else {
                0
            };
            let out_entry = TarEntry {
                name: out_name,
                sort: entry.sort,
                link,
                size,
                stored_size: size,
                mode: entry.mode,
                changed: entry.changed,
                sparse: None,
            };

            let stored = match &entry.sparse {
                Some(sparse) => {
                    tar_out.begin_sparse(&out_entry, sparse).map_err(written)?;
                    sparse.extents.iter().map(|extent| extent.length).sum()
                }

                None => {
                    tar_out.begin(&out_entry).map_err(written)?;
                    size
                }
            };

            if entry.sort == TarSort::File {
                copy_checked(
                    &mut tar_in,
                    &mut tar_out,
                    &mut piece,
                    archive,
                    to,
                    reading.watching,
                )?;
                tar_out.pad(stored).map_err(written)?;
            }
        }

        tar_in.drain().map_err(damaged)?;

        let now = Timestamp::now().as_second();

        for folder in &plan.new_folders {
            let mut name = folder.as_os_str().as_bytes().to_vec();

            name.push(b'/');
            tar_out
                .begin(&TarEntry {
                    name,
                    sort: TarSort::Folder,
                    link: Vec::new(),
                    size: 0,
                    stored_size: 0,
                    mode: 0o755,
                    changed: now,
                    sparse: None,
                })
                .map_err(written)?;
        }

        write_tar(&items, tar_out, to, reading.watching)?;
        Ok(())
    };

    match kind {
        Kind::Tar => {
            let mut writer = BufWriter::new(made);

            run(&mut writer)?;
            writer.flush().map_err(written)?;
        }

        Kind::TarGzip => {
            let mut writer = GzEncoder::new(BufWriter::new(made), level.gzip());

            run(&mut writer)?;
            writer
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }

        Kind::TarXz => {
            let mut writer = XzWriter::new(
                BufWriter::new(made),
                XzOptions::with_preset(level.xz_preset()),
            )
            .map_err(written)?;

            run(&mut writer)?;
            writer
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }

        Kind::TarBzip2 => {
            let mut writer = BzEncoder::new(BufWriter::new(made), level.bzip2());

            run(&mut writer)?;
            writer
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }

        _ => {
            return Err(Error::CannotEdit {
                path: archive.to_path_buf(),
            });
        }
    }

    Ok(left_out)
}

fn edit_seven(job: &EditJob<'_>, file: File, made: File) -> Result<Vec<LeftOut>> {
    let (archive, to, plan, reading, level) =
        (job.archive, job.to, job.plan, job.reading, job.level);
    let password = reading
        .password
        .map_or_else(Password::empty, |secret| Password::new(secret.reveal()));
    let memory = usize::try_from(MOST_MEMORY / 1024).unwrap_or(usize::MAX);

    let mut reader = ArchiveReader::new_with_memory_limit(
        Followed::stoppable(file, reading.watching),
        password,
        memory,
    )
    .map_err(|source| seven_read_fault(archive, reading.password.is_some(), source))?;

    let is_locked =
        (0..reader.archive().files.len()).any(|at| reader.archive().is_file_encrypted(at));

    if is_locked && reading.password.is_none() {
        return Err(Error::NeedsPassword {
            path: archive.to_path_buf(),
        });
    }

    let members: Vec<PathBuf> = reader
        .archive()
        .files
        .iter()
        .filter(|entry| !entry.is_anti_item)
        .filter_map(|entry| {
            placed(entry.name.as_bytes(), Splits::AtBothSlashes)
                .ok()
                .flatten()
        })
        .collect();
    let mut existing = plan.places_after(archive, members.iter().map(PathBuf::as_path))?;

    let (items, left_out) = gather_additions(&made, to, plan, &mut existing, reading.watching)?;
    let fault = |source| seven_not_written(to, source);
    let mut writer = ArchiveWriter::new(made).map_err(fault)?;

    configure_seven(&mut writer, level, reading.password.filter(|_| is_locked));

    let mut failed = None;

    reader
        .for_each_entries_with_decision(|entry, data| {
            if reading.watching.is_stopped() {
                failed = Some(Error::Stopped);
                return Ok(EntryDecision::Stop);
            }

            if entry.is_anti_item {
                return Ok(EntryDecision::Continue);
            }

            let unsafe_name = || Error::UnsafeName {
                path: archive.to_path_buf(),
                name: entry.name.clone(),
            };
            let place = match placed(entry.name.as_bytes(), Splits::AtBothSlashes) {
                Ok(Some(place)) => place,
                Ok(None) if entry.is_directory => return Ok(EntryDecision::Continue),

                Ok(None) | Err(_) => {
                    failed = Some(unsafe_name());
                    return Ok(EntryDecision::Stop);
                }
            };

            if plan.is_removed(&place) {
                return Ok(EntryDecision::Continue);
            }

            let mut out = entry.clone();

            if let Some(renamed) = plan.renamed(&place) {
                out.name = renamed.to_string_lossy().into_owned();
            }

            let pushed = if out.is_directory || !out.has_stream {
                writer.push_archive_entry(out, None::<&[u8]>)
            } else {
                writer.push_archive_entry(out, Some(data))
            };

            if let Err(error) = pushed {
                failed = Some(fault(error));
                return Ok(EntryDecision::Stop);
            }

            Ok(EntryDecision::Continue)
        })
        .map_err(|source| seven_read_fault(archive, is_locked, source))?;

    if let Some(error) = failed {
        return Err(error);
    }

    for folder in &plan.new_folders {
        let name = folder.to_string_lossy();
        let entry = ArchiveEntry::new_directory(&name);

        writer
            .push_archive_entry(entry, None::<&[u8]>)
            .map_err(fault)?;
    }

    write_seven_items(&mut writer, &items, to, reading.watching)?;
    writer
        .finish()
        .map_err(|source| Error::written(to, source))?;
    Ok(left_out)
}

fn copy_checked(
    from: &mut dyn Read,
    to_writer: &mut dyn Write,
    piece: &mut [u8],
    archive: &Path,
    to: &Path,
    watching: &dyn Watching,
) -> Result<()> {
    loop {
        if watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let read = match from.read(piece) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Error::damaged(archive, error)),
        };

        to_writer
            .write_all(&piece[..read])
            .map_err(|source| Error::written(to, source))?;
    }
}

fn without_links_above(path: &Path) -> Result<(PathBuf, OsString)> {
    let read = |source| Error::read(path, source);
    let (folder, name) = path
        .parent()
        .zip(path.file_name())
        .ok_or_else(|| read(io::ErrorKind::InvalidInput.into()))?;

    let folder = fs::canonicalize(folder).map_err(read)?;

    Ok((folder.join(name), name.to_os_string()))
}

fn free_name(name: &OsStr, taken: &mut HashSet<Vec<u8>>) -> Vec<u8> {
    let bytes = name.as_bytes();
    let slash = bytes
        .iter()
        .rposition(|byte| *byte == b'/')
        .map_or(0, |at| at + 1);

    let ending = bytes[slash..]
        .iter()
        .rposition(|byte| *byte == b'.')
        .filter(|at| *at > 0)
        .map_or(bytes.len(), |at| slash + at);

    let numbered = |number: u32| {
        let suffix = format!(" ({number})");

        [&bytes[..ending], suffix.as_bytes(), &bytes[ending..]].concat()
    };
    let free = std::iter::once(bytes.to_vec())
        .chain((2..).map(numbered))
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or_else(|| bytes.to_vec());

    taken.insert(free.clone());
    free
}

fn poured(item: &Item, into: &mut dyn Write, to: &Path, watching: &dyn Watching) -> Result<()> {
    let mut source = Source::of(item, watching)?;
    let mut piece = vec![0; PIECE];

    loop {
        let read = match source.read(&mut piece) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(source.blame(&item.path, to, error)),
        };

        into.write_all(&piece[..read])
            .map_err(|source| Error::written(to, source))?;
    }
}

fn write_tar<W: Write>(
    items: &[Item],
    mut tar: TarWriter<W>,
    to: &Path,
    watching: &dyn Watching,
) -> Result<W> {
    let written = |source| Error::written(to, source);

    for item in items {
        let mut name = item.name.clone();

        let (sort, link) = match &item.what {
            What::Folder => {
                name.push(b'/');
                (TarSort::Folder, Vec::new())
            }

            What::File => (TarSort::File, Vec::new()),
            What::Link(target) => (TarSort::Link, target.clone()),
        };

        tar.begin(&TarEntry {
            name,
            sort,
            link,
            size: item.size,
            stored_size: item.size,
            mode: item.mode,
            changed: item.changed,
            sparse: None,
        })
        .map_err(written)?;

        if matches!(item.what, What::File) {
            poured(item, &mut tar, to, watching)?;
            tar.pad(item.size).map_err(written)?;
        }
    }

    tar.finish().map_err(written)
}

fn text_of<'a>(item: &Item, bytes: &'a [u8]) -> Result<&'a str> {
    std::str::from_utf8(bytes).map_err(|_| Error::NameNotText {
        path: item.path.clone(),
    })
}

fn zip_not_written(to: &Path, source: ZipError) -> Error {
    match source {
        ZipError::Io(source) => Error::written(to, source),
        source => Error::ZipNotWritten {
            path: to.to_path_buf(),
            source,
        },
    }
}

fn zip_options<'a>(
    item: &Item,
    to: &Path,
    level: Level,
    password: Option<&'a Secret>,
) -> Result<FullFileOptions<'a, 'static>> {
    const EXTENDED_TIMESTAMP: u16 = 0x5455;
    const HOLDS_WHEN_CHANGED: u8 = 1;
    const NEEDS_LARGE: u64 = 0xf000_0000;

    let mut options = FullFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(level.zip_level()))
        .unix_permissions(item.mode)
        .large_file(item.size >= NEEDS_LARGE);

    if let Some(secret) = password
        && !matches!(item.what, What::Folder)
    {
        options = options.with_aes_encryption(AesMode::Aes256, secret.reveal());
    }

    if let Some(time) = local_time(item.changed) {
        options = options.last_modified_time(time);
    }

    if let Ok(seconds) = i32::try_from(item.changed) {
        let mut field = vec![HOLDS_WHEN_CHANGED];

        field.extend_from_slice(&seconds.to_le_bytes());
        options
            .add_extra_field(EXTENDED_TIMESTAMP, field, false)
            .map_err(|source| zip_not_written(to, source))?;
    }

    Ok(options)
}

fn local_time(changed: i64) -> Option<zip::DateTime> {
    let time = Timestamp::from_second(changed)
        .ok()?
        .to_zoned_datetime(TimeZone::system());

    zip::DateTime::from_date_and_time(
        u16::try_from(time.year()).ok()?,
        u8::try_from(time.month()).ok()?,
        u8::try_from(time.day()).ok()?,
        u8::try_from(time.hour()).ok()?,
        u8::try_from(time.minute()).ok()?,
        u8::try_from(time.second()).ok()?,
    )
    .ok()
}

fn write_zip(items: &[Item], file: File, to: &Path, packing: &Packing) -> Result<()> {
    let fault = |source| zip_not_written(to, source);

    if let Some(password) = packing.password {
        let mut zip = ZipWriter::new_stream(BufWriter::new(file));

        write_zip_items(
            &mut zip,
            items,
            to,
            packing.level,
            Some(password),
            packing.watching,
        )?;
        zip.finish()
            .map_err(fault)?
            .into_inner()
            .flush()
            .map_err(|source| Error::written(to, source))?;
    } else {
        let mut zip = ZipWriter::new(file);

        write_zip_items(&mut zip, items, to, packing.level, None, packing.watching)?;
        zip.finish().map_err(fault)?;
    }

    Ok(())
}

fn write_zip_items<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    items: &[Item],
    to: &Path,
    level: Level,
    password: Option<&Secret>,
    watching: &dyn Watching,
) -> Result<()> {
    let fault = |source| zip_not_written(to, source);

    for item in items {
        let name = text_of(item, &item.name)?;
        let options = zip_options(item, to, level, password)?;

        match &item.what {
            What::Folder => zip.add_directory(name, options).map_err(fault)?,

            What::Link(target) => zip
                .add_symlink(name, text_of(item, target)?, options)
                .map_err(fault)?,

            What::File => {
                zip.start_file(name, options).map_err(fault)?;
                poured(item, zip, to, watching)?;
            }
        }
    }

    Ok(())
}

fn configure_seven<W: Write + Seek>(
    seven: &mut ArchiveWriter<W>,
    level: Level,
    password: Option<&Secret>,
) {
    let lzma = Lzma2Options::from_level(level.seven_level());

    if let Some(secret) = password {
        seven.set_content_methods(vec![
            AesEncoderOptions::new(Password::new(secret.reveal())).into(),
            lzma.into(),
        ]);
        seven.set_encrypt_header(true);
    } else {
        seven.set_content_methods(vec![lzma.into()]);
    }
}

fn write_seven(items: &[Item], file: File, to: &Path, packing: &Packing) -> Result<()> {
    let fault = |source| seven_not_written(to, source);
    let mut seven = ArchiveWriter::new(file).map_err(fault)?;

    configure_seven(&mut seven, packing.level, packing.password);
    write_seven_items(&mut seven, items, to, packing.watching)?;
    seven
        .finish()
        .map_err(|source| Error::written(to, source))?;
    Ok(())
}

fn write_seven_items<W: Write + Seek>(
    seven: &mut ArchiveWriter<W>,
    items: &[Item],
    to: &Path,
    watching: &dyn Watching,
) -> Result<()> {
    const UNIX_ATTRIBUTES: u32 = 0x8000;
    const AS_A_FOLDER: u32 = 0x10;
    const AS_A_FILE: u32 = 0x20;
    const SECONDS_BEFORE_UNIX: i64 = 11_644_473_600;
    const TICKS_A_SECOND: u64 = 10_000_000;

    let fault = |source| seven_not_written(to, source);

    for item in items {
        let name = text_of(item, &item.name)?;
        let (mode, attribute) = match item.what {
            What::Folder => (FOLDER_MODE, AS_A_FOLDER),
            What::File => (FILE_MODE, AS_A_FILE),
            What::Link(_) => (LINK_MODE, AS_A_FILE),
        };
        let mut entry = if matches!(item.what, What::Folder) {
            ArchiveEntry::new_directory(name)
        } else {
            ArchiveEntry::new_file(name)
        };

        entry.has_windows_attributes = true;
        entry.windows_attributes = attribute | UNIX_ATTRIBUTES | ((mode | item.mode) << 16);

        if let Some(ticks) = item
            .changed
            .checked_add(SECONDS_BEFORE_UNIX)
            .and_then(|seconds| u64::try_from(seconds).ok())
            .and_then(|seconds| seconds.checked_mul(TICKS_A_SECOND))
        {
            entry.has_last_modified_date = true;
            entry.last_modified_date = NtTime::from(ticks);
        }

        match &item.what {
            What::Folder => seven
                .push_archive_entry(entry, None::<&[u8]>)
                .map_err(fault)?,

            What::Link(target) => seven
                .push_archive_entry(entry, Some(target.as_slice()))
                .map_err(fault)?,

            What::File if item.size == 0 => {
                entry.has_stream = false;
                seven
                    .push_archive_entry(entry, None::<&[u8]>)
                    .map_err(fault)?
            }

            What::File => {
                let mut source = Source::of(item, watching)?;

                match seven.push_archive_entry(entry, Some(&mut source)) {
                    Ok(pushed) => pushed,

                    Err(error) => {
                        return Err(match source.fault {
                            None => seven_not_written(to, error),
                            Some(_) => source.blame(&item.path, to, io::ErrorKind::Other.into()),
                        });
                    }
                }
            }
        };
    }

    Ok(())
}

fn seven_not_written(to: &Path, source: sevenz_rust2::Error) -> Error {
    match source {
        sevenz_rust2::Error::Io(source, _) => Error::written(to, source),
        source => Error::SevenZipNotWritten {
            path: to.to_path_buf(),
            source: Box::new(source),
        },
    }
}

fn seven_read_fault(path: &Path, has_a_password: bool, source: sevenz_rust2::Error) -> Error {
    use sevenz_rust2::Error as Fault;

    let path = path.to_path_buf();

    match source {
        Fault::PasswordRequired => Error::NeedsPassword { path },

        Fault::MaybeBadPassword(_) | Fault::ChecksumVerificationFailed if has_a_password => {
            Error::WrongPassword { path }
        }

        Fault::UnsupportedCompressionMethod(_) | Fault::Unsupported(_) => {
            Error::UnknownMethod { path }
        }

        Fault::MaxMemLimited { .. } => Error::TooMuchMemory { path },

        source => Error::DamagedSevenZip {
            path,
            source: Box::new(source),
        },
    }
}

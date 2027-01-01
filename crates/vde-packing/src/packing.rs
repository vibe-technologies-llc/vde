mod editing;

use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, BufWriter, Read, Seek, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

use bzip2::Compression as BzipLevel;
use flate2::{Compression, write::GzEncoder};
use jiff::{Timestamp, tz::TimeZone};
use lzma_rust2::{XzOptions, XzWriter};
use rustix::fs::{CWD, Mode, OFlags, ResolveFlags, openat2};
use serde::{Deserialize, Serialize};
use sevenz_rust2::{
    ArchiveEntry, ArchiveWriter, NtTime, Password,
    encoder_options::{AesEncoderOptions, Lzma2Options},
};
use vde_core::Secret;
use zip::{AesMode, CompressionMethod, ZipWriter, result::ZipError, write::FullFileOptions};

pub use self::editing::{Change, edit};
pub(crate) use self::editing::{Editing, edited};
use crate::{
    error::{Error, Result},
    made::{Made, settled, thrown_away},
    skipping::Skips,
    tar::{Kept, TarEntry, TarSort, TarWriter},
    tree::{LeftOut, PIECE, Why},
    unpacking::Owner,
    watching::{HeldUp, Unwatched, Watching},
    zstd::{Effort, ZstdWriter},
};

const LINK_MODE: u32 = 0o120_000;
const FOLDER_MODE: u32 = 0o040_000;
const FILE_MODE: u32 = 0o100_000;
const EVERY_PERMISSION: u32 = 0o777;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Format {
    Zip,
    SevenZip,
    TarZstd,
    TarXz,
    TarGzip,
    Tar,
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
    pub hides_names: bool,
    pub skips: Option<&'a Skips>,
    pub largest_part: Option<u64>,
    pub owner: Option<Owner>,
    pub watching: &'a dyn Watching,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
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
    skips: Skips,
    watching: &'a dyn Watching,
}

struct Walked<'a> {
    items: std::vec::IntoIter<Item>,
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

trait Supply {
    fn next(&mut self) -> Result<Option<Item>>;
    fn content<'a>(&'a mut self, item: &Item) -> Result<Box<dyn Content + 'a>>;
}

trait Content: Read {
    fn blamed(&mut self, path: &Path) -> Option<Error>;
}

impl Supply for Walked<'_> {
    fn next(&mut self) -> Result<Option<Item>> {
        Ok(self.items.next())
    }

    fn content<'a>(&'a mut self, item: &Item) -> Result<Box<dyn Content + 'a>> {
        Ok(Box::new(Source::of(item, self.watching)?))
    }
}

impl Content for Source<'_> {
    fn blamed(&mut self, path: &Path) -> Option<Error> {
        self.fault.take().map(|fault| match fault {
            Fault::Changed => Error::Changed {
                path: path.to_path_buf(),
            },
            Fault::Read(source) => Error::read(path, source),
        })
    }
}

impl Format {
    pub const ALL: [Self; 6] = [
        Self::Zip,
        Self::SevenZip,
        Self::TarZstd,
        Self::TarXz,
        Self::TarGzip,
        Self::Tar,
    ];

    pub const fn ending(self) -> &'static str {
        match self {
            Self::Zip => ".zip",
            Self::TarGzip => ".tar.gz",
            Self::TarXz => ".tar.xz",
            Self::SevenZip => ".7z",
            Self::TarZstd => ".tar.zst",
            Self::Tar => ".tar",
        }
    }

    pub const fn levels(self) -> &'static [Level] {
        match self {
            Self::Zip | Self::SevenZip | Self::TarZstd | Self::TarXz | Self::TarGzip => &Level::ALL,
            Self::Tar => &[],
        }
    }

    pub const fn hides_names(self) -> bool {
        matches!(self, Self::SevenZip)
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
            hides_names: true,
            skips: None,
            largest_part: None,
            owner: None,
            watching: &Unwatched,
        }
    }
}

impl Level {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Normal, Self::Small];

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

    const fn zstd(self) -> Effort {
        match self {
            Self::Fast => Effort::FAST,
            Self::Normal => Effort::NORMAL,
            Self::Small => Effort::SMALL,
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

impl Gathered<'_> {
    fn take(&mut self, path: PathBuf, name: Vec<u8>) -> Result<()> {
        if self.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        if self.skips.skips(path.file_name().unwrap_or_default()) {
            return Ok(());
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
            owner,
            watching,
            ..Packing::default()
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
    let made = Made::begun(to, packing.owner, packing.largest_part).map_err(written)?;

    let packed = packed_into(made, sources, to, packing)
        .and_then(|left_out| settled(to).map(|()| left_out).map_err(written));

    if packed.is_err() {
        thrown_away(to);
    }

    packed.map_err(|error| {
        if packing.watching.is_stopped() {
            Error::Stopped
        } else {
            error
        }
    })
}

fn packed_into(
    made: Made,
    sources: &[PathBuf],
    to: &Path,
    packing: &Packing,
) -> Result<Vec<LeftOut>> {
    let written = |source| Error::written(to, source);
    let mut gathered = Gathered {
        items: Vec::new(),
        left_out: Vec::new(),
        made: made.identity().map_err(written)?,
        skips: packing.skips.cloned().unwrap_or_default(),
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

    let items = &mut Walked {
        items: gathered.items.into_iter(),
        watching: packing.watching,
    };

    match packing.format {
        Format::Zip => write_zip(items, made, to, packing)?,
        Format::SevenZip => write_seven(items, made, to, packing)?,

        Format::Tar => {
            write_tar(items, TarWriter::new(BufWriter::new(made)), to)?
                .flush()
                .map_err(written)?;
        }

        Format::TarZstd => {
            let squeezed = ZstdWriter::new(BufWriter::new(made), packing.level.zstd());

            write_tar(items, TarWriter::new(squeezed), to)?
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }

        Format::TarGzip => {
            let squeezed = GzEncoder::new(BufWriter::new(made), packing.level.gzip());

            write_tar(items, TarWriter::new(squeezed), to)?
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

            write_tar(items, TarWriter::new(squeezed), to)?
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }
    }

    Ok(gathered.left_out)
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

fn poured(supply: &mut dyn Supply, item: &Item, into: &mut dyn Write, to: &Path) -> Result<()> {
    let mut source = supply.content(item)?;
    let mut piece = vec![0; PIECE];

    loop {
        let read = match source.read(&mut piece) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,

            Err(error) => {
                return Err(source
                    .blamed(&item.path)
                    .unwrap_or_else(|| Error::written(to, error)));
            }
        };

        into.write_all(&piece[..read])
            .map_err(|source| Error::written(to, source))?;
    }
}

fn write_tar<W: Write>(supply: &mut dyn Supply, mut tar: TarWriter<W>, to: &Path) -> Result<W> {
    let written = |source| Error::written(to, source);

    while let Some(item) = supply.next()? {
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
            kept: Kept::default(),
        })
        .map_err(written)?;

        if matches!(item.what, What::File) {
            poured(supply, &item, &mut tar, to)?;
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

fn write_zip(supply: &mut dyn Supply, file: Made, to: &Path, packing: &Packing) -> Result<()> {
    let fault = |source| zip_not_written(to, source);

    if let Some(password) = packing.password {
        let mut zip = ZipWriter::new_stream(BufWriter::new(file));

        write_zip_items(&mut zip, supply, to, packing.level, Some(password))?;
        zip.finish()
            .map_err(fault)?
            .into_inner()
            .flush()
            .map_err(|source| Error::written(to, source))?;
    } else {
        let mut zip = ZipWriter::new(file);

        write_zip_items(&mut zip, supply, to, packing.level, None)?;
        zip.finish().map_err(fault)?;
    }

    Ok(())
}

fn write_zip_items<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    supply: &mut dyn Supply,
    to: &Path,
    level: Level,
    password: Option<&Secret>,
) -> Result<()> {
    let fault = |source| zip_not_written(to, source);

    while let Some(item) = supply.next()? {
        let name = text_of(&item, &item.name)?;
        let options = zip_options(&item, to, level, password)?;

        match &item.what {
            What::Folder => zip.add_directory(name, options).map_err(fault)?,

            What::Link(target) => zip
                .add_symlink(name, text_of(&item, target)?, options)
                .map_err(fault)?,

            What::File => {
                zip.start_file(name, options).map_err(fault)?;
                poured(supply, &item, zip, to)?;
            }
        }
    }

    Ok(())
}

fn configure_seven<W: Write + Seek>(
    seven: &mut ArchiveWriter<W>,
    level: Level,
    (password, hides_names): (Option<&Secret>, bool),
) {
    let lzma = Lzma2Options::from_level(level.seven_level());

    if let Some(secret) = password {
        seven.set_content_methods(vec![
            AesEncoderOptions::new(Password::new(secret.reveal())).into(),
            lzma.into(),
        ]);
        seven.set_encrypt_header(hides_names);
    } else {
        seven.set_content_methods(vec![lzma.into()]);
    }
}

fn write_seven(supply: &mut dyn Supply, file: Made, to: &Path, packing: &Packing) -> Result<()> {
    let fault = |source| seven_not_written(to, source);
    let mut seven = ArchiveWriter::new(file).map_err(fault)?;

    configure_seven(
        &mut seven,
        packing.level,
        (packing.password, packing.hides_names),
    );
    write_seven_items(&mut seven, supply, to)?;
    seven
        .finish()
        .map_err(|source| Error::written(to, source))?;
    Ok(())
}

fn write_seven_items<W: Write + Seek>(
    seven: &mut ArchiveWriter<W>,
    supply: &mut dyn Supply,
    to: &Path,
) -> Result<()> {
    const UNIX_ATTRIBUTES: u32 = 0x8000;
    const AS_A_FOLDER: u32 = 0x10;
    const AS_A_FILE: u32 = 0x20;
    const SECONDS_BEFORE_UNIX: i64 = 11_644_473_600;
    const TICKS_A_SECOND: u64 = 10_000_000;

    let fault = |source| seven_not_written(to, source);

    while let Some(item) = supply.next()? {
        let name = text_of(&item, &item.name)?;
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
                let mut source = supply.content(&item)?;

                match seven.push_archive_entry(entry, Some(&mut source)) {
                    Ok(pushed) => pushed,

                    Err(error) => {
                        return Err(source
                            .blamed(&item.path)
                            .unwrap_or_else(|| seven_not_written(to, error)));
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

use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use jiff::{civil, tz::TimeZone};
use zip::{CompressionMethod, ExtraField, ZipArchive, result::ZipError};

use crate::{
    error::{Error, Result},
    names::{Splits, decoded, placed},
    streams::{Squeeze, squeezed},
    tree::{MOST_MEMORY, Tree, Why},
    unpacking::{Listed, Reading, Sort},
    watching::Followed,
};

const KIND_OF_MODE: u32 = 0o170_000;
const LINK_MODE: u32 = 0o120_000;
const FOLDER_MODE: u32 = 0o040_000;
const FILE_MODE: u32 = 0o100_000;

type Zipped<'a> = ZipArchive<BufReader<Followed<'a, File>>>;

struct About {
    name: String,
    size: u64,
    changed: Option<i64>,
    mode: Option<u32>,
    sort: Sort,
    method: CompressionMethod,
    crc: u32,
    is_locked: bool,
}

struct Checked<R> {
    inner: R,
    seen: crc32fast::Hasher,
    wanted: u32,
}

#[derive(Debug, thiserror::Error)]
#[error("what came out of the ZIP archive is not what went in")]
struct Changed;

impl<R: Read> Read for Checked<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;

        self.seen.update(&buffer[..read]);

        if read == 0 && !buffer.is_empty() && self.seen.clone().finalize() != self.wanted {
            return Err(io::Error::new(io::ErrorKind::InvalidData, Changed));
        }

        Ok(read)
    }
}

pub(crate) fn end_of_the_directory(file: &mut File) -> io::Result<Option<u64>> {
    const END: &[u8] = b"PK\x05\x06";
    const END_LENGTH: u64 = 22;
    const LONGEST_COMMENT: u64 = 65_535;
    const LOCATOR: &[u8] = b"PK\x06\x07";
    const LOCATOR_LENGTH: usize = 20;

    let length = file.seek(SeekFrom::End(0))?;
    let from = length.saturating_sub(END_LENGTH + LONGEST_COMMENT + LOCATOR_LENGTH as u64);
    let mut tail = Vec::new();

    file.seek(SeekFrom::Start(from))?;
    Read::by_ref(file)
        .take(length - from)
        .read_to_end(&mut tail)?;

    let Some(at) = (0..=tail.len().saturating_sub(END_LENGTH as usize))
        .rev()
        .find(|at| tail[*at..].starts_with(END) && tail.len() - at >= END_LENGTH as usize)
    else {
        return Ok(None);
    };
    let entries = u64::from(u16::from_le_bytes([tail[at + 10], tail[at + 11]]));

    let locator = at
        .checked_sub(LOCATOR_LENGTH)
        .filter(|locator| tail[*locator..].starts_with(LOCATOR));

    let Some(locator) = locator else {
        return Ok(Some(entries));
    };
    let mut held = [0; 8];

    held.copy_from_slice(&tail[locator + 8..locator + 16]);

    let mut record = [0; 40];

    file.seek(SeekFrom::Start(u64::from_le_bytes(held)))?;

    if file.read_exact(&mut record).is_err() {
        return Ok(Some(entries));
    }

    held.copy_from_slice(&record[32..40]);
    Ok(Some(entries.max(u64::from_le_bytes(held))))
}

pub(crate) fn listed(path: &Path, file: File, reading: &Reading) -> Result<Vec<Listed>> {
    let mut zip = opened(path, file, reading)?;

    (0..zip.len())
        .map(|at| {
            let about = about(path, &mut zip, at)?;

            Ok(Listed {
                name: PathBuf::from(about.name),
                size: about.size,
                changed: about.changed,
                sort: about.sort,
                is_locked: about.is_locked,
            })
        })
        .collect()
}

pub(crate) fn unpack(tree: &mut Tree, path: &Path, file: File, reading: &Reading) -> Result<()> {
    const RUNS: u32 = 0o111;
    const LONGEST_TARGET: u64 = 4096;

    let mut zip = opened(path, file, reading)?;

    let all: Vec<About> = (0..zip.len())
        .map(|at| about(path, &mut zip, at))
        .collect::<Result<_>>()?;

    if reading.password.is_none() && all.iter().any(|about| about.is_locked) {
        return Err(Error::NeedsPassword {
            path: path.to_path_buf(),
        });
    }

    let whole = all
        .iter()
        .filter(|about| about.sort == Sort::File)
        .fold(0_u64, |whole, about| whole.saturating_add(about.size));

    reading.watching.expect(whole);

    for (at, about) in all.iter().enumerate() {
        let unsafe_name = || Error::UnsafeName {
            path: path.to_path_buf(),
            name: about.name.clone(),
        };
        let Some(place) =
            placed(about.name.as_bytes(), Splits::AtBothSlashes).map_err(|_| unsafe_name())?
        else {
            if about.sort == Sort::Folder {
                continue;
            }

            return Err(unsafe_name());
        };

        match about.sort {
            Sort::Folder => tree.folder(&place, about.changed)?,
            Sort::Other => tree.leave_out(&place, Why::Device)?,

            Sort::Link => {
                let is_zip_crypto = about.is_locked && !is_aes(&mut zip, at);
                let mut target = Vec::new();

                entry_reader(path, &mut zip, at, about, reading)?
                    .take(LONGEST_TARGET)
                    .read_to_end(&mut target)
                    .map_err(|source| failed_to_read(path, is_zip_crypto, source))?;
                tree.link(place, target, about.changed)?;
            }

            Sort::File => {
                let runs = about.mode.is_some_and(|mode| mode & RUNS != 0);
                let is_zip_crypto = about.is_locked && !is_aes(&mut zip, at);
                let source = entry_reader(path, &mut zip, at, about, reading)?;
                let mut source = Followed::counting(source, reading.watching);

                tree.file(&place, about.changed, runs, &mut source, &|source| {
                    failed_to_read(path, is_zip_crypto, source)
                })?;
            }
        }
    }

    Ok(())
}

pub(crate) fn zip_fault(path: &Path, source: ZipError) -> Error {
    let path = path.to_path_buf();

    match source {
        ZipError::InvalidPassword => Error::WrongPassword { path },
        ZipError::CompressionMethodNotSupported(_) => Error::UnknownMethod { path },
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => Error::NeedsPassword { path },
        ZipError::UnsupportedArchive(_) => Error::UnknownMethod { path },
        source => Error::DamagedZip { path, source },
    }
}

fn opened<'a>(path: &Path, mut file: File, reading: &Reading<'a>) -> Result<Zipped<'a>> {
    let entries = end_of_the_directory(&mut file)
        .and_then(|entries| file.seek(SeekFrom::Start(0)).map(|_| entries))
        .map_err(|source| Error::read(path, source))?;
    let most = reading.limits.most_entries;

    if entries.is_some_and(|entries| entries > most) {
        return Err(Error::TooMany {
            path: path.to_path_buf(),
            most,
        });
    }

    let followed = Followed::stoppable(file, reading.watching);

    ZipArchive::new(BufReader::new(followed)).map_err(|source| zip_fault(path, source))
}

fn about(path: &Path, zip: &mut Zipped, at: usize) -> Result<About> {
    const MARKED_AS_UTF8: u16 = 1 << 11;

    let entry = zip
        .by_index_raw(at)
        .map_err(|source| zip_fault(path, source))?;

    let is_marked = entry.flags().as_u16() & MARKED_AS_UTF8 != 0;
    let name = decoded(entry.name_raw(), is_marked);
    let mode = entry.unix_mode();
    let is_folder = name.ends_with(['/', '\\']);

    let sort = match mode.map_or(0, |mode| mode & KIND_OF_MODE) {
        _ if is_folder => Sort::Folder,
        FOLDER_MODE => Sort::Folder,
        LINK_MODE => Sort::Link,
        0 | FILE_MODE => Sort::File,
        _ => Sort::Other,
    };
    let kept = entry.extra_data_fields().find_map(|field| match field {
        ExtraField::ExtendedTimestamp(times) => times
            .mod_time()
            .map(|seconds| i64::from(seconds.cast_signed())),
        _ => None,
    });
    let changed = kept.or_else(|| entry.last_modified().and_then(seconds_of));

    Ok(About {
        name,
        size: entry.size(),
        changed,
        mode,
        sort,
        method: entry.compression(),
        crc: entry.crc32(),
        is_locked: entry.encrypted(),
    })
}

fn seconds_of(local: zip::DateTime) -> Option<i64> {
    let time = civil::DateTime::new(
        i16::try_from(local.year()).ok()?,
        i8::try_from(local.month()).ok()?,
        i8::try_from(local.day()).ok()?,
        i8::try_from(local.hour()).ok()?,
        i8::try_from(local.minute()).ok()?,
        i8::try_from(local.second()).ok()?,
        0,
    )
    .ok()?;

    Some(
        time.to_zoned_datetime(TimeZone::system())
            .ok()?
            .timestamp()
            .as_second(),
    )
}

fn is_aes(zip: &mut Zipped, at: usize) -> bool {
    zip.get_aes_verification_key_and_salt(at)
        .is_ok_and(|aes| aes.is_some())
}

fn failed_to_read(path: &Path, is_zip_crypto: bool, source: io::Error) -> Error {
    if is_zip_crypto && source.kind() != io::ErrorKind::OutOfMemory {
        return Error::WrongPassword {
            path: path.to_path_buf(),
        };
    }

    Error::damaged(path, source)
}

fn entry_reader<'z>(
    path: &'z Path,
    zip: &'z mut Zipped,
    at: usize,
    about: &About,
    reading: &Reading,
) -> Result<Box<dyn Read + 'z>> {
    let fault = |source| zip_fault(path, source);

    if about.is_locked {
        let password = reading.password.ok_or_else(|| Error::NeedsPassword {
            path: path.to_path_buf(),
        })?;
        let entry = zip
            .by_index_decrypt(at, password.reveal().as_bytes())
            .map_err(fault)?;

        return Ok(Box::new(entry));
    }

    let method = about.method;
    let is_read_here = [
        CompressionMethod::LZMA,
        CompressionMethod::XZ,
        CompressionMethod::ZSTD,
    ]
    .contains(&method);

    if !is_read_here {
        return Ok(Box::new(zip.by_index(at).map_err(fault)?));
    }

    let raw = zip.by_index_raw(at).map_err(fault)?;
    let damaged = |source| Error::damaged(path, source);

    let decoded: Box<dyn Read + 'z> = if method == CompressionMethod::LZMA {
        Box::new(lzma(path, raw, about.size)?)
    } else if method == CompressionMethod::XZ {
        squeezed(Squeeze::Xz, raw).map_err(damaged)?
    } else {
        squeezed(Squeeze::Zstd, raw).map_err(damaged)?
    };

    Ok(Box::new(Checked {
        inner: decoded,
        seen: crc32fast::Hasher::new(),
        wanted: about.crc,
    }))
}

fn lzma<R: Read>(path: &Path, mut raw: R, size: u64) -> Result<lzma_rust2::LzmaReader<R>> {
    let damaged = |source| Error::damaged(path, source);
    let mut header = [0; 9];

    raw.read_exact(&mut header).map_err(damaged)?;

    let [_, _, _, _, properties, dictionary @ ..] = header;
    let dictionary = u32::from_le_bytes(dictionary);

    let needed =
        lzma_rust2::lzma_get_memory_usage_by_props(dictionary, properties).map_err(damaged)?;

    if u64::from(needed) > MOST_MEMORY / 1024 {
        return Err(Error::TooMuchMemory {
            path: path.to_path_buf(),
        });
    }

    lzma_rust2::LzmaReader::new_with_props(raw, size, properties, dictionary, None).map_err(damaged)
}

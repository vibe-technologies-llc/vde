use std::{
    fs::{self, DirEntry, File},
    io,
    os::windows::fs::{FileExt, MetadataExt as _},
    path::{Path, PathBuf},
};

use thiserror::Error;
use winsafe::{
    GetDiskFreeSpaceEx, GetFileAttributes, MoveFile, SetFileAttributes,
    co::{ERROR, FILE_ATTRIBUTE},
};

const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;
const REPARSE_POINT: u32 = 0x0400;
const NEAR_MAX_PATH: usize = 240;

#[derive(Debug, Error)]
#[error("the file is open in another program")]
struct OpenElsewhere;

pub(in crate::carry) fn make_hidden_dir(path: &Path) -> io::Result<()> {
    let extended = extended_path(path)?;
    let text = as_str(&extended)?;

    fs::create_dir_all(&extended)?;

    let before = GetFileAttributes(text).map_err(as_io_error)?;

    SetFileAttributes(text, before | FILE_ATTRIBUTE::HIDDEN).map_err(as_io_error)
}

pub(in crate::carry) fn make_private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(extended_path(path)?)
}

pub(in crate::carry) fn free_room(folder: &Path) -> io::Result<u64> {
    let extended = extended_path(folder)?;
    let mut free = 0;

    GetDiskFreeSpaceEx(Some(as_str(&extended)?), Some(&mut free), None, None)
        .map_err(as_io_error)?;
    Ok(free)
}

pub(in crate::carry) fn rename_if_free(from: &Path, to: &Path) -> io::Result<bool> {
    let from = extended_path(from)?;
    let to = extended_path(to)?;

    match MoveFile(as_str(&from)?, as_str(&to)?) {
        Ok(()) => Ok(true),
        Err(ERROR::ALREADY_EXISTS | ERROR::FILE_EXISTS) => Ok(false),
        Err(ERROR::ACCESS_DENIED) if fs::symlink_metadata(&to).is_ok() => Ok(false),
        Err(error) => Err(as_io_error(error)),
    }
}

pub(in crate::carry) const fn uses_windows_names(_: &Path) -> bool {
    true
}

pub(in crate::carry) fn fs_path(path: &Path) -> PathBuf {
    extended_path(path).unwrap_or_else(|_| path.to_path_buf())
}

pub(in crate::carry) fn read_at(file: &File, at: u64, into: &mut [u8]) -> io::Result<usize> {
    FileExt::seek_read(file, into, at).map_err(map_open_error)
}

pub(in crate::carry) fn write_all_at(file: &File, mut at: u64, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        match FileExt::seek_write(file, bytes, at).map_err(map_open_error)? {
            0 => return Err(io::ErrorKind::WriteZero.into()),

            written => {
                at += written as u64;
                bytes = &bytes[written..];
            }
        }
    }

    Ok(())
}

pub(in crate::carry) fn is_link(entry: &DirEntry, chosen_root: Option<&Path>) -> io::Result<bool> {
    if entry.file_type()?.is_symlink() {
        return Ok(true);
    }

    let path = entry.path();
    let about = fs::symlink_metadata(&path)?;

    if about.file_attributes() & REPARSE_POINT == 0 {
        return Ok(false);
    }

    if fs::read_link(&path).is_ok() {
        return Ok(true);
    }

    if about.is_dir() {
        return Ok(match (chosen_root, fs::canonicalize(&path)) {
            (Some(root), Ok(real)) => !real.starts_with(root),
            _ => true,
        });
    }

    Ok(false)
}

pub(in crate::carry) fn is_plain_dir(path: &Path) -> io::Result<bool> {
    let about = fs::symlink_metadata(fs_path(path))?;

    Ok(about.is_dir()
        && !about.file_type().is_symlink()
        && about.file_attributes() & REPARSE_POINT == 0)
}

pub(in crate::carry) fn is_plain_dir_entry(entry: &DirEntry) -> io::Result<bool> {
    is_plain_dir(&entry.path())
}

pub(in crate::carry) fn canonical_root(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

pub(in crate::carry) fn check_readable(path: &Path) -> io::Result<()> {
    open_for_reading(path).map(|_| ())
}

pub(in crate::carry) fn open_for_reading(path: &Path) -> io::Result<File> {
    File::open(fs_path(path)).map_err(map_open_error)
}

fn extended_path(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let Some(text) = absolute.to_str() else {
        return Ok(absolute);
    };

    if text.starts_with(r"\\?\") || text.starts_with(r"\\.\") || text.len() < NEAR_MAX_PATH {
        return Ok(absolute);
    }

    let normalized = text.replace('/', r"\");

    if let Some(unc) = normalized.strip_prefix(r"\\") {
        Ok(PathBuf::from(format!(r"\\?\UNC\{unc}")))
    } else {
        Ok(PathBuf::from(format!(r"\\?\{normalized}")))
    }
}

fn as_str(path: &Path) -> io::Result<&str> {
    path.to_str()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidFilename))
}

fn as_io_error(error: ERROR) -> io::Error {
    map_open_error(io::Error::from_raw_os_error(error.raw() as i32))
}

fn map_open_error(error: io::Error) -> io::Error {
    match error.raw_os_error() {
        Some(SHARING_VIOLATION | LOCK_VIOLATION) => {
            io::Error::new(io::ErrorKind::ResourceBusy, OpenElsewhere)
        }

        _ => error,
    }
}

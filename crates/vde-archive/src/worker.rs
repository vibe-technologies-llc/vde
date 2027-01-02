mod apart;
mod ongoing;
mod placing;
mod reading;
mod taking;
mod working;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use jiff::Timestamp;
use rustix::fs::statvfs;
use vde_core::Picture;
use vde_packing::Kind;
use vde_work::Done;

pub use self::{
    apart::ARCHIVES,
    placing::{bin_archive, undo_bin},
    reading::{
        arrange, check_password, find_recent, load_preview, look_at_sources, name_the_kind,
        remember, scan_archive,
    },
    taking::{cleanup_session_dir, clear_what_was_left, copy_out, open_entry, unpacked_for_now},
    working::{start_edit, start_pack, start_test, start_unpack},
};
#[cfg(test)]
pub use self::{
    placing::move_to_free,
    taking::{
        Session, clear_what_was_left_in, opened_as, private_folder_below, without_the_right_to_run,
    },
    working::run_pack,
};
use crate::error::Failure;

const PROGRAM_ID: &str = "vde-archive";
static WORK_NUMBERS: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct ArchiveMeta {
    pub kind: Kind,
    pub archive_bytes: u64,
}

#[derive(Clone, Debug)]
pub enum ScanOutcome {
    Done,
    LockedNamesHidden,
    WrongPassword,
    Damaged,
    UnsafeNames,
    Rar,
    NotAnArchive,
    UnknownMethod,
    Failed(Arc<Failure>),
}

#[derive(Clone, Debug)]
pub struct WorkProgress {
    pub done: u64,
    pub whole: u64,
    pub current: String,
    pub started: Instant,
}

impl WorkProgress {
    pub fn percent(&self) -> Option<u8> {
        let whole = self.whole.max(1);
        let percent = self.done.min(whole).saturating_mul(100) / whole;

        u8::try_from(percent).ok().filter(|_| self.whole > 0)
    }
}

#[derive(Clone, Debug)]
pub enum WorkOutcome {
    Unpacked {
        results: Vec<PathBuf>,
        into: PathBuf,
        files: u64,
        left_out: u64,
        binned_archive: Option<Vec<Done>>,
    },
    Packed {
        archive: PathBuf,
        into: PathBuf,
        size: u64,
        left_out: u64,
    },
    Tested {
        files: u64,
    },
    Edited {
        archive: PathBuf,
        undo: Vec<Done>,
        summary: String,
    },
    WrongPassword,
    NeedsPassword,
    NoRoom {
        needed: u64,
        free: u64,
    },
    Damaged,
    UnsafeNames,
    NameTaken(String),
    Stopped,
    Failed(Arc<Failure>),
}

#[derive(Clone, Debug)]
pub enum PreviewContent {
    Image(Picture),
    Text(String),
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct Recent {
    pub path: PathBuf,
    pub kind: Option<Arc<str>>,
    pub opened: Option<Timestamp>,
}

pub fn next_work_number() -> u64 {
    WORK_NUMBERS.fetch_add(1, Ordering::Relaxed)
}

fn free_space(folder: &Path) -> u64 {
    let target = if folder.exists() {
        folder
    } else {
        folder.parent().unwrap_or(Path::new("/"))
    };

    statvfs(target)
        .map(|stat| stat.f_bavail.saturating_mul(stat.f_frsize))
        .unwrap_or(0)
}

pub const fn mime_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Zip => "application/zip",
        Kind::SevenZip => "application/x-7z-compressed",
        Kind::Tar => "application/x-tar",
        Kind::TarGzip => "application/x-compressed-tar",
        Kind::TarXz => "application/x-xz-compressed-tar",
        Kind::TarZstd => "application/x-zstd-compressed-tar",
        Kind::TarBzip2 => "application/x-bzip2-compressed-tar",
        Kind::Gzip => "application/gzip",
        Kind::Xz => "application/x-xz",
        Kind::Zstd => "application/zstd",
        Kind::Bzip2 => "application/x-bzip2",
        Kind::Rar => "application/vnd.rar",
    }
}

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Zip => "ZIP",
        Kind::SevenZip => "7z",
        Kind::Tar => "tar",
        Kind::TarGzip => "tar.gz",
        Kind::TarXz => "tar.xz",
        Kind::TarZstd => "tar.zst",
        Kind::TarBzip2 => "tar.bz2",
        Kind::Gzip => "gzip",
        Kind::Xz => "xz",
        Kind::Zstd => "zstd",
        Kind::Bzip2 => "bzip2",
        Kind::Rar => "RAR",
    }
}

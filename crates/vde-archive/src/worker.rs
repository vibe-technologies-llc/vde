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

use rustix::fs::statvfs;
use vde_core::Picture;
use vde_packing::Kind;
use vde_work::Done;

pub use self::{
    apart::ARCHIVES,
    placing::{bin_archive, undo_bin},
    reading::{arrange, load_icons, load_preview, probe_sources, scan_archive},
    taking::{cleanup_session_dir, clear_what_was_left, open_entry, unpacked_for_now},
    working::{start_edit, start_pack, start_test, start_unpack},
};
#[cfg(test)]
pub use self::{
    placing::move_to_free,
    taking::{
        Session, clear_what_was_left_in, opened_as, private_folder_below, without_the_right_to_run,
    },
};
use crate::{error::Failure, tree::FileKind};

const PROGRAM_ID: &str = "vde-archive";
static WORK_NUMBERS: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct ArchiveMeta {
    pub kind: Kind,
    pub archive_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Clone, Debug)]
pub enum ScanOutcome {
    Done { thumbs: Vec<(PathBuf, Picture)> },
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

#[derive(Clone, Debug)]
pub enum WorkOutcome {
    Unpacked {
        result_path: PathBuf,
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

#[derive(Clone, Debug, Default)]
pub struct SourceProbe {
    pub files: u64,
    pub bytes: u64,
    pub mostly_media: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Icons {
    pub archive_large: Option<Picture>,
    pub archive_small: Option<Picture>,
    pub folder_large: Option<Picture>,
    pub folder_small: Option<Picture>,
    pub by_kind: Vec<(FileKind, Picture)>,
}

pub fn next_work_number() -> u64 {
    WORK_NUMBERS.fetch_add(1, Ordering::Relaxed)
}

pub fn free_space(folder: &Path) -> u64 {
    let target = if folder.exists() {
        folder
    } else {
        folder.parent().unwrap_or(Path::new("/"))
    };

    statvfs(target)
        .map(|stat| stat.f_bavail.saturating_mul(stat.f_frsize))
        .unwrap_or(0)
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

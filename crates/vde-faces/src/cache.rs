use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    process,
};

use serde::{Deserialize, Serialize};
use vde_text::installed::Watched;

use crate::{
    error::{Error, Result},
    library::Family,
    read::Face,
};

const MAGIC: &[u8] = b"vde faces 3\n";
const MAX_CACHE_BYTES: usize = 64 << 20;
const MAX_CACHED_FILES: usize = 65_536;
const MAX_CACHED_FAMILIES: usize = 16_384;
const MAX_FACES_PER_CACHED_FILE: usize = 256;

#[derive(Clone, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct FileStamp {
    pub size: u64,
    pub mtime_sec: i64,
    pub mtime_nsec: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WatchedEntry {
    pub path: PathBuf,
    pub changed: Option<(i64, i64)>,
}

impl From<&Watched> for WatchedEntry {
    fn from(watched: &Watched) -> Self {
        Self {
            path: watched.path.clone(),
            changed: watched.changed,
        }
    }
}

impl WatchedEntry {
    pub fn is_as_it_was(&self) -> bool {
        let watched = Watched {
            path: self.path.clone(),
            changed: self.changed,
        };

        watched.is_as_it_was()
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct CachedFile {
    pub path: PathBuf,
    pub stamp: FileStamp,
    pub faces: Vec<Face>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct WarmSnapshot {
    pub language: String,
    pub settings: Vec<PathBuf>,
    pub user_fonts_dir: PathBuf,
    pub watched: Vec<WatchedEntry>,
    pub families: Vec<Family>,
    pub failed_files: Vec<PathBuf>,
}

impl WarmSnapshot {
    pub fn is_valid_for(
        &self,
        language: &str,
        settings: &[PathBuf],
        user_fonts_dir: &Path,
    ) -> bool {
        self.language == language
            && self.settings == settings
            && self.user_fonts_dir == user_fonts_dir
            && self.watched.iter().all(WatchedEntry::is_as_it_was)
    }

    fn is_well_formed(&self) -> bool {
        self.families.len() <= MAX_CACHED_FAMILIES
            && self.failed_files.len() <= MAX_CACHED_FILES
            && self
                .families
                .iter()
                .all(|family| family.codepoints.is_valid())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Cache {
    pub language: String,
    pub snapshot: Option<WarmSnapshot>,
    pub files: Vec<CachedFile>,
}

impl Cache {
    pub fn decode_snapshot(bytes: &[u8]) -> Option<WarmSnapshot> {
        if bytes.len() > MAX_CACHE_BYTES {
            return None;
        }

        let body = bytes.strip_prefix(MAGIC)?;
        let (snap_len, rest) = read_u32(body)?;

        let snap_bytes = rest.get(..snap_len as usize)?;
        let snapshot: Option<WarmSnapshot> = postcard::from_bytes(snap_bytes).ok()?;

        snapshot.filter(WarmSnapshot::is_well_formed)
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_CACHE_BYTES {
            return None;
        }

        let body = bytes.strip_prefix(MAGIC)?;
        let (snap_len, rest) = read_u32(body)?;

        let snap_bytes = rest.get(..snap_len as usize)?;
        let after_snap = rest.get(snap_len as usize..)?;
        let (files_len, rest) = read_u32(after_snap)?;

        let files_bytes = rest.get(..files_len as usize)?;

        if rest.len() != files_len as usize {
            return None;
        }

        let snapshot: Option<WarmSnapshot> = postcard::from_bytes(snap_bytes).ok()?;

        if let Some(snap) = &snapshot
            && !snap.is_well_formed()
        {
            return None;
        }

        let (language, files): (String, Vec<CachedFile>) =
            postcard::from_bytes(files_bytes).ok()?;

        if files.len() > MAX_CACHED_FILES {
            return None;
        }

        for entry in &files {
            if entry.faces.len() > MAX_FACES_PER_CACHED_FILE {
                return None;
            }

            if entry.faces.iter().any(|face| !face.codepoints.is_valid()) {
                return None;
            }
        }

        Some(Self {
            language,
            snapshot,
            files,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let snap_bytes = postcard::to_stdvec(&self.snapshot).unwrap_or_default();
        let files_bytes = postcard::to_stdvec(&(&self.language, &self.files)).unwrap_or_default();

        let mut out = Vec::with_capacity(MAGIC.len() + 8 + snap_bytes.len() + files_bytes.len());

        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(snap_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&snap_bytes);
        out.extend_from_slice(&(files_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&files_bytes);
        out
    }

    pub fn load_bytes(path: &Path) -> Option<Vec<u8>> {
        let meta = fs::metadata(path).ok()?;

        if meta.len() > MAX_CACHE_BYTES as u64 {
            return None;
        }

        fs::read(path).ok()
    }

    pub fn load(path: &Path) -> Option<Self> {
        let bytes = Self::load_bytes(path)?;

        Self::decode(&bytes)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let bytes = self.encode();

        write_atomically(path, &bytes).map_err(|source| Error::Write {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn into_map(self) -> HashMap<PathBuf, CachedFile> {
        self.files
            .into_iter()
            .map(|entry| (entry.path.clone(), entry))
            .collect()
    }
}

fn read_u32(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let (head, rest) = bytes.split_first_chunk::<4>()?;

    Some((u32::from_le_bytes(*head), rest))
}

pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let beside = path.with_added_extension(format!("{}.tmp", process::id()));

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let done = fs::write(&beside, bytes).and_then(|()| fs::rename(&beside, path));

    if done.is_err() {
        let _ = fs::remove_file(&beside);
    }

    done
}

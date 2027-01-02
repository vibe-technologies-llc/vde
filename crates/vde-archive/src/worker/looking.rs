use std::{
    fs::{self},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use rustix::fs::statvfs;
use vde_packing::{Listed, Sort};
use vde_programs::{Kinds, Mimes};
use vde_toolkit::Post;
use vde_work::name_of;

use super::{
    ScanOutcome,
    reading::{FIRST_BATCH, KnownKinds, NEXT_BATCH},
};
use crate::app::Message;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lying {
    pub name: String,
    pub folded: String,
    pub kind: Arc<str>,
    pub is_folder: bool,
}

#[derive(Clone, Debug, Default)]
pub struct There {
    pub lying: Vec<Lying>,
    pub free: u64,
    pub whole: u64,
    pub drive: Option<String>,
}

struct Walk<'a> {
    id: u64,
    kinds: &'a Kinds,
    known: KnownKinds,
    batch: Vec<(Listed, Arc<str>)>,
    most: usize,
    stop: &'a AtomicBool,
    post: &'a Post<Message>,
}

impl Lying {
    pub fn named(name: String, is_folder: bool, kinds: &Mimes) -> Self {
        let kind = if is_folder {
            vde_programs::FOLDER
        } else {
            kinds.of_a_name(&name).unwrap_or("text/plain")
        };

        Self {
            folded: name.to_lowercase(),
            kind: Arc::from(kind),
            name,
            is_folder,
        }
    }
}

impl There {
    pub fn of(folder: &Path, kinds: &Mimes) -> Self {
        let mut lying: Vec<Lying> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let is_folder = entry
                    .file_type()
                    .is_ok_and(|kind| kind.is_dir() || kind.is_symlink() && entry.path().is_dir());

                (!name.starts_with('.')).then(|| Lying::named(name, is_folder, kinds))
            })
            .collect();

        lying.sort_by(|one, other| one.folded.cmp(&other.folded));

        let room = statvfs(folder).ok();
        let bytes = |blocks: u64| {
            room.as_ref()
                .map_or(0, |room| blocks.saturating_mul(room.f_frsize))
        };

        Self {
            lying,
            free: bytes(room.as_ref().map_or(0, |room| room.f_bavail)),
            whole: bytes(room.as_ref().map_or(0, |room| room.f_blocks)),
            drive: drive_apart(folder),
        }
    }

    pub fn find(&self, name: &str) -> Option<&Lying> {
        let folded = name.to_lowercase();
        let from = self
            .lying
            .partition_point(|lying| lying.folded.as_str() < folded.as_str());

        self.lying[from..]
            .iter()
            .take_while(|lying| lying.folded == folded)
            .find(|lying| lying.name == name)
    }

    pub fn beside(&self, name: &str) -> (&[Lying], &[Lying]) {
        const BEFORE: usize = 2;
        const AFTER: usize = 3;

        let folded = name.to_lowercase();
        let at = self
            .lying
            .partition_point(|lying| lying.folded.as_str() < folded.as_str());
        let (before, after) = self.lying.split_at(at);

        let from = before
            .len()
            .saturating_sub(BEFORE.max((BEFORE + AFTER).saturating_sub(after.len())));
        let shown = before.len() - from;

        (
            &before[from..],
            &after[..after.len().min((BEFORE + AFTER).saturating_sub(shown))],
        )
    }
}

impl Walk<'_> {
    fn lists(&mut self, source: &Path, below: &Path) {
        let name = below.join(source.file_name().unwrap_or_default());
        let mut waiting = vec![(source.to_path_buf(), name)];

        while let Some((path, name)) = waiting.pop() {
            if self.stop.load(Ordering::Relaxed) {
                return;
            }

            let Ok(about) = fs::symlink_metadata(&path) else {
                continue;
            };
            let sort = if about.is_dir() {
                Sort::Folder
            } else if about.is_symlink() {
                Sort::Link
            } else if about.is_file() {
                Sort::File
            } else {
                Sort::Other
            };

            if about.is_dir() {
                let inside = fs::read_dir(&path).into_iter().flatten().flatten();

                waiting.extend(inside.map(|entry| (entry.path(), name.join(entry.file_name()))));
            }

            let listed = Listed {
                name,
                size: if about.is_file() { about.len() } else { 0 },
                packed_size: None,
                changed: Some(about.mtime()),
                sort,
                runs: false,
                is_locked: false,
            };

            self.batch.push(self.known.of(listed, self.kinds));

            if self.batch.len() >= self.most {
                self.most = NEXT_BATCH;
                self.sends();
            }
        }
    }

    fn sends(&mut self) {
        let batch = std::mem::take(&mut self.batch);

        self.post.send(Message::ScanBatch(self.id, batch));
    }
}

pub fn look_there(folder: PathBuf, kinds: Arc<Kinds>, post: Post<Message>) {
    thread::spawn(move || {
        let there = There::of(&folder, &kinds);

        post.send(Message::SeenThere(folder, Arc::new(there)));
    });
}

pub fn list_sources(
    id: u64,
    sources: Vec<PathBuf>,
    kinds: Arc<Kinds>,
    stop: Arc<AtomicBool>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let mut walk = Walk {
            id,
            kinds: &kinds,
            known: KnownKinds::default(),
            batch: Vec::new(),
            most: FIRST_BATCH,
            stop: &stop,
            post: &post,
        };

        for source in &sources {
            walk.lists(source, Path::new(""));
        }

        if !stop.load(Ordering::Relaxed) {
            walk.sends();
            post.send(Message::ScanFinished(id, ScanOutcome::Done));
        }
    });
}

fn drive_apart(folder: &Path) -> Option<String> {
    let drive_of = |path: &Path| fs::metadata(path).map(|about| about.dev()).ok();
    let drive = drive_of(folder)?;
    let home = std::env::home_dir().and_then(|home| drive_of(&home));

    if Some(drive) == drive_of(Path::new("/")) || Some(drive) == home {
        return None;
    }

    folder
        .ancestors()
        .take_while(|above| drive_of(above) == Some(drive))
        .last()
        .map(name_of)
        .filter(|name| !name.is_empty())
}

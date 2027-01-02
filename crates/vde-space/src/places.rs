use std::path::{Path, PathBuf};

use vde_status::Drive;

use crate::count::Snapshot;

const MOST_KEPT: usize = 6;
const MOST_PARTS: usize = 6;

#[derive(Clone, Debug)]
pub struct Mounted {
    pub name: String,
    pub at: PathBuf,
    pub free: u64,
    pub whole: u64,
    pub is_read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    pub root: PathBuf,
    pub bytes: u64,
    pub parts: Vec<u64>,
}

impl Mounted {
    pub fn share_in_use(&self) -> f32 {
        if self.whole == 0 {
            return 0.0;
        }

        1.0 - (self.free as f64 / self.whole as f64) as f32
    }

    pub fn is_nearly_full(&self) -> bool {
        const NEARLY_FULL: f32 = 0.9;

        self.share_in_use() > NEARLY_FULL
    }
}

impl Counted {
    pub fn of(snapshot: &Snapshot) -> Self {
        let children = &snapshot.root.children;
        let mut parts: Vec<u64> = children
            .iter()
            .take(MOST_PARTS)
            .map(|child| child.bytes)
            .collect();

        let rest = snapshot.root.bytes.saturating_sub(parts.iter().sum());

        parts.push(rest);

        Self {
            root: snapshot.root_path.clone(),
            bytes: snapshot.root.bytes,
            parts,
        }
    }
}

pub fn mounted(drives: Vec<Drive>) -> Vec<Mounted> {
    drives
        .into_iter()
        .filter_map(|drive| {
            let at = drive.at.clone()?;
            let room = drive.in_use();

            Some(Mounted {
                name: drive.called(),
                at,
                free: room.free,
                whole: room.whole,
                is_read_only: drive.is_read_only,
            })
        })
        .collect()
}

pub fn keep(all: &mut Vec<Counted>, counted: Counted) {
    match all.iter_mut().find(|known| known.root == counted.root) {
        Some(known) => *known = counted,
        None => all.push(counted),
    }

    if all.len() > MOST_KEPT {
        all.remove(0);
    }
}

pub fn holding<'a>(all: &'a [Mounted], path: &Path) -> Option<&'a Mounted> {
    all.iter()
        .filter(|mounted| path.starts_with(&mounted.at))
        .max_by_key(|mounted| mounted.at.as_os_str().len())
}

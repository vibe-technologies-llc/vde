use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use vde_compress::Compress;
use vde_core::Secret;
use vde_packing::{Kind, name_without_a_number};
use vde_toolkit::{Chosen, TypedAhead, widgets::TabId};
use vde_work::{Done, name_of};

use super::{
    album::Photos,
    reach::{Pace, Reach},
};
use crate::{
    error::Failure,
    tree::{ArchiveTree, Node},
    words,
    worker::{self, PreviewContent, WorkProgress},
};

#[derive(Clone, Debug)]
pub enum FaultKind {
    Damaged,
    UnsafeNames,
    NoRoom { needed: u64, free: u64 },
    Rar,
    NotAnArchive,
    UnknownMethod,
    Other(Arc<Failure>),
}

#[derive(Clone, Debug, Default)]
pub struct LockedState {
    pub names_hidden: bool,
    pub typed: Secret,
    pub shows: bool,
    pub is_wrong: bool,
    pub is_checked: bool,
}

#[derive(Clone, Debug)]
pub struct WorkingState {
    pub number: u64,
    pub title: String,
    pub into: Option<PathBuf>,
    pub progress: Option<WorkProgress>,
    pub reach: Option<Rc<RefCell<Reach>>>,
    pub needed: u64,
    pub pace: Pace,
    pub stop: Arc<AtomicBool>,
    pub behind: Arc<AtomicBool>,
}

#[derive(Clone, Debug)]
pub struct Binned {
    pub archive: PathBuf,
    pub done: Vec<Done>,
}

#[derive(Clone, Debug)]
pub enum Ended {
    Extracted {
        results: Vec<PathBuf>,
        into: PathBuf,
        files: u64,
        left_out: u64,
        binned: Option<Binned>,
    },
    Packed {
        archive: PathBuf,
        size: u64,
        left_out: u64,
    },
    Tested {
        files: u64,
    },
    Binned(Binned),
    Failed(FaultKind),
}

#[derive(Clone, Debug)]
pub struct PreviewState {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub changed: Option<i64>,
    pub loading: bool,
    pub content: PreviewContent,
}

#[derive(Clone, Debug)]
pub struct Naming {
    pub path: PathBuf,
    pub typed: String,
    pub selects: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hindrance {
    NothingRead,
    Locked,
    Working,
    CannotBeChanged(Kind),
    InParts,
}

#[derive(Clone, Debug)]
pub struct Extraction {
    pub tab: TabId,
    pub entries: Option<Vec<PathBuf>>,
    pub into: PathBuf,
    pub in_a_new_folder: bool,
    pub is_binned_after: bool,
}

#[derive(Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

#[derive(Default)]
pub struct Archive {
    pub path: Option<PathBuf>,
    pub making: Option<Compress>,
    pub into: Option<PathBuf>,
    pub is_seeking: bool,
    pub kind: Option<Kind>,
    pub archive_bytes: u64,
    pub tree: ArchiveTree,
    pub folder: PathBuf,
    pub before: Vec<PathBuf>,
    pub after: Vec<PathBuf>,
    pub chosen: Chosen,
    pub chosen_bytes: u64,
    pub chosen_packed: u64,
    pub search: String,
    pub scanning: bool,
    pub password: Option<Secret>,
    pub locked: Option<LockedState>,
    pub working: Option<WorkingState>,
    pub ended: Option<Ended>,
    pub fault: Option<FaultKind>,
    pub preview: Option<PreviewState>,
    pub naming: Option<Naming>,
    pub photos: Option<Photos>,
    pub last_undo: Option<Binned>,
    pub listed_as: Option<String>,
    pub(super) typed_ahead: TypedAhead,
    pub(super) is_read_anew: bool,
    pub(super) was_arranged: bool,
    pub(super) to_choose: Vec<PathBuf>,
    pub(super) scan_id: u64,
    pub(super) scan_stop: Option<Stop>,
    pub(super) arranging_id: u64,
    pub(super) arranging_stop: Option<Stop>,
    pub(crate) preview_stop: Option<Stop>,
}

impl Stop {
    pub fn shared(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.0)
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl WorkingState {
    pub fn begun(title: String, into: Option<PathBuf>) -> Self {
        Self {
            number: worker::next_work_number(),
            title,
            into,
            progress: None,
            reach: None,
            needed: 0,
            pace: Pace::default(),
            stop: Arc::default(),
            behind: Arc::default(),
        }
    }
}

impl WorkingState {
    pub fn done_and_whole(&self) -> (u64, u64) {
        match (&self.reach, &self.progress) {
            (Some(reach), _) if self.needed > 0 => {
                (reach.borrow().written.min(self.needed), self.needed)
            }

            (_, Some(progress)) => (progress.done.min(progress.whole), progress.whole),
            _ => (0, 0),
        }
    }

    pub fn percent(&self) -> Option<u8> {
        let (done, whole) = self.done_and_whole();

        u8::try_from(done.saturating_mul(100).checked_div(whole)?).ok()
    }

    pub fn share(&self) -> f32 {
        let (done, whole) = self.done_and_whole();

        (done as f64 / whole.max(1) as f64).clamp(0.0, 1.0) as f32
    }
}

impl Hindrance {
    pub fn told(self) -> String {
        match self {
            Self::NothingRead => words::facts_reading(0),
            Self::Locked => words::off_locked().to_owned(),
            Self::Working => words::off_working().to_owned(),
            Self::InParts => words::off_parts().to_owned(),
            Self::CannotBeChanged(kind) => words::off_kind(worker::kind_name(kind)),
        }
    }
}

impl Archive {
    pub fn of(path: PathBuf) -> Self {
        Self {
            kind: Kind::told_by(&name_of(&path)),
            path: Some(path),
            ..Self::default()
        }
    }

    pub fn making(compress: Compress) -> Self {
        Self {
            making: Some(compress),
            ..Self::default()
        }
    }

    pub fn title(&self) -> String {
        match &self.path {
            Some(path) => name_of(path),
            None if self.making.is_some() => words::new_archive().to_owned(),
            None => words::new_tab().to_owned(),
        }
    }

    pub const fn is_empty(&self) -> bool {
        self.path.is_none() && self.making.is_none()
    }

    pub const fn is_arranging(&self) -> bool {
        self.arranging_stop.is_some()
    }

    pub fn hides_its_names(&self) -> bool {
        self.locked
            .as_ref()
            .is_some_and(|locked| locked.names_hidden)
    }

    pub const fn why_nothing_comes_out(&self) -> Option<Hindrance> {
        if self.locked.is_some() {
            Some(Hindrance::Locked)
        } else if self.working.is_some() {
            Some(Hindrance::Working)
        } else if self.scanning || self.path.is_none() {
            Some(Hindrance::NothingRead)
        } else {
            None
        }
    }

    pub fn why_it_cannot_be_changed(&self) -> Option<Hindrance> {
        match self.kind {
            Some(kind) if !kind.can_edit() => Some(Hindrance::CannotBeChanged(kind)),
            _ if self.is_in_parts() => Some(Hindrance::InParts),
            _ => self.why_nothing_comes_out(),
        }
    }

    fn is_in_parts(&self) -> bool {
        self.path
            .as_ref()
            .and_then(|path| path.file_name())
            .is_some_and(|name| name_without_a_number(name) != name)
    }

    pub fn chosen_nodes(&self) -> impl Iterator<Item = &Arc<Node>> {
        self.chosen.items().filter_map(|place| self.tree.at(place))
    }

    pub fn chosen_tops(&self) -> impl Iterator<Item = &Arc<Node>> {
        self.chosen_nodes().filter(|node| {
            !self.tree.above(node).any(|above| {
                self.tree
                    .place_of_the(above.id)
                    .is_some_and(|place| self.chosen.holds(place))
            })
        })
    }

    pub fn chosen_paths(&self) -> Vec<PathBuf> {
        self.chosen_tops().map(|node| node.path.clone()).collect()
    }

    pub fn only_chosen(&self) -> Option<&Arc<Node>> {
        (self.chosen.count() == 1)
            .then(|| self.chosen_nodes().next())
            .flatten()
    }

    pub fn only_chosen_file(&self) -> Option<&Arc<Node>> {
        self.only_chosen().filter(|node| !node.is_folder)
    }

    pub fn is_chosen_anew(&mut self, chosen: Chosen) {
        self.chosen = chosen;

        let (bytes, packed) = self
            .chosen_tops()
            .fold((0_u64, 0_u64), |(bytes, packed), node| {
                (
                    bytes.saturating_add(node.size),
                    packed.saturating_add(node.packed),
                )
            });

        self.chosen_bytes = bytes;
        self.chosen_packed = packed;
    }

    pub fn key_of_the_page(&self) -> String {
        match &self.listed_as {
            Some(listed_as) if self.is_arranging() => listed_as.clone(),
            _ => self.key_of_what_is_asked_for(),
        }
    }

    pub(super) fn key_of_what_is_asked_for(&self) -> String {
        let path = self.path.as_deref().unwrap_or(Path::new(""));
        let is_searched = !self.search.trim().is_empty();

        format!("{} {} {is_searched}", path.display(), self.folder.display())
    }

    pub const fn looks_into_one_at_once(&self) -> bool {
        const MOST_READ_ON_THE_WAY: u64 = 32 << 20;

        matches!(self.kind, Some(Kind::Zip | Kind::Tar))
            || self.archive_bytes <= MOST_READ_ON_THE_WAY
    }

    pub fn close_preview(&mut self) -> bool {
        self.preview_stop = None;
        self.preview.take().is_some()
    }
}

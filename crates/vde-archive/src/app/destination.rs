use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use vde_packing::name_without_ending;
use vde_toolkit::Desk;
use vde_work::{name_of, names_to_try};

use super::{Archive, ArchiveApp, Ended, Message};
use crate::{
    tree::Node,
    worker::{self, There},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coming {
    pub names: Vec<(String, bool)>,
    pub others: usize,
    pub count: u64,
}

impl ArchiveApp {
    pub fn destination(&self) -> &Path {
        let archive = self.shown();

        match &archive.making {
            Some(compress) => compress.folder(),
            None => archive.into.as_deref().unwrap_or(&self.downloads),
        }
    }

    pub fn seen_there(&self) -> Option<&Arc<There>> {
        self.there.as_ref().map(|(_, there)| there)
    }

    pub(super) fn looks_there(&self, desk: &Desk<Message>) {
        if !self.shown().is_empty() {
            worker::look_there(
                self.destination().to_path_buf(),
                Arc::clone(&self.kinds),
                desk.post(),
            );
        }
    }

    pub(super) fn seen(&mut self, folder: PathBuf, there: Arc<There>) {
        if folder == self.destination() {
            self.there = Some((folder, there));
        }
    }

    pub(super) fn goes_into(&mut self, folder: PathBuf, desk: &Desk<Message>) {
        let archive = self.shown_mut();

        archive.into = Some(folder.clone());

        if matches!(
            archive.ended,
            Some(Ended::Failed(_) | Ended::Extracted { .. })
        ) {
            archive.ended = None;
        }

        if !self.places.iter().any(|place| place.path == folder) && !self.others.contains(&folder) {
            self.others.push(folder);
        }

        self.looks_there(desk);
    }

    pub fn what_comes(&self) -> Coming {
        const MOST_NAMED: usize = 3;

        let archive = self.shown();
        let named = |name: &str, is_folder| {
            let is_free = |name: &String| {
                self.seen_there()
                    .is_none_or(|there| there.find(name).is_none())
            };

            names_to_try(name.as_ref(), is_folder)
                .map(|name| name.to_string_lossy().into_owned())
                .take(1_000)
                .find(is_free)
                .unwrap_or_else(|| name.to_owned())
        };
        let count = archive.chosen_tops().count() as u64;

        let only = archive.only_top().filter(|_| count == 0);

        if let Some(only) = only {
            return Coming {
                names: vec![(named(&only.name, only.is_folder), only.is_folder)],
                others: 0,
                count,
            };
        }

        if self.prefs.new_folder {
            let path = archive.path.as_deref().unwrap_or(Path::new(""));
            let name = name_without_ending(name_of(path).as_ref());

            return Coming {
                names: vec![(named(&name.to_string_lossy(), true), true)],
                others: 0,
                count,
            };
        }

        let named_as = |node: &Arc<Node>| (named(&node.name, node.is_folder), node.is_folder);
        let (names, all): (Vec<_>, usize) = if count > 0 {
            (
                archive
                    .chosen_tops()
                    .take(MOST_NAMED)
                    .map(named_as)
                    .collect(),
                count as usize,
            )
        } else {
            let roots = &archive.tree.roots;

            (
                roots
                    .iter()
                    .take(MOST_NAMED)
                    .map(|id| named_as(&archive.tree.nodes[*id]))
                    .collect(),
                roots.len(),
            )
        };

        Coming {
            others: all - names.len(),
            names,
            count,
        }
    }

    pub fn bytes_needed(&self) -> u64 {
        let archive = self.shown();

        if archive.chosen.is_empty() {
            archive.tree.summary.unpacked_bytes
        } else {
            archive.chosen_bytes
        }
    }

    pub fn has_no_room(&self) -> bool {
        self.seen_there()
            .is_some_and(|there| there.free > 0 && self.bytes_needed() > there.free)
    }
}

impl Archive {
    pub fn only_top(&self) -> Option<&Node> {
        match self.tree.roots.as_slice() {
            [only] => Some(&self.tree.nodes[*only]),
            _ => None,
        }
    }
}

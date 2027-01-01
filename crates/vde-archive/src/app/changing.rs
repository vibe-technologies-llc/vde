use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use vde_packing::Change;
use vde_toolkit::{Desk, widgets::TabId};
use vde_work::{is_a_name, name_of};

use super::{ActiveDialog, Archive, ArchiveApp, Binned, Ended, Message, Naming};
use crate::{words, worker};

impl ArchiveApp {
    pub(super) fn confirm_new_folder(&mut self, desk: &mut Desk<Message>) {
        if let Some(ActiveDialog::NewFolder(name)) = self.dialog.take() {
            let trimmed = name.trim();

            if can_be_a_name(trimmed) {
                let folder = self.shown().folder.join(trimmed);

                self.change(
                    self.tabs.focused().id,
                    vec![Change::NewFolder(folder.clone())],
                    (words::status_folder_made(), vec![folder]),
                    desk,
                );
            }
        }
    }

    pub(super) fn start_rename(&mut self, desk: &mut Desk<Message>) {
        if Self::says_why_not(self.shown().why_it_cannot_be_changed(), desk) {
            return;
        }

        let archive = self.shown_mut();

        archive.naming = archive.only_chosen().map(|node| Naming {
            path: node.path.clone(),
            typed: node.name.clone(),
            selects: Path::new(&node.name)
                .file_stem()
                .filter(|_| !node.is_folder)
                .map_or(node.name.len(), OsStr::len),
        });
    }

    pub(super) fn take_the_name(&mut self, desk: &mut Desk<Message>) {
        let Some(Naming { path, typed, .. }) = self.shown_mut().naming.take() else {
            return;
        };
        let typed = typed.trim();

        if typed == name_of(&path) {
            return;
        }

        if !can_be_a_name(typed) {
            desk.say(words::status_no_name());
            return;
        }

        let to = path.with_file_name(typed);

        self.change(
            self.tabs.focused().id,
            vec![Change::Rename {
                from: path,
                to: to.clone(),
            }],
            (words::status_renamed(), vec![to]),
            desk,
        );
    }

    pub(super) fn delete(&mut self, desk: &mut Desk<Message>) {
        let chosen = self.shown().chosen_paths();

        if !chosen.is_empty() && !Self::says_why_not(self.shown().why_it_cannot_be_changed(), desk)
        {
            self.change(
                self.tabs.focused().id,
                vec![Change::Remove(chosen)],
                (words::status_removed(), Vec::new()),
                desk,
            );
        }
    }

    pub(super) fn add(
        &mut self,
        tab: TabId,
        sources: Vec<PathBuf>,
        into: PathBuf,
        desk: &mut Desk<Message>,
    ) {
        let hindrance = self
            .open
            .get(&tab)
            .and_then(Archive::why_it_cannot_be_changed);

        if sources.is_empty() || Self::says_why_not(hindrance, desk) {
            return;
        }

        let added = sources
            .iter()
            .filter_map(|source| Some(into.join(source.file_name()?)))
            .collect();

        self.change(
            tab,
            vec![Change::Add { sources, into }],
            (words::status_added(), added),
            desk,
        );
    }

    pub(super) fn dropped(&mut self, paths: Vec<PathBuf>, into: PathBuf, desk: &mut Desk<Message>) {
        if !self.was_dragged_out(&paths) {
            self.add(self.tabs.focused().id, paths, into, desk);
        }
    }

    pub(super) fn archive_binned(&mut self, path: &Path, binned: Binned, desk: &mut Desk<Message>) {
        let known = self
            .open
            .iter()
            .find(|(_, archive)| archive.path.as_deref() == Some(path))
            .map(|(tab, _)| *tab);

        if let Some(tab) = known {
            self.empties(tab, Ended::Binned(binned), desk);
        }
    }

    pub(super) fn empties(&mut self, tab: TabId, ended: Ended, desk: &Desk<Message>) {
        let archive = Archive {
            ended: Some(ended),
            ..Archive::default()
        };

        if let Some(named) = self.tabs.tab_mut(tab) {
            named.rename(&archive.title());
        }

        self.open.insert(tab, archive);
        self.focused_is_another(desk);
    }

    pub(super) fn undo_last(&mut self, desk: &mut Desk<Message>) {
        let archive = self.shown_mut();

        let binned = match &mut archive.ended {
            Some(Ended::Binned(binned)) => Some(binned.clone()),
            Some(Ended::Extracted { binned, .. }) => binned.take(),
            _ => None,
        };

        if let Some(binned) = binned.or_else(|| archive.last_undo.take()) {
            if matches!(archive.ended, Some(Ended::Binned(_))) {
                archive.ended = None;
            }

            worker::undo_bin(binned, self.bin.clone(), desk.post());
        }
    }

    pub(super) fn can_still_undo(&mut self, binned: Binned) {
        let archive = self.shown_mut();

        if archive.is_empty() && archive.ended.is_none() {
            archive.ended = Some(Ended::Binned(binned));
        } else {
            archive.last_undo.get_or_insert(binned);
        }
    }
}

pub fn can_be_a_name(name: &str) -> bool {
    is_a_name(OsStr::new(name)) && !name.contains('\\')
}

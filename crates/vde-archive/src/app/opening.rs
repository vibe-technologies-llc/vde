use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use vde_core::Secret;
use vde_toolkit::{Desk, widgets::TabId};

use super::{Archive, ArchiveApp, FaultKind, Launch, LockedState, Message, archive::Stop, view};
use crate::{
    prefs::AtTheStart,
    tree::Kinded,
    worker::{self, ArchiveMeta, ScanOutcome},
};

impl ArchiveApp {
    pub(super) fn starts(&mut self, read: AtTheStart, desk: &Desk<Message>) {
        let launch = std::mem::replace(&mut self.launch, Launch::Empty);

        self.prefs = read.prefs;
        self.downloads = read.folder;
        self.places = read.places;

        match launch {
            Launch::Empty => {}
            Launch::Open(path) => self.open_archive(path, desk),

            Launch::Pack(sources) => {
                worker::look_at_sources(sources, Message::Compresses, desk.post());
            }

            #[cfg(test)]
            Launch::MadeUp => {}
        }
    }

    pub(super) fn open_archive(&mut self, path: PathBuf, desk: &Desk<Message>) {
        self.own.step_back();

        let known = self
            .open
            .iter()
            .find(|(_, archive)| archive.path.as_ref() == Some(&path))
            .map(|(tab, _)| *tab);

        if let Some(tab) = known {
            self.tabs.focus(tab);
            self.looks_there(desk);
            return;
        }

        let tab = if self.shown().is_empty() && self.shown().working.is_none() {
            self.tabs.focused().id
        } else {
            self.open_a_tab(Archive::default())
        };

        worker::remember(path.clone());
        self.fill(tab, Archive::of(path), desk);
    }

    pub(super) fn reopen(&mut self, path: PathBuf, desk: &Desk<Message>) {
        let known = self
            .open
            .iter()
            .find(|(_, archive)| archive.path.as_ref() == Some(&path))
            .map(|(tab, _)| *tab);

        match known {
            Some(tab) => self.read_anew(tab, desk),
            None => self.open_archive(path, desk),
        }
    }

    pub(super) fn fill(&mut self, tab: TabId, archive: Archive, desk: &Desk<Message>) {
        if let Some(named) = self.tabs.tab_mut(tab) {
            named.rename(&archive.title());
        }

        self.open.insert(tab, archive);
        self.read_anew(tab, desk);
        self.looks_there(desk);
    }

    pub(super) fn read_anew(&mut self, tab: TabId, desk: &Desk<Message>) {
        let kinds = Arc::clone(&self.kinds);
        let Some(archive) = self.open.get_mut(&tab) else {
            return;
        };
        let Some(path) = archive.path.clone() else {
            return;
        };

        let stop = Stop::default();
        let heeded = stop.shared();

        archive.close_preview();
        archive.scan_id = worker::next_work_number();
        archive.scan_stop = Some(stop);
        archive.scanning = true;
        archive.is_read_anew = true;
        archive.fault = None;
        worker::scan_archive(
            archive.scan_id,
            path,
            archive.password.clone(),
            kinds,
            heeded,
            desk.post(),
        );
    }

    fn scanned(&mut self, id: u64) -> Option<&mut Archive> {
        self.open
            .values_mut()
            .find(|archive| archive.scanning && archive.scan_id == id)
    }

    pub(super) fn learnt_about(&mut self, id: u64, meta: ArchiveMeta) {
        if let Some(archive) = self.scanned(id) {
            archive.kind = Some(meta.kind);
            archive.archive_bytes = meta.archive_bytes;
        }
    }

    pub(super) fn more_was_listed(&mut self, id: u64, batch: Vec<Kinded>, desk: &Desk<Message>) {
        if let Some(archive) = self.scanned(id) {
            archive.begins_anew();
            archive.tree.insert_batch(batch);

            if archive.tree.is_worth_showing_anew() {
                archive.arrange(desk);
            }
        }
    }

    pub(super) fn listing_finished(
        &mut self,
        id: u64,
        outcome: ScanOutcome,
        desk: &mut Desk<Message>,
    ) {
        let Some(archive) = self.scanned(id) else {
            return;
        };

        archive.scanning = false;
        archive.scan_stop = None;
        archive.begins_anew();
        archive.fault = fault_of(&outcome);

        match outcome {
            ScanOutcome::LockedNamesHidden => archive.locked = Some(LockedState::of_names()),

            ScanOutcome::WrongPassword => {
                let locked = archive.locked.get_or_insert_with(LockedState::of_names);

                locked.is_wrong = true;
                locked.is_checked = false;
                archive.password = None;
                desk.give_the_keys_to_a_field(view::PASSWORD_KEY);
            }

            _ => {
                let is_locked =
                    archive.tree.summary.has_locked_entries && archive.password.is_none();

                archive.locked = is_locked.then(LockedState::default);
                archive.leaves_folders_that_are_gone();
                archive.arrange(desk);
            }
        }
    }

    pub(super) fn unlock(&mut self, desk: &Desk<Message>) {
        let tab = self.tabs.focused().id;
        let archive = self.shown_mut();
        let Some(locked) = archive
            .locked
            .as_mut()
            .filter(|locked| !locked.typed.is_empty() && !locked.is_checked)
        else {
            return;
        };

        locked.is_checked = true;

        let typed = locked.typed.clone();
        let of_entry = archive
            .tree
            .smallest_locked()
            .map(|node| (node.path.clone(), node.size))
            .filter(|_| !locked.names_hidden);

        match (of_entry, archive.path.clone()) {
            (Some(entry), Some(path)) => {
                worker::check_password((path, entry), typed, desk.post());
            }

            _ => {
                archive.password = Some(typed);
                self.read_anew(tab, desk);
            }
        }
    }

    pub(super) fn password_was_checked(&mut self, path: &Path, password: Secret, is_right: bool) {
        let checked = self
            .open
            .values_mut()
            .find(|archive| archive.path.as_deref() == Some(path));
        let Some(archive) = checked else {
            return;
        };

        if is_right {
            archive.password = Some(password);
            archive.locked = None;
        } else if let Some(locked) = &mut archive.locked {
            locked.is_wrong = true;
            locked.is_checked = false;
        }
    }
}

impl LockedState {
    fn of_names() -> Self {
        Self {
            names_hidden: true,
            ..Self::default()
        }
    }
}

impl Archive {
    fn begins_anew(&mut self) {
        if std::mem::take(&mut self.is_read_anew) {
            self.to_choose.extend(self.chosen_paths());
            self.tree.clear();
            self.photos = None;
        }
    }
}

fn fault_of(outcome: &ScanOutcome) -> Option<FaultKind> {
    Some(match outcome {
        ScanOutcome::Done | ScanOutcome::LockedNamesHidden | ScanOutcome::WrongPassword => {
            return None;
        }

        ScanOutcome::Damaged => FaultKind::Damaged,
        ScanOutcome::UnsafeNames => FaultKind::UnsafeNames,
        ScanOutcome::Rar => FaultKind::Rar,
        ScanOutcome::NotAnArchive => FaultKind::NotAnArchive,
        ScanOutcome::UnknownMethod => FaultKind::UnknownMethod,
        ScanOutcome::Failed(why) => FaultKind::Other(Arc::clone(why)),
    })
}

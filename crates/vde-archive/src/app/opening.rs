use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use vde_core::Secret;
use vde_packing::Listed;
use vde_toolkit::{Chosen, Desk};

use super::{ArchiveApp, FaultKind, Launch, LockedState, Message, Stage};
use crate::{
    prefs::AtTheStart,
    worker::{self, ArchiveMeta, ScanOutcome},
};

impl ArchiveApp {
    pub(super) fn starts(&mut self, read: AtTheStart, desk: &Desk<Message>) {
        let launch = std::mem::replace(&mut self.launch, Launch::Empty);

        self.prefs = read.prefs;
        self.default_folder = read.folder.clone();

        if self.stage != Stage::Empty {
            return;
        }

        self.target_folder = read.folder;

        match launch {
            Launch::Empty => {}
            Launch::Open { path, inside } => self.open_archive(path, inside, desk),
            Launch::Pack(sources) => self.begin_new_archive(sources, desk),

            #[cfg(test)]
            Launch::MadeUp => {}
        }
    }

    pub(super) fn open_archive(&mut self, path: PathBuf, inside: bool, desk: &Desk<Message>) {
        if let Some(stop) = self.scan_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }

        self.scan_id += 1;

        let target = path
            .parent()
            .map_or_else(|| self.default_folder.clone(), Path::to_path_buf);

        self.path = Some(path.clone());
        self.kind = None;
        self.archive_bytes = 0;
        self.target_folder = target.clone();
        self.free_bytes = 0;
        self.close_preview();
        self.forget_the_arranging();
        self.tree.clear();
        self.chosen = Chosen::default();
        self.search.clear();
        self.thumbs.clear();
        self.locked = None;
        self.done = None;
        self.fault = None;
        self.scanning = true;
        self.open_inside_requested = inside || self.prefs.open_inside;
        self.set_stage(if self.open_inside_requested {
            Stage::Inside
        } else {
            Stage::Card
        });

        let stop = Arc::new(AtomicBool::new(false));

        self.scan_stop = Some(Arc::clone(&stop));
        worker::scan_archive(self.scan_id, path, target, None, stop, desk.post());
    }

    pub(super) fn rescan_with_password(&mut self, desk: &Desk<Message>) {
        let Some(path) = self.path.clone() else {
            return;
        };

        if let Some(stop) = self.scan_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }

        self.scan_id += 1;
        self.forget_the_arranging();
        self.tree.clear();
        self.chosen = Chosen::default();
        self.thumbs.clear();
        self.scanning = true;

        let password = self.active_password();
        let stop = Arc::new(AtomicBool::new(false));

        self.scan_stop = Some(Arc::clone(&stop));
        worker::scan_archive(
            self.scan_id,
            path,
            self.target_folder.clone(),
            password,
            stop,
            desk.post(),
        );
    }

    pub(super) fn learnt_about(&mut self, meta: ArchiveMeta) {
        self.kind = Some(meta.kind);
        self.archive_bytes = meta.archive_bytes;
        self.free_bytes = meta.free_bytes;
    }

    pub(super) fn more_was_listed(&mut self, batch: Vec<Listed>, desk: &Desk<Message>) {
        let was_empty = self.tree.nodes.is_empty();

        self.tree.insert_batch(batch);

        if was_empty {
            self.tree.expand_first_level();
        }

        if self.tree.is_worth_showing_anew() {
            self.arrange(desk);
        }
    }

    pub(super) fn listing_finished(&mut self, outcome: ScanOutcome, desk: &Desk<Message>) {
        self.scanning = false;
        self.scan_stop = None;

        match outcome {
            ScanOutcome::Done { thumbs } => {
                self.thumbs = thumbs;
                self.tree.expand_first_level();
                self.arrange(desk);

                if self.tree.summary.has_locked_entries && self.active_password().is_none() {
                    self.locked = Some(LockedState {
                        names_hidden: false,
                        secret: Secret::default(),
                        show_password: false,
                        is_wrong: false,
                    });
                } else if let Some(locked) = &mut self.locked {
                    locked.is_wrong = false;
                    locked.names_hidden = false;
                }

                if self.open_inside_requested
                    && !self
                        .locked
                        .as_ref()
                        .is_some_and(|locked| locked.names_hidden)
                {
                    self.set_stage(Stage::Inside);
                }
            }

            ScanOutcome::LockedNamesHidden => {
                self.locked = Some(LockedState {
                    names_hidden: true,
                    secret: Secret::default(),
                    show_password: false,
                    is_wrong: false,
                });
                self.set_stage(Stage::Card);
            }

            ScanOutcome::WrongPassword => {
                let locked = self.locked.get_or_insert_with(|| LockedState {
                    names_hidden: true,
                    secret: Secret::default(),
                    show_password: false,
                    is_wrong: true,
                });

                locked.is_wrong = true;
                self.set_stage(Stage::Card);
            }

            ScanOutcome::Damaged => {
                self.fault = Some(FaultKind::Damaged);
                self.set_stage(Stage::Fault);
            }

            ScanOutcome::UnsafeNames => {
                self.fault = Some(FaultKind::UnsafeNames);
                self.set_stage(Stage::Fault);
            }

            ScanOutcome::Rar => {
                self.fault = Some(FaultKind::Rar);
                self.set_stage(Stage::Fault);
            }

            ScanOutcome::NotAnArchive => {
                self.fault = Some(FaultKind::NotAnArchive);
                self.set_stage(Stage::Fault);
            }

            ScanOutcome::UnknownMethod => {
                self.fault = Some(FaultKind::UnknownMethod);
                self.set_stage(Stage::Fault);
            }

            ScanOutcome::Failed(why) => {
                self.fault = Some(FaultKind::Other(why));
                self.set_stage(Stage::Fault);
            }
        }
    }

    pub(super) fn look_inside(&mut self, desk: &mut Desk<Message>) {
        if let Some(locked) = &self.locked
            && locked.names_hidden
        {
            if locked.secret.is_empty() {
                return;
            }

            self.open_inside_requested = true;
            self.rescan_with_password(desk);
            return;
        }

        self.set_stage(Stage::Inside);
    }
}

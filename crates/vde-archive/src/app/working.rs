use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    thread,
};

use vde_core::Secret;
use vde_packing::Change;
use vde_toolkit::{Desk, Stay};
use vde_work::{Asked, Choosing, Wanted};

use super::{ArchiveApp, DoneState, FaultKind, LockedState, Message, Stage, Target, WorkingState};
use crate::{
    words,
    worker::{self, WorkOutcome},
};

impl ArchiveApp {
    pub(super) fn usual_target(&self) -> Target {
        Target {
            folder: self.target_folder.clone(),
            free_bytes: self.free_bytes,
        }
    }

    pub(super) fn start_unpack_work(
        &mut self,
        into: Target,
        chosen: Option<HashSet<PathBuf>>,
        desk: &mut Desk<Message>,
    ) {
        let Some(archive) = self.path.clone() else {
            return;
        };

        if self.working.is_some() {
            return;
        }

        if let Some(locked) = &self.locked
            && locked.secret.is_empty()
        {
            return;
        }

        let needed = chosen
            .as_ref()
            .map_or(self.tree.summary.unpacked_bytes, |chosen| {
                self.tree.bytes_within(chosen)
            });

        if needed > 0 && into.free_bytes > 0 && needed > into.free_bytes {
            self.fault = Some(FaultKind::NoRoom {
                needed,
                free: into.free_bytes,
            });
            self.set_stage(Stage::Fault);
            return;
        }

        let number = worker::next_work_number();
        let stop = Arc::new(AtomicBool::new(false));
        let behind = Arc::new(AtomicBool::new(false));
        let stay = stay_of(desk);
        let return_stage = self.stage;
        let move_to_bin = (self.prefs.move_to_bin && chosen.is_none()).then(|| self.bin.clone());

        self.working = Some(WorkingState {
            number,
            title: words::unpacking_title(self.archive_stem()),
            progress: None,
            stop: Arc::clone(&stop),
            behind: Arc::clone(&behind),
            return_stage,
            needed,
        });
        self.set_stage(Stage::Working);

        worker::start_unpack(
            number,
            archive,
            into.folder,
            chosen,
            self.active_password(),
            move_to_bin,
            stop,
            behind,
            stay,
            desk.post(),
        );
    }

    pub(super) fn start_pack_work(&mut self, desk: &mut Desk<Message>) {
        let Some(state) = self.new_archive.clone() else {
            return;
        };
        let trimmed = state.name.trim();

        if trimmed.is_empty() || trimmed.contains('/') || trimmed == "." || trimmed == ".." {
            return;
        }

        let file_name = format!("{trimmed}{}", state.format.ending());
        let password = (state.format.supports_password() && !state.password.is_empty())
            .then_some(state.password);
        let number = worker::next_work_number();
        let stop = Arc::new(AtomicBool::new(false));
        let behind = Arc::new(AtomicBool::new(false));
        let stay = stay_of(desk);

        self.working = Some(WorkingState {
            number,
            title: words::packing_title(trimmed),
            progress: None,
            stop: Arc::clone(&stop),
            behind: Arc::clone(&behind),
            return_stage: Stage::NewArchive,
            needed: self.tree.summary.unpacked_bytes,
        });
        self.set_stage(Stage::Working);

        worker::start_pack(
            number,
            state.sources,
            state.save_in,
            file_name,
            state.format,
            state.level,
            password,
            stop,
            behind,
            stay,
            desk.post(),
        );
    }

    pub(super) fn start_edit_work(
        &mut self,
        changes: Vec<Change>,
        summary: String,
        desk: &mut Desk<Message>,
    ) {
        let Some(archive) = self.path.clone() else {
            return;
        };

        if !self.can_edit() || self.working.is_some() {
            return;
        }

        let number = worker::next_work_number();
        let stop = Arc::new(AtomicBool::new(false));
        let behind = Arc::new(AtomicBool::new(false));

        self.working = Some(WorkingState {
            number,
            title: words::editing_title(self.archive_stem()),
            progress: None,
            stop: Arc::clone(&stop),
            behind: Arc::clone(&behind),
            return_stage: Stage::Inside,
            needed: self.tree.summary.unpacked_bytes,
        });
        self.set_stage(Stage::Working);

        worker::start_edit(
            number,
            archive,
            changes,
            self.active_password(),
            summary,
            self.bin.clone(),
            stop,
            behind,
            stay_of(desk),
            desk.post(),
        );
    }

    pub(super) fn choose_where_to_unpack(&self, entries: Vec<PathBuf>, desk: &Desk<Message>) {
        let choosing = Choosing {
            title: words::choose_folder_title().to_owned(),
            accept: Some(words::unpack().to_owned()),
            wanted: Wanted::Folders { several: false },
            folder: Some(self.target_folder.clone()),
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                && let Some(folder) = chosen.paths.into_iter().next()
                && let Some(first) = entries.into_iter().next()
            {
                let free_bytes = worker::free_space(&folder);

                post.send(Message::UnpackSingleTo(
                    first,
                    Target { folder, free_bytes },
                ));
            }
        });
    }

    pub(super) fn test_archive(&mut self, desk: &mut Desk<Message>) {
        let Some(archive) = self.path.clone() else {
            return;
        };

        if self.working.is_some() {
            return;
        }

        let number = worker::next_work_number();
        let stop = Arc::new(AtomicBool::new(false));
        let behind = Arc::new(AtomicBool::new(false));

        self.working = Some(WorkingState {
            number,
            title: words::testing_title(self.archive_stem()),
            progress: None,
            stop: Arc::clone(&stop),
            behind: Arc::clone(&behind),
            return_stage: self.stage,
            needed: self.tree.summary.unpacked_bytes,
        });
        self.set_stage(Stage::Working);
        worker::start_test(
            number,
            archive,
            self.active_password(),
            stop,
            behind,
            stay_of(desk),
            desk.post(),
        );
    }

    pub(super) fn work_finished(
        &mut self,
        number: u64,
        outcome: WorkOutcome,
        desk: &mut Desk<Message>,
    ) {
        let Some(working) = self.working.take_if(|working| working.number == number) else {
            return;
        };

        self.dialog = None;

        match outcome {
            WorkOutcome::Unpacked {
                result_path,
                into,
                files,
                left_out,
                binned_archive,
            } => {
                let can_bin_archive = binned_archive.is_none() && self.path.is_some();

                self.done = Some(DoneState {
                    is_unpack: true,
                    result_path,
                    into,
                    files,
                    size: 0,
                    left_out,
                    binned_archive,
                    can_bin_archive,
                });
                self.set_stage(Stage::Done);
            }

            WorkOutcome::Packed {
                archive,
                into,
                size,
                left_out,
            } => {
                self.new_archive = None;
                self.done = Some(DoneState {
                    is_unpack: false,
                    result_path: archive,
                    into,
                    files: 0,
                    size,
                    left_out,
                    binned_archive: None,
                    can_bin_archive: false,
                });
                self.set_stage(Stage::Done);
            }

            WorkOutcome::Tested { files } => {
                self.tested_files = files;
                self.set_stage(Stage::Tested);
            }

            WorkOutcome::Edited {
                archive,
                undo,
                summary,
            } => {
                let locked = self.locked.take();

                self.last_undo = Some((undo, archive.clone()));
                desk.say(summary);
                self.open_archive(archive, true, desk);

                if locked.is_some() {
                    self.locked = locked;
                    self.rescan_with_password(desk);
                }
            }

            WorkOutcome::WrongPassword => {
                let locked = self.locked.get_or_insert_with(|| LockedState {
                    names_hidden: false,
                    secret: Secret::default(),
                    show_password: false,
                    is_wrong: true,
                });

                locked.is_wrong = true;
                self.set_stage(Stage::Card);
            }

            WorkOutcome::NeedsPassword => {
                self.locked.get_or_insert_with(|| LockedState {
                    names_hidden: false,
                    secret: Secret::default(),
                    show_password: false,
                    is_wrong: false,
                });
                self.set_stage(Stage::Card);
            }

            WorkOutcome::NoRoom { needed, free } => {
                self.fault = Some(FaultKind::NoRoom {
                    needed: needed.max(working.needed),
                    free,
                });
                self.set_stage(Stage::Fault);
            }

            WorkOutcome::Damaged => {
                self.fault = Some(FaultKind::Damaged);
                self.set_stage(Stage::Fault);
            }

            WorkOutcome::UnsafeNames => {
                self.fault = Some(FaultKind::UnsafeNames);
                self.set_stage(Stage::Fault);
            }

            WorkOutcome::NameTaken(name) => {
                desk.say(words::status_name_taken(name));
                self.set_stage(working.return_stage);
            }

            WorkOutcome::Stopped => {
                self.set_stage(working.return_stage);
            }

            WorkOutcome::Failed(why) => {
                self.fault = Some(FaultKind::Other(why));
                self.set_stage(Stage::Fault);
            }
        }
    }
}

pub(super) fn stay_of(desk: &mut Desk<Message>) -> Option<Arc<Stay>> {
    desk.door()
        .and_then(|door| door.stays_without_a_window())
        .map(Arc::new)
}

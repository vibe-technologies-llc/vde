use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

use vde_packing::Change;
use vde_toolkit::{Desk, Stay, widgets::TabId};
use vde_work::name_of;

use super::{
    Archive, ArchiveApp, Binned, Ended, Extraction, FaultKind, LockedState, Message, Where,
    WorkingState, folder_of, reach::Reach,
};
use crate::{
    words,
    worker::{self, WorkOutcome, WorkProgress},
};

impl Archive {
    pub(super) fn begins_to_work(&mut self, working: WorkingState) {
        self.working = Some(working);
        self.ended = None;
    }
}

impl ArchiveApp {
    pub(super) fn extract(&mut self, to: &Where, is_binned_after: bool, desk: &mut Desk<Message>) {
        let archive = self.shown();

        if Self::says_why_not(archive.why_nothing_comes_out(), desk) {
            return;
        }

        let Some(here) = archive.path.as_deref().map(folder_of) else {
            return;
        };
        let chosen = archive.chosen_paths();

        let extraction = Extraction {
            tab: self.tabs.focused().id,
            is_binned_after: is_binned_after || self.prefs.move_to_bin && chosen.is_empty(),
            entries: (!chosen.is_empty()).then_some(chosen),
            into: self.destination().to_path_buf(),
            in_a_new_folder: self.prefs.new_folder,
        };

        match to {
            Where::There => self.extract_into(extraction, desk),

            Where::Here => self.extract_into(
                Extraction {
                    into: here,
                    ..extraction
                },
                desk,
            ),

            Where::Choose => self.choose_a_folder(
                &here,
                move |into| Message::ExtractInto(Extraction { into, ..extraction }),
                desk,
            ),
        }
    }

    pub(super) fn extract_into(&mut self, extraction: Extraction, desk: &mut Desk<Message>) {
        let Extraction {
            tab,
            entries,
            into,
            in_a_new_folder,
            is_binned_after,
        } = extraction;
        let bin = is_binned_after.then(|| self.bin.clone());
        let Some(archive) = self.open.get_mut(&tab) else {
            return;
        };
        let Some(path) = archive.path.clone() else {
            return;
        };

        if Self::says_why_not(archive.why_nothing_comes_out(), desk) {
            return;
        }

        archive.into = Some(into.clone());

        let needed = entries
            .as_ref()
            .map_or(archive.tree.summary.unpacked_bytes, |entries| {
                entries
                    .iter()
                    .filter_map(|entry| archive.tree.id_of(entry))
                    .fold(0, |sum, id| sum.saturating_add(archive.tree.nodes[id].size))
            });
        let working = WorkingState {
            reach: Some(Rc::new(RefCell::new(Reach::of_the(entries.clone())))),
            needed,
            ..WorkingState::begun(words::unpacking_to(name_of(&into)), Some(into.clone()))
        };

        worker::start_unpack(
            working.number,
            path,
            (into, in_a_new_folder),
            (entries, needed),
            archive.password.clone(),
            bin,
            working.stop.clone(),
            working.behind.clone(),
            stay_of(desk),
            desk.post(),
        );
        archive.begins_to_work(working);
        self.looks_there(desk);
    }

    pub(super) fn change(
        &mut self,
        tab: TabId,
        changes: Vec<Change>,
        (summary, to_choose): (&str, Vec<PathBuf>),
        desk: &mut Desk<Message>,
    ) {
        let bin = self.bin.clone();
        let Some(archive) = self.open.get_mut(&tab) else {
            return;
        };
        let Some(path) = archive
            .path
            .clone()
            .filter(|_| archive.why_it_cannot_be_changed().is_none())
        else {
            return;
        };

        let working = WorkingState::begun(words::editing_title(name_of(&path)), None);

        worker::start_edit(
            working.number,
            path,
            changes,
            archive.password.clone(),
            summary.to_owned(),
            bin,
            working.stop.clone(),
            working.behind.clone(),
            stay_of(desk),
            desk.post(),
        );
        archive.to_choose = to_choose;
        archive.begins_to_work(working);
    }

    pub(super) fn test_archive(&mut self, desk: &mut Desk<Message>) {
        let archive = self.shown_mut();

        if Self::says_why_not(archive.why_nothing_comes_out(), desk) {
            return;
        }

        let Some(path) = archive.path.clone() else {
            return;
        };
        let working = WorkingState::begun(words::testing_title(name_of(&path)), None);

        worker::start_test(
            working.number,
            path,
            archive.password.clone(),
            working.stop.clone(),
            working.behind.clone(),
            stay_of(desk),
            desk.post(),
        );
        archive.begins_to_work(working);
    }

    pub(super) fn goes_on(&mut self, number: u64, progress: WorkProgress) {
        let Some(tab) = self.tab_of_the_work(number) else {
            return;
        };
        let Some(archive) = self.open.get_mut(&tab) else {
            return;
        };
        let Some(working) = &mut archive.working else {
            return;
        };
        let heard = progress.heard;

        if let Some(reach) = &working.reach {
            reach.borrow_mut().hears(&archive.tree, &progress.written);
        }

        working.progress = Some(progress);

        let (done, whole) = working.done_and_whole();

        working.pace.hears(heard, done, whole);

        let percent = working.percent();

        if let Some(tab) = self.tabs.tab_mut(tab) {
            tab.reached(percent);
        }
    }

    pub(super) fn tab_of_the_work(&self, number: u64) -> Option<TabId> {
        self.open
            .iter()
            .find(|(_, archive)| {
                archive
                    .working
                    .as_ref()
                    .is_some_and(|working| working.number == number)
            })
            .map(|(tab, _)| *tab)
    }

    pub(super) fn work_finished(
        &mut self,
        number: u64,
        outcome: WorkOutcome,
        desk: &mut Desk<Message>,
    ) {
        let working = self.open.iter_mut().find_map(|(tab, archive)| {
            archive
                .working
                .take_if(|working| working.number == number)
                .map(|_| *tab)
        });
        let Some(tab) = working else {
            return;
        };

        if let Some(tab) = self.tabs.tab_mut(tab) {
            tab.reached(None);
        }

        if matches!(self.dialog, Some(super::ActiveDialog::CloseWhileWorking(_))) {
            self.dialog = None;
        }

        match outcome {
            WorkOutcome::Unpacked {
                results,
                into,
                files,
                left_out,
                binned_archive,
            } => self.came_out(
                tab,
                (results, into),
                (files, left_out),
                binned_archive,
                desk,
            ),

            WorkOutcome::Packed {
                archive,
                size,
                left_out,
                ..
            } => {
                let ended = Ended::Packed {
                    archive: archive.clone(),
                    size,
                    left_out,
                };
                let made = Archive {
                    ended: Some(ended),
                    ..Archive::of(archive)
                };

                self.fill(tab, made, desk);
            }

            WorkOutcome::Tested { files } => self.ends(tab, Some(Ended::Tested { files })),

            WorkOutcome::Edited {
                archive: path,
                undo,
                summary,
            } => {
                desk.say(summary);

                if let Some(archive) = self.open.get_mut(&tab) {
                    archive.last_undo = Some(Binned {
                        archive: path,
                        done: undo,
                    });
                }

                self.read_anew(tab, desk);
            }

            WorkOutcome::WrongPassword | WorkOutcome::NeedsPassword => {
                if let Some(archive) = self.open.get_mut(&tab) {
                    archive.password = None;
                    archive.locked = Some(LockedState {
                        is_wrong: matches!(outcome, WorkOutcome::WrongPassword),
                        ..LockedState::default()
                    });
                }
            }

            WorkOutcome::NoRoom { needed, free } => {
                self.fails(tab, FaultKind::NoRoom { needed, free }, desk);
            }

            WorkOutcome::Damaged => self.fails(tab, FaultKind::Damaged, desk),
            WorkOutcome::UnsafeNames => self.fails(tab, FaultKind::UnsafeNames, desk),
            WorkOutcome::Failed(why) => self.fails(tab, FaultKind::Other(why), desk),
            WorkOutcome::NameTaken(name) => desk.say(words::status_name_taken(name)),
            WorkOutcome::Stopped => {}
        }
    }

    fn came_out(
        &mut self,
        tab: TabId,
        (results, into): (Vec<PathBuf>, PathBuf),
        (files, left_out): (u64, u64),
        binned: Option<Vec<vde_work::Done>>,
        desk: &Desk<Message>,
    ) {
        let path = self.open.get(&tab).and_then(|archive| archive.path.clone());
        let binned = binned
            .zip(path)
            .map(|(done, archive)| Binned { archive, done });
        let is_binned = binned.is_some();

        let ended = Ended::Extracted {
            results,
            into,
            files,
            left_out,
            binned,
        };

        if is_binned {
            self.empties(tab, ended, desk);
        } else {
            self.ends(tab, Some(ended));
        }

        self.looks_there(desk);
    }

    fn ends(&mut self, tab: TabId, ended: Option<Ended>) {
        if let Some(archive) = self.open.get_mut(&tab) {
            archive.ended = ended;
        }
    }

    fn fails(&mut self, tab: TabId, fault: FaultKind, desk: &Desk<Message>) {
        self.ends(tab, Some(Ended::Failed(fault)));
        self.looks_there(desk);
    }
}

pub(super) fn stay_of(desk: &mut Desk<Message>) -> Option<Arc<Stay>> {
    desk.door()
        .and_then(|door| door.stays_without_a_window())
        .map(Arc::new)
}

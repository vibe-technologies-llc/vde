use std::{ffi::OsStr, path::PathBuf};

use vde_packing::Change;
use vde_toolkit::Desk;
use vde_work::{Done, is_a_name};

use super::{ActiveDialog, ArchiveApp, Message, Stage};
use crate::{
    words,
    worker::{self},
};

impl ArchiveApp {
    pub(super) fn confirm_new_folder(&mut self, desk: &mut Desk<Message>) {
        if let Some(ActiveDialog::NewFolder(name)) = self.dialog.take() {
            let trimmed = name.trim();

            if can_be_a_name(trimmed) {
                let folder = self.current_drop_folder().join(trimmed);

                self.start_edit_work(
                    vec![Change::NewFolder(folder)],
                    words::status_folder_made().to_owned(),
                    desk,
                );
            }
        }
    }

    pub(super) fn confirm_rename(&mut self, desk: &mut Desk<Message>) {
        if let Some(ActiveDialog::Rename { from, name }) = self.dialog.take() {
            let trimmed = name.trim();

            if can_be_a_name(trimmed) {
                let to = from
                    .parent()
                    .map_or_else(|| PathBuf::from(trimmed), |parent| parent.join(trimmed));

                if to != from {
                    self.start_edit_work(
                        vec![Change::Rename { from, to }],
                        words::status_renamed().to_owned(),
                        desk,
                    );
                }
            }
        }
    }

    pub(super) fn delete(&mut self, paths: Vec<PathBuf>, desk: &mut Desk<Message>) {
        if !paths.is_empty() && self.can_edit() {
            self.tree.untick_all();
            self.start_edit_work(
                vec![Change::Remove(paths)],
                words::status_removed().to_owned(),
                desk,
            );
        }
    }

    pub(super) fn files_added(&mut self, sources: Vec<PathBuf>, desk: &mut Desk<Message>) {
        if !sources.is_empty() && self.can_edit() {
            let into = self.current_drop_folder();

            self.start_edit_work(
                vec![Change::Add { sources, into }],
                words::status_added().to_owned(),
                desk,
            );
        }
    }

    pub(super) fn dropped_inside(&mut self, paths: Vec<PathBuf>, desk: &mut Desk<Message>) {
        if !paths.is_empty() && !self.was_dragged_out(&paths) && self.can_edit() {
            let into = self.current_drop_folder();

            self.start_edit_work(
                vec![Change::Add {
                    sources: paths,
                    into,
                }],
                words::status_added().to_owned(),
                desk,
            );
        }
    }

    pub(super) fn archive_binned(&mut self, done: Vec<Done>, desk: &mut Desk<Message>) {
        if let Some(state) = &mut self.done {
            state.binned_archive = Some(done);
            state.can_bin_archive = false;
        } else {
            desk.say(words::status_binned());
            self.path = None;
            self.set_stage(Stage::Empty);
        }
    }

    pub(super) fn can_still_undo(&mut self, done: Vec<Done>, reopen: Option<PathBuf>) {
        match (reopen, &mut self.done) {
            (Some(archive), _) if self.last_undo.is_none() => {
                self.last_undo = Some((done, archive));
            }

            (None, Some(state)) => {
                state.binned_archive = Some(done);
                state.can_bin_archive = false;
            }

            _ => {}
        }
    }

    pub(super) fn undo_last(&mut self, desk: &mut Desk<Message>) {
        if let Some(state) = &mut self.done
            && let Some(done) = state.binned_archive.take()
        {
            state.can_bin_archive = true;
            worker::undo_bin(done, None, self.bin.clone(), desk.post());
        } else if let Some((done, archive)) = self.last_undo.take() {
            worker::undo_bin(done, Some(archive), self.bin.clone(), desk.post());
        }
    }
}

pub fn can_be_a_name(name: &str) -> bool {
    is_a_name(OsStr::new(name)) && !name.contains('\\')
}

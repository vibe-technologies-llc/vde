use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use vde_programs::{Openers, open};
use vde_toolkit::{Desk, Pick};
use vde_work::name_of;

use super::{ArchiveApp, Message, PreviewState, Stage};
use crate::{
    error::Failure,
    tree::Tick,
    worker::{self, PreviewContent},
};

impl ArchiveApp {
    pub(super) fn show_in_files(path: PathBuf) {
        thread::spawn(move || {
            let target = if path.is_dir() {
                path
            } else {
                path.parent().map_or(path.clone(), Path::to_path_buf)
            };

            if let Some(files) = vde_programs::own("vde-files") {
                let _ = open(&files, &[target], &[]);
            } else {
                let openers = Openers::load();
                let mimes = vde_programs::Mimes::load();

                if let Some(program) = openers.of(vde_programs::FOLDER, &mimes).first() {
                    let _ = open(program, &[target], &[]);
                }
            }
        });
    }

    pub(super) fn drag_out(&mut self, desk: &mut Desk<Message>) -> bool {
        let Some(archive) = self.path.clone() else {
            return false;
        };
        let dragged_paths = match self.stage {
            Stage::Inside => {
                let Some(focused_id) = self.focused_node_id() else {
                    return false;
                };
                let focused = &self.tree.nodes[focused_id];

                if focused.tick == Tick::All {
                    self.tree.chosen_paths()
                } else {
                    vec![focused.path.clone()]
                }
            }

            _ => return false,
        };

        if dragged_paths.is_empty() {
            return false;
        }

        let password = self.active_password();
        let icon = self.icons.folder_small.clone();
        let dragged_out = Arc::clone(&self.dragged_out);
        let post = desk.post();

        desk.carry_files_later(
            move || {
                let unpacked = worker::next_item_folder()
                    .map_err(|source| Failure::written(&archive, source))
                    .and_then(|folder| {
                        dragged_out.lock().push(folder.clone());
                        worker::extract_into(&folder, &archive, &dragged_paths, password.as_ref())
                    });

                unpacked.unwrap_or_else(|failure| {
                    post.send(Message::Status(failure.to_string()));
                    Vec::new()
                })
            },
            icon,
        );
        true
    }

    pub(super) fn handle_pick(&mut self, pick: Pick, desk: &mut Desk<Message>) {
        let count = self.tree.visible.len();

        match pick {
            Pick::Open(at) => {
                self.chosen.take(&Pick::Only(at), count);

                if let Some(row) = self.tree.visible.get(at) {
                    let node_id = row.node_id;
                    let is_folder = self.tree.nodes[node_id].is_folder;
                    let path = self.tree.nodes[node_id].path.clone();

                    if is_folder {
                        self.tree.toggle_expand(node_id, &self.search);
                    } else {
                        self.open_single_entry(path, desk);
                    }
                }
            }

            Pick::All => self.tree.tick_all_toggle(),
            Pick::Nothing => self.chosen.take(&Pick::Nothing, count),

            other => {
                self.chosen.take(&other, count);
            }
        }
    }

    pub(super) fn open_single_entry(&self, entry: PathBuf, desk: &Desk<Message>) {
        let Some(archive) = self.path.clone() else {
            return;
        };

        worker::open_entry(archive, entry, self.active_password(), desk.post());
    }

    pub(super) fn toggle_preview_for(&mut self, entry: PathBuf, desk: &Desk<Message>) {
        let is_shown = self
            .preview
            .as_ref()
            .is_some_and(|preview| preview.path == entry);

        self.close_preview();

        if is_shown {
            return;
        }

        let Some(archive) = self.path.clone() else {
            return;
        };

        self.preview_id += 1;

        let id = self.preview_id;

        self.preview = Some(PreviewState {
            id,
            name: name_of(&entry),
            path: entry.clone(),
            loading: true,
            content: PreviewContent::Unavailable,
        });

        let stop = Arc::new(AtomicBool::new(false));

        self.preview_stop = Some(Arc::clone(&stop));
        worker::load_preview(
            id,
            archive,
            entry,
            self.active_password(),
            stop,
            desk.post(),
        );
    }

    pub(super) fn close_preview(&mut self) -> bool {
        if let Some(stop) = self.preview_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }

        self.preview.take().is_some()
    }

    pub(super) fn current_drop_folder(&self) -> PathBuf {
        let Some(id) = self.focused_node_id() else {
            return PathBuf::new();
        };
        let node = &self.tree.nodes[id];

        if node.is_folder {
            node.path.clone()
        } else {
            node.path
                .parent()
                .map_or_else(PathBuf::new, Path::to_path_buf)
        }
    }

    pub(super) fn was_dragged_out(&self, paths: &[PathBuf]) -> bool {
        let folders = self.dragged_out.lock();

        paths
            .iter()
            .all(|path| folders.iter().any(|folder| path.starts_with(folder)))
    }
}

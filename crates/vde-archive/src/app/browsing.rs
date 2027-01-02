use std::{
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use jiff::ZonedDateTime;
use vde_programs::{Openers, open};
use vde_toolkit::{Desk, Pick};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{
    ActiveDialog, Archive, ArchiveApp, Ended, Hindrance, Message, PreviewState, Properties,
    archive::Stop, folder_of,
};
use crate::{
    tree::{Node, is_photo_previewable, is_text_previewable},
    view, words,
    worker::{self, PreviewContent},
};

impl ArchiveApp {
    pub(super) fn show_in_files(path: PathBuf) {
        thread::spawn(move || {
            if let Some(mut files) = vde_programs::own("vde-files") {
                files.command = files.command.replace("%f", "--show %f");

                let _ = open(&files, &[path], &[]);
            } else {
                let openers = Openers::load();
                let mimes = vde_programs::Mimes::load();

                if let Some(program) = openers.of(vde_programs::FOLDER, &mimes).first() {
                    let _ = open(program, &[folder_of(&path)], &[]);
                }
            }
        });
    }

    pub(super) fn drag_out(&mut self, desk: &mut Desk<Message>) -> bool {
        let archive = self.shown();
        let (Some(path), None) = (archive.path.clone(), &archive.locked) else {
            return false;
        };
        let dragged = archive.chosen_paths();

        if dragged.is_empty() {
            return false;
        }

        let password = archive.password.clone();
        let icon = archive
            .chosen_nodes()
            .next()
            .and_then(|node| self.icon_at(&node.kind, view::SIDE_OF_AN_ICON));
        let dragged_out = Arc::clone(&self.dragged_out);
        let post = desk.post();

        desk.carry_files_later(
            move || {
                let unpacked =
                    worker::unpacked_for_now(&path, &dragged, password.as_ref(), &|folder| {
                        dragged_out.lock().push(folder.to_path_buf());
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

    pub(super) fn copy(&self, desk: &mut Desk<Message>) {
        let archive = self.shown();
        let chosen = archive.chosen_paths();

        if archive.locked.is_some() {
            Self::says_why_not(Some(Hindrance::Locked), desk);
        } else if let Some(path) = archive.path.clone().filter(|_| !chosen.is_empty()) {
            worker::copy_out(path, chosen, archive.password.clone(), desk.post());
        }
    }

    pub(super) fn handle_pick(&mut self, pick: Pick, desk: &mut Desk<Message>) {
        if self.shown().naming.is_some() {
            self.take_the_name(desk);
        }

        let archive = self.shown_mut();
        let count = archive.tree.shown.len();
        let is_one_of_several = |at| archive.chosen.count() > 1 && archive.chosen.holds(at);

        match pick {
            Pick::Out => return archive.goes_up(desk),

            Pick::Open(at) | Pick::OpenElsewhere(at) => {
                if !is_one_of_several(at) {
                    archive.is_picked(&pick, count);
                }

                return self.open_what_is_chosen(desk);
            }

            Pick::Name(at) if archive.chosen.holds(at) => return self.start_rename(desk),
            Pick::Letter(letter) => archive.chooses_by_letter(letter),
            pick => archive.is_picked(&pick, count),
        }

        let archive = self.shown_mut();

        if !matches!(archive.ended, Some(Ended::Failed(_))) {
            archive.ended = None;
        }

        self.previews_what_is_chosen(desk);
    }

    fn previews_what_is_chosen(&mut self, desk: &Desk<Message>) {
        const LET_GO_ON: Duration = Duration::from_millis(70);

        let has_room = !self.is_narrow();
        let archive = self.shown_mut();

        let chosen = archive.only_chosen_file().filter(|node| {
            has_room
                && archive.looks_into_one_at_once()
                && (is_photo_previewable(&node.name) || is_text_previewable(&node.name))
        });

        let is_shown = archive
            .preview
            .as_ref()
            .is_some_and(|preview| chosen.is_some_and(|node| node.path == preview.path));

        if is_shown {
            return;
        }

        if chosen.is_some() && archive.locked.is_none() {
            self.show_a_preview(LET_GO_ON, desk);
        } else {
            archive.close_preview();
        }
    }

    fn open_what_is_chosen(&mut self, desk: &mut Desk<Message>) {
        let archive = self.shown_mut();

        if let Some(folder) = archive.only_chosen().filter(|node| node.is_folder) {
            let folder = folder.path.clone();

            archive.goes_to(folder, desk);
            return;
        }

        let files: Vec<PathBuf> = archive
            .chosen_nodes()
            .filter(|node| !node.is_folder)
            .map(|node| node.path.clone())
            .collect();

        if archive.locked.is_some() {
            Self::says_why_not(Some(Hindrance::Locked), desk);
            return;
        }

        if let Some(path) = &archive.path {
            for file in files {
                worker::open_entry(path.clone(), file, archive.password.clone(), desk.post());
            }
        }
    }

    pub(super) fn open_the_previewed(&self, desk: &Desk<Message>) {
        let archive = self.shown();

        if let (Some(path), Some(preview)) = (&archive.path, &archive.preview) {
            worker::open_entry(
                path.clone(),
                preview.path.clone(),
                archive.password.clone(),
                desk.post(),
            );
        }
    }

    pub(super) fn toggle_preview(&mut self, desk: &mut Desk<Message>) {
        if self.shown().locked.is_some() {
            Self::says_why_not(Some(Hindrance::Locked), desk);
        } else if !self.shown_mut().close_preview() {
            self.show_a_preview(Duration::ZERO, desk);
        }
    }

    fn show_a_preview(&mut self, waits: Duration, desk: &Desk<Message>) {
        let archive = self.shown_mut();
        let Some((entry, size, changed)) = archive
            .only_chosen_file()
            .map(|node| (node.path.clone(), node.size, node.last_changed()))
        else {
            return;
        };
        let Some(path) = archive.path.clone() else {
            return;
        };

        let id = worker::next_work_number();
        let stop = Stop::default();
        let heeded = stop.shared();

        archive.close_preview();
        archive.preview = Some(PreviewState {
            id,
            name: name_of(&entry),
            size,
            changed,
            path: entry.clone(),
            loading: true,
            content: PreviewContent::Unavailable,
        });
        archive.preview_stop = Some(stop);
        worker::load_preview(
            id,
            path,
            entry,
            archive.password.clone(),
            (heeded, waits),
            desk.post(),
        );
    }

    pub(super) fn was_dragged_out(&self, paths: &[PathBuf]) -> bool {
        let folders = self.dragged_out.lock();

        paths
            .iter()
            .all(|path| folders.iter().any(|folder| path.starts_with(folder)))
    }

    pub(super) fn tell_about_what_is_chosen(&mut self, desk: &Desk<Message>) {
        let archive = self.shown();

        if archive.chosen.is_empty() {
            self.tell_about_the_archive();
            return;
        }

        let Some(node) = archive.only_chosen() else {
            let facts = vec![
                (
                    words::fact_items().to_owned(),
                    common::items(archive.chosen.count() as u64),
                ),
                (words::column_size().to_owned(), sized(archive.chosen_bytes)),
            ];

            self.dialog = Some(ActiveDialog::Properties(Properties {
                name: words::chosen_items(archive.chosen.count() as u64),
                icon: vde_programs::FOLDER.to_owned(),
                kind: None,
                facts,
            }));
            return;
        };

        let properties = self.properties_of(node, archive);

        if let Some(kind) = properties.kind.clone() {
            worker::name_the_kind(kind, Arc::clone(&self.kinds), desk.post());
        }

        self.dialog = Some(ActiveDialog::Properties(properties));
    }

    fn properties_of(&self, node: &Node, archive: &Archive) -> Properties {
        let yes_or_no = |is| if is { words::yes() } else { words::no() };
        let changed = node
            .last_changed()
            .map(|changed| view::when(changed, &ZonedDateTime::now(), &self.dates));
        let packed = (archive.tree.summary.has_packed_sizes)
            .then(|| (words::column_packed(), sized(node.packed)));
        let contents = node
            .is_folder
            .then(|| (words::fact_contents(), words::fact_files(node.file_count)));

        let lies_in = match name_of(node.lies_in()) {
            name if name.is_empty() => archive.title(),
            _ => node.lies_in().display().to_string(),
        };

        let facts = [
            contents,
            Some((words::column_size(), sized(node.size))),
            packed,
            changed.map(|changed| (words::column_changed(), changed)),
            Some((words::fact_location(), lies_in)),
            (!node.is_folder).then(|| {
                (
                    words::fact_encrypted(),
                    yes_or_no(node.is_locked).to_owned(),
                )
            }),
        ];

        Properties {
            name: node.name.clone(),
            icon: node.kind.to_string(),
            kind: (!node.is_folder).then(|| Arc::clone(&node.kind)),
            facts: facts
                .into_iter()
                .flatten()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        }
    }

    pub(super) fn tell_about_the_archive(&mut self) {
        let archive = self.shown();
        let (Some(path), Some(kind)) = (&archive.path, archive.kind) else {
            return;
        };
        let is_locked = archive.tree.summary.has_locked_entries || archive.hides_its_names();
        let told = |name: &str, value: String| (name.to_owned(), value);

        let mut facts = vec![told(
            words::kind_label(),
            worker::kind_name(kind).to_owned(),
        )];

        if !archive.hides_its_names() {
            facts.extend([
                told(
                    words::fact_contents(),
                    words::fact_files(archive.tree.summary.file_count),
                ),
                told(
                    words::column_size(),
                    sized(archive.tree.summary.unpacked_bytes),
                ),
            ]);
        }

        facts.extend([
            told(words::column_packed(), sized(archive.archive_bytes)),
            told(
                words::fact_location(),
                folder_of(path).display().to_string(),
            ),
            told(
                words::fact_encrypted(),
                if is_locked { words::yes() } else { words::no() }.to_owned(),
            ),
        ]);

        self.dialog = Some(ActiveDialog::Properties(Properties {
            name: archive.title(),
            icon: worker::mime_of(kind).to_owned(),
            kind: None,
            facts,
        }));
    }

    pub(super) fn names_the_kind(&mut self, kind: &Arc<str>, name: String) {
        if let Some(ActiveDialog::Properties(properties)) = &mut self.dialog
            && properties.kind.take_if(|asked| asked == kind).is_some()
        {
            properties
                .facts
                .insert(0, (words::fact_kind().to_owned(), name));
        }
    }
}

impl Archive {
    fn is_picked(&mut self, pick: &Pick, count: usize) {
        let mut chosen = self.chosen.clone();

        chosen.take(pick, count);
        self.is_chosen_anew(chosen);
    }

    fn chooses_by_letter(&mut self, letter: char) {
        let tree = &self.tree;
        let count = tree.shown.len();

        let found = self.typed_ahead.place_of(
            (letter, Instant::now()),
            self.chosen.stands_at(),
            count,
            |place| tree.at(place).map(|node| node.name.as_str()),
        );

        if let Some(at) = found {
            self.is_picked(&Pick::Only(at), count);
        }
    }
}

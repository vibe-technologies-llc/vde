use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::AtomicBool,
};

use vde_toolkit::{Chosen, Desk, widgets::TabId};

use super::{Archive, ArchiveApp, Message, archive::Stop};
use crate::worker;

const DEEPER: (f32, f32) = (24.0, 0.0);
const HIGHER: (f32, f32) = (-24.0, 0.0);

impl Archive {
    pub(super) fn arrange(&mut self, desk: &Desk<Message>) {
        const MOST_AT_ONCE: usize = 2_000;

        self.arranging_stop = None;
        self.arranging_id = worker::next_work_number();

        let arranging = self.tree.arranging(&self.folder, &self.search);

        if arranging.count() > MOST_AT_ONCE {
            let stop = Stop::default();

            worker::arrange(self.arranging_id, arranging, stop.shared(), desk.post());
            self.arranging_stop = Some(stop);
        } else if let Some(rows) = arranging.rows(&AtomicBool::new(false)) {
            self.are_arranged(rows);
        }
    }

    pub(super) fn are_arranged(&mut self, rows: Vec<usize>) {
        let mut places = vec![None; self.tree.nodes.len()];

        for (place, id) in rows.iter().enumerate() {
            places[*id] = Some(place);
        }

        let before = std::mem::replace(&mut self.tree.shown, Rc::new(rows));
        let to_choose: Vec<usize> = std::mem::take(&mut self.to_choose)
            .iter()
            .filter_map(|path| places[self.tree.id_of(path)?])
            .collect();

        self.arranging_stop = None;
        self.is_chosen_anew(if to_choose.is_empty() {
            self.chosen
                .moved(|place| places.get(*before.get(place)?).copied().flatten())
        } else {
            Chosen::these(to_choose)
        });
    }

    pub(super) fn shows(&mut self, folder: PathBuf, desk: &Desk<Message>) {
        self.comes_from = if folder.starts_with(&self.folder) {
            DEEPER
        } else {
            HIGHER
        };
        self.to_choose = child_towards(&folder, &self.folder).into_iter().collect();
        self.folder = folder;
        self.search.clear();
        self.naming = None;
        self.close_preview();
        self.tree.shown = Rc::default();
        self.is_chosen_anew(Chosen::default());
        self.arrange(desk);
    }

    pub(super) fn goes_to(&mut self, folder: PathBuf, desk: &Desk<Message>) {
        if folder == self.folder && self.search.is_empty() {
            return;
        }

        if folder != self.folder {
            self.before.push(self.folder.clone());
            self.after.clear();
        }

        self.shows(folder, desk);
    }

    pub(super) fn goes_back(&mut self, desk: &Desk<Message>) {
        if let Some(folder) = self.before.pop() {
            self.after.push(self.folder.clone());
            self.shows(folder, desk);
        }
    }

    pub(super) fn goes_forward(&mut self, desk: &Desk<Message>) {
        if let Some(folder) = self.after.pop() {
            self.before.push(self.folder.clone());
            self.shows(folder, desk);
        }
    }

    pub(super) fn goes_up(&mut self, desk: &Desk<Message>) {
        if let Some(above) = self.folder.parent().map(Path::to_path_buf) {
            self.goes_to(above, desk);
        }
    }

    pub(super) fn leaves_folders_that_are_gone(&mut self) {
        while !self.tree.is_a_folder(&self.folder) && self.folder.pop() {}

        self.before.retain(|folder| self.tree.is_a_folder(folder));
        self.after.retain(|folder| self.tree.is_a_folder(folder));
    }
}

impl ArchiveApp {
    pub(super) fn take_the_order(&mut self, id: u64, rows: Vec<usize>) {
        let waiting = self
            .open
            .values_mut()
            .find(|archive| archive.arranging_id == id);

        if let Some(archive) = waiting {
            archive.are_arranged(rows);
        }
    }

    pub(super) fn arrange_the(&mut self, tab: TabId, desk: &Desk<Message>) {
        if let Some(archive) = self.open.get_mut(&tab) {
            archive.arrange(desk);
        }
    }
}

fn child_towards(above: &Path, below: &Path) -> Option<PathBuf> {
    let rest = below.strip_prefix(above).ok()?;

    Some(above.join(rest.components().next()?))
}

use std::path::{Path, PathBuf};

use vde_compress::{Art, Compress, Order, Said, Then, kind_of, name_for};
use vde_toolkit::{Desk, widgets::TabId};
use vde_work::name_of;

use super::{Archive, ArchiveApp, Message, WorkingState, archive::Stop};
use crate::{words, worker};

impl ArchiveApp {
    pub(super) fn begins_to_compress(
        &mut self,
        sources: Vec<PathBuf>,
        is_one_file: bool,
        desk: &mut Desk<Message>,
    ) {
        let documents = self
            .places
            .iter()
            .find(|place| place.icon == "folder-documents")
            .map_or(&self.downloads, |place| &place.path);
        let into = sources
            .first()
            .and_then(|first| first.parent())
            .unwrap_or(documents)
            .to_path_buf();
        let name = if sources.is_empty() {
            words::app_name().to_owned()
        } else {
            name_for(&sources, &into, is_one_file)
        };

        let compress = Compress::of(sources, into, name);

        let is_free = self.shown().is_empty() && self.shown().working.is_none();
        let archive = Archive::making(compress);

        let tab = if is_free {
            let tab = self.tabs.focused().id;

            if let Some(named) = self.tabs.tab_mut(tab) {
                named.rename(&archive.title());
            }

            self.open.insert(tab, archive);
            tab
        } else {
            self.open_a_tab(archive)
        };

        self.own.step_back();
        self.lists_the_sources(tab, desk);

        let says = said_by(tab);

        if let Some(compress) = self.the_new_one(tab) {
            compress.begins(desk.post(), says);
        }
    }

    fn the_new_one(&mut self, tab: TabId) -> Option<&mut Compress> {
        self.open.get_mut(&tab)?.making.as_mut()
    }

    fn lists_the_sources(&mut self, tab: TabId, desk: &Desk<Message>) {
        let kinds = std::sync::Arc::clone(&self.kinds);
        let Some(archive) = self.open.get_mut(&tab) else {
            return;
        };
        let Some(compress) = &archive.making else {
            return;
        };

        let stop = Stop::default();
        let heeded = stop.shared();

        archive.scan_id = worker::next_work_number();
        archive.scan_stop = Some(stop);
        archive.scanning = true;
        archive.is_read_anew = true;
        worker::list_sources(
            archive.scan_id,
            compress.sources().to_vec(),
            kinds,
            heeded,
            desk.post(),
        );
    }

    pub(super) fn adds_to_the_new(
        &mut self,
        tab: TabId,
        paths: Vec<PathBuf>,
        is_one_file: bool,
        desk: &mut Desk<Message>,
    ) {
        let Some(compress) = self.the_new_one(tab) else {
            return;
        };

        let is_taken = |path: &PathBuf| {
            compress
                .sources()
                .iter()
                .any(|source| source != path && source.file_name() == path.file_name())
        };
        let (taken, free): (Vec<_>, Vec<_>) = paths.into_iter().partition(is_taken);

        if let Some(taken) = taken.first() {
            desk.say(words::status_name_taken(name_of(taken)));
        }

        if free.is_empty() {
            return;
        }

        compress.takes(free, is_one_file);
        compress.counts_anew(desk.post(), said_by(tab));
        self.lists_the_sources(tab, desk);
    }

    pub(super) fn removes_from_the_new(&mut self, desk: &mut Desk<Message>) {
        let tab = self.tabs.focused().id;
        let chosen = self.shown().chosen_paths();
        let Some(compress) = self.the_new_one(tab) else {
            return;
        };

        let leaving: Vec<PathBuf> = compress
            .sources()
            .iter()
            .filter(|source| {
                chosen
                    .iter()
                    .any(|path| Some(path.as_os_str()) == source.file_name())
            })
            .cloned()
            .collect();

        if leaving.is_empty() {
            return;
        }

        compress.leaves(&leaving);
        compress.counts_anew(desk.post(), said_by(tab));
        self.shown_mut()
            .is_chosen_anew(vde_toolkit::Chosen::default());
        self.lists_the_sources(tab, desk);
    }

    pub(super) fn compresses(&mut self, tab: TabId, said: Said, desk: &mut Desk<Message>) {
        let says = said_by(tab);
        let Some(archive) = self.open.get_mut(&tab) else {
            return;
        };
        let Some(compress) = &mut archive.making else {
            return;
        };

        if archive.working.is_some() {
            return;
        }

        match compress.hears(said) {
            Then::Stays => {}
            Then::Counts => compress.counts_anew(desk.post(), says),

            Then::Closes => {
                if self.tabs.open().len() > 1 {
                    self.closes_the(tab, desk);
                } else {
                    self.fills_with_nothing(tab, desk);
                }
            }

            Then::ChoosesAFolder => {
                compress.chooses_a_folder(desk.post().name_of_the_window(), desk.post(), says);
            }

            Then::Starts(order) => {
                if !cfg!(test) {
                    compress.keeps_its_choices();
                }

                self.starts_to_pack(tab, order, desk);
            }
        }
    }

    fn fills_with_nothing(&mut self, tab: TabId, desk: &Desk<Message>) {
        let archive = Archive::default();

        if let Some(named) = self.tabs.tab_mut(tab) {
            named.rename(&archive.title());
        }

        self.open.insert(tab, archive);
        self.focused_is_another(desk);
    }

    pub fn art_of(&self, compress: &Compress) -> Art {
        const LARGE: u32 = 32;
        const SMALL: u32 = 20;

        Art {
            archive: self.icon_at(kind_of(compress.format()), LARGE),
            folder: self.icon_at(vde_programs::FOLDER, SMALL),
            places: self
                .places
                .iter()
                .map(|place| (place.path.clone(), self.icon_at(place.icon, SMALL)))
                .collect(),
        }
    }

    fn starts_to_pack(&mut self, tab: TabId, order: Order, desk: &mut Desk<Message>) {
        let title = words::packing_title(name_of(Path::new(&order.name)));
        let working = WorkingState::begun(title, Some(order.into.clone()));

        worker::start_pack(
            working.number,
            order,
            self.bin.clone(),
            working.stop.clone(),
            working.behind.clone(),
            super::working::stay_of(desk),
            desk.post(),
        );

        if let Some(archive) = self.open.get_mut(&tab) {
            archive.begins_to_work(working);
        }

        self.looks_there(desk);
    }
}

pub fn said_by(tab: TabId) -> impl Fn(Said) -> Message + Copy + Send + 'static {
    move |said| Message::Compress(tab, said)
}

use std::path::{Path, PathBuf};

use vde_compress::{Art, Compress, Order, Said, Then, kind_of, name_for};
use vde_toolkit::{Desk, Dialog, Heading};
use vde_work::name_of;

use super::{Archive, ArchiveApp, Message, WorkingState};
use crate::{words, worker};

impl ArchiveApp {
    pub(super) fn begins_to_compress(
        &mut self,
        sources: Vec<PathBuf>,
        is_one_file: bool,
        desk: &Desk<Message>,
    ) {
        let Some(first) = sources.first() else {
            return;
        };

        let into = first
            .parent()
            .map_or_else(|| self.downloads.clone(), Path::to_path_buf);
        let name = name_for(&sources, &into, is_one_file);

        let mut compress = Compress::of(sources, into, name);

        compress.begins(desk.post(), Message::Compress);
        self.own.step_back();
        self.compress = Some(compress);
    }

    pub(super) fn compresses(&mut self, said: Said, desk: &mut Desk<Message>) {
        let Some(compress) = &mut self.compress else {
            return;
        };

        match compress.hears(said) {
            Then::Stays => {}
            Then::Closes => self.compress = None,
            Then::Counts => compress.counts_anew(desk.post(), Message::Compress),

            Then::ChoosesAFolder => compress.chooses_a_folder(
                desk.post().name_of_the_window(),
                desk.post(),
                Message::Compress,
            ),

            Then::Starts(order) => {
                if !cfg!(test) {
                    compress.keeps_its_choices();
                }

                self.compress = None;
                self.starts_to_pack(order, desk);
            }
        }
    }

    pub(super) fn dialog_to_compress(&self) -> Option<Dialog<Message>> {
        let compress = self.compress.as_ref()?;

        Some(compress.dialog(&self.art_of(compress), Message::Compress))
    }

    pub(super) fn heading_to_compress(&self) -> Option<Heading> {
        let compress = self.compress.as_ref()?;

        Some(compress.heading(&self.art_of(compress)))
    }

    fn art_of(&self, compress: &Compress) -> Art {
        const LARGE: u32 = 32;
        const SMALL: u32 = 16;

        Art {
            archive: self.icon_at(kind_of(compress.format()), LARGE),
            folder: self.icon_at(vde_programs::FOLDER, SMALL),
            ..Art::default()
        }
    }

    fn starts_to_pack(&mut self, order: Order, desk: &mut Desk<Message>) {
        let tab = if self.shown().is_empty() && self.shown().working.is_none() {
            self.tabs.focused().id
        } else {
            self.open_a_tab(Archive::default())
        };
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
    }
}

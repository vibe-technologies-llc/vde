use std::{path::PathBuf, sync::Arc};

use vde_toolkit::{
    Desk, Parcel,
    widgets::{Tab, TabId},
};

use super::{Editor, Job, Message, Safe, Safekeeping, Sheet, State};
use crate::{
    asked::{Asked, Place},
    kept::{self, Heard, KeptWriter},
    words,
};

#[derive(Debug)]
pub struct Moved {
    tab: Tab,
    sheet: Sheet,
    safe: Option<Safe>,
    writer: Option<Arc<KeptWriter>>,
}

impl Sheet {
    pub(super) fn glimpse(&self) -> Vec<String> {
        const LOOKED_AT: usize = 200;
        const LONGEST: usize = 80;
        const LINES: usize = 10;

        if self.state != State::Ready {
            return Vec::new();
        }

        let text = self.document.text();

        (0..text.lines().min(LOOKED_AT))
            .map(|line| {
                let start = text.line_start(line);
                let end = text.floor_to_a_letter(text.line_end(line).min(start + LONGEST));

                text.slice(start..end).replace('\t', "    ")
            })
            .filter(|line| !line.trim().is_empty())
            .take(LINES)
            .map(|line| line.trim_end().to_owned())
            .collect()
    }
}

impl Editor {
    pub fn kept_with(paths: Vec<PathBuf>, safekeeping: Arc<Safekeeping>) -> Self {
        Self {
            safekeeping,
            ..Self::opening(paths)
        }
    }

    pub fn asked_for(asked: Asked, safekeeping: Arc<Safekeeping>) -> Self {
        let paths = asked.0.iter().map(|(path, _)| path.clone()).collect();
        let places = asked
            .0
            .into_iter()
            .filter_map(|(path, place)| Some((path, place?)))
            .collect();

        Self {
            places,
            ..Self::kept_with(paths, safekeeping)
        }
    }

    pub(super) fn goes_to_the_place_asked_for(&mut self, tab: TabId) {
        let Some(sheet) = self
            .sheets
            .get_mut(&tab)
            .filter(|sheet| sheet.state == State::Ready)
        else {
            return;
        };
        let place = sheet
            .path
            .as_ref()
            .and_then(|path| self.places.remove(path));

        if let Some(Place { line, column }) = place {
            sheet.document.go_to(line, column);
        }
    }

    pub fn welcoming(parcel: Parcel, safekeeping: Arc<Safekeeping>) -> Self {
        let arriving = parcel.opened();

        if arriving.is_none() {
            eprintln!("vde-editor: what arrived is not a tab of the editor");
        }

        Self {
            arriving,
            ..Self::kept_with(Vec::new(), safekeeping)
        }
    }

    pub(super) fn keeps_with_the_others(&mut self, desk: &mut Desk<Message>) -> bool {
        let Some(folder) = kept::place() else {
            return false;
        };
        let heard = desk.post();

        self.seat = Some(self.safekeeping.joined(move |news| {
            heard.send(match news {
                Heard::TakenBack(taken) => Message::TakenBack(taken),
                Heard::NotKept(why) => Message::NotKept(words::not_kept(why)),
            });
        }));

        let (writer, is_the_first) = self.safekeeping.writer(folder);

        if is_the_first {
            writer.take_back();
        }

        self.writer = Some(writer);
        is_the_first
    }

    pub(super) fn may_move(&self, tab: TabId) -> bool {
        !self.is_at_the_start()
            && !self.is_leaving
            && self.being_named != Some(tab)
            && self.sheets.get(&tab).is_some_and(|sheet| !sheet.is_saving)
    }

    pub(super) fn gives_away(&mut self, tab: TabId, desk: &mut Desk<Message>) -> Option<Moved> {
        if !self.may_move(tab) {
            return None;
        }

        let leaving = self.tabs.tab(tab)?.clone();

        if self.tabs.open().len() == 1 {
            self.open_an_empty_tab();
        }

        let sheet = self.sheets.remove(&tab)?;
        let safe = self.safe.remove(&tab);

        self.tabs.close(tab);

        if self.closing == Some(tab) {
            self.closing = None;
        }

        self.settle_after_a_move(desk);

        Some(Moved {
            tab: leaving,
            sheet,
            safe,
            writer: self.writer.clone(),
        })
    }

    pub(super) fn takes_in(&mut self, moved: Moved, place: usize, desk: &mut Desk<Message>) {
        let Moved {
            tab,
            mut sheet,
            safe,
            writer,
        } = moved;
        let id = tab.id;
        let blank = self.is_at_the_start().then(|| self.focused());

        self.own.step_back();

        if let Some(blank) = blank {
            self.sheets.remove(&blank);
        }

        if sheet.path.is_none() && self.is_taken(sheet.number) {
            sheet.number = self.free_number();
        }

        self.tabs.insert(tab, place);

        if let Some(blank) = blank {
            self.tabs.close(blank);
        }

        self.tabs.focus(id);
        self.awaits_a_text = false;
        self.writer = self.writer.take().or(writer);

        if let Some(safe) = safe {
            self.safe.insert(id, safe);
        }

        let unread = sheet.path.clone().filter(|_| sheet.state == State::Reading);
        let known = sheet
            .path
            .clone()
            .zip(sheet.stamp)
            .filter(|_| sheet.state == State::Ready);

        sheet.colouring = None;
        self.sheets.insert(id, sheet);
        self.colour_in(id);

        if let Some(path) = unread {
            self.read(id, path);
        }

        if let Some((path, was)) = known {
            self.jobs.push(Job::Check {
                tab: id,
                path,
                was: Some(was),
            });
        }

        self.settle_after_a_move(desk);
    }

    fn settle_after_a_move(&mut self, desk: &mut Desk<Message>) {
        self.turned_to_another();
        self.watch_what_is_open();
        self.retitle();
        self.keep_what_is_unsaved(desk);
        self.run_the_jobs(desk);
    }
}

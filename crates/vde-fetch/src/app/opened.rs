use std::{
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_toolkit::Desk;
use vde_work::Space;

use super::{FetchApp, Message, Place};
use crate::fetches::{Download, Pace, Wish};

const POINTS: usize = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stretch {
    #[default]
    Minute,
    FiveMinutes,
    Hour,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Room {
    pub space: Option<Space>,
    of: PathBuf,
    asked_at: Option<Instant>,
}

impl Stretch {
    pub const ALL: [Self; 3] = [Self::Minute, Self::FiveMinutes, Self::Hour];

    const fn long(self) -> Duration {
        Duration::from_secs(match self {
            Self::Minute => 60,
            Self::FiveMinutes => 300,
            Self::Hour => 3600,
        })
    }

    fn each(self) -> Duration {
        self.long() / POINTS as u32
    }
}

impl FetchApp {
    pub fn opened_download(&self) -> Option<&Arc<Download>> {
        let number = self.opened?;

        self.told
            .downloads
            .iter()
            .find(|download| download.number == number)
    }

    pub(super) fn opens_the_details(&mut self) {
        let Some(download) = self.only_chosen() else {
            return;
        };

        self.opened = Some(download.number);
        self.pointed = None;
        self.watches();
    }

    pub(super) fn closes_the_details(&mut self) {
        if let Some(number) = self.opened.take() {
            self.chooses_only(number);
        }

        self.watches();
    }

    pub(super) fn watches(&mut self) {
        if self.opened != self.details.as_ref().map(|details| details.number) {
            self.details = None;
        }

        self.behind.wishes(Wish::Watch(self.opened));
    }

    pub(super) fn looks_at_the_speed(&mut self) {
        if self.place == Place::Speed {
            self.past = self.behind.paces(self.stretch.long(), POINTS).into();
            self.past_until = Instant::now();
        }
    }

    pub(super) fn speed_goes_on_at(&self) -> Option<Instant> {
        let is_told_of_it = self.told.is_loading();
        let has_any = || self.past.iter().any(|pace| *pace != Pace::default());

        (self.place == Place::Speed && !is_told_of_it && has_any())
            .then(|| self.past_until + self.stretch.each())
    }

    pub(super) fn looks_at_the_room(&mut self, desk: &Desk<Message>) {
        const OFTEN_ENOUGH: Duration = Duration::from_secs(5);

        let folder = self.prefs.folder();
        let is_known = self.room.of == folder
            && self
                .room
                .asked_at
                .is_some_and(|asked| asked.elapsed() < OFTEN_ENOUGH);

        if is_known || cfg!(test) {
            return;
        }

        let post = desk.post();

        self.room.asked_at = Some(Instant::now());
        self.room.of.clone_from(&folder);

        thread::spawn(move || {
            let there = folder.ancestors().find_map(Space::at).map(Message::RoomIs);

            there.is_some_and(|told| post.send(told))
        });
    }
}

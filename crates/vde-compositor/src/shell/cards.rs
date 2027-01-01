use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use vde_core::{DmaBuf, Layout};

use super::{Shell, surface::SurfaceId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownCard {
    pub device: Option<u64>,
    pub drawn_on: Arc<[Layout]>,
    pub screens: Vec<String>,
    pub draws_for_programs: bool,
}

#[derive(Debug, Default)]
pub struct Cards {
    all: Vec<KnownCard>,
    ever_named: HashSet<Layout>,
}

impl KnownCard {
    pub(super) fn draws_on(&self, memory: &DmaBuf) -> bool {
        let layout = Layout {
            format: memory.format,
            modifier: memory.modifier,
            planes: memory.planes.len() as u32,
        };

        self.device.is_some() && self.drawn_on.contains(&layout)
    }

    fn layouts_of(&self, format: u32) -> impl Iterator<Item = &Layout> {
        self.drawn_on
            .iter()
            .filter(move |layout| layout.format == format)
    }
}

impl Cards {
    pub(super) fn of(&self, screen: &str) -> Option<&KnownCard> {
        self.all
            .iter()
            .find(|card| card.screens.iter().any(|known| known == screen))
            .or_else(|| self.of_programs())
    }

    fn of_programs(&self) -> Option<&KnownCard> {
        self.all.iter().find(|card| card.draws_for_programs)
    }

    pub(super) fn device_of(&self, screen: &str) -> Option<u64> {
        self.of(screen)?.device
    }

    pub(super) fn were_ever_named(&self, layout: &Layout) -> bool {
        self.ever_named.contains(layout)
    }

    pub(super) fn draws_on_whatever_programs_bring(&self, screen: &str, format: u32) -> bool {
        let Some((card, of_programs)) = self.of(screen).zip(self.of_programs()) else {
            return false;
        };

        card.device.is_some()
            && card.layouts_of(format).next().is_some()
            && of_programs
                .layouts_of(format)
                .all(|layout| card.drawn_on.contains(layout))
    }
}

impl Shell {
    pub fn knows_the_cards(&mut self, cards: Vec<KnownCard>) {
        if cards == self.cards.all {
            return;
        }

        let devices_before: HashMap<String, Option<u64>> = self
            .filling
            .keys()
            .chain(self.raised.keys())
            .map(|screen| (screen.clone(), self.cards.device_of(screen)))
            .collect();

        self.cards
            .ever_named
            .extend(cards.iter().flat_map(|card| card.drawn_on.iter().copied()));
        self.cards.all = cards;
        self.captures.has_something_new = true;

        let on_another: HashSet<SurfaceId> = self
            .filling
            .iter()
            .chain(&self.raised)
            .filter(|(screen, _)| devices_before[*screen] != self.cards.device_of(screen))
            .map(|(_, surface)| *surface)
            .collect();

        self.advise(|surface| on_another.contains(&surface));
    }
}

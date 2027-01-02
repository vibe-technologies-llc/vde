use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use vde_config::{Start, StartPage, StartPart, StartPlace};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_start::{Chosen, bring, carry, is_there, place_of};
use vde_toolkit::{Desk, Heeded, Keys, Shuffle};

use crate::{Message, SettingsApp, sheet::Change};

#[derive(Clone, Debug)]
pub enum Asked {
    Choose(Chosen),
    TakeOff(Chosen),
    Bring(Chosen),
    Carried(Chosen, Shuffle),
    AddAFolder,
    FolderToAdd(PathBuf),
    TurnTheSize,
    AsAtFirst,
    Undo,
}

#[derive(Debug, Default)]
pub struct Arranging {
    pub chosen: Option<Chosen>,
    pub shows_its_sides: bool,
    carried: Option<Start>,
    before: Vec<Start>,
    changed: Option<Instant>,
}

impl Arranging {
    pub const fn can_be_undone(&self) -> bool {
        !self.before.is_empty()
    }

    pub fn shown<'a>(&'a self, saved: &'a Start) -> &'a Start {
        self.carried.as_ref().unwrap_or(saved)
    }

    pub fn page(&self, start: &Start) -> StartPage {
        match &self.chosen {
            Some(Chosen::Page(page)) if start.shown_pages().contains(page) => *page,
            Some(Chosen::App(_) | Chosen::Part(_)) => StartPage::Pinned,
            _ => start.first_page(),
        }
    }

    pub fn forgets_what_was_before(&mut self) {
        self.before.clear();
        self.changed = None;
    }

    pub fn remembers(&mut self, before: Start, now: Instant) {
        const ONE_CHANGE_LASTS: Duration = Duration::from_millis(600);
        const MOST: usize = 50;

        let goes_on = self
            .changed
            .replace(now)
            .is_some_and(|changed| now.saturating_duration_since(changed) < ONE_CHANGE_LASTS);

        if goes_on && self.can_be_undone() {
            return;
        }

        self.before.push(before);

        if self.before.len() > MOST {
            self.before.remove(0);
        }
    }

    fn carries(&mut self, what: &Chosen, saved: &Start, shuffle: Shuffle) {
        let mut start = self.carried.take().unwrap_or_else(|| saved.clone());

        carry(&mut start, what, shuffle);
        self.chosen = is_there(&start, what).then(|| what.clone());
        self.carried = Some(start);
    }

    fn chooses_what_is_left(&mut self, start: &Start) {
        if self
            .chosen
            .as_ref()
            .is_some_and(|chosen| !is_there(start, chosen))
        {
            self.chosen = None;
        }
    }
}

impl SettingsApp {
    pub fn asked_of_the_start_menu(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Choose(chosen) => {
                if is_there(&self.settings.start, &chosen) {
                    desk.give_the_keys_to_an_area(chosen.to_string());
                    self.start_menu.chosen = Some(chosen);
                }
            }

            Asked::TakeOff(chosen) => self.take_off_the_menu(&chosen, desk),

            Asked::Bring(chosen) => {
                let what = chosen.clone();

                self.change(
                    &Change::by(move |settings| bring(&mut settings.start, &what)),
                    desk,
                );
                self.start_menu.chosen = Some(chosen);
            }

            Asked::Carried(_, Shuffle::LetGo) => {
                if let Some(carried) = self.start_menu.carried.take() {
                    self.change(
                        &Change::by(move |settings| settings.start = carried.clone()),
                        desk,
                    );
                }
            }

            Asked::Carried(what, shuffle) => {
                self.start_menu
                    .carries(&what, &self.settings.start, shuffle);
            }

            Asked::AddAFolder => Self::choose_a_folder_for_the_menu(desk),

            Asked::FolderToAdd(folder) => {
                let place = Chosen::Place(StartPlace::Own(folder));

                self.asked_of_the_start_menu(Asked::Bring(place), desk);
            }

            Asked::TurnTheSize => {
                self.start_menu.shows_its_sides = !self.start_menu.shows_its_sides;
            }

            Asked::AsAtFirst => {
                self.change(
                    &Change::by(|settings| settings.start.looks_as_at_first()),
                    desk,
                );
                self.start_menu.chooses_what_is_left(&self.settings.start);
            }

            Asked::Undo => {
                if let Some(before) = self.start_menu.before.pop() {
                    let left = std::mem::take(&mut self.start_menu.before);

                    self.change(
                        &Change::by(move |settings| settings.start = before.clone()),
                        desk,
                    );
                    self.start_menu.before = left;
                    self.start_menu.changed = None;
                    self.start_menu.chooses_what_is_left(&self.settings.start);
                }
            }
        }
    }

    fn take_off_the_menu(&mut self, chosen: &Chosen, desk: &mut Desk<Message>) {
        let place = place_of(&self.settings.start, chosen).map(|(place, _)| place);
        let what = chosen.clone();

        self.change(
            &Change::by(move |settings| carry(&mut settings.start, &what, Shuffle::Away)),
            desk,
        );

        let next = place.and_then(|place| next_to(&self.settings.start, chosen, place));

        if let Some(next) = &next {
            desk.give_the_keys_to_an_area(next.to_string());
        }

        self.start_menu.chosen = next;
    }

    pub fn key_of_the_start_menu(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        let held = event.modifiers.without_locks();

        let Keys::Area(area) = desk.who_has_the_keys() else {
            return Heeded::Not;
        };
        let Some(chosen) =
            Chosen::called(area).filter(|chosen| is_there(&self.settings.start, chosen))
        else {
            return Heeded::Not;
        };
        let by = match event.key {
            Key::Left | Key::Up => -1,
            Key::Right | Key::Down => 1,
            _ => 0,
        };

        if by != 0 && (held.is_empty() || held == Modifiers::CONTROL) {
            self.step_in_the_menu(&chosen, by, desk);
            self.start_menu.chosen = Some(chosen);
            return Heeded::Anew;
        }

        if !matches!(event.key, Key::Delete | Key::Backspace) || !held.is_empty() {
            return Heeded::Not;
        }

        self.take_off_the_menu(&chosen, desk);
        Heeded::Anew
    }

    fn step_in_the_menu(&mut self, chosen: &Chosen, by: isize, desk: &mut Desk<Message>) {
        let to = place_of(&self.settings.start, chosen)
            .and_then(|(place, count)| place.checked_add_signed(by).filter(|to| *to < count));
        let Some(to) = to else {
            return;
        };
        let what = chosen.clone();

        self.change(
            &Change::by(move |settings| carry(&mut settings.start, &what, Shuffle::To(to))),
            desk,
        );
    }
}

fn next_to(start: &Start, chosen: &Chosen, place: usize) -> Option<Chosen> {
    fn beside<T: Clone>(all: &[T], place: usize) -> Option<T> {
        all.get(place).or_else(|| all.last()).cloned()
    }

    match chosen {
        Chosen::Page(_) => beside(&start.pages, place).map(Chosen::Page),
        Chosen::Part(_) => beside(&start.parts, place).map(Chosen::Part),
        Chosen::Place(_) => beside(&start.places, place).map(Chosen::Place),
        Chosen::App(_) => beside(&start.pinned, place).map(Chosen::App),

        Chosen::Button(_) => {
            beside(&start.shown_buttons().collect::<Vec<_>>(), place).map(Chosen::Button)
        }
    }
}

pub fn what_can_be_added(start: &Start) -> Vec<Chosen> {
    let pages = StartPage::ALL.map(Chosen::Page);
    let parts = StartPart::ALL.map(Chosen::Part);

    pages
        .into_iter()
        .chain(parts)
        .filter(|chosen| !is_there(start, chosen))
        .collect()
}

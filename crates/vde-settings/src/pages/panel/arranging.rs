use std::time::{Duration, Instant};

use vde_config::{Hours, OwnSign, Panel, Part, Settings, Shows, taskbar::OwnItem};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_taskbar::{Chosen, Pace, is_upright};
use vde_toolkit::{Desk, Heeded, Keys, Shuffle};

use crate::{Message, SettingsApp, sheet::Change};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Items,
    Place,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Turned(Tab),
    Choose(Chosen),
    TakeOff(Part),
    Bring(Part),
    AddAnOwn { is_a_folder: bool },
    Carried(Chosen, Shuffle),
    Pin(String, bool),
    AsAtFirst,
    Undo,
}

pub struct Arranging {
    pub tab: Tab,
    pub chosen: Option<Chosen>,
    pub pace: Pace,
    carried: Option<Carried>,
    before: Vec<Before>,
    changed: Option<Instant>,
}

#[derive(Debug)]
struct Carried {
    what: Chosen,
    taskbar: Panel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Before {
    taskbar: Panel,
    hours: Hours,
}

impl Default for Arranging {
    fn default() -> Self {
        const GONE_ON: [f32; 16] = [
            0.0, 0.01, 0.03, 0.06, 0.11, 0.16, 0.21, 0.27, 0.33, 0.39, 0.44, 0.48, 0.51, 0.54,
            0.58, 0.62,
        ];

        Self {
            tab: Tab::default(),
            chosen: None,
            pace: Pace::gone_on(&GONE_ON),
            carried: None,
            before: Vec::new(),
            changed: None,
        }
    }
}

impl Tab {
    pub const ALL: [Self; 2] = [Self::Items, Self::Place];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Items => "items of the taskbar",
            Self::Place => "place of the taskbar",
        }
    }

    pub const fn other(self) -> Self {
        match self {
            Self::Items => Self::Place,
            Self::Place => Self::Items,
        }
    }
}

impl Before {
    pub fn of(settings: &Settings) -> Self {
        Self {
            taskbar: settings.panel.clone(),
            hours: settings.time.hours,
        }
    }
}

impl Arranging {
    pub const fn can_be_undone(&self) -> bool {
        !self.before.is_empty()
    }

    pub fn is_coming(&self, part: Part) -> bool {
        self.carried
            .as_ref()
            .is_some_and(|carried| carried.what == Chosen::Item(part))
    }

    pub fn shown<'a>(&'a self, saved: &'a Panel) -> &'a Panel {
        self.carried
            .as_ref()
            .map_or(saved, |carried| &carried.taskbar)
    }

    pub fn forgets_what_was_before(&mut self) {
        self.before.clear();
        self.changed = None;
    }

    pub fn remembers(&mut self, before: Before, now: Instant) {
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

    pub fn chooses(&mut self, chosen: Chosen) {
        self.tab = Tab::Items;
        self.chosen = Some(chosen);
    }

    fn carries(&mut self, what: Chosen, saved: &Panel, shuffle: Shuffle) {
        let mut taskbar = self
            .carried
            .take()
            .map_or_else(|| saved.clone(), |carried| carried.taskbar);

        put(&mut taskbar, &what, shuffle);

        let is_there = match &what {
            Chosen::Item(part) => taskbar.items().contains(part),
            Chosen::App(program) => taskbar.pinned.contains(program),
        };

        self.chosen = is_there.then(|| what.clone());
        self.carried = Some(Carried { what, taskbar });
    }
}

impl SettingsApp {
    pub fn asked_of_the_taskbar(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Turned(tab) => {
                self.taskbar.tab = tab;
                self.marked = None;
            }

            Asked::Choose(chosen) => {
                desk.give_the_keys_to_an_area(chosen.to_string());
                self.taskbar.chooses(chosen);
            }

            Asked::TakeOff(part) => self.take_off(part, desk),

            Asked::Bring(part) => {
                self.change(
                    &Change::by(move |settings| bring(&mut settings.panel, part)),
                    desk,
                );
                self.taskbar.chooses(Chosen::Item(part));
            }

            Asked::AddAnOwn { is_a_folder } => {
                let before = self.settings.panel.items();

                self.change(
                    &Change::by(move |settings| {
                        let item = OwnItem {
                            is_a_folder,
                            ..OwnItem::default()
                        };

                        if let Some(part) = settings.panel.adds_an_own(item) {
                            settings.panel.brings(part);
                        }
                    }),
                    desk,
                );

                let added = self.settings.panel.items();
                let added = added.into_iter().find(|part| !before.contains(part));

                if let Some(part) = added {
                    self.taskbar.chooses(Chosen::Item(part));
                }
            }

            Asked::Carried(_, Shuffle::LetGo) => self.let_go_of_what_is_carried(desk),

            Asked::Carried(what, shuffle) => {
                self.taskbar.carries(what, &self.settings.panel, shuffle);
            }

            Asked::Pin(program, is_pinned) => self.pin(program, is_pinned, desk),

            Asked::AsAtFirst => {
                self.change(
                    &Change::by(|settings| settings.panel.has_items_as_at_first()),
                    desk,
                );
                self.choose_what_is_left();
            }

            Asked::Undo => self.undo(desk),
        }
    }

    fn take_off(&mut self, part: Part, desk: &mut Desk<Message>) {
        self.change(
            &Change::by(move |settings| settings.panel.removes(part)),
            desk,
        );
        self.choose_what_is_left();
    }

    fn pin(&mut self, program: String, is_pinned: bool, desk: &mut Desk<Message>) {
        self.change(
            &Change::by(move |settings| {
                let pinned = &mut settings.panel.pinned;

                pinned.retain(|known| *known != program);

                if is_pinned {
                    pinned.push(program.clone());
                }
            }),
            desk,
        );
    }

    fn undo(&mut self, desk: &mut Desk<Message>) {
        let Some(before) = self.taskbar.before.pop() else {
            return;
        };
        let left = std::mem::take(&mut self.taskbar.before);

        self.change(
            &Change::by(move |settings| {
                let Before { taskbar, hours } = before.clone();

                settings.panel = taskbar;
                settings.time.hours = hours;
            }),
            desk,
        );
        self.taskbar.before = left;
        self.taskbar.changed = None;
        self.choose_what_is_left();
    }

    fn choose_what_is_left(&mut self) {
        let is_gone = matches!(
            &self.taskbar.chosen,
            Some(Chosen::Item(part)) if !self.settings.panel.items().contains(part)
        );

        if is_gone {
            self.taskbar.chosen = None;
        }
    }

    pub fn key_of_the_taskbar(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        let held = event.modifiers.without_locks();

        if held == Modifiers::CONTROL && matches!(event.key, Key::PageUp | Key::PageDown) {
            self.taskbar.tab = self.taskbar.tab.other();
            return Heeded::Anew;
        }

        let Keys::Area(area) = desk.who_has_the_keys() else {
            return Heeded::Not;
        };
        let Some(chosen) = Chosen::called(area).filter(|chosen| self.lies_in_the_bar(chosen))
        else {
            return Heeded::Not;
        };
        let by = match (event.key, is_upright(&self.settings.panel)) {
            (Key::Left, false) | (Key::Up, true) => -1,
            (Key::Right, false) | (Key::Down, true) => 1,
            _ => 0,
        };

        if by != 0 && (held.is_empty() || held == Modifiers::CONTROL) {
            self.step_aside(&chosen, by, desk);
            self.taskbar.chooses(chosen);
            return Heeded::Anew;
        }

        if !matches!(event.key, Key::Delete | Key::Backspace) || !held.is_empty() {
            return Heeded::Not;
        }

        self.take_away(&chosen, desk);
        Heeded::Anew
    }

    fn lies_in_the_bar(&self, chosen: &Chosen) -> bool {
        match chosen {
            Chosen::Item(part) => self.settings.panel.items().contains(part),
            Chosen::App(program) => self.settings.panel.pinned.contains(program),
        }
    }

    fn step_aside(&mut self, chosen: &Chosen, by: isize, desk: &mut Desk<Message>) {
        let taskbar = &self.settings.panel;
        let (place, count) = match chosen {
            Chosen::Item(part) => {
                let items = taskbar.items();

                (items.iter().position(|known| known == part), items.len())
            }

            Chosen::App(program) => (
                taskbar.pinned.iter().position(|known| known == program),
                taskbar.pinned.len(),
            ),
        };
        let to = place.and_then(|place| place.checked_add_signed(by));
        let Some(to) = to.filter(|to| *to < count) else {
            return;
        };

        let what = chosen.clone();

        self.change(
            &Change::by(move |settings| put(&mut settings.panel, &what, Shuffle::To(to))),
            desk,
        );
    }

    fn take_away(&mut self, chosen: &Chosen, desk: &mut Desk<Message>) {
        let next = match chosen {
            Chosen::Item(part) => {
                let items = self.settings.panel.items();
                let place = items.iter().position(|known| known == part);

                self.take_off(*part, desk);

                let left = self.settings.panel.items();

                place
                    .and_then(|place| left.get(place).or_else(|| left.last()))
                    .copied()
                    .map(Chosen::Item)
            }

            Chosen::App(program) => {
                let pinned = &self.settings.panel.pinned;
                let place = pinned.iter().position(|known| known == program);

                self.pin(program.clone(), false, desk);

                let left = &self.settings.panel.pinned;

                place
                    .and_then(|place| left.get(place).or_else(|| left.last()))
                    .cloned()
                    .map(Chosen::App)
            }
        };

        self.taskbar.chosen.clone_from(&next);

        if let Some(next) = next {
            desk.give_the_keys_to_an_area(next.to_string());
        }
    }

    fn let_go_of_what_is_carried(&mut self, desk: &mut Desk<Message>) {
        let Some(Carried { what, taskbar }) = self.taskbar.carried.take() else {
            return;
        };

        let place = match &what {
            Chosen::Item(part) => taskbar.items().iter().position(|known| known == part),

            Chosen::App(program) => taskbar.pinned.iter().position(|known| known == program),
        };
        let shuffle = place.map_or(Shuffle::Away, Shuffle::To);

        self.change(
            &Change::by(move |settings| put(&mut settings.panel, &what, shuffle)),
            desk,
        );
    }
}

pub fn is_behind_the_arrow(taskbar: &Panel) -> bool {
    taskbar.shows(OwnSign::Clipboard.id()) != Shows::Always
}

fn put(taskbar: &mut Panel, what: &Chosen, shuffle: Shuffle) {
    match (what, shuffle) {
        (_, Shuffle::LetGo) => {}
        (Chosen::Item(part), Shuffle::Away) => taskbar.removes(*part),

        (Chosen::Item(part), Shuffle::To(place)) => {
            bring(taskbar, *part);
            taskbar.moves(*part, place);
        }

        (Chosen::App(program), Shuffle::Away) => taskbar.pinned.retain(|known| known != program),

        (Chosen::App(program), Shuffle::To(place)) => {
            taskbar.pinned.retain(|known| known != program);
            taskbar
                .pinned
                .insert(place.min(taskbar.pinned.len()), program.clone());
        }
    }
}

fn bring(taskbar: &mut Panel, part: Part) {
    let sign = match part {
        Part::Clipboard => Some(OwnSign::Clipboard),
        Part::Player => Some(OwnSign::Music),
        _ => None,
    };

    if let Some(sign) = sign {
        taskbar.show(sign.id(), Shows::Always);
    }

    taskbar.brings(part);
}

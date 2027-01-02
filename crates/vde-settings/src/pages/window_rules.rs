mod leaves;
mod running;
mod says;
#[cfg(test)]
mod tests;
mod things;
mod view;

use std::{fmt, sync::Arc, time::Duration};

use vde_config::{Kinds, OpensAt, Rule, Ruled, Settings};
use vde_core::{Chord, Key, KeyEvent, Modifiers};
use vde_toolkit::{Command, Desk, Heeded, Keys, Resting, Shuffle, widgets::Icon};

use self::things::Now;
pub use self::{
    leaves::{leaf, opens_above},
    running::{Running, Sighting},
    things::Thing,
    view::{foot, page},
};
use crate::{Message, SettingsApp, sheet::Change, words};

pub const CHOOSING: &str = "window rules new";
pub const NAMING: &str = "window rules program";
pub const MORE: &str = "window rules more";
pub const OPENING: &str = "window rules opens as";
pub const WIDTH: &str = "window rules width";
pub const HEIGHT: &str = "window rules height";
pub const ACROSS: &str = "window rules across";
pub const DOWN: &str = "window rules down";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id(u64);

#[derive(Clone)]
pub struct Edit(Arc<dyn Fn(&mut Rule) + Send + Sync>);

#[derive(Clone, Debug)]
pub enum Asked {
    Open(Id),
    Turn(Id),
    Carry(Id, Shuffle),
    Delete(Id),
    Undo,
    Change(Id, Edit),
    Taken(Box<Message>),
    Write(Id, Edit),
    Commit,
    Type(&'static str, String),
    Entered,
    Add(Id, Thing),
    Show(Thing),
    Point(Thing),
    Choose,
    New(String, Option<Box<Running>>),
    Rename(Id, String),
    Pick,
    Picked(Result<Option<Box<Running>>, String>),
    Looked(Sighting),
}

#[derive(Clone, Debug)]
struct Waiting {
    place: usize,
    before: Rule,
    after: Rule,
}

#[derive(Clone, Debug)]
struct Carried {
    rule: Rule,
    from: usize,
}

#[derive(Debug)]
struct Deleted {
    place: usize,
    rule: Rule,
    name: String,
}

#[derive(Default)]
pub struct WindowRules {
    ids: Vec<Id>,
    followed: Vec<Rule>,
    last_id: u64,
    open: Option<Id>,
    as_it_is: Option<(Id, Running)>,
    waiting: Option<Waiting>,
    rest: Option<Resting<()>>,
    pub running: Vec<Running>,
    pub is_unsighted: bool,
    carried: Option<Carried>,
    deleted: Option<Deleted>,
    pointed: Option<Thing>,
    typed: String,
    wanted: Option<String>,
    pub room: (f32, f32),
}

impl Edit {
    pub fn new(edit: impl Fn(&mut Rule) + Send + Sync + 'static) -> Self {
        Self(Arc::new(edit))
    }
}

impl fmt::Debug for Edit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Edit")
    }
}

impl Id {
    pub fn key(self) -> String {
        format!("window rule {}", self.0)
    }
}

impl WindowRules {
    #[cfg(test)]
    pub fn first(&self) -> Option<Id> {
        self.ids.first().copied()
    }

    pub fn follow(&mut self, rules: &[Rule]) {
        if self.followed == rules {
            return;
        }

        let is_as_long = self.followed.len() == rules.len();
        let mut old: Vec<Option<(Id, Rule)>> = self
            .ids
            .drain(..)
            .zip(self.followed.drain(..))
            .map(Some)
            .collect();

        let mut ids: Vec<Option<Id>> = rules
            .iter()
            .map(|rule| {
                old.iter_mut()
                    .find(|one| one.as_ref().is_some_and(|(_, known)| known == rule))
                    .and_then(Option::take)
                    .map(|(id, _)| id)
            })
            .collect();

        if is_as_long {
            for (id, one) in ids.iter_mut().zip(&mut old) {
                if id.is_none() {
                    *id = one.take().map(|(id, _)| id);
                }
            }
        }

        for id in ids {
            let id = id.unwrap_or_else(|| {
                self.last_id += 1;
                Id(self.last_id)
            });

            self.ids.push(id);
        }

        self.followed = rules.to_vec();

        if self.open.is_some_and(|open| !self.ids.contains(&open)) {
            self.open = None;
        }
    }

    pub fn reapply(&self, settings: &mut Settings) {
        if let Some(Waiting {
            place,
            before,
            after,
        }) = &self.waiting
        {
            replaced(*place, before.clone(), after.clone()).make(settings);
        }
    }

    pub fn leaf_turned(&mut self, name: &str, is_open: bool, rules: &[Rule]) {
        self.pointed = None;

        if !is_open {
            return;
        }

        let ruled = self
            .open
            .and_then(|open| self.place_of(open))
            .and_then(|place| rules.get(place))
            .map(|rule| &rule.ruled);
        let number = ruled.and_then(|ruled| number_of(name, ruled));

        self.typed = number.map_or_else(String::new, |number| number.to_string());
    }

    pub const fn open(&self) -> Option<Id> {
        self.open
    }

    fn place_of(&self, id: Id) -> Option<usize> {
        self.ids.iter().position(|known| *known == id)
    }

    fn id_at(&self, place: usize) -> Option<Id> {
        self.ids.get(place).copied()
    }

    fn move_the_id(&mut self, from: usize, to: usize) {
        if from < self.ids.len() && to < self.ids.len() {
            let id = self.ids.remove(from);
            let rule = self.followed.remove(from);

            self.ids.insert(to, id);
            self.followed.insert(to, rule);
        }
    }
}

impl SettingsApp {
    pub(crate) fn window_rules_asked(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Open(id) => self.open_the_rule(id, desk),

            Asked::Turn(id) => {
                self.change_the_rule(id, &Edit::new(|rule| rule.is_on = !rule.is_on), desk);
            }

            Asked::Carry(id, shuffle) => self.carry_the_rule(id, shuffle, desk),
            Asked::Delete(id) => self.delete_the_rule(id, desk),
            Asked::Undo => self.take_the_delete_back(desk),
            Asked::Change(id, edit) => self.change_the_rule(id, &edit, desk),

            Asked::Taken(means) => {
                desk.leave_the_leaf();
                desk.post().send(*means);
            }

            Asked::Write(id, edit) => self.write_the_rule_later(id, &edit, desk),
            Asked::Commit => self.commit_the_rule(desk),
            Asked::Type(leaf, text) => self.type_a_number(leaf, text, desk),

            Asked::Entered => {
                self.commit_the_rule(desk);
                desk.leave_the_leaf();
            }

            Asked::Add(id, thing) => {
                let now = self.now_of(id);

                desk.leave_the_leaf();
                self.change_the_rule(
                    id,
                    &Edit::new(move |rule| thing.put_into(&mut rule.ruled, &now)),
                    desk,
                );
            }

            Asked::Show(thing) => {
                desk.leave_the_leaf();
                desk.give_the_keys_to_an_area(view::key_of_the_sign(thing));
                desk.bring_into_view(view::key_of_the_sign(thing));
            }

            Asked::Point(thing) => self.window_rules.pointed = Some(thing),
            Asked::Choose => desk.raise(CHOOSING),

            Asked::New(program, running) => {
                desk.leave_the_leaf();
                self.rule_for(&program, running.map(|running| *running), desk);
            }

            Asked::Rename(id, program) => {
                desk.leave_the_leaf();
                self.window_rules.as_it_is = None;
                self.change_the_rule(
                    id,
                    &Edit::new(move |rule| rule.program.clone_from(&program)),
                    desk,
                );
            }

            Asked::Pick => {
                desk.leave_the_leaf();

                if self.is_kept {
                    running::pick(desk);
                }
            }

            Asked::Picked(Ok(Some(running))) => {
                let program = running.program.clone();

                self.rule_for(&program, Some(*running), desk);
            }

            Asked::Picked(Ok(None)) => {}
            Asked::Picked(Err(error)) => desk.say(words::rules_pick_failed(error)),

            Asked::Looked(sighting) => {
                self.window_rules.is_unsighted = matches!(sighting, Sighting::Withheld);
                self.window_rules.running = match sighting {
                    Sighting::Windows(running) => running,
                    Sighting::Withheld => Vec::new(),
                };
                self.open_what_was_wanted(desk);
            }
        }
    }

    fn ruled_of(&self, id: Id) -> Option<&Ruled> {
        let place = self.window_rules.place_of(id)?;

        self.settings.rules.get(place).map(|rule| &rule.ruled)
    }

    pub(crate) fn look_at_the_windows(&self, desk: &Desk<Message>) {
        if self.is_kept {
            running::look(desk.post());
        }
    }

    pub(crate) fn want_the_rules_of(&mut self, identifier: &str, desk: &mut Desk<Message>) {
        self.window_rules.wanted = Some(identifier.to_owned());
        self.look_at_the_windows(desk);
    }

    pub(crate) fn leave_the_window_rules(&mut self, desk: &mut Desk<Message>) {
        self.commit_the_rule(desk);
        self.window_rules.deleted = None;
        self.window_rules.as_it_is = None;
        self.window_rules.open = None;
    }

    pub(crate) fn window_rules_commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(
                Icon::Plus,
                words::rules_new(),
                Message::WindowRules(Asked::Choose),
            )
            .on(Chord::new(Modifiers::CONTROL, Key::Letter('n'))),
        ]
    }

    pub(crate) fn window_rules_hear(
        &mut self,
        event: &KeyEvent,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let held = event.modifiers.without_locks();

        if event.key == Key::Escape && held == Modifiers::NONE {
            let Some(open) = self.window_rules.open else {
                return Heeded::Not;
            };

            desk.give_the_keys_to_an_area(open.key());
            self.open_the_rule(open, desk);
            return Heeded::Anew;
        }

        let Keys::Area(key) = desk.who_has_the_keys() else {
            return Heeded::Not;
        };
        let Some((place, id)) = self
            .window_rules
            .ids
            .iter()
            .copied()
            .enumerate()
            .find(|(_, id)| id.key() == *key)
        else {
            return Heeded::Not;
        };
        let last = self.window_rules.ids.len() - 1;

        let by = match event.key {
            Key::Up => Some(place.saturating_sub(1)),
            Key::Down => Some((place + 1).min(last)),
            _ => None,
        };

        match (event.key, held, by) {
            (Key::Letter(' '), Modifiers::NONE, _) => {
                self.window_rules_asked(Asked::Turn(id), desk);
            }

            (Key::Delete, Modifiers::NONE, _) => {
                let next = self
                    .window_rules
                    .id_at(if place == last {
                        place.saturating_sub(1)
                    } else {
                        place + 1
                    })
                    .filter(|next| *next != id);

                self.delete_the_rule(id, desk);

                if let Some(next) = next {
                    desk.give_the_keys_to_an_area(next.key());
                }
            }

            (_, Modifiers::ALT, Some(to)) => {
                self.move_the_rule(place, to, desk);
                desk.give_the_keys_to_an_area(id.key());
                desk.bring_into_view(id.key());
            }

            (_, Modifiers::NONE, Some(to)) => {
                if let Some(next) = self.window_rules.id_at(to) {
                    desk.give_the_keys_to_an_area(next.key());
                    desk.bring_into_view(next.key());
                }
            }

            _ => return Heeded::Not,
        }

        Heeded::Anew
    }

    fn open_the_rule(&mut self, id: Id, desk: &mut Desk<Message>) {
        self.commit_the_rule(desk);

        let is_closing = self.window_rules.open == Some(id);

        self.window_rules.open = (!is_closing).then_some(id);
        self.window_rules.pointed = None;

        if self
            .window_rules
            .as_it_is
            .as_ref()
            .is_some_and(|(of, _)| is_closing || *of != id)
        {
            self.window_rules.as_it_is = None;
        }

        if !is_closing {
            desk.bring_into_view(view::key_of_the_card(id));
        }
    }

    fn change_the_rule(&mut self, id: Id, edit: &Edit, desk: &mut Desk<Message>) {
        self.commit_the_rule(desk);

        let Some(place) = self.window_rules.place_of(id) else {
            return;
        };
        let Some(before) = self.settings.rules.get(place).cloned() else {
            return;
        };
        let mut after = before.clone();

        (edit.0)(&mut after);

        if after != before {
            self.window_rules.deleted = None;
            self.change(&replaced(place, before, after), desk);
            self.window_rules.follow(&self.settings.rules);
        }
    }

    fn type_a_number(&mut self, leaf: &'static str, text: String, desk: &mut Desk<Message>) {
        let number = vde_words::numbers().read(text.trim());

        self.window_rules.typed = text;

        if let Some(id) = self.window_rules.open
            && let Some(number) = number
        {
            let edit = Edit::new(move |rule| put_number(leaf, number.round(), &mut rule.ruled));

            self.write_the_rule_later(id, &edit, desk);
        }
    }

    fn write_the_rule_later(&mut self, id: Id, edit: &Edit, desk: &mut Desk<Message>) {
        const AFTER: Duration = Duration::from_millis(600);

        let Some(place) = self.window_rules.place_of(id) else {
            return;
        };

        if self
            .window_rules
            .waiting
            .as_ref()
            .is_some_and(|waiting| waiting.place != place)
        {
            self.commit_the_rule(desk);
        }

        let Some(current) = self.settings.rules.get(place).cloned() else {
            return;
        };
        let mut after = current.clone();

        (edit.0)(&mut after);

        if after == current {
            return;
        }

        let before = self
            .window_rules
            .waiting
            .take()
            .map_or(current, |waiting| waiting.before);

        self.settings.rules[place].clone_from(&after);
        self.window_rules.waiting = Some(Waiting {
            place,
            before,
            after,
        });
        self.window_rules.follow(&self.settings.rules);

        let post = desk.post();

        self.window_rules
            .rest
            .get_or_insert_with(|| {
                Resting::after(AFTER, move |_| {
                    post.send(Message::WindowRules(Asked::Commit));
                })
            })
            .keep(());
    }

    pub(crate) fn commit_the_rule(&mut self, desk: &mut Desk<Message>) {
        let Some(Waiting {
            place,
            before,
            after,
        }) = self.window_rules.waiting.take()
        else {
            return;
        };

        if before != after {
            self.change(&replaced(place, before, after), desk);
        }
    }

    fn carry_the_rule(&mut self, id: Id, shuffle: Shuffle, desk: &mut Desk<Message>) {
        let Some(place) = self.window_rules.place_of(id) else {
            return;
        };

        match shuffle {
            Shuffle::To(to) => {
                if self.window_rules.carried.is_none() {
                    self.commit_the_rule(desk);
                }

                let Some(rule) = self.settings.rules.get(place).cloned() else {
                    return;
                };

                self.window_rules
                    .carried
                    .get_or_insert(Carried { rule, from: place });

                let to = to.min(self.settings.rules.len() - 1);

                if to != place {
                    let rule = self.settings.rules.remove(place);

                    self.settings.rules.insert(to, rule);
                    self.window_rules.move_the_id(place, to);
                }
            }

            Shuffle::LetGo => {
                if let Some(Carried { rule, from }) = self.window_rules.carried.take()
                    && from != place
                {
                    self.change(&moved(rule, place), desk);
                }
            }

            Shuffle::Away => {}
        }
    }

    fn move_the_rule(&mut self, from: usize, to: usize, desk: &mut Desk<Message>) {
        self.commit_the_rule(desk);

        if from == to {
            return;
        }

        let Some(rule) = self.settings.rules.get(from).cloned() else {
            return;
        };

        self.window_rules.move_the_id(from, to);
        self.change(&moved(rule, to), desk);
    }

    fn delete_the_rule(&mut self, id: Id, desk: &mut Desk<Message>) {
        self.commit_the_rule(desk);

        let Some(place) = self.window_rules.place_of(id) else {
            return;
        };
        let Some(rule) = self.settings.rules.get(place).cloned() else {
            return;
        };
        let name = view::name_of(self, &rule.program);

        self.change(&removed(place, rule.clone()), desk);
        self.window_rules.follow(&self.settings.rules);
        self.window_rules.deleted = Some(Deleted { place, rule, name });
    }

    fn take_the_delete_back(&mut self, desk: &mut Desk<Message>) {
        let Some(Deleted { place, rule, .. }) = self.window_rules.deleted.take() else {
            return;
        };

        self.change(&inserted(place, rule), desk);
        self.window_rules.follow(&self.settings.rules);
    }

    fn rule_for(&mut self, program: &str, running: Option<Running>, desk: &mut Desk<Message>) {
        self.commit_the_rule(desk);
        self.window_rules.follow(&self.settings.rules);

        let found = self.settings.rules.iter().position(|rule| {
            rule.title.is_empty() && rule.windows == Kinds::All && rule.is_of_program(program)
        });

        if found.is_none() {
            let rule = Rule {
                program: program.to_owned(),
                ..Rule::default()
            };

            self.window_rules.deleted = None;
            self.change(&added(rule), desk);
            self.window_rules.follow(&self.settings.rules);
        }

        let Some(id) = self
            .window_rules
            .id_at(found.unwrap_or(self.settings.rules.len().saturating_sub(1)))
        else {
            return;
        };

        self.window_rules.open = Some(id);
        self.window_rules.pointed = None;
        self.window_rules.as_it_is = running.map(|running| (id, running));
        desk.give_the_keys_to_an_area(id.key());
        desk.bring_into_view(view::key_of_the_card(id));
    }

    fn open_what_was_wanted(&mut self, desk: &mut Desk<Message>) {
        let Some(wanted) = self.window_rules.wanted.take() else {
            return;
        };
        let found = self
            .window_rules
            .running
            .iter()
            .find(|running| running.identifier == wanted)
            .cloned();

        if let Some(running) = found {
            let program = running.program.clone();

            self.rule_for(&program, Some(running), desk);
        }
    }

    fn now_of(&self, id: Id) -> Now {
        let Some(rule) = self
            .window_rules
            .place_of(id)
            .and_then(|place| self.settings.rules.get(place))
        else {
            return Now::default();
        };
        let running = self
            .window_rules
            .as_it_is
            .as_ref()
            .filter(|(of, _)| *of == id)
            .map(|(_, running)| running)
            .or_else(|| {
                self.window_rules
                    .running
                    .iter()
                    .find(|running| rule.is_of_program(&running.program))
            });
        let mut now = running.map_or_else(Now::default, |running| running.now(&self.screens.here));

        if now.screen.is_none() {
            now.screen = self
                .screens
                .here
                .first()
                .map(|screen| screen.name().to_owned());
        }

        now
    }
}

fn number_of(leaf: &str, ruled: &Ruled) -> Option<i32> {
    match (leaf, ruled.size, ruled.opens_at) {
        (WIDTH, Some(size), _) => Some(size.width.into()),
        (HEIGHT, Some(size), _) => Some(size.height.into()),
        (ACROSS, _, Some(OpensAt::Place { x, .. })) => Some(x),
        (DOWN, _, Some(OpensAt::Place { y, .. })) => Some(y),
        _ => None,
    }
}

fn put_number(leaf: &str, number: f64, ruled: &mut Ruled) {
    const SIDES: std::ops::RangeInclusive<f64> = 100.0..=u16::MAX as f64;
    const PLACES: std::ops::RangeInclusive<f64> = -100_000.0..=100_000.0;

    match (leaf, &mut ruled.size, &mut ruled.opens_at) {
        (WIDTH, Some(size), _) if SIDES.contains(&number) => size.width = number as u16,
        (HEIGHT, Some(size), _) if SIDES.contains(&number) => size.height = number as u16,

        (ACROSS, _, Some(OpensAt::Place { x, .. })) if PLACES.contains(&number) => {
            *x = number as i32;
        }

        (DOWN, _, Some(OpensAt::Place { y, .. })) if PLACES.contains(&number) => {
            *y = number as i32;
        }

        _ => {}
    }
}

fn replaced(place: usize, before: Rule, after: Rule) -> Change {
    Change::by(move |settings| {
        if settings.rules.get(place) == Some(&after) {
            return;
        }

        if let Some(found) = found(&settings.rules, place, &before) {
            settings.rules[found].clone_from(&after);
        }
    })
}

fn removed(place: usize, rule: Rule) -> Change {
    Change::by(move |settings| {
        if let Some(found) = found(&settings.rules, place, &rule) {
            settings.rules.remove(found);
        }
    })
}

fn moved(rule: Rule, to: usize) -> Change {
    Change::by(move |settings| {
        if settings.rules.get(to) == Some(&rule) {
            return;
        }

        if let Some(from) = settings.rules.iter().position(|one| *one == rule) {
            let rule = settings.rules.remove(from);

            settings.rules.insert(to.min(settings.rules.len()), rule);
        }
    })
}

fn added(rule: Rule) -> Change {
    Change::by(move |settings| settings.rules.push(rule.clone()))
}

fn inserted(place: usize, rule: Rule) -> Change {
    Change::by(move |settings| {
        settings
            .rules
            .insert(place.min(settings.rules.len()), rule.clone());
    })
}

fn found(rules: &[Rule], place: usize, rule: &Rule) -> Option<usize> {
    if rules.get(place) == Some(rule) {
        Some(place)
    } else {
        rules.iter().position(|one| one == rule)
    }
}

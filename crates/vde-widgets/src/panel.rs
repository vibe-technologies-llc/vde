use std::borrow::Cow;

mod aloud;
mod controls;
mod face;
mod fields;
mod list;
mod page;
mod ticks;
mod told;

pub use controls::{
    ChoiceBar, Style, Touch, draw_a_sign_before, draw_a_switch_on, draw_a_touched_choice,
    draw_a_touched_sign_before, draw_a_touched_slider, draw_a_touched_switch, draw_bound,
    draw_choice, draw_choice_in, draw_slider, draw_switch, draw_undo, light_around_a_knob,
    options_in, track_at_rest, track_of, wide_while_waiting,
};
use controls::{copy_in, steps};
use face::Face;
pub use fields::{
    Card, Cards, Control, Field, Kinds, Number, Pick, Preset, Said, Section, Tick, Ticks,
};
use list::{Choices, Listed, Open, Sought as Words, draw_choices, draw_search, draw_the_card};
use page::{Asked as Sought, Page};
use ticks::Preview;
pub use told::{Form, Reach, Told};
use vde_core::{Chord, Key, KeyEvent, Modifiers, Stroke};

use crate::{Measure, Rect, Room, Sketch, TextField, words};

const A_PAGE: usize = 9;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Shown {
    Section(usize),
    Changed,
    Found,
}

impl Shown {
    const fn section(self) -> Option<usize> {
        match self {
            Self::Section(section) => Some(section),
            Self::Changed | Self::Found => None,
        }
    }

    fn name(self, sections: &[Section]) -> &'static str {
        match self {
            Self::Section(section) => sections.get(section).map_or("", |section| section.name),
            Self::Changed => words::changed(),
            Self::Found => words::found(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    Change { key: String, said: Said },
    Copy { key: String, name: String },
    Press { key: String },
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trying<'a> {
    pub section: usize,
    pub group: &'static str,
    pub value: Option<(&'a str, f64)>,
    pub option: Option<(&'a str, &'a str)>,
    pub is_slid: bool,
}

pub trait Book {
    fn sections(&self) -> Vec<Section>;

    fn fields(&self) -> Vec<Field>;

    fn foot(&self, _has_changes: bool) -> Option<Field> {
        None
    }

    fn draw_the_head(&self, _trying: &Trying<'_>, _within: Rect, _on: &mut Sketch<'_>) {}
}

#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub room: Room,
    pub book: &'a dyn Book,
    pub measure: &'a Measure,
}

#[derive(Clone, Debug, PartialEq)]
enum Doing {
    Text {
        key: String,
        field: TextField,
    },
    Chord {
        key: String,
    },
    List {
        key: String,
        typed: TextField,
        at: usize,
        scrolled: Option<f32>,
    },
    Number {
        key: String,
        typed: TextField,
        is_all_taken: bool,
    },
    Beside {
        key: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Seek,
    Nav(usize),
    Group(usize),
    Changed,
    Heading(usize),
    Chip(usize),
    Undo(usize),
    Option(usize, usize),
    Less(usize),
    More(usize),
    Slider(usize),
    Value(usize),
    Listed(usize),
    Search,
    Beside(usize, usize),
    Card(usize, usize),
    Copy(usize, usize),
    Control(usize),
    Row(usize),
    Nothing,
}

impl Hit {
    fn place(self) -> Option<usize> {
        match self {
            Self::Undo(place)
            | Self::Option(place, _)
            | Self::Less(place)
            | Self::More(place)
            | Self::Slider(place)
            | Self::Value(place)
            | Self::Beside(place, _)
            | Self::Card(place, _)
            | Self::Copy(place, _)
            | Self::Control(place)
            | Self::Row(place) => Some(place),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    section: usize,
    group: Option<usize>,
    is_on_the_changed: bool,
    kind: usize,
    chip: usize,
    focused: Option<usize>,
    card: usize,
    is_among_the_cards: bool,
    scrolled: f32,
    beside_scrolled: Option<f32>,
    tried: Option<(String, f64)>,
    stepping: Option<(String, f64)>,
    sought_beside: TextField,
    is_led_by_keys: bool,
    seek: TextField,
    struck: Option<Chord>,
    doing: Option<Doing>,
    hover: Option<Hit>,
    sliding: Option<String>,
    is_scrolled_by_hand: bool,
}

impl Panel {
    pub fn is_typing(&self) -> bool {
        matches!(self.doing, Some(Doing::Chord { .. }))
    }

    pub fn is_sliding(&self) -> bool {
        self.sliding.is_some() || self.stepping.is_some()
    }

    fn is_seeking(&self) -> bool {
        self.struck.is_some() || !self.seek.text.trim().is_empty()
    }

    fn shown(&self) -> Shown {
        if self.is_seeking() {
            Shown::Found
        } else if self.is_on_the_changed {
            Shown::Changed
        } else {
            Shown::Section(self.section)
        }
    }

    fn trying<'a>(
        &'a self,
        fields: &'a [Field],
        page: &Page,
        book: &dyn Book,
    ) -> Option<Trying<'a>> {
        let section = self.shown().section()?;
        let option = fields.iter().enumerate().find_map(|(place, field)| {
            let Control::Pick(pick) = &field.control else {
                return None;
            };

            if !pick.is_beside {
                return None;
            }

            let option = match self.hover {
                Some(Hit::Beside(_, row)) => pick.options.get(row),
                _ if self.focused == Some(place) => pick.options.get(self.card),
                _ => None,
            };

            option.map(|option| (field.key.as_str(), option.as_str()))
        });

        Some(Trying {
            section,
            group: book
                .sections()
                .get(section)
                .and_then(|section| section.groups.get(page.active).copied())
                .unwrap_or_default(),
            value: self
                .tried
                .as_ref()
                .map(|(key, value)| (key.as_str(), *value)),
            option,
            is_slid: self.sliding.is_some() && self.tried.is_some(),
        })
    }

    pub fn room_of_the_section(&self, around: &Around<'_>) -> Option<(usize, Rect)> {
        let section = self.shown().section()?;
        let page = self.page(&[], around);

        Some((
            section,
            Rect {
                x: page.title.x,
                width: page.title.width,
                ..page.view
            },
        ))
    }

    fn fields(&self, around: &Around<'_>) -> Vec<Field> {
        let sections = around.book.sections();
        let words = self.seek.text.trim();
        let has_the_words = |name: &str| name.to_lowercase().contains(&words.to_lowercase());

        let shown = self.shown();
        let mut listed = around.book.fields();

        match shown {
            Shown::Section(section) => {
                listed.retain(|field| field.section == section);

                let kinds = listed.iter().enumerate().find_map(|(place, field)| {
                    let Control::Cards(cards) = &field.control else {
                        return None;
                    };

                    Some((
                        place,
                        Field::of_kinds(field, cards.kinds.as_ref()?, self.kind),
                    ))
                });

                if let Some((place, kinds)) = kinds {
                    listed.insert(place, kinds);
                }
            }

            Shown::Changed => {
                listed.retain(|field| field.is_said && field.is_a_change);
                listed.extend(around.book.foot(!listed.is_empty()));
            }

            Shown::Found => {}
        }

        if shown != Shown::Changed {
            listed.sort_by_key(|field| field.is_beside_in(shown));
        }

        let sought = shown
            .section()
            .map_or("", |_| self.sought_beside.text.trim())
            .to_lowercase();
        let is_shown = |card: &Card| match shown {
            Shown::Section(_) => self.kind == 0 || card.kind == self.kind,
            Shown::Changed => card.when.is_some(),
            Shown::Found => true,
        };

        for field in &mut listed {
            match &mut field.control {
                Control::Number(number) => {
                    if let Some((_, value)) =
                        self.tried.as_ref().filter(|(key, _)| *key == field.key)
                    {
                        *number = number.at(*value);
                    }
                }

                Control::Pick(pick) if pick.is_beside && !sought.is_empty() => pick
                    .options
                    .retain(|option| option.to_lowercase().contains(&sought)),

                Control::Cards(cards) => cards.cards.retain(is_shown),
                _ => {}
            }
        }

        if let Some(struck) = self.struck {
            listed.retain(|field| field.is_struck_by(struck));
            return listed;
        }

        if words.is_empty() {
            return listed;
        }

        listed.retain_mut(|field| {
            let section = sections
                .get(field.section)
                .map_or("", |section| section.name);

            if field.answers_to(words, section) {
                return true;
            }

            match &mut field.control {
                Control::Cards(cards) => {
                    cards.cards.retain(|card| has_the_words(&card.name));
                    !cards.cards.is_empty()
                }

                Control::Pick(pick) if pick.is_beside => {
                    pick.options.retain(|option| has_the_words(option));
                    !pick.options.is_empty()
                }

                _ => false,
            }
        });
        listed
    }

    fn page(&self, fields: &[Field], around: &Around<'_>) -> Page {
        Page::of(
            &Sought {
                sections: &around.book.sections(),
                fields,
                shown: self.shown(),
                group: self.group,
                scrolled: self.scrolled,
                beside_scrolled: self.beside_scrolled,
            },
            around,
        )
    }

    pub fn scroll(&mut self, by: f32, (x, y): (f32, f32), is_by_hand: bool, around: &Around<'_>) {
        let fields = self.fields(around);
        let page = self.page(&fields, around);

        if let Some(listed) = self.listed(&fields, &page, around) {
            if listed.whole.holds(x, y)
                && let Some(Doing::List { scrolled, .. }) = &mut self.doing
            {
                *scrolled = Some((listed.rows.scrolled + by).clamp(0.0, listed.rows.most));
            }

            return;
        }

        if let Some(families) = page
            .beside
            .filter(|families| families.most > 0.0 && families.within.holds(x, y))
        {
            self.beside_scrolled = Some((families.scrolled + by).clamp(0.0, families.most));
            self.is_scrolled_by_hand = is_by_hand;
            return;
        }

        self.group = None;
        self.scrolled = (page.scrolled + by).clamp(0.0, page.most);
        self.is_scrolled_by_hand = is_by_hand;
    }

    pub fn typed(&mut self, event: &KeyEvent, around: &Around<'_>) -> Vec<Asked> {
        if event.stroke == Stroke::Release {
            return Vec::new();
        }

        self.hover = None;
        self.is_scrolled_by_hand = false;

        let event = &*match self.doing {
            Some(Doing::Chord { .. }) => Cow::Borrowed(event),
            _ => event.on_the_main_keys(),
        };

        if let Some(doing) = self.doing.take() {
            return self.go_on(doing, event, around);
        }

        if let Key::Held(_) = event.key {
            return Vec::new();
        }

        self.is_led_by_keys = true;

        let fields = self.fields(around);
        let focused = self.focused.and_then(|place| fields.get(place));
        let held = event.modifiers.without_locks();
        let is_a_chord =
            !(held & !Modifiers::SHIFT).is_empty() || matches!(event.key, Key::Function(_));

        if is_a_chord && !self.edits_what_is_sought(event) {
            if let Some(field) = focused
                && matches!(&field.control, Control::Cards(cards) if cards.can_be_copied)
                && held == Modifiers::CONTROL
                && event.key == Key::Letter('c')
            {
                return self.copied(field);
            }

            self.strike(Chord::new(held, event.key));
            return Vec::new();
        }

        let asked = match event.key {
            Key::Escape if self.is_seeking() => {
                self.seek_nothing();
                Vec::new()
            }

            Key::Escape => vec![Asked::Leave],

            Key::Tab => {
                self.go_to_the_next(held.has(Modifiers::SHIFT), around.book.sections().len());
                return Vec::new();
            }

            Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                self.go(event.key, &fields, around);
                Vec::new()
            }

            Key::Left | Key::Right => {
                let by = if event.key == Key::Left { -1.0 } else { 1.0 };

                match focused {
                    Some(field) => self.turn(field, by),
                    None => Vec::new(),
                }
            }

            Key::Delete if focused.is_some_and(|field| field.is_said) => focused
                .map(|field| changed(&field.key, Said::AsMade))
                .into_iter()
                .collect(),

            Key::Enter => match focused {
                Some(field) => self.press(field),

                None => {
                    self.focused = (!fields.is_empty()).then_some(0);
                    Vec::new()
                }
            },

            Key::Letter(' ') if self.focused.is_some() && !self.is_seeking() => {
                focused.map_or_else(Vec::new, |field| self.press(field))
            }

            _ => {
                self.struck = None;

                if self.seek.typed_as_seen(event, around.measure) {
                    self.focused = None;
                    self.is_among_the_cards = false;
                    self.card = 0;
                    self.scrolled = 0.0;
                }

                return Vec::new();
            }
        };

        self.show_the_focused(around);
        asked
    }

    fn edits_what_is_sought(&self, event: &KeyEvent) -> bool {
        !self.seek.text.is_empty()
            && event.modifiers.without_locks() == Modifiers::CONTROL
            && matches!(event.key, Key::Backspace | Key::Left | Key::Right)
    }

    fn strike(&mut self, chord: Chord) {
        if chord.to_string().parse::<Chord>().is_ok() {
            self.seek = TextField::default();
            self.struck = Some(chord);
            self.focused = None;
            self.scrolled = 0.0;
        }
    }

    fn seek_nothing(&mut self) {
        self.seek = TextField::default();
        self.struck = None;
        self.focused = None;
        self.is_among_the_cards = false;
        self.scrolled = 0.0;
        self.group = None;
    }

    fn go_to_the_next(&mut self, is_back: bool, last: usize) {
        let place = if self.is_on_the_changed {
            last
        } else {
            self.section
        };
        let step = if is_back { last } else { 1 };

        let next = (place + step) % (last + 1);

        if next < last {
            self.go_to(next);
        } else {
            self.go_to_the_changed();
        }
    }

    fn go_to_the_changed(&mut self) {
        self.go_to(self.section);
        self.is_on_the_changed = true;
    }

    fn go_to_the_group(&mut self, section: usize, group: usize, around: &Around<'_>) {
        self.go_to(section);

        let page = self.page(&self.fields(around), around);

        if let Some(heading) = page.headings.get(group) {
            self.scrolled = (heading.rect.y - page.view.y).clamp(0.0, page.most);
        }

        self.group = Some(group);
    }

    fn go_to(&mut self, section: usize) {
        self.seek_nothing();
        self.card = 0;
        self.sought_beside = TextField::default();
        self.beside_scrolled = None;
        self.is_on_the_changed = false;
        self.section = section;
    }

    fn go(&mut self, key: Key, fields: &[Field], around: &Around<'_>) {
        if fields.is_empty() {
            return;
        }

        let page = self.page(fields, around);
        let is_down = matches!(key, Key::Down | Key::PageDown);
        let steps = if matches!(key, Key::PageUp | Key::PageDown) {
            A_PAGE
        } else {
            1
        };

        for _ in 0..steps {
            if !self.step(is_down, fields, &page) {
                break;
            }
        }
    }

    fn step(&mut self, is_down: bool, fields: &[Field], page: &Page) -> bool {
        let Some(place) = self.focused else {
            if is_down {
                self.enter(0, true, fields, page);
            }

            return is_down;
        };

        let place = place.min(fields.len() - 1);
        let cards = page.cards_of(place);

        let has_a_head = matches!(fields[place].control, Control::Ticks(_));

        if has_a_head && is_down != self.is_among_the_cards && (is_down || self.card == 0) {
            self.is_among_the_cards = is_down;
            self.card = 0;
            return true;
        }

        if cards.count > 0 && (!has_a_head || self.is_among_the_cards) {
            if is_down && self.card + cards.across < cards.count {
                self.card += cards.across;
                self.focused = Some(place);
                self.is_among_the_cards = true;
                return true;
            }

            if !is_down && self.card >= cards.across {
                self.card -= cards.across;
                return true;
            }
        }

        if is_down {
            if place + 1 == fields.len() {
                return false;
            }

            self.enter(place + 1, true, fields, page);
        } else if place > 0 {
            self.enter(place - 1, false, fields, page);
        } else {
            self.focused = None;
            self.is_among_the_cards = false;
            return false;
        }

        true
    }

    fn enter(&mut self, place: usize, is_from_above: bool, fields: &[Field], page: &Page) {
        let cards = page.cards_of(place);
        let worn = match &fields[place].control {
            Control::Pick(pick) if cards.count > 0 => pick
                .options
                .iter()
                .position(|option| *option == pick.chosen),

            _ => None,
        };

        let is_at_its_head = is_from_above && matches!(fields[place].control, Control::Ticks(_));

        self.focused = Some(place);
        self.is_among_the_cards = cards.count > 0 && !is_at_its_head;
        self.card = match worn {
            Some(worn) => worn,
            None if is_from_above => 0,
            None => cards.count.saturating_sub(1),
        };
    }

    fn turn(&mut self, field: &Field, by: f64) -> Vec<Asked> {
        let listed = match &field.control {
            Control::Cards(cards) => Some(cards.cards.len()),
            Control::Pick(pick) if field.is_beside_in(self.shown()) => Some(pick.options.len()),
            _ => None,
        };

        if let Some(count) = listed {
            self.card = if by > 0.0 {
                (self.card + 1).min(count.saturating_sub(1))
            } else {
                self.card.saturating_sub(1)
            };
            return Vec::new();
        }

        if let Control::Ticks(_) = field.control {
            if self.is_among_the_cards {
                return Vec::new();
            }

            return self
                .chosen_from(field, usize::from(by > 0.0))
                .into_iter()
                .collect();
        }

        let names = field.control.names();

        if let Some(chosen) = field.control.chosen() {
            let next = if by > 0.0 {
                (chosen + 1).min(names.len() - 1)
            } else {
                chosen.saturating_sub(1)
            };

            return self.chosen_from(field, next).into_iter().collect();
        }

        match &field.control {
            Control::Pick(pick) => {
                let place = pick
                    .options
                    .iter()
                    .position(|option| *option == pick.chosen);
                let next = match place {
                    Some(place) if by < 0.0 => place.checked_sub(1),
                    Some(place) => Some(place + 1),
                    None => Some(0),
                };

                next.and_then(|next| pick.options.get(next))
                    .map(|option| changed(&field.key, Said::Text(option.clone())))
                    .into_iter()
                    .collect()
            }

            Control::Number(number) => vec![changed(&field.key, number.stepped(by).said())],
            Control::Switch { turned, .. } => vec![changed(&field.key, turned.clone())],
            _ => Vec::new(),
        }
    }

    fn press(&mut self, field: &Field) -> Vec<Asked> {
        let key = field.key.clone();

        self.doing = match &field.control {
            Control::Switch { turned, .. } => return vec![changed(&key, turned.clone())],

            Control::Choice(..) | Control::Kinds(..) => {
                let next = field
                    .control
                    .chosen()
                    .map_or(0, |chosen| (chosen + 1) % field.control.names().len());

                return self.chosen_from(field, next).into_iter().collect();
            }

            Control::Ticks(ticks) if self.is_among_the_cards => {
                return ticks
                    .turned_at(self.card)
                    .map(|said| changed(&key, said))
                    .into_iter()
                    .collect();
            }

            Control::Ticks(_) => {
                let next = usize::from(field.control.chosen() == Some(0));

                return self.chosen_from(field, next).into_iter().collect();
            }

            Control::Button(_) => return vec![Asked::Press { key }],

            Control::Text(text, _) => Some(Doing::Text {
                key,
                field: TextField::with(text),
            }),

            Control::Chords(_) => Some(Doing::Chord { key }),

            Control::Pick(pick) if field.is_beside_in(self.shown()) => {
                return pick
                    .options
                    .get(self.card)
                    .map(|option| changed(&key, Said::Text(option.clone())))
                    .into_iter()
                    .collect();
            }

            Control::Pick(pick) => Some(Doing::List {
                key,
                typed: TextField::default(),
                at: pick
                    .options
                    .iter()
                    .position(|option| *option == pick.chosen)
                    .unwrap_or(0),
                scrolled: None,
            }),

            Control::Cards(cards) => {
                return cards
                    .cards
                    .get(self.card)
                    .map(|card| changed(&key, card.said.clone()))
                    .into_iter()
                    .collect();
            }

            Control::Number(number) => Some(Doing::Number {
                key,
                typed: TextField::with(&number.written()),
                is_all_taken: true,
            }),
        };

        Vec::new()
    }

    fn chosen_from(&mut self, field: &Field, option: usize) -> Option<Asked> {
        if let Control::Kinds(..) = field.control {
            self.kind = option;
            return None;
        }

        field
            .control
            .said_by(option)
            .map(|said| changed(&field.key, said))
    }

    fn go_on(&mut self, doing: Doing, event: &KeyEvent, around: &Around<'_>) -> Vec<Asked> {
        match doing {
            Doing::Text { key, mut field } => match event.key {
                Key::Escape => Vec::new(),
                Key::Enter | Key::Tab => vec![text_changed(&key, &field.text)],

                _ => {
                    field.typed_as_seen(event, around.measure);
                    self.doing = Some(Doing::Text { key, field });
                    Vec::new()
                }
            },

            Doing::Chord { key } => {
                let held = event.modifiers.without_locks();

                match event.key {
                    Key::Held(_) => {
                        self.doing = Some(Doing::Chord { key });
                        Vec::new()
                    }

                    Key::Escape if held.is_empty() => Vec::new(),

                    Key::Backspace if held.is_empty() => {
                        vec![changed(&key, Said::Several(Vec::new()))]
                    }

                    pressed => {
                        let chord = Chord::new(held, pressed).to_string();

                        if chord.parse::<Chord>().is_err() {
                            return Vec::new();
                        }

                        vec![changed(&key, Said::Text(chord))]
                    }
                }
            }

            Doing::List {
                key,
                mut typed,
                mut at,
                ..
            } => {
                let fields = self.fields(around);
                let options = matching(options_of(&fields, &key), &typed.text);
                let last = options.len().saturating_sub(1);

                match event.key {
                    Key::Escape => return Vec::new(),

                    Key::Enter => {
                        return options
                            .get(at)
                            .map(|option| changed(&key, Said::Text((*option).clone())))
                            .into_iter()
                            .collect();
                    }

                    Key::Down | Key::Tab => at = (at + 1).min(last),
                    Key::Up => at = at.saturating_sub(1),
                    Key::PageDown => at = (at + A_PAGE).min(last),
                    Key::PageUp => at = at.saturating_sub(A_PAGE),

                    _ => {
                        if typed.typed_as_seen(event, around.measure) {
                            at = 0;
                        }
                    }
                }

                self.doing = Some(Doing::List {
                    key,
                    typed,
                    at,
                    scrolled: Some(0.0),
                });
                self.show_the_listed(around);
                Vec::new()
            }

            Doing::Number {
                key,
                typed,
                is_all_taken,
            } => self.write_a_number(key, typed, is_all_taken, event, around),

            Doing::Beside { key } => self.seek_beside(key, event, around),
        }
    }

    pub fn take_text(&mut self, text: &str) {
        self.take_in(text, TextField::insert);
    }

    pub fn paste_text(&mut self, text: &str) {
        self.take_in(text, TextField::paste);
    }

    fn take_in(&mut self, text: &str, put: fn(&mut TextField, &str)) {
        match &mut self.doing {
            Some(Doing::Text { field, .. } | Doing::List { typed: field, .. }) => {
                put(field, text);
            }

            Some(Doing::Number {
                typed,
                is_all_taken,
                ..
            }) => {
                if std::mem::take(is_all_taken) {
                    typed.select_all();
                }

                put(typed, text);
            }

            Some(Doing::Beside { .. }) => {
                put(&mut self.sought_beside, text);
                self.show_the_first_beside();
            }

            Some(Doing::Chord { .. }) => {}

            None => {
                self.struck = None;
                self.focused = None;
                put(&mut self.seek, text);
            }
        }
    }

    fn copied(&self, field: &Field) -> Vec<Asked> {
        let Control::Cards(cards) = &field.control else {
            return Vec::new();
        };

        cards
            .cards
            .get(self.card)
            .map(|card| Asked::Copy {
                key: field.key.clone(),
                name: card.name.clone(),
            })
            .into_iter()
            .collect()
    }

    fn hit(
        &self,
        x: f32,
        y: f32,
        fields: &[Field],
        page: &Page,
        around: &Around<'_>,
    ) -> Option<Hit> {
        let measure = around.measure;

        if !page.whole.holds(x, y) {
            return None;
        }

        if page.nav.seek.holds(x, y) {
            return Some(Hit::Seek);
        }

        if page.nav.changed.holds(x, y) {
            return Some(Hit::Changed);
        }

        if let Some(group) = page
            .nav
            .groups
            .iter()
            .position(|(_, rect)| rect.holds(x, y))
        {
            return Some(Hit::Group(group));
        }

        if let Some(section) = page.nav.sections.iter().position(|rect| rect.holds(x, y)) {
            return Some(Hit::Nav(section));
        }

        if !page.view.holds(x, y) {
            return Some(Hit::Nothing);
        }

        if page.search.is_some_and(|search| search.holds(x, y)) {
            return Some(Hit::Search);
        }

        if let Some(beside) = page.beside.filter(|beside| beside.within.holds(x, y)) {
            return Some(
                beside
                    .at(x, y)
                    .map_or(Hit::Nothing, |row| Hit::Beside(beside.place, row)),
            );
        }

        if let Some(heading) = page
            .headings
            .iter()
            .position(|heading| heading.leads_to.is_some() && heading.rect.holds(x, y))
        {
            return Some(Hit::Heading(heading));
        }

        let chip = fields
            .iter()
            .zip(&page.items)
            .find_map(|(field, item)| self.preview(field, item, page, measure))
            .and_then(|preview| preview.chips.iter().position(|chip| chip.holds(x, y)));

        if let Some(chip) = chip {
            return Some(Hit::Chip(chip));
        }

        let hit = fields
            .iter()
            .zip(&page.items)
            .enumerate()
            .find_map(|(place, (field, item))| {
                if field.is_said && item.undo.holds(x, y) {
                    return Some(Hit::Undo(place));
                }

                if let Some((card, rect)) = item.cards.all().find(|(_, rect)| rect.holds(x, y)) {
                    let can_be_copied =
                        matches!(&field.control, Control::Cards(cards) if cards.can_be_copied);

                    return Some(if can_be_copied && copy_in(rect, measure).holds(x, y) {
                        Hit::Copy(place, card)
                    } else {
                        Hit::Card(place, card)
                    });
                }

                if item.control.holds(x, y) {
                    return Some(hit_in(place, field, item.control, (x, y), measure));
                }

                item.row.holds(x, y).then_some(Hit::Row(place))
            });

        hit.or(Some(Hit::Nothing))
    }

    fn preview<'a>(
        &self,
        field: &'a Field,
        item: &page::Item,
        page: &Page,
        measure: &Measure,
    ) -> Option<Preview<'a>> {
        match &field.control {
            Control::Ticks(ticks) => Preview::beside(item, ticks, self.chip, page, measure),
            _ => None,
        }
    }

    pub fn holds(&self, x: f32, y: f32, around: &Around<'_>) -> bool {
        let fields = self.fields(around);
        let page = self.page(&fields, around);

        self.listed(&fields, &page, around)
            .is_some_and(|listed| listed.whole.holds(x, y))
            || self.hit(x, y, &fields, &page, around).is_some()
    }

    pub fn point(&mut self, at: Option<(f32, f32)>, around: &Around<'_>) -> bool {
        let hover = at.and_then(|(x, y)| {
            let fields = self.fields(around);
            let page = self.page(&fields, around);

            if let Some(listed) = self.listed(&fields, &page, around) {
                let row = listed.rows.at(x, y).map(Hit::Listed);

                return row.or_else(|| listed.search.holds(x, y).then_some(Hit::Search));
            }

            self.hit(x, y, &fields, &page, around)
        });
        let has_changed = hover != self.hover;

        self.hover = hover;
        has_changed
    }

    pub fn is_over_a_control(&self) -> bool {
        !matches!(
            self.hover,
            None | Some(Hit::Nothing | Hit::Row(_) | Hit::Seek | Hit::Search | Hit::Value(_))
        )
    }

    pub fn is_over_what_is_typed(&self) -> bool {
        matches!(self.hover, Some(Hit::Seek | Hit::Search | Hit::Value(_)))
    }

    pub fn is_a_slider_at(&self, x: f32, y: f32, around: &Around<'_>) -> bool {
        let fields = self.fields(around);
        let page = self.page(&fields, around);

        self.listed(&fields, &page, around).is_none()
            && matches!(self.hit(x, y, &fields, &page, around), Some(Hit::Slider(_)))
    }

    pub fn marked(&self) -> Option<&str> {
        match &self.doing {
            Some(
                Doing::Text { field, .. }
                | Doing::List { typed: field, .. }
                | Doing::Number { typed: field, .. },
            ) => field.selected_text(),

            Some(Doing::Beside { .. }) => self.sought_beside.selected_text(),
            Some(Doing::Chord { .. }) => None,
            None => self.seek.selected_text(),
        }
    }

    pub fn pressed(&mut self, x: f32, y: f32, around: &Around<'_>) -> Vec<Asked> {
        let fields = self.fields(around);
        let page = self.page(&fields, around);

        self.is_scrolled_by_hand = false;

        self.is_led_by_keys = false;

        if let Some(listed) = self.listed(&fields, &page, around) {
            if listed.search.holds(x, y) {
                return Vec::new();
            }

            let Some(Doing::List { key, typed, .. }) = self.doing.take() else {
                return Vec::new();
            };

            return listed
                .rows
                .at(x, y)
                .and_then(|row| {
                    matching(options_of(&fields, &key), &typed.text)
                        .get(row)
                        .map(|option| changed(&key, Said::Text((*option).clone())))
                })
                .into_iter()
                .collect();
        }

        let hit = self.hit(x, y, &fields, &page, around);

        let mut asked = match self.doing.take() {
            Some(Doing::Text { key, field })
                if hit
                    .and_then(Hit::place)
                    .and_then(|place| fields.get(place))
                    .map(|field| &field.key)
                    != Some(&key) =>
            {
                vec![text_changed(&key, &field.text)]
            }

            Some(doing @ Doing::Text { .. }) => {
                self.doing = Some(doing);
                return Vec::new();
            }

            Some(Doing::Number { key, typed, .. }) => {
                let pressed = hit.and_then(Hit::place).and_then(|place| fields.get(place));
                let is_the_same = pressed.is_some_and(|field| field.key == key);

                if is_the_same && matches!(hit, Some(Hit::Value(_))) {
                    self.doing = Some(Doing::Number {
                        key,
                        typed,
                        is_all_taken: false,
                    });
                    return Vec::new();
                }

                let asked = number_written(&key, &typed.text, &fields);

                if is_the_same {
                    return asked;
                }

                asked
            }

            _ => Vec::new(),
        };

        let Some(hit) = hit else {
            return asked;
        };

        if let Some(place) = hit.place() {
            self.focused = Some(place);
            self.is_among_the_cards =
                matches!(hit, Hit::Card(..) | Hit::Copy(..) | Hit::Beside(..));
        }

        let field = hit.place().and_then(|place| fields.get(place));

        if let Some(field) = field
            && let Some(section) = self.shown().section()
        {
            self.group = group_of(around.book.sections().get(section), field);
        }

        match (hit, field) {
            (Hit::Nav(section), _) => self.go_to(section),
            (Hit::Group(group), _) => self.go_to_the_group(self.section, group, around),
            (Hit::Changed, _) => self.go_to_the_changed(),
            (Hit::Chip(chip), _) => self.chip = chip,

            (Hit::Heading(heading), _) => {
                if let Some((section, group)) = page.headings[heading].leads_to {
                    self.go_to_the_group(section, group, around);
                }
            }

            (Hit::Seek, _) => {
                self.focused = None;
                self.is_among_the_cards = false;
            }

            (Hit::Undo(_), Some(field)) => asked.push(changed(&field.key, Said::AsMade)),

            (Hit::Option(_, option), Some(field)) => {
                asked.extend(self.chosen_from(field, option));
            }

            (Hit::Search, _) => {
                self.doing = page
                    .beside
                    .and_then(|beside| fields.get(beside.place))
                    .map(|field| Doing::Beside {
                        key: field.key.clone(),
                    });
            }

            (Hit::Value(_), Some(field)) => asked.extend(self.press(field)),

            (Hit::Less(_), Some(field)) => {
                self.stepping = Some((field.key.clone(), -1.0));
                self.step_on(around);
            }

            (Hit::More(_), Some(field)) => {
                self.stepping = Some((field.key.clone(), 1.0));
                self.step_on(around);
            }

            (Hit::Slider(place), Some(field)) => {
                self.sliding = Some(field.key.clone());

                if let Some(asked_for) = self.slide(field, page.items[place].control, x, around) {
                    asked.push(asked_for);
                }
            }

            (Hit::Card(_, card), Some(field)) => {
                self.card = card;

                match &field.control {
                    Control::Ticks(ticks) => {
                        self.show_the_tick(ticks);
                        asked.extend(self.press(field));
                    }

                    Control::Cards(_) => asked.extend(self.press(field)),
                    _ => {}
                }
            }

            (Hit::Copy(_, card), Some(field)) => {
                self.card = card;
                asked.extend(self.copied(field));
            }

            (Hit::Beside(_, row), Some(field)) => {
                self.card = row;
                asked.extend(self.press(field));
            }

            (Hit::Control(_), Some(field)) => asked.extend(self.press(field)),
            _ => {}
        }

        asked
    }

    fn show_the_tick(&mut self, ticks: &Ticks) {
        self.chip = ticks
            .ticks
            .get(self.card)
            .and_then(|tick| tick.shown_with)
            .unwrap_or(self.chip);
    }

    pub fn slid(&mut self, x: f32, around: &Around<'_>) -> Vec<Asked> {
        let Some(key) = self.sliding.clone() else {
            return Vec::new();
        };
        let fields = self.fields(around);
        let page = self.page(&fields, around);

        fields
            .iter()
            .zip(&page.items)
            .find(|(field, _)| field.key == key)
            .and_then(|(field, item)| self.slide(field, item.control, x, around))
            .into_iter()
            .collect()
    }

    fn slide(
        &mut self,
        field: &Field,
        control: Rect,
        x: f32,
        around: &Around<'_>,
    ) -> Option<Asked> {
        let number = field.control.number()?;
        let track = track_of(control, &number, around.measure);
        let share = f64::from((x - track.x) / track.width);

        let wanted = number.at_a_share(share)?;

        if !wanted.is_said_at_the_end {
            return Some(changed(&field.key, wanted.said()));
        }

        self.tried = Some((field.key.clone(), wanted.value));
        None
    }

    pub fn step_on(&mut self, around: &Around<'_>) -> bool {
        let Some((key, by)) = self.stepping.clone() else {
            return false;
        };

        let stepped = self
            .fields(around)
            .iter()
            .find(|field| field.key == key)
            .and_then(|field| field.control.number())
            .map(|number| number.stepped(by).value);

        self.tried = stepped.map(|value| (key, value));
        self.tried.is_some()
    }

    pub fn let_go(&mut self, around: &Around<'_>) -> Vec<Asked> {
        self.sliding = None;
        self.stepping = None;

        let Some((key, value)) = self.tried.take() else {
            return Vec::new();
        };

        self.fields(around)
            .iter()
            .find(|field| field.key == key)
            .and_then(|field| field.control.number())
            .filter(|number| number.value != value)
            .map(|number| changed(&key, number.at(value).said()))
            .into_iter()
            .collect()
    }

    fn write_a_number(
        &mut self,
        key: String,
        mut typed: TextField,
        mut is_all_taken: bool,
        event: &KeyEvent,
        around: &Around<'_>,
    ) -> Vec<Asked> {
        let fields = self.fields(around);

        match event.key {
            Key::Escape => return Vec::new(),
            Key::Enter | Key::Tab => return number_written(&key, &typed.text, &fields),

            Key::Up | Key::Down => {
                let by = if event.key == Key::Up { 1.0 } else { -1.0 };
                let stepped = fields
                    .iter()
                    .find(|field| field.key == key)
                    .and_then(|field| field.control.number())
                    .map(|number| {
                        let value = number.read(&typed.text).unwrap_or(number.value);

                        number.at(value).stepped(by)
                    });

                if let Some(stepped) = stepped {
                    typed = TextField::with(&stepped.written());
                    is_all_taken = true;
                }
            }

            _ => {
                let writes =
                    !event.text.is_empty() || matches!(event.key, Key::Backspace | Key::Delete);

                if is_all_taken && writes {
                    typed.select_all();
                }

                typed.typed(event);

                if !matches!(event.key, Key::Held(_)) {
                    is_all_taken = false;
                }
            }
        }

        self.doing = Some(Doing::Number {
            key,
            typed,
            is_all_taken,
        });
        Vec::new()
    }

    fn seek_beside(&mut self, key: String, event: &KeyEvent, around: &Around<'_>) -> Vec<Asked> {
        let fields = self.fields(around);
        let place = fields.iter().position(|field| field.key == key);
        let count = match place.map(|place| &fields[place].control) {
            Some(Control::Pick(pick)) => pick.options.len(),
            _ => 0,
        };
        let mut asked = Vec::new();

        match event.key {
            Key::Tab => return asked,

            Key::Escape => {
                let is_blank = self.sought_beside.text.is_empty();

                self.sought_beside = TextField::default();
                self.beside_scrolled = None;

                if is_blank {
                    return asked;
                }
            }

            Key::Enter => {
                if let Some(place) = place {
                    asked = self.press(&fields[place]);
                }
            }

            Key::Down | Key::Up | Key::PageDown | Key::PageUp => {
                let by = if matches!(event.key, Key::PageDown | Key::PageUp) {
                    A_PAGE
                } else {
                    1
                };

                self.card = if self.focused != place {
                    0
                } else if matches!(event.key, Key::Down | Key::PageDown) {
                    (self.card + by).min(count.saturating_sub(1))
                } else {
                    self.card.saturating_sub(by)
                };
                self.focused = place;
                self.is_among_the_cards = true;
                self.show_the_focused(around);
            }

            _ => {
                if self.sought_beside.typed_as_seen(event, around.measure) {
                    self.show_the_first_beside();
                }
            }
        }

        self.doing = Some(Doing::Beside { key });
        asked
    }

    fn show_the_first_beside(&mut self) {
        self.focused = None;
        self.is_among_the_cards = false;
        self.card = 0;
        self.beside_scrolled = Some(0.0);
    }

    pub fn draw(&self, around: &Around<'_>, on: &mut Sketch<'_>) {
        let fields = self.fields(around);
        let page = self.page(&fields, around);
        let style = Style {
            is_slid: self.is_sliding(),
            ..Style::of(on.wear, on.measure)
        };

        Face {
            panel: self,
            fields: &fields,
            page: &page,
            around,
            style,
        }
        .draw(on);

        if let Some(listed) = self.listed(&fields, &page, around) {
            self.draw_the_listed(&listed, around, on);
        }
    }

    fn draw_the_listed(&self, listed: &Listed, around: &Around<'_>, on: &mut Sketch<'_>) {
        let Some(Doing::List { key, typed, at, .. }) = &self.doing else {
            return;
        };
        let wear = *on.wear;
        let fields = self.fields(around);

        let Some(pick) = pick_of(&fields, key) else {
            return;
        };

        let options = matching(&pick.options, &typed.text);
        let pointed = match self.hover {
            Some(Hit::Listed(row)) => Some(row),
            _ => None,
        };

        draw_the_card(listed.whole, on);
        draw_search(
            listed.search,
            &Words {
                typed,
                unless_typed: pick.sought,
                count: options.len(),
                has_the_keys: true,
            },
            wear,
            on,
        );
        draw_choices(
            &listed.rows,
            &Choices {
                options: &options,
                pick,
                at: Some(*at),
                pointed,
            },
            wear,
            on,
        );
        on.scrolled(
            "listed",
            listed.rows.within,
            (listed.rows.scrolled, listed.rows.most),
            self.is_scrolled_by_hand,
        );
        on.entered();
    }

    fn listed(&self, fields: &[Field], page: &Page, around: &Around<'_>) -> Option<Listed> {
        let Some(Doing::List {
            key,
            typed,
            at,
            scrolled,
        }) = &self.doing
        else {
            return None;
        };
        let options = options_of(fields, key);
        let place = fields.iter().position(|field| field.key == *key)?;

        let open = Open {
            place,
            count: matching(options, &typed.text).len(),
            all: options.len(),
            at: *at,
            scrolled: *scrolled,
        };

        Some(Listed::beside(
            page.items[place].control,
            around.room.body,
            &open,
            around.measure,
        ))
    }

    fn show_the_listed(&mut self, around: &Around<'_>) {
        let fields = self.fields(around);
        let page = self.page(&fields, around);

        let Some(listed) = self.listed(&fields, &page, around) else {
            return;
        };

        if let Some(Doing::List { at, scrolled, .. }) = &mut self.doing {
            *scrolled = Some(listed.rows.scrolled_to(*at));
        }
    }

    fn show_the_focused(&mut self, around: &Around<'_>) {
        let fields = self.fields(around);
        let page = self.page(&fields, around);
        let margin = around.measure.of(40.0).min(page.view.height / 4.0);

        self.scrolled = page.scrolled;

        let field = self.focused.and_then(|place| fields.get(place));

        if let Some(field) = field
            && let Some(section) = self.shown().section()
        {
            self.group = group_of(around.book.sections().get(section), field);
        }

        if self.is_among_the_cards
            && let Some(Control::Ticks(ticks)) = field.map(|field| &field.control)
        {
            self.show_the_tick(ticks);
        }

        let Some(item) = self.focused.and_then(|place| page.items.get(place)) else {
            return;
        };

        if let Some(beside) = page
            .beside
            .filter(|beside| self.focused == Some(beside.place))
        {
            self.beside_scrolled = Some(beside.scrolled_to(self.card));
        }

        let shown = if self.is_among_the_cards && item.cards.count > 0 {
            item.cards.rect(self.card)
        } else {
            item.row
        };
        let margin = margin.min((page.view.height - shown.height).max(0.0) / 2.0);

        let above = page.view.y + margin - shown.y;
        let below = shown.bottom() + margin - page.view.bottom();

        let by = if above > 0.0 { -above } else { below.max(0.0) };

        self.scrolled = (page.scrolled + by).clamp(0.0, page.most);
    }
}

fn group_of(section: Option<&Section>, field: &Field) -> Option<usize> {
    section?
        .groups
        .iter()
        .position(|group| *group == field.group)
}

fn hit_in(
    place: usize,
    field: &Field,
    control: Rect,
    (x, y): (f32, f32),
    measure: &Measure,
) -> Hit {
    let parts = options_in(field.control.names().len(), control);

    if !parts.is_empty() {
        return parts
            .iter()
            .position(|part| part.holds(x, y))
            .map_or(Hit::Row(place), |option| Hit::Option(place, option));
    }

    match &field.control {
        Control::Number(number) if number.is_slid => {
            let track = track_of(control, number, measure);

            if x > track.right() + measure.of(10.0) {
                Hit::Value(place)
            } else {
                Hit::Slider(place)
            }
        }

        Control::Number(_) => {
            let (less, more) = steps(control);

            if less.holds(x, y) {
                Hit::Less(place)
            } else if more.holds(x, y) {
                Hit::More(place)
            } else {
                Hit::Value(place)
            }
        }

        _ => Hit::Control(place),
    }
}

fn changed(key: &str, said: Said) -> Asked {
    Asked::Change {
        key: key.to_owned(),
        said,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Knob {
    pub label: &'static str,
    pub section: &'static str,
    pub shown: String,
    pub turned: Option<Asked>,
}

pub fn knobs(book: &dyn Book) -> Vec<Knob> {
    let sections = book.sections();

    book.fields()
        .into_iter()
        .filter(|field| !matches!(field.control, Control::Chords(_)))
        .map(|field| Knob {
            label: field.label,
            section: sections
                .get(field.section)
                .map_or("", |section| section.name),
            shown: match &field.control {
                Control::Cards(cards) => cards.chosen.clone(),
                control => control.shown(),
            },
            turned: match field.control {
                Control::Switch { turned, .. } => Some(changed(&field.key, turned)),
                _ => None,
            },
        })
        .collect()
}

fn text_changed(key: &str, text: &str) -> Asked {
    let text = text.trim();

    changed(
        key,
        if text.is_empty() {
            Said::AsMade
        } else {
            Said::Text(text.to_owned())
        },
    )
}

fn pick_of<'a>(fields: &'a [Field], key: &str) -> Option<&'a Pick> {
    fields.iter().find_map(|field| match &field.control {
        Control::Pick(pick) if field.key == key => Some(pick),
        _ => None,
    })
}

fn options_of<'a>(fields: &'a [Field], key: &str) -> &'a [String] {
    pick_of(fields, key).map_or(&[], |pick| pick.options.as_slice())
}

fn matching<'a>(options: &'a [String], typed: &str) -> Vec<&'a String> {
    let typed = typed.to_lowercase();

    options
        .iter()
        .filter(|option| option.to_lowercase().contains(&typed))
        .collect()
}

fn number_written(key: &str, written: &str, fields: &[Field]) -> Vec<Asked> {
    fields
        .iter()
        .find(|field| field.key == key)
        .and_then(|field| {
            let number = field.control.number()?;
            let value = number.read(written)?;

            (number.value != value).then(|| changed(key, number.at(value).said()))
        })
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests;

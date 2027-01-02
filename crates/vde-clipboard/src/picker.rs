mod draw;
mod lately;
mod layout;
mod shown;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use vde_core::{Key, KeyEvent, Keypad, Modifiers};
use vde_emoji::{Book, Lately, Takes, Tone, Tones};
use vde_toolkit::{
    App, Desk, Element, Heeded, Input, Place, Voiced,
    config::Settings,
    wayland::{News, Pasting, PointerButton},
    widgets::{Entry, Icon, Measure, Rect, Sketch, TextField},
};
use vde_words::common;

pub use self::{lately::Remembered, layout::OpensAt};
use self::{
    layout::{ABOVE_THE_LINES, VIEW},
    shown::{Cell, LATELY, Line, Shown},
};
use crate::{Keeper, kept::Heard, kind, layout::growth_of, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Card,
    EndOfTheField,
    Tab(usize),
    Cell(usize),
    Lane,
    Tones,
    Tone(usize),
    ForEvery,
    Outside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Insert(usize),
    InsertTheCapital(usize),
    Copy(usize),
    ShowTones(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub tones: Option<Tones>,
    pub row: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toning {
    cell: usize,
    chosen: usize,
    is_on_the_switch: bool,
    is_for_every: bool,
}

pub struct Picker {
    keeper: Arc<Keeper>,
    book: Arc<Book>,
    remembered: Remembered,
    lately: Lately,
    pastes: Option<Pasting>,
    most_copied: usize,
    opens_at: OpensAt,
    all: Shown,
    found: Option<Shown>,
    field: TextField,
    chosen: usize,
    pointed: Option<Part>,
    pressed: Option<Part>,
    scrolled: f32,
    glides: bool,
    is_scrolled_by_hand: bool,
    toning: Option<Toning>,
    gathered: Vec<(String, &'static str)>,
    held: Modifiers,
    grows: f32,
}

impl Picker {
    pub fn new(
        keeper: Arc<Keeper>,
        book: Arc<Book>,
        remembered: Remembered,
        pastes: Option<Pasting>,
        most_copied: usize,
        opens_at: OpensAt,
    ) -> Self {
        let lately = remembered.now();

        Self {
            all: Shown::all(&book, &lately),
            keeper,
            book,
            remembered,
            lately,
            pastes,
            most_copied,
            opens_at,
            found: None,
            field: TextField::default(),
            chosen: 0,
            pointed: None,
            pressed: None,
            scrolled: 0.0,
            glides: false,
            is_scrolled_by_hand: false,
            toning: None,
            gathered: Vec::new(),
            held: Modifiers::NONE,
            grows: 1.0,
        }
    }

    fn query(&self) -> &str {
        let typed = &self.field.text;

        typed.strip_prefix('/').unwrap_or(typed).trim()
    }

    fn shown(&self) -> &Shown {
        self.found.as_ref().unwrap_or(&self.all)
    }

    fn cell(&self, at: usize) -> Option<&Cell> {
        self.shown().cells.get(at)
    }

    fn most_scrolled(&self) -> f32 {
        const UNDER_THE_LAST: f32 = 10.0;

        (ABOVE_THE_LINES + self.shown().tall + UNDER_THE_LAST - VIEW).max(0.0)
    }

    fn named(&self) -> Option<&Cell> {
        match self.pointed {
            Some(Part::Cell(at)) if self.toning.is_none() => self.cell(at),
            _ => self.cell(self.chosen),
        }
    }

    fn tab(&self) -> Option<usize> {
        self.found
            .is_none()
            .then(|| self.all.tab_at(self.scrolled))
            .flatten()
    }

    fn stop_seeking(&mut self) {
        self.field = TextField::default();
        self.seek();
    }

    fn seek(&mut self) {
        let query = self.query();

        self.found = (!query.is_empty()).then(|| Shown::found(&self.book, &self.lately, query));
        self.chosen = 0;
        self.scrolled = 0.0;
        self.glides = false;
        self.is_scrolled_by_hand = false;
        self.pointed = None;
        self.toning = None;
    }

    fn scroll_to(&mut self, to: f32, glides: bool) {
        self.scrolled = to.clamp(0.0, self.most_scrolled());
        self.glides = glides;
    }

    fn choose(&mut self, at: usize) {
        self.chosen = at;
        self.is_scrolled_by_hand = false;
        self.pointed = None;

        let Some(placed) = self.shown().line_of(at) else {
            return;
        };
        let (top, bottom) = (placed.top, placed.top + placed.tall);
        let heading = self
            .shown()
            .lines
            .iter()
            .take_while(|line| line.top < top)
            .last()
            .filter(|line| matches!(line.line, Line::Heading(_)))
            .map_or(0.0, |line| line.tall);

        if top - heading < self.scrolled {
            self.scroll_to(top - heading, true);
        } else if bottom + ABOVE_THE_LINES > self.scrolled + VIEW {
            self.scroll_to(bottom + ABOVE_THE_LINES - VIEW, true);
        }
    }

    fn step(&mut self, by: isize) {
        let last = self.shown().cells.len().checked_sub(1);

        if let Some(last) = last {
            self.choose(self.chosen.saturating_add_signed(by).min(last));
        }
    }

    fn step_a_line(&mut self, is_down: bool, times: usize) {
        for _ in 0..times {
            match self.shown().above_or_below(self.chosen, is_down) {
                Some(next) => self.choose(next),
                None => break,
            }
        }
    }

    fn turn_to(&mut self, tab: usize) {
        let Some((_, top)) = self.all.tabs.get(tab).copied() else {
            return;
        };
        let first = self
            .all
            .lines
            .iter()
            .filter(|placed| placed.top >= top)
            .map(|placed| placed.line.cells())
            .find(|cells| !cells.is_empty());

        if self.found.is_some() {
            self.stop_seeking();
        }

        self.chosen = first.map_or(0, |cells| cells.start);
        self.pointed = None;
        self.scroll_to(top, true);
    }

    fn step_a_tab(&mut self, is_back: bool) {
        let many = self.all.tabs.len();
        let now = self.tab().unwrap_or(0);

        if self.found.is_none() && many > 0 {
            let next = if is_back { now + many - 1 } else { now + 1 };

            self.turn_to(next % many);
        }
    }

    fn pick(&mut self, at: usize, stays: bool, desk: &mut Desk<Message>) {
        if let Some(cell) = self.cell(at) {
            let picked = (cell.text.clone(), cell.plain);

            self.gathers(picked, stays, desk);
        }
    }

    fn pick_the_capital(&mut self, at: usize, stays: bool, desk: &mut Desk<Message>) {
        if let Some(capital) = self.cell(at).and_then(|cell| cell.capital) {
            self.gathers((capital.to_owned(), capital), stays, desk);
        }
    }

    fn gathers(&mut self, picked: (String, &'static str), stays: bool, desk: &mut Desk<Message>) {
        self.gathered.push(picked);

        if !stays {
            self.leave(desk);
        }
    }

    fn leave(&mut self, desk: &mut Desk<Message>) {
        self.give_what_was_gathered();
        desk.close();
    }

    fn give_what_was_gathered(&mut self) {
        let gathered = std::mem::take(&mut self.gathered);

        if gathered.is_empty() {
            return;
        }

        let text: String = gathered.iter().map(|(text, _)| text.as_str()).collect();
        let used: Vec<&str> = gathered.iter().map(|(_, plain)| *plain).collect();

        match self.pastes {
            Some(pasting) => self.keeper.insert(&text, pasting),
            None => self.copy(&text),
        }

        self.remembered.uses(&used);
    }

    fn copy(&self, text: &str) {
        let copied = Arc::new(kind::written_down(text));
        let heard = Heard::of(News::Copied(Arc::clone(&copied)), None);

        self.keeper.shelf.lock().hears(heard, self.most_copied);
        self.keeper.give(&copied);
    }

    fn copy_and_leave(&mut self, at: usize, desk: &mut Desk<Message>) {
        let Some((text, plain)) = self.cell(at).map(|cell| (cell.text.clone(), cell.plain)) else {
            return;
        };

        if self.pastes.is_none() {
            self.give_what_was_gathered();
        }

        self.copy(&text);
        self.remembered.uses(&[plain]);
        self.leave(desk);
    }

    fn show_the_tones(&mut self, at: usize) {
        let Some(cell) = self.cell(at).filter(|cell| cell.takes != Takes::Nothing) else {
            return;
        };
        let worn = self
            .lately
            .tones_of(cell.plain)
            .map(|worn| match cell.takes {
                Takes::Two => worn,
                _ => Tones::Both(worn.first()),
            });

        let chosen = choices(cell.takes)
            .iter()
            .position(|choice| choice.tones == worn)
            .unwrap_or(0);

        self.toning = Some(Toning {
            cell: at,
            chosen,
            is_on_the_switch: false,
            is_for_every: false,
        });
        self.choose(at);
    }

    fn in_tones(&self, cell: &Cell, tones: Option<Tones>) -> String {
        self.book.known(cell.plain).map_or_else(
            || cell.plain.to_owned(),
            |known| known.item.toned(tones).into_owned(),
        )
    }

    fn wear(&mut self, chosen: usize, stays: bool, desk: &mut Desk<Message>) {
        let Some(toning) = self.toning.take() else {
            return;
        };
        let Some(cell) = self.cell(toning.cell).cloned() else {
            return;
        };
        let Some(choice) = choices(cell.takes).get(chosen).copied() else {
            return;
        };

        let text = self.in_tones(&cell, choice.tones);

        self.remembered
            .wears(cell.plain, choice.tones, toning.is_for_every);
        self.gathers((text, cell.plain), stays, desk);

        if stays {
            self.look_again();
        }
    }

    fn look_again(&mut self) {
        self.lately = self.remembered.now();
        self.all = Shown::all(&self.book, &self.lately);

        if self.found.is_some() {
            self.found = Some(Shown::found(&self.book, &self.lately, self.query()));
        }

        self.chosen = self.chosen.min(self.shown().cells.len().saturating_sub(1));
    }

    fn typed_among_the_tones(&mut self, key: Key, stays: bool, desk: &mut Desk<Message>) {
        let takes = self
            .toning
            .as_ref()
            .and_then(|toning| self.cell(toning.cell))
            .map_or(Takes::Nothing, |cell| cell.takes);
        let choices = choices(takes);
        let Some(toning) = &mut self.toning else {
            return;
        };

        match key {
            Key::Escape => self.toning = None,
            Key::Tab => toning.is_on_the_switch = true,
            Key::Up if toning.is_on_the_switch => toning.is_on_the_switch = false,

            Key::Up => {
                if let Some(above) = in_the_row_beside(&choices, toning.chosen, false) {
                    toning.chosen = above;
                }
            }

            Key::Down => match in_the_row_beside(&choices, toning.chosen, true) {
                Some(below) => toning.chosen = below,
                None => toning.is_on_the_switch = true,
            },

            Key::Left | Key::Right if !toning.is_on_the_switch => {
                let next = if key == Key::Left {
                    toning.chosen.checked_sub(1)
                } else {
                    Some(toning.chosen + 1)
                };
                let is_in_the_same_row = |next: &usize| {
                    choices.get(*next).map(|choice| choice.row)
                        == choices.get(toning.chosen).map(|choice| choice.row)
                };

                if let Some(next) = next.filter(is_in_the_same_row) {
                    toning.chosen = next;
                }
            }

            Key::Enter | Key::Letter(' ') if toning.is_on_the_switch => {
                toning.is_for_every = !toning.is_for_every;
            }

            Key::Enter => {
                let chosen = toning.chosen;

                self.wear(chosen, stays, desk);
            }

            _ => {}
        }
    }

    fn typed(&mut self, event: &KeyEvent, measure: &Measure, desk: &mut Desk<Message>) {
        const A_PAGE: usize = 5;

        let held = event.modifiers.without_locks();
        let key = as_seen(event.key, vde_words::spoken().is_leftward());
        let is_kept_open = held.has(Modifiers::CONTROL);

        if matches!(key, Key::Held(_)) {
            return;
        }

        if self.toning.is_some() {
            self.typed_among_the_tones(key, is_kept_open, desk);
            return;
        }

        match key {
            Key::Escape if self.field.text.is_empty() => self.leave(desk),

            Key::Escape => self.stop_seeking(),

            Key::Up => self.step_a_line(false, 1),
            Key::Down => self.step_a_line(true, 1),
            Key::Left if held.is_empty() => self.step(-1),
            Key::Right if held.is_empty() => self.step(1),
            Key::PageUp => self.step_a_line(false, A_PAGE),
            Key::PageDown => self.step_a_line(true, A_PAGE),
            Key::Tab => self.step_a_tab(held == Modifiers::SHIFT),

            Key::Enter if held.has(Modifiers::SHIFT) => {
                if self
                    .cell(self.chosen)
                    .is_some_and(|cell| cell.capital.is_some())
                {
                    self.pick_the_capital(self.chosen, is_kept_open, desk);
                } else {
                    self.show_the_tones(self.chosen);
                }
            }

            Key::Enter => self.pick(self.chosen, is_kept_open, desk),

            Key::Letter('c') if held == Modifiers::CONTROL => {
                self.copy_and_leave(self.chosen, desk);
            }

            Key::Letter('v') if held == Modifiers::CONTROL => desk.paste(),

            _ => {
                if !self.takes_a_number(event, desk) {
                    let before = self.field.text.clone();

                    self.field.typed_as_seen(event, measure);

                    if self.field.text != before {
                        self.seek();
                    }
                }
            }
        }
    }

    fn takes_a_number(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> bool {
        let held = event.modifiers.without_locks();
        let is_meant = held.is_empty() && self.field.text.is_empty();
        let is_numbered = matches!(
            self.all.lines.get(1).map(|placed| &placed.line),
            Some(Line::Lately(_))
        );

        let Some(place) = digit_of(event).filter(|_| is_meant && is_numbered) else {
            return false;
        };
        let many = self.all.lines[1].line.cells().len().min(LATELY);

        if place < many {
            self.pick(place, false, desk);
        }

        true
    }

    fn is_pointed_at(&mut self, at: Option<(f32, f32)>, whole: Rect, measure: &Measure) -> Heeded {
        if self.pressed == Some(Part::Lane)
            && let Some((_, y)) = at
        {
            let laid = self.laid(whole, measure);

            self.scroll_to(laid.scrolled_at(y, self.shown().tall), false);
            return Heeded::Anew;
        }

        let part = at.map(|(x, y)| self.laid(whole, measure).part_at(x, y));

        if part == self.pointed {
            return Heeded::AsBefore;
        }

        self.pointed = part;
        Heeded::Anew
    }

    fn is_pressed_at(
        &mut self,
        (x, y): (f32, f32),
        button: PointerButton,
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let laid = self.laid(whole, measure);
        let part = laid.part_at(x, y);
        let is_of_the_tones = matches!(part, Part::Tones | Part::Tone(_) | Part::ForEvery);

        if self.toning.is_some() && !is_of_the_tones {
            self.toning = None;
            return Heeded::Anew;
        }

        match (part, button) {
            (Part::Outside, _) => self.leave(desk),

            (Part::Cell(at), PointerButton::Right) => {
                self.chosen = at;
                desk.offer_at(
                    self.menu_of(at),
                    ((x / measure.scale) as i32, (y / measure.scale) as i32),
                );
            }

            (Part::Lane, PointerButton::Left) => {
                self.pressed = Some(part);
                self.scroll_to(laid.scrolled_at(y, self.shown().tall), true);
            }

            (part, PointerButton::Left) => self.pressed = Some(part),
            _ => {}
        }

        Heeded::Anew
    }

    fn is_let_go_at(
        &mut self,
        (x, y): (f32, f32),
        button: PointerButton,
        held: Modifiers,
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if button != PointerButton::Left {
            return Heeded::AsBefore;
        }

        let part = self.laid(whole, measure).part_at(x, y);
        let stays = held.has(Modifiers::CONTROL);

        if self.pressed.take() != Some(part) {
            return Heeded::Anew;
        }

        match part {
            Part::EndOfTheField => self.stop_seeking(),
            Part::Tab(tab) => self.turn_to(tab),
            Part::Tone(tone) => self.wear(tone, stays, desk),

            Part::Cell(at) => {
                self.chosen = at;
                self.pick(at, stays, desk);
            }

            Part::ForEvery => {
                if let Some(toning) = &mut self.toning {
                    toning.is_for_every = !toning.is_for_every;
                }
            }

            _ => {}
        }

        Heeded::Anew
    }

    fn menu_of(&self, at: usize) -> Vec<Vec<Entry<Message>>> {
        let Some(cell) = self.cell(at) else {
            return Vec::new();
        };
        let entry = |means, icon, text: &str, chord: &str| Entry {
            means,
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: vec![chord.to_owned()],
            marked: None,
        };
        let inserts = self
            .pastes
            .is_some()
            .then(|| entry(Message::Insert(at), Icon::Paste, words::insert(), "Enter"));

        let in_capitals = cell.capital.map(|_| {
            entry(
                Message::InsertTheCapital(at),
                Icon::Font,
                words::capital(),
                "Shift+Enter",
            )
        });
        let copies = entry(Message::Copy(at), Icon::Copy, common::copy(), "Ctrl+C");

        let tones = (cell.takes != Takes::Nothing).then(|| {
            entry(
                Message::ShowTones(at),
                Icon::Hand,
                words::skin_tones(),
                "Shift+Enter",
            )
        });

        [
            inserts
                .into_iter()
                .chain(in_capitals)
                .chain([copies])
                .collect(),
            tones.into_iter().collect(),
        ]
        .into_iter()
        .filter(|group: &Vec<_>| !group.is_empty())
        .collect()
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        self.give_what_was_gathered();
    }
}

impl App for Picker {
    type Message = Message;

    fn title(&self) -> String {
        words::emoji_and_symbols().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn pane(&self) -> Option<vde_toolkit::config::Pane> {
        Some(vde_toolkit::config::Pane::Search)
    }

    fn view(&self) -> Element<Message> {
        Element::Spread
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.grows = growth_of(settings);
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        self.draw(whole, on);
    }

    fn card(&self, whole: Rect, measure: &Measure) -> Option<Rect> {
        Some(self.laid(whole, measure).card)
    }

    fn voiced(&self, whole: Rect, measure: &Measure) -> Vec<Voiced<Message>> {
        let laid = self.laid(whole, measure);
        let count = self.shown().cells.len();
        let field = Voiced::Field {
            rect: laid.field,
            name: self.title(),
            text: self.field.text.clone(),
            anchor: self.field.marked_from(),
            caret: self.field.cursor(),
        };

        let cells = laid.cells.iter().filter_map(|(at, rect)| {
            let cell = self.cell(*at)?;

            Some(Voiced::Item {
                rect: *rect,
                name: cell.name.to_owned(),
                about: cell.text.clone(),
                place: (*at, count),
                is_chosen: *at == self.chosen,
                means: Message::Insert(*at),
            })
        });
        let nothing = (count == 0).then(|| Voiced::Words {
            rect: laid.view,
            words: words::nothing_found().to_owned(),
        });

        [field].into_iter().chain(cells).chain(nothing).collect()
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        match input {
            Input::Key(event) => {
                self.typed(event, measure, desk);
                Heeded::Anew
            }

            Input::Text(text) => {
                self.field.insert(text);
                self.seek();
                Heeded::Anew
            }

            Input::Held(held) => {
                self.held = held;
                Heeded::Not
            }

            Input::Pointed(at) => self.is_pointed_at(at, whole, measure),
            Input::Pressed(at, button) => self.is_pressed_at(at, button, whole, measure, desk),

            Input::Released(at, button) => {
                self.is_let_go_at(at, button, self.held, whole, measure, desk)
            }

            Input::Wheeled((x, y), by) => {
                if self.toning.is_some() || !self.laid(whole, measure).card.holds(x, y) {
                    return Heeded::AsBefore;
                }

                self.is_scrolled_by_hand = true;
                self.scroll_to(self.scrolled + by / (measure.scale * self.grows), false);
                self.pointed = None;
                self.is_pointed_at(Some((x, y)), whole, measure);
                Heeded::Anew
            }

            Input::Rested(_) => Heeded::AsBefore,
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Insert(at) => self.pick(at, false, desk),
            Message::InsertTheCapital(at) => self.pick_the_capital(at, false, desk),
            Message::Copy(at) => self.copy_and_leave(at, desk),
            Message::ShowTones(at) => self.show_the_tones(at),
        }
    }
}

fn choices(takes: Takes) -> Vec<Choice> {
    let choice = |tones, row, column| Choice { tones, row, column };
    let toned: Vec<Choice> = match takes {
        Takes::Nothing => Vec::new(),

        Takes::One => Tone::ALL
            .into_iter()
            .zip(1..)
            .map(|(tone, column)| choice(Some(Tones::Both(tone)), 0, column))
            .collect(),

        Takes::Two => Tone::ALL
            .into_iter()
            .enumerate()
            .flat_map(|(row, first)| {
                Tone::ALL.into_iter().zip(1..).map(move |(second, column)| {
                    choice(Some(Tones::of(first, second)), row, column)
                })
            })
            .collect(),
    };

    [choice(None, 0, 0)].into_iter().chain(toned).collect()
}

fn in_the_row_beside(choices: &[Choice], from: usize, is_below: bool) -> Option<usize> {
    let here = choices.get(from)?;
    let row = if is_below {
        here.row.checked_add(1)?
    } else {
        here.row.checked_sub(1)?
    };

    choices
        .iter()
        .enumerate()
        .filter(|(_, choice)| choice.row == row)
        .min_by_key(|(_, choice)| choice.column.abs_diff(here.column))
        .map(|(place, _)| place)
}

fn as_seen(key: Key, is_leftward: bool) -> Key {
    let key = match key {
        Key::Keypad(Keypad::Enter) => Key::Enter,
        Key::Keypad(Keypad::Up) => Key::Up,
        Key::Keypad(Keypad::Down) => Key::Down,
        Key::Keypad(Keypad::Left) => Key::Left,
        Key::Keypad(Keypad::Right) => Key::Right,
        key => key,
    };

    match key {
        Key::Left if is_leftward => Key::Right,
        Key::Right if is_leftward => Key::Left,
        key => key,
    }
}

fn digit_of(event: &KeyEvent) -> Option<usize> {
    let as_digit = |letter: char| {
        letter
            .to_digit(10)
            .filter(|digit| *digit > 0)
            .map(|digit| digit as usize - 1)
    };

    match event.key {
        Key::Letter(letter) => as_digit(letter).or_else(|| {
            let is_shifted_there =
                !letter.is_alphanumeric() && !event.modifiers.without_locks().has(Modifiers::SHIFT);

            event
                .shifted
                .filter(|_| is_shifted_there)
                .and_then(as_digit)
        }),

        Key::Keypad(Keypad::Digit(digit)) => {
            (1..=9).contains(&digit).then(|| usize::from(digit) - 1)
        }

        _ => None,
    }
}

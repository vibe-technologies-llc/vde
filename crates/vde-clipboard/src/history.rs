use std::{
    io,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use jiff::ZonedDateTime;
use vde_core::{Key, KeyEvent, Keypad, Modifiers, Picture};
use vde_toolkit::{
    Afloat, App, Desk, Element, Heeded, Input, Place, Voiced,
    config::Settings,
    document::{Action, Document, Ending, Rope, Selection},
    said_to_a_new_program,
    wayland::{Copied, Pasting, PointerButton},
    widgets::{Entry, Icon, Measure, Rect, Sketch, TextField},
};
use vde_words::common;

use crate::{
    Keeper,
    days::{Group, by_day},
    deeds::{opens, saves},
    kept::{Cleared, Kept},
    kind::{self, Sort, What},
    layout::{self, AROUND, EditorPlace, INSIDE_A_ROW, growth_of, larger},
    signs::Signs,
    words,
};

pub const UNDOES_FOR: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Paste,
    PastePlain,
    Copy,
    Pin,
    Edit,
    OpenTheLink,
    SaveThePicture,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Pin,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Card,
    Row(usize),
    Quick(usize, Quick),
    Bar,
    EndOfTheField,
    Keep,
    ClearNow,
    Undo,
    Preview,
    PreviewPaste,
    PreviewPlain,
    Editor,
    Save,
    Cancel,
    Outside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Keep,
    Clear,
}

#[derive(Clone, Debug)]
pub enum Message {
    Does(Deed, Arc<Copied>),
    Written(Action),
    Seen(Arc<Copied>, Picture),
    AsksToClear,
    Answers(Answer),
    UndoIsOver(u64),
    Saved(bool),
    ThereIsMore,
}

#[derive(Debug)]
pub struct Look {
    pub copied: Arc<Copied>,
    pub scrolled: f32,
    pub large: Option<Picture>,
}

#[derive(Debug)]
pub struct Edit {
    pub copied: Arc<Copied>,
    pub document: Document,
}

#[derive(Debug)]
pub struct Undo {
    pub cleared: Cleared,
    pub number: u64,
}

pub struct History {
    pub kept: Vec<Kept>,
    pub signs: Signs,
    keeper: Arc<Keeper>,
    pastes: Option<Pasting>,
    most: usize,
    pub hangs_at: (i32, i32),
    pub field: TextField,
    pub pinned: Vec<usize>,
    pub recent: Vec<usize>,
    days: Vec<Group>,
    pub chosen: usize,
    pub scrolled: f32,
    pub pointed: Option<Part>,
    menu_is_at: Option<usize>,
    pub pressed: Option<Part>,
    pointed_since: Option<(usize, Instant)>,
    pointer_is_at: Option<(f32, f32)>,
    pub bar_held_at: Option<f32>,
    pub is_scrolled_by_hand: bool,
    pub asking: Option<Answer>,
    pub asked_about: usize,
    pub look: Option<Look>,
    pub edit: Option<Edit>,
    pub cleared: Option<Undo>,
    pub note: Option<&'static str>,
    walked: bool,
    clearings: u64,
    pub grows: f32,
}

impl Deed {
    pub const fn icon(self) -> Icon {
        match self {
            Self::Paste => Icon::Paste,
            Self::PastePlain => Icon::Letters,
            Self::Copy => Icon::Copy,
            Self::Pin => Icon::Pin,
            Self::Edit => Icon::Pencil,
            Self::OpenTheLink => Icon::Globe,
            Self::SaveThePicture => Icon::Fetch,
            Self::Remove => Icon::Trash,
        }
    }

    pub fn name(self, is_pinned: bool) -> &'static str {
        match self {
            Self::Paste => common::paste(),
            Self::PastePlain => words::paste_plain(),
            Self::Copy => common::copy(),
            Self::Pin if is_pinned => words::unpin(),
            Self::Pin => words::pin(),
            Self::Edit => words::edit(),
            Self::OpenTheLink => words::open_the_link(),
            Self::SaveThePicture => words::save_the_picture(),
            Self::Remove => words::remove(),
        }
    }

    pub fn chord(self) -> &'static str {
        match self {
            Self::Paste => "Enter",
            Self::PastePlain => "Shift+Enter",
            Self::Copy => "Ctrl+C",
            Self::Pin => "Ctrl+P",
            Self::Edit => "F2",
            Self::OpenTheLink => "Ctrl+O",
            Self::SaveThePicture => "Ctrl+S",
            Self::Remove => "Del",
        }
    }

    pub fn can_be_done_with(self, kept: &Kept) -> bool {
        match self {
            Self::Paste | Self::Copy | Self::Pin | Self::Remove => true,
            Self::PastePlain => match &*kept.what {
                What::Text(_) | What::Files { .. } => true,
                What::Picture { .. } | What::Other { .. } => kind::text_of(&kept.copied).is_some(),
            },
            Self::Edit => matches!(*kept.what, What::Text(_)),
            Self::OpenTheLink => matches!(
                &*kept.what,
                What::Text(written) if written.sort == Sort::Link
            ),
            Self::SaveThePicture => kind::picture_bytes(&kept.copied).is_some(),
        }
    }
}

impl History {
    pub fn new(
        keeper: Arc<Keeper>,
        pastes: Option<Pasting>,
        most: usize,
        hangs_at: (i32, i32),
    ) -> Self {
        let kept = keeper.shelf.lock().all();
        let signs = keeper.signs.lock().clone();

        let mut history = Self {
            kept,
            signs,
            keeper,
            pastes,
            most,
            hangs_at,
            field: TextField::default(),
            pinned: Vec::new(),
            recent: Vec::new(),
            days: Vec::new(),
            chosen: 0,
            scrolled: 0.0,
            pointed: None,
            menu_is_at: None,
            pressed: None,
            pointed_since: None,
            pointer_is_at: None,
            bar_held_at: None,
            is_scrolled_by_hand: false,
            asking: None,
            asked_about: 0,
            look: None,
            edit: None,
            cleared: None,
            note: None,
            walked: false,
            clearings: 0,
            grows: 1.0,
        };

        history.arrange();
        history.chosen = history.latest();
        history
    }

    pub fn query(&self) -> &str {
        &self.field.text
    }

    pub fn is_searching(&self) -> bool {
        !self.query().trim().is_empty()
    }

    pub fn words(&self) -> Vec<String> {
        self.query()
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    }

    pub fn unpinned(&self) -> impl Iterator<Item = usize> {
        (0..self.kept.len()).filter(|at| !self.kept[*at].is_pinned())
    }

    pub fn pinned_in_order(&self) -> Vec<usize> {
        let mut pinned: Vec<usize> = (0..self.kept.len())
            .filter(|at| self.kept[*at].is_pinned())
            .collect();

        pinned.sort_by_key(|at| self.kept[*at].pinned_at);
        pinned
    }

    fn arrange(&mut self) {
        let words = self.words();

        if words.is_empty() {
            self.recent = self.unpinned().collect();
            self.pinned = self.pinned_in_order();
            self.days = by_day(
                self.recent.iter().map(|at| &self.kept[*at]),
                &ZonedDateTime::now(),
            );
        } else {
            let whole = self.query().trim().to_lowercase();

            self.recent = (0..self.kept.len())
                .filter(|at| {
                    let what = &self.kept[*at].what;

                    what.is_called(&whole) || {
                        let name = what.name().to_lowercase();

                        words
                            .iter()
                            .all(|word| what.sought().contains(word) || name.contains(word))
                    }
                })
                .collect();
            self.pinned.clear();
            self.days.clear();
        }

        self.chosen = self.chosen.min(self.count().saturating_sub(1));
    }

    pub fn count(&self) -> usize {
        self.pinned.len() + self.recent.len()
    }

    pub fn group_of(&self, row: usize) -> Option<Group> {
        match row.checked_sub(self.pinned.len()) {
            None => Some(Group::Pinned),
            Some(recent) => self.days.get(recent).copied(),
        }
    }

    const fn latest(&self) -> usize {
        if self.recent.is_empty() {
            0
        } else {
            self.pinned.len()
        }
    }

    pub fn at(&self, row: usize) -> Option<&Kept> {
        self.pinned
            .get(row)
            .or_else(|| self.recent.get(row.checked_sub(self.pinned.len())?))
            .map(|at| &self.kept[*at])
    }

    pub fn row_of(&self, copied: &Arc<Copied>) -> Option<usize> {
        (0..self.count()).find(|row| self.at(*row).is_some_and(|kept| kept.copied == *copied))
    }

    fn chosen_copy(&self) -> Option<Arc<Copied>> {
        self.at(self.chosen).map(|kept| Arc::clone(&kept.copied))
    }

    fn menu_of(&self, row: usize) -> Vec<Vec<Entry<Message>>> {
        const GROUPS: [&[Deed]; 2] = [
            &[
                Deed::Paste,
                Deed::PastePlain,
                Deed::OpenTheLink,
                Deed::SaveThePicture,
            ],
            &[Deed::Pin, Deed::Edit, Deed::Remove],
        ];

        let Some(kept) = self.at(row) else {
            return Vec::new();
        };

        GROUPS
            .iter()
            .map(|group| {
                group
                    .iter()
                    .filter(|deed| deed.can_be_done_with(kept))
                    .map(|deed| Entry {
                        means: Message::Does(*deed, Arc::clone(&kept.copied)),
                        icon: deed.icon(),
                        text: deed.name(kept.is_pinned()).to_owned(),
                        about: String::new(),
                        chords: vec![deed.chord().to_owned()],
                        marked: None,
                    })
                    .collect()
            })
            .collect()
    }

    fn reload(&mut self) {
        self.kept = self.keeper.shelf.lock().all();
        self.arrange();
    }

    fn forget_what_is_by_a_row(&mut self) {
        self.look = None;
        self.pressed = None;
        self.pointed = None;
    }

    pub fn does(&mut self, deed: Deed, copied: &Arc<Copied>, desk: &mut Desk<Message>) {
        let Some(kept) = self.kept.iter().find(|kept| kept.copied == *copied) else {
            return;
        };

        if !deed.can_be_done_with(kept) {
            return;
        }

        let what = Arc::clone(&kept.what);

        self.note = None;
        self.asking = None;

        match deed {
            Deed::Paste => self.take(copied, Arc::clone(copied), desk),

            Deed::PastePlain => {
                if let Some(plain) = kind::plain_of(copied) {
                    self.take(copied, Arc::new(plain), desk);
                }
            }

            Deed::Copy => {
                self.keeper.shelf.lock().takes_out(copied);
                self.keeper.give(copied);
                desk.close();
            }

            Deed::Pin => {
                let chosen = self.chosen_copy();
                let done = self.keeper.shelf.lock().turn_the_pin(copied);

                tell_of(done);
                self.reload();

                if let Some(chosen) = chosen {
                    self.follow(&chosen);
                }
            }

            Deed::Remove => {
                let chosen = self.chosen_copy().filter(|chosen| chosen != copied);
                let done = self.keeper.shelf.lock().takes_away(copied);

                if matches!(done, Ok(true)) {
                    self.keeper.give_nothing();
                }

                tell_of(done.map(drop));
                self.forget_what_is_by_a_row();
                self.reload();

                if let Some(chosen) = chosen {
                    self.follow(&chosen);
                }
            }

            Deed::Edit => {
                if let Some(text) = kind::text_of(copied) {
                    self.forget_what_is_by_a_row();
                    self.follow(copied);

                    let mut document = Document::of(Rope::from(text.as_str()), Ending::Lf);

                    document.apply(Action::Select {
                        selection: Selection {
                            anchor: text.len(),
                            head: text.len(),
                        },
                        follows: true,
                    });
                    self.edit = Some(Edit {
                        copied: Arc::clone(copied),
                        document,
                    });
                }
            }

            Deed::OpenTheLink => {
                if let Some(address) = what.link() {
                    opens(address, said_to_a_new_program());
                    desk.close();
                }
            }

            Deed::SaveThePicture => saves(Arc::clone(copied), desk.post()),
        }
    }

    fn follow(&mut self, copied: &Arc<Copied>) {
        if let Some(row) = self.row_of(copied) {
            self.chosen = row;
        }

        self.pointed = None;
    }

    fn take(&mut self, copied: &Arc<Copied>, given: Arc<Copied>, desk: &mut Desk<Message>) {
        self.keeper.shelf.lock().takes_out(copied);
        self.keeper.give(&given);

        if let Some(pasting) = self.pastes {
            self.keeper.paste(pasting);
        }

        desk.close();
    }

    fn paste_the(&mut self, row: usize, desk: &mut Desk<Message>) {
        if let Some(copied) = self.at(row).map(|kept| Arc::clone(&kept.copied)) {
            self.does(Deed::Paste, &copied, desk);
        }
    }

    pub fn can_be_swept(&self) -> bool {
        self.unpinned().next().is_some()
    }

    fn ask_before_clearing(&mut self) {
        self.asking = match self.asking {
            None if self.can_be_swept() => Some(Answer::Keep),
            _ => None,
        };

        if self.asking.is_some() {
            self.asked_about = self.unpinned().count();
        }

        self.look = None;
    }

    fn answers(&mut self, answer: Answer, desk: &mut Desk<Message>) {
        self.asking = None;

        if answer == Answer::Clear {
            self.clear(desk);
        }
    }

    fn clear(&mut self, desk: &mut Desk<Message>) {
        if !self.can_be_swept() {
            return;
        }

        let cleared = self.keeper.shelf.lock().clear();
        let post = desk.post();

        self.keeper.give_nothing();
        self.clearings += 1;

        let number = self.clearings;

        self.cleared = Some(Undo { cleared, number });
        self.forget_what_is_by_a_row();
        self.note = None;
        self.asking = None;
        self.field = TextField::default();
        self.scrolled = 0.0;
        self.reload();
        self.chosen = self.latest();

        thread::spawn(move || {
            thread::sleep(UNDOES_FOR);
            post.send(Message::UndoIsOver(number));
        });
    }

    fn undo(&mut self) {
        let Some(undo) = self.cleared.take() else {
            return;
        };
        let again = self.keeper.shelf.lock().put_back(undo.cleared, self.most);

        if let Some(copied) = again {
            self.keeper.give(&copied);
        }

        self.forget_what_is_by_a_row();
        self.reload();
        self.chosen = self.latest();
        self.keeper.seeks_pictures(&self.kept);
    }

    fn save_the_edit(&mut self) {
        let Some(edit) = self.edit.take() else {
            return;
        };
        let text = edit.document.snapshot().text;
        let text = text.slice(0..text.len());

        if text.trim().is_empty() || kind::text_of(&edit.copied).as_deref() == Some(&text) {
            return;
        }

        let changed = Arc::new(kind::written_down(&text));
        let done = self
            .keeper
            .shelf
            .lock()
            .changes(&edit.copied, Arc::clone(&changed));

        if matches!(done, Ok(true)) {
            self.keeper.give(&changed);
        }

        tell_of(done.map(drop));
        self.reload();
        self.follow(&changed);
    }

    fn open_the_look(&mut self, copied: &Arc<Copied>, desk: &mut Desk<Message>) {
        let is_a_picture = self
            .kept
            .iter()
            .any(|kept| kept.copied == *copied && kept.what.seen().is_some());

        if is_a_picture && kind::picture_bytes(copied).is_some() {
            looked_at_closer(Arc::clone(copied), desk);
        }

        self.look = Some(Look {
            copied: Arc::clone(copied),
            scrolled: 0.0,
            large: None,
        });
    }

    fn choose(&mut self, row: usize, whole: Rect, measure: &Measure) {
        self.chosen = row;
        self.is_scrolled_by_hand = false;
        self.look = None;
        self.keep_in_sight(whole, measure);
    }

    fn looks_or_stops(&mut self, desk: &mut Desk<Message>) {
        if self.look.take().is_none()
            && let Some(copied) = self.chosen_copy()
        {
            self.open_the_look(&copied, desk);
        }
    }

    fn step(&mut self, by: isize, whole: Rect, measure: &Measure) {
        let count = self.count();

        if count == 0 {
            return;
        }

        let next = (self.chosen as isize + by).rem_euclid(count as isize);

        self.choose(next as usize, whole, measure);
    }

    fn typed(
        &mut self,
        event: &KeyEvent,
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) {
        const A_PAGE: usize = 10;

        let key = match event.key {
            Key::Keypad(Keypad::Enter) => Key::Enter,
            key => key,
        };
        let held = event.modifiers.without_locks();
        let is_at_the_end = self.field.before_the_cursor() == self.field.text;
        let last = self.count().saturating_sub(1);

        if !matches!(key, Key::Held(_)) && self.is_answered_by(key, held, desk) {
            return;
        }

        match key {
            Key::Held(_) => {}

            Key::Letter('v')
                if held.has(Modifiers::SUPER)
                    && !held.has(Modifiers::CONTROL)
                    && !held.has(Modifiers::ALT) =>
            {
                self.walked = true;

                let by = if held.has(Modifiers::SHIFT) { -1 } else { 1 };

                self.step(by, whole, measure);
            }

            Key::Escape if self.look.is_some() => self.look = None,

            Key::Escape if !self.field.text.is_empty() => self.stops_seeking(),

            Key::Escape => desk.close(),

            Key::Up | Key::Keypad(Keypad::Up) => self.step(-1, whole, measure),
            Key::Down | Key::Keypad(Keypad::Down) => self.step(1, whole, measure),
            Key::Tab if held == Modifiers::SHIFT => self.step(-1, whole, measure),
            Key::Tab => self.step(1, whole, measure),

            Key::PageUp => {
                self.choose(self.chosen.saturating_sub(A_PAGE), whole, measure);
            }

            Key::PageDown => self.choose((self.chosen + A_PAGE).min(last), whole, measure),
            Key::Home if self.field.text.is_empty() => self.choose(0, whole, measure),
            Key::End if self.field.text.is_empty() => self.choose(last, whole, measure),

            Key::Enter => {
                let deed = if held == Modifiers::SHIFT {
                    Deed::PastePlain
                } else {
                    Deed::Paste
                };

                if let Some(copied) = self.chosen_copy() {
                    self.does(deed, &copied, desk);
                }
            }

            Key::Left if held.is_empty() && self.look.is_some() => self.look = None,

            Key::Right if held.is_empty() && is_at_the_end => {
                if self.look.is_none() {
                    self.looks_or_stops(desk);
                }
            }

            Key::Function(2) if held.is_empty() => {
                if let Some(copied) = self.chosen_copy() {
                    self.does(Deed::Edit, &copied, desk);
                }
            }

            Key::Delete if held == Modifiers::CONTROL | Modifiers::SHIFT => {
                self.ask_before_clearing();
            }

            Key::Delete if held.is_empty() && is_at_the_end => {
                if let Some(copied) = self.chosen_copy() {
                    self.does(Deed::Remove, &copied, desk);
                }
            }

            Key::Letter('z') if held == Modifiers::CONTROL && self.cleared.is_some() => {
                self.undo();
            }

            Key::Letter(letter @ ('o' | 'e' | 'p' | 's')) if held == Modifiers::CONTROL => {
                let deed = match letter {
                    'o' => Deed::OpenTheLink,
                    'e' => Deed::Edit,
                    'p' => Deed::Pin,
                    _ => Deed::SaveThePicture,
                };

                if let Some(copied) = self.chosen_copy() {
                    self.does(deed, &copied, desk);
                }
            }

            Key::Letter('c') if held == Modifiers::CONTROL => {
                if let Some(marked) = self.field.selected_text() {
                    desk.copy(marked);
                } else if let Some(copied) = self.chosen_copy() {
                    self.does(Deed::Copy, &copied, desk);
                }
            }

            Key::Letter('v') if held == Modifiers::CONTROL => desk.paste(),

            Key::Letter(' ') if self.field.text.is_empty() && held.is_empty() => {
                self.looks_or_stops(desk);
            }

            _ => {
                let before = self.field.text.clone();

                self.field.typed_as_seen(event, measure);

                if self.field.text != before {
                    self.seeks();
                }
            }
        }
    }

    fn is_answered_by(&mut self, key: Key, held: Modifiers, desk: &mut Desk<Message>) -> bool {
        let Some(answer) = self.asking else {
            return false;
        };

        match key {
            Key::Escape => self.asking = None,
            Key::Enter => self.answers(answer, desk),

            Key::Delete if held == Modifiers::CONTROL | Modifiers::SHIFT => {
                self.answers(Answer::Clear, desk);
            }

            Key::Left | Key::Right | Key::Tab => {
                self.asking = Some(match answer {
                    Answer::Keep => Answer::Clear,
                    Answer::Clear => Answer::Keep,
                });
            }

            _ => {
                self.asking = None;
                return false;
            }
        }

        true
    }

    fn stops_seeking(&mut self) {
        self.field = TextField::default();
        self.seeks();
    }

    fn seeks(&mut self) {
        self.forget_what_is_by_a_row();
        self.note = None;
        self.asking = None;
        self.scrolled = 0.0;
        self.is_scrolled_by_hand = false;
        self.arrange();
        self.chosen = self.latest();
    }

    fn heeds(
        &mut self,
        input: Input<'_>,
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        match input {
            Input::Key(event) if self.edit.is_some() => match event.key {
                Key::Escape => {
                    self.edit = None;
                    Heeded::Anew
                }

                Key::Enter | Key::Keypad(Keypad::Enter)
                    if event.modifiers.without_locks() == Modifiers::CONTROL =>
                {
                    self.save_the_edit();
                    Heeded::Anew
                }

                _ => Heeded::Not,
            },

            Input::Key(event) => {
                self.typed(event, whole, measure, desk);
                Heeded::Anew
            }

            Input::Text(_) if self.edit.is_some() => Heeded::Not,

            Input::Text(text) => {
                self.field.insert(text);
                self.seeks();
                Heeded::Anew
            }

            Input::Held(held) => self.is_held_down(held, desk),
            Input::Pointed(at) => self.is_pointed_at(at, whole, measure),
            Input::Pressed(at, button) => self.is_pressed_at(at, button, whole, measure, desk),
            Input::Released(at, button) => self.is_let_go_at(at, button, whole, measure, desk),
            Input::Wheeled(at, by) => self.is_wheeled(at, by, whole, measure),
            Input::Rested(_) => Heeded::AsBefore,
        }
    }

    fn is_pointed_at(&mut self, at: Option<(f32, f32)>, whole: Rect, measure: &Measure) -> Heeded {
        if let Some((held_at, (_, y))) = self.bar_held_at.zip(at) {
            return self.pulls_the_bar(y - held_at, whole, measure);
        }

        let part = at.map(|(x, y)| self.laid(whole, measure).part_at((x, y), measure));

        if part == self.pointed {
            return Heeded::AsBefore;
        }

        self.pointed = part;

        let row = part.and_then(|part| self.row_under(part));

        if self.pointed_since.map(|(row, _)| row) != row {
            self.pointed_since = row.map(|row| (row, Instant::now()));
        }

        Heeded::Anew
    }

    fn pulls_the_bar(&mut self, top: f32, whole: Rect, measure: &Measure) -> Heeded {
        let Some((list, bar)) = self.laid(whole, measure).list.and_then(|list| {
            let bar = list.bar(measure)?;

            Some((list, bar))
        }) else {
            return Heeded::AsBefore;
        };

        let track = list.track(measure);
        let room = (track.height - bar.height).max(1.0);

        self.scrolled = ((top - track.y) / room * list.most).clamp(0.0, list.most);
        self.is_scrolled_by_hand = true;
        Heeded::Anew
    }

    fn takes_hold_of_the_bar(&mut self, y: f32, whole: Rect, measure: &Measure) {
        let Some(bar) = self
            .laid(whole, measure)
            .list
            .and_then(|list| list.bar(measure))
        else {
            return;
        };

        let held_at = if (bar.y..bar.bottom()).contains(&y) {
            y - bar.y
        } else {
            bar.height / 2.0
        };

        self.bar_held_at = Some(held_at);
        self.pulls_the_bar(y - held_at, whole, measure);
    }

    fn is_pressed_at(
        &mut self,
        (x, y): (f32, f32),
        button: PointerButton,
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let part = match self.laid(whole, measure).part_at((x, y), measure) {
            Part::Quick(row, _) if !self.has_shown_what_is_quick(row) => Part::Row(row),
            part => part,
        };

        match (part, button) {
            (Part::Editor, _) => return Heeded::Not,
            (Part::Outside, _) if self.edit.is_some() => self.edit = None,
            (Part::Outside, _) if self.asking.is_some() => self.asking = None,
            (Part::Outside, _) => desk.close(),

            (part, PointerButton::Right)
                if self.edit.is_none() && self.row_under(part).is_some() =>
            {
                let row = self.row_under(part).unwrap_or(self.chosen);

                let of = |length: f32| (length / measure.scale * self.grows) as i32;

                self.look = None;
                self.menu_is_at = Some(row);
                desk.offer_at(self.menu_of(row), (of(x), of(y)));
            }

            (Part::Bar, PointerButton::Left) => self.takes_hold_of_the_bar(y, whole, measure),
            (part, PointerButton::Left) => self.pressed = Some(part),
            _ => {}
        }

        Heeded::Anew
    }

    fn has_shown_what_is_quick(&self, row: usize) -> bool {
        const LONG_ENOUGH_TO_BE_SEEN: Duration = Duration::from_millis(80);

        self.pointed_since
            .is_some_and(|(at, since)| at == row && since.elapsed() >= LONG_ENOUGH_TO_BE_SEEN)
    }

    pub fn lit_row(&self) -> Option<usize> {
        self.menu_is_at
            .or_else(|| self.pointed.and_then(|part| self.row_under(part)))
            .filter(|_| self.edit.is_none())
    }

    pub const fn row_under(&self, part: Part) -> Option<usize> {
        match part {
            Part::Row(row) | Part::Quick(row, _) => Some(row),
            _ => None,
        }
    }

    fn does_at_once(&mut self, row: usize, quick: Quick, desk: &mut Desk<Message>) {
        let Some(copied) = self.at(row).map(|kept| Arc::clone(&kept.copied)) else {
            return;
        };

        let deed = match quick {
            Quick::Pin => Deed::Pin,
            Quick::Remove => Deed::Remove,
        };

        self.does(deed, &copied, desk);
    }

    fn is_let_go_at(
        &mut self,
        (x, y): (f32, f32),
        button: PointerButton,
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if button != PointerButton::Left {
            return Heeded::AsBefore;
        }

        if self.bar_held_at.take().is_some() {
            return Heeded::Anew;
        }

        let part = self.laid(whole, measure).part_at((x, y), measure);

        if part == Part::Editor {
            return Heeded::Not;
        }

        let part = match (self.pressed.take(), part) {
            (Some(Part::Row(pressed)), Part::Quick(row, _)) if pressed == row => Part::Row(row),
            (Some(pressed), part) if pressed == part => part,
            _ => return Heeded::Anew,
        };

        match part {
            Part::Row(row) if self.edit.is_none() => self.paste_the(row, desk),

            Part::Quick(row, quick) if self.edit.is_none() => {
                self.does_at_once(row, quick, desk);
            }

            Part::EndOfTheField if self.edit.is_some() => {}
            Part::EndOfTheField if !self.field.text.is_empty() => self.stops_seeking(),
            Part::EndOfTheField => self.ask_before_clearing(),
            Part::Keep => self.answers(Answer::Keep, desk),
            Part::ClearNow => self.answers(Answer::Clear, desk),
            Part::Undo => self.undo(),

            Part::PreviewPaste | Part::PreviewPlain => {
                let deed = if part == Part::PreviewPaste {
                    Deed::Paste
                } else {
                    Deed::PastePlain
                };

                if let Some(copied) = self.look.as_ref().map(|look| Arc::clone(&look.copied)) {
                    self.does(deed, &copied, desk);
                }
            }

            Part::Save => self.save_the_edit(),
            Part::Cancel => self.edit = None,
            _ => {}
        }

        Heeded::Anew
    }

    fn is_wheeled(
        &mut self,
        (x, y): (f32, f32),
        by: f32,
        whole: Rect,
        measure: &Measure,
    ) -> Heeded {
        const AS_ROWS_ARE_TALL: f32 = 1.7;

        if self.edit.is_some() {
            return Heeded::Not;
        }

        let laid = self.laid(whole, measure);
        let by = by / measure.scale * AS_ROWS_ARE_TALL;

        if let Some(preview) = &laid.preview
            && preview.card.holds(x, y)
        {
            if let Some(look) = &mut self.look {
                look.scrolled = (preview.scrolled + by).clamp(0.0, preview.most);
            }
        } else if laid.card.holds(x, y) {
            let list = laid.list.unwrap_or_default();

            self.scrolled = (list.scrolled + by).clamp(0.0, list.most);
            self.is_scrolled_by_hand = true;
            self.pointed = None;
            self.is_pointed_at(Some((x, y)), whole, measure);
        } else {
            return Heeded::AsBefore;
        }

        Heeded::Anew
    }

    fn is_held_down(&mut self, held: Modifiers, desk: &mut Desk<Message>) -> Heeded {
        if !self.walked || held.has(Modifiers::SUPER) {
            return Heeded::Not;
        }

        self.walked = false;
        self.paste_the(self.chosen, desk);
        Heeded::Anew
    }
}

impl App for History {
    type Message = Message;

    fn title(&self) -> String {
        words::what_was_copied().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn pane(&self) -> Option<vde_toolkit::config::Pane> {
        Some(vde_toolkit::config::Pane::Search)
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.grows = growth_of(settings);
    }

    fn view(&self) -> Element<Message> {
        const BESIDE_THE_EDITOR: f32 = 2.0 * (AROUND + INSIDE_A_ROW);

        let Some(edit) = &self.edit else {
            return Element::Spread;
        };
        let at = EditorPlace::of(self);

        let mut editor = Element::editor("what is changed", edit.document.snapshot(), |action| {
            Message::Written(action)
        });

        if let Element::Editor(editor) = &mut editor {
            editor.tall = Some(layout::EDITOR * self.grows);
            editor.is_written_as_the_interface = true;
        }

        Element::Spread.under(vec![Afloat {
            place: Rc::new(move |whole, _, measure| at.corner(whole, measure)),
            inner: Element::at_most((layout::WIDE - BESIDE_THE_EDITOR) * self.grows, editor),
        }])
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        self.keeper.is_looked_at(desk.post());
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        self.draw(whole, on);
    }

    fn card(&self, whole: Rect, measure: &Measure) -> Option<Rect> {
        Some(self.laid(whole, &larger(measure, self.grows)).card)
    }

    fn voiced(&self, whole: Rect, measure: &Measure) -> Vec<Voiced<Message>> {
        let laid = self.laid(whole, &larger(measure, self.grows));
        let field = Voiced::Field {
            rect: laid.field,
            name: common::search().to_owned(),
            text: self.field.text.clone(),
            anchor: self.field.marked_from(),
            caret: self.field.cursor(),
        };
        let rows = laid.rows.iter().filter_map(|row| {
            let kept = self.at(row.row)?;
            let name = match &*kept.what {
                What::Text(written) => written.line.clone(),
                what => what.name(),
            };
            let program = self.signs.program(kept).map(|program| program.name.clone());
            let pinned = kept.pinned_at.map(|_| words::pinned().to_owned());

            let about: Vec<String> = [program, pinned].into_iter().flatten().collect();

            Some(Voiced::Item {
                rect: row.rect,
                name,
                about: about.join(", "),
                place: (row.row, self.count()),
                is_chosen: row.row == self.chosen,
                means: Message::Does(Deed::Paste, Arc::clone(&kept.copied)),
            })
        });
        let nothing = (self.count() == 0).then(|| {
            if self.field.text.is_empty() {
                words::nothing_copied()
            } else {
                words::nothing_found()
            }
        });

        let said = nothing
            .into_iter()
            .chain(self.note)
            .map(|words| Voiced::Words {
                rect: laid.card,
                words: words.to_owned(),
            });

        let can_be_cleared = self.field.text.is_empty() && self.can_be_swept();
        let sweep = can_be_cleared.then(|| Voiced::Item {
            rect: laid.end_of_the_field,
            name: words::clear_all().to_owned(),
            about: String::new(),
            place: (0, 1),
            is_chosen: false,
            means: Message::AsksToClear,
        });
        let answers = laid.asked.iter().flat_map(|asked| {
            [
                (asked.keep, common::cancel(), Answer::Keep),
                (asked.clear, words::clear_all(), Answer::Clear),
            ]
            .into_iter()
            .enumerate()
            .map(|(place, (rect, name, answer))| Voiced::Item {
                rect,
                name: name.to_owned(),
                about: words::clear_count(self.unpinned().count()),
                place: (place, 2),
                is_chosen: self.asking == Some(answer),
                means: Message::Answers(answer),
            })
        });

        [field]
            .into_iter()
            .chain(sweep)
            .chain(answers)
            .chain(rows)
            .chain(said)
            .collect()
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let measure = &larger(measure, self.grows);

        if let Input::Pointed(at) = input {
            self.pointer_is_at = at;
        }

        if !matches!(
            input,
            Input::Pointed(None) | Input::Held(_) | Input::Rested(_)
        ) {
            self.menu_is_at = None;
        }

        let moves_the_rows = |history: &Self| (history.asking.is_some(), history.cleared.is_some());
        let before = moves_the_rows(self);
        let heeded = self.heeds(input, whole, measure, desk);

        if moves_the_rows(self) != before {
            self.pointed = self
                .pointer_is_at
                .map(|at| self.laid(whole, measure).part_at(at, measure));
        }

        heeded
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        if !matches!(message, Message::Seen(..) | Message::UndoIsOver(_)) {
            self.menu_is_at = None;
        }

        match message {
            Message::Does(deed, copied) => self.does(deed, &copied, desk),

            Message::Written(action) => {
                if let Some(edit) = &mut self.edit {
                    edit.document.apply(action);
                }
            }

            Message::Seen(copied, picture) => {
                if let Some(look) = self.look.as_mut().filter(|look| look.copied == copied) {
                    look.large = Some(picture);
                }
            }

            Message::AsksToClear => self.ask_before_clearing(),
            Message::Answers(answer) => self.answers(answer, desk),

            Message::ThereIsMore => {
                let was_led = self.chosen != self.latest();
                let chosen = self.chosen_copy().filter(|_| was_led);

                self.signs = self.keeper.signs.lock().clone();
                self.reload();

                self.chosen = chosen
                    .and_then(|chosen| self.row_of(&chosen))
                    .unwrap_or_else(|| self.latest());
            }

            Message::UndoIsOver(number) => {
                self.cleared.take_if(|undo| undo.number == number);
            }

            Message::Saved(is_saved) => {
                self.note = Some(if is_saved {
                    words::saved_to_pictures()
                } else {
                    words::picture_not_saved()
                });
            }
        }
    }
}

fn looked_at_closer(copied: Arc<Copied>, desk: &mut Desk<Message>) {
    const SIDE: u32 = 768;

    let post = desk.post();

    thread::spawn(move || {
        let Some((_, bytes)) = kind::picture_bytes(&copied) else {
            return;
        };

        if let Ok(small) = vde_picture::made_small(bytes, SIDE) {
            post.send(Message::Seen(copied, small.pixels.into()));
        }
    });
}

fn tell_of(done: io::Result<()>) {
    if let Err(error) = done {
        eprintln!("vde-clipboard: what is pinned is not written down: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    use parking_lot::Mutex;
    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_toolkit::{
        App, Desk, Heeded, Input, Wish,
        document::Action,
        wayland::{Copied, News, Pasting, PointerButton},
        widgets::{Measure, Rect},
    };

    use super::{Answer, History, Message, Part, Quick};
    use crate::{
        Gives, Keeper,
        days::Group,
        kept::{Heard, Shelf, tests::text},
        pinned::Pinned,
    };

    const WHOLE: Rect = Rect::new(0.0, 0.0, 1200.0, 800.0);

    #[derive(Clone, Default)]
    struct Given(Arc<Mutex<Vec<Option<Arc<Copied>>>>>);

    struct Clipboard {
        history: History,
        keeper: Arc<Keeper>,
        given: Given,
        desk: Desk<Message>,
    }

    impl Gives for Given {
        fn give(&self, copied: &Arc<Copied>) {
            self.0.lock().push(Some(Arc::clone(copied)));
        }

        fn give_nothing(&self) {
            self.0.lock().push(None);
        }

        fn paste(&self, _: Pasting) {}

        fn insert(&self, _: &str, _: Pasting) {}
    }

    impl Clipboard {
        fn of(all: &[Arc<Copied>]) -> Self {
            Self::at(all, (100, 100))
        }

        fn at(all: &[Arc<Copied>], hangs_at: (i32, i32)) -> Self {
            let keeper = Arc::<Keeper>::default();
            let given = Given::default();
            let mut shelf = Shelf::with(Pinned::nowhere());

            for copied in all.iter().rev() {
                let news = News::Copied(Arc::clone(copied));

                shelf.hears(Heard::of(news, None), 25);
            }

            *keeper.shelf.lock() = shelf;
            *keeper.giver.lock() = Some(Box::new(given.clone()));

            Self {
                history: History::new(Arc::clone(&keeper), Some(Pasting::Usual), 25, hangs_at),
                keeper,
                given,
                desk: Desk::default(),
            }
        }

        fn words(all: &[&str]) -> Self {
            Self::of(&all.iter().map(|said| text(said)).collect::<Vec<_>>())
        }

        fn hears(&mut self, input: Input<'_>) -> Heeded {
            self.history.hears(input, WHOLE, &measure(), &mut self.desk)
        }

        fn strikes(&mut self, key: Key, modifiers: Modifiers) {
            let mut event = KeyEvent::pressed(key, modifiers);

            if let Key::Letter(letter) = key
                && modifiers.is_empty()
            {
                event.text = letter.to_string();
            }

            self.hears(Input::Key(&event));
        }

        fn clears(&mut self) {
            for _ in 0..2 {
                self.strikes(Key::Delete, Modifiers::CONTROL | Modifiers::SHIFT);
            }
        }

        fn rests_on(&mut self, row: usize) {
            let at = self.row_at(row);

            self.hears(Input::Pointed(Some(at)));
            self.history.pointed_since = Some((
                row,
                Instant::now().checked_sub(Duration::from_secs(1)).unwrap(),
            ));
        }

        fn part_of(&self, wanted: Part) -> (f32, f32) {
            let laid = self.history.laid(WHOLE, &measure());

            (0..WHOLE.height as i32)
                .step_by(2)
                .flat_map(|y| (0..WHOLE.width as i32).step_by(2).map(move |x| (x, y)))
                .map(|(x, y)| (x as f32, y as f32))
                .find(|(x, y)| laid.part_at((*x, *y), &measure()) == wanted)
                .unwrap()
        }

        fn types(&mut self, said: &str) {
            for letter in said.chars() {
                self.strikes(Key::Letter(letter), Modifiers::NONE);
            }
        }

        fn shown(&self) -> Vec<String> {
            (0..self.history.count())
                .filter_map(|row| self.history.at(row))
                .map(|kept| kept.what.name())
                .collect()
        }

        fn given(&self) -> Vec<Option<String>> {
            self.given
                .0
                .lock()
                .iter()
                .map(|copied| {
                    copied
                        .as_ref()
                        .map(|copied| String::from_utf8(copied.kinds[0].1.clone()).unwrap())
                })
                .collect()
        }

        fn is_closed(&mut self) -> bool {
            self.desk.take_wishes().contains(&Wish::Close)
        }

        fn row_at(&self, row: usize) -> (f32, f32) {
            let laid = self.history.laid(WHOLE, &measure());
            let rect = laid
                .rows
                .iter()
                .find(|shown| shown.row == row)
                .unwrap()
                .rect;

            (rect.x + 60.0, rect.y + rect.height / 2.0)
        }

        fn presses(&mut self, at: (f32, f32), button: PointerButton) {
            self.hears(Input::Pressed(at, button));
            self.hears(Input::Released(at, button));
        }
    }

    fn measure() -> Measure {
        Measure::like(1.0, 7.0, 17.0)
    }

    fn some(said: &str) -> Option<String> {
        Some(said.to_owned())
    }

    #[test]
    fn a_number_is_sought_as_any_word_is() {
        let mut clipboard = Clipboard::words(&["one", "NT-4471-QK", "three"]);

        clipboard.types("4471");

        assert_eq!(clipboard.shown(), ["NT-4471-QK"]);
        assert!(clipboard.given().is_empty());

        clipboard.strikes(Key::Enter, Modifiers::NONE);

        assert_eq!(clipboard.given(), [some("NT-4471-QK")]);
    }

    #[test]
    fn every_word_must_be_found_and_the_name_of_a_kind_finds_the_kind() {
        let mut clipboard = Clipboard::words(&[
            "Ferry leaves at seven",
            "https://example.com/ferry",
            "#C4A7E7",
        ]);

        clipboard.types("ferry seven");

        assert_eq!(clipboard.shown(), ["Ferry leaves at seven"]);

        for (sought, found) in [
            ("link", "example.com/ferry"),
            ("colour", "#C4A7E7"),
            ("color", "#C4A7E7"),
        ] {
            clipboard.history.field = vde_toolkit::widgets::TextField::default();
            clipboard.types(sought);

            assert_eq!(clipboard.shown(), [found], "{sought}");
        }
    }

    #[test]
    fn shift_and_enter_paste_the_words_without_their_looks() {
        let rich = Arc::new(Copied {
            kinds: vec![
                ("text/html".to_owned(), b"<b>bold</b>".to_vec()),
                ("text/plain".to_owned(), b"bold".to_vec()),
            ],
        });
        let mut clipboard = Clipboard::of(std::slice::from_ref(&rich));

        clipboard.strikes(Key::Enter, Modifiers::SHIFT);

        assert_eq!(clipboard.given(), [some("bold")]);
        assert!(clipboard.is_closed());
        assert_eq!(clipboard.keeper.shelf.lock().last(), Some(rich));
    }

    #[test]
    fn what_is_pinned_stands_first_and_survives_clearing_all_which_can_be_undone() {
        let mut clipboard = Clipboard::words(&["one", "two", "three"]);

        clipboard.strikes(Key::Down, Modifiers::NONE);
        clipboard.strikes(Key::Letter('p'), Modifiers::CONTROL);

        assert_eq!(clipboard.shown(), ["two", "one", "three"]);
        assert_eq!(clipboard.history.chosen, 0);

        clipboard.clears();

        assert_eq!(clipboard.shown(), ["two"]);
        assert_eq!(clipboard.given(), [None]);

        clipboard.strikes(Key::Letter('z'), Modifiers::CONTROL);

        assert_eq!(clipboard.shown(), ["two", "one", "three"]);
        assert_eq!(clipboard.given(), [None, some("one")]);
        assert_eq!(clipboard.history.chosen, 1);
    }

    #[test]
    fn undo_is_over_once_its_time_is() {
        let mut clipboard = Clipboard::words(&["one"]);

        clipboard.clears();
        clipboard
            .history
            .update(Message::UndoIsOver(1), &mut clipboard.desk);
        clipboard.strikes(Key::Letter('z'), Modifiers::CONTROL);

        assert!(clipboard.shown().is_empty());
        assert!(clipboard.history.cleared.is_none());
    }

    #[test]
    fn a_password_is_never_shown() {
        let mut clipboard = Clipboard::words(&["one"]);

        clipboard
            .keeper
            .shelf
            .lock()
            .hears(Heard::of(News::NotToBeKept, None), 25);
        clipboard.history = History::new(Arc::clone(&clipboard.keeper), None, 25, (0, 0));

        assert_eq!(clipboard.shown(), ["one"]);
    }

    #[test]
    fn super_held_and_v_tapped_walks_down_and_letting_go_pastes() {
        let mut clipboard = Clipboard::words(&["one", "two", "three"]);

        clipboard.hears(Input::Held(Modifiers::SUPER));
        clipboard.hears(Input::Held(Modifiers::NONE));

        assert!(clipboard.given().is_empty());

        clipboard.hears(Input::Held(Modifiers::SUPER));
        clipboard.strikes(Key::Letter('v'), Modifiers::SUPER);
        clipboard.strikes(Key::Letter('v'), Modifiers::SUPER);
        clipboard.strikes(Key::Letter('v'), Modifiers::SUPER | Modifiers::SHIFT);
        clipboard.hears(Input::Held(Modifiers::NONE));

        assert_eq!(clipboard.given(), [some("two")]);
        assert!(clipboard.is_closed());
    }

    #[test]
    fn clearing_is_asked_about_and_the_keys_begin_on_keeping() {
        let mut clipboard = Clipboard::words(&["one", "two"]);
        let asks = |clipboard: &mut Clipboard| {
            clipboard.strikes(Key::Delete, Modifiers::CONTROL | Modifiers::SHIFT);

            assert_eq!(clipboard.history.asking, Some(Answer::Keep));
        };

        for key in [Key::Enter, Key::Escape] {
            asks(&mut clipboard);
            clipboard.strikes(key, Modifiers::NONE);

            assert_eq!(clipboard.shown(), ["one", "two"]);
            assert!(!clipboard.is_closed());
        }

        let sweep = clipboard.part_of(Part::EndOfTheField);

        clipboard.presses(sweep, PointerButton::Left);

        let clear = clipboard.part_of(Part::ClearNow);

        clipboard.presses(clear, PointerButton::Left);

        assert!(clipboard.shown().is_empty());

        clipboard.strikes(Key::Letter('z'), Modifiers::CONTROL);

        assert_eq!(clipboard.shown(), ["one", "two"]);
    }

    #[test]
    fn the_row_under_a_pointer_at_rest_is_lit_as_a_question_moves_the_rows_and_after_it() {
        let mut clipboard = Clipboard::words(&["one", "two", "three", "four", "five"]);

        let resting = clipboard.row_at(3);
        let under_it = |clipboard: &Clipboard| {
            clipboard
                .history
                .laid(WHOLE, &measure())
                .part_at(resting, &measure())
        };

        clipboard.hears(Input::Pointed(Some(resting)));

        for key in [Key::Delete, Key::Escape] {
            let held = if key == Key::Delete {
                Modifiers::CONTROL | Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            let before = clipboard.history.pointed;

            clipboard.strikes(key, held);

            assert_ne!(clipboard.history.pointed, before);
            assert_eq!(clipboard.history.pointed, Some(under_it(&clipboard)));
        }
    }

    #[test]
    fn control_and_c_copy_without_pasting_and_what_is_marked_in_the_search_first() {
        let mut clipboard = Clipboard::words(&["one", "two"]);

        clipboard.strikes(Key::Down, Modifiers::NONE);
        clipboard.strikes(Key::Letter('c'), Modifiers::CONTROL);

        assert_eq!(clipboard.given(), [some("two")]);
        assert!(clipboard.is_closed());

        clipboard.types("tw");
        clipboard.strikes(Key::Letter('a'), Modifiers::CONTROL);
        clipboard.strikes(Key::Letter('c'), Modifiers::CONTROL);

        assert_eq!(clipboard.desk.take_wishes(), [Wish::Copy("tw".to_owned())]);
    }

    #[test]
    fn the_space_bar_shows_the_whole_of_what_is_chosen_and_an_arrow_puts_it_away() {
        let mut clipboard = Clipboard::words(&["one", "two"]);

        assert!(clipboard.history.look.is_none());

        for is_shown in [true, false, true] {
            clipboard.strikes(Key::Letter(' '), Modifiers::NONE);

            assert_eq!(clipboard.history.look.is_some(), is_shown);
        }

        clipboard.strikes(Key::Down, Modifiers::NONE);

        assert!(clipboard.history.look.is_none());
        assert_eq!(clipboard.history.chosen, 1);
    }

    #[test]
    fn escape_leaves_what_is_open_before_it_closes() {
        let mut clipboard = Clipboard::words(&["1\n2\n3\n4\n5\n6\n7"]);

        clipboard.strikes(Key::Letter(' '), Modifiers::NONE);

        assert!(clipboard.history.look.is_some());

        clipboard.strikes(Key::Escape, Modifiers::NONE);

        assert!(!clipboard.is_closed());

        clipboard.strikes(Key::Escape, Modifiers::NONE);

        assert!(clipboard.is_closed());
    }

    #[test]
    fn delete_removes_what_is_chosen_and_nothing_is_left_in_the_clipboard_of_it() {
        let mut clipboard = Clipboard::words(&["one", "two"]);

        clipboard.strikes(Key::Delete, Modifiers::NONE);

        assert_eq!(clipboard.shown(), ["two"]);
        assert_eq!(clipboard.given(), [None]);
    }

    #[test]
    fn what_is_copied_while_it_is_looked_at_comes_first_and_what_was_chosen_stays_chosen() {
        let mut clipboard = Clipboard::words(&["one", "two"]);
        let comes = |clipboard: &mut Clipboard, said: &str| {
            let news = News::Copied(text(said));

            clipboard
                .keeper
                .shelf
                .lock()
                .hears(Heard::of(news, None), 25);
            clipboard.keeper.tells_who_looks();

            let told = clipboard.desk.next_posted(Duration::ZERO).unwrap();

            clipboard.history.update(told, &mut clipboard.desk);
        };

        clipboard.history.begin(&mut clipboard.desk);
        comes(&mut clipboard, "three");

        assert_eq!(clipboard.shown(), ["three", "one", "two"]);
        assert_eq!(clipboard.history.chosen, 0);

        clipboard.strikes(Key::Down, Modifiers::NONE);
        comes(&mut clipboard, "four");

        assert_eq!(clipboard.shown(), ["four", "three", "one", "two"]);
        assert_eq!(clipboard.history.chosen, 2);
    }

    #[test]
    fn what_is_edited_takes_the_place_of_what_was_copied() {
        let mut clipboard = Clipboard::words(&["one", "two"]);

        clipboard.strikes(Key::Letter('e'), Modifiers::CONTROL);
        clipboard.history.update(
            Message::Written(Action::Type(" two".to_owned())),
            &mut clipboard.desk,
        );
        clipboard.strikes(Key::Enter, Modifiers::CONTROL);

        assert_eq!(clipboard.shown(), ["one two", "two"]);
        assert_eq!(clipboard.given(), [some("one two")]);
    }

    #[test]
    fn a_row_pastes_when_it_is_let_go_of_and_a_press_outside_closes() {
        let mut clipboard = Clipboard::words(&["one", "two"]);

        let second = clipboard.row_at(1);

        clipboard.hears(Input::Pressed(second, PointerButton::Left));

        assert!(clipboard.given().is_empty());

        clipboard.hears(Input::Released(second, PointerButton::Left));

        assert_eq!(clipboard.given(), [some("two")]);

        clipboard.is_closed();
        clipboard.presses((900.0, 700.0), PointerButton::Left);

        assert!(clipboard.is_closed());
    }

    #[test]
    fn the_pointer_opens_nothing_by_itself_and_the_row_under_it_has_buttons_of_its_own() {
        let mut clipboard = Clipboard::words(&["one", "two", "three"]);

        let second = clipboard.row_at(1);
        let before = clipboard.history.laid(WHOLE, &measure()).rows;

        clipboard.hears(Input::Pointed(Some(second)));

        assert_eq!(clipboard.history.chosen, 0);
        assert_eq!(clipboard.history.laid(WHOLE, &measure()).rows, before);

        let removes = clipboard.part_of(Part::Quick(0, Quick::Remove));

        clipboard.rests_on(0);
        clipboard.presses(removes, PointerButton::Left);

        assert_eq!(clipboard.shown(), ["two", "three"]);
        assert_eq!(clipboard.history.chosen, 0);

        let unseen = clipboard.part_of(Part::Quick(1, Quick::Remove));

        clipboard.hears(Input::Pointed(Some(unseen)));
        clipboard.presses(unseen, PointerButton::Left);

        assert_eq!(clipboard.shown(), ["two", "three"]);
        assert_eq!(clipboard.given().last(), Some(&some("three")));
    }

    #[test]
    fn it_is_as_large_however_much_is_in_it_and_stays_within_the_screen() {
        let size_of = |all: &[&str]| {
            let card = Clipboard::words(all).history.laid(WHOLE, &measure()).card;

            (card.width, card.height)
        };

        assert_eq!(size_of(&["one"]), (372.0, 520.0));
        assert_eq!(size_of(&[]), (372.0, 520.0));
        assert_eq!(size_of(&["one"; 30]), (372.0, 520.0));

        for at in [(0, 0), (1150, 100), (100, 790), (1190, 800), (600, 400)] {
            let card = Clipboard::at(&[text("one")], at)
                .history
                .laid(WHOLE, &measure())
                .card;

            assert!(card.x >= 8.0 && card.right() <= 1192.0, "{at:?}");
            assert!(card.y >= 8.0 && card.bottom() <= 792.0, "{at:?}");
        }
    }

    #[test]
    fn what_was_copied_stands_by_day_below_what_is_pinned_and_without_days_once_it_is_sought() {
        let mut clipboard = Clipboard::words(&["one", "two", "three"]);
        let groups = |clipboard: &Clipboard| -> Vec<Group> {
            clipboard
                .history
                .laid(WHOLE, &measure())
                .headings
                .iter()
                .map(|(group, _)| *group)
                .collect()
        };

        assert_eq!(groups(&clipboard), [Group::Today]);

        clipboard.strikes(Key::Letter('p'), Modifiers::CONTROL);

        assert_eq!(groups(&clipboard), [Group::Pinned, Group::Today]);

        clipboard.types("t");

        assert!(groups(&clipboard).is_empty());
        assert_eq!(clipboard.shown(), ["two", "three"]);
    }

    #[test]
    fn the_cross_at_the_end_of_the_search_takes_away_what_was_typed_and_clears_nothing() {
        let mut clipboard = Clipboard::words(&["one", "two"]);

        clipboard.types("tw");

        let cross = clipboard.part_of(Part::EndOfTheField);

        clipboard.presses(cross, PointerButton::Left);

        assert!(clipboard.history.field.text.is_empty());
        assert!(clipboard.history.asking.is_none());
        assert_eq!(clipboard.shown(), ["one", "two"]);
    }

    #[test]
    fn f2_edits_what_is_chosen_and_it_is_seen_whole() {
        let all: Vec<_> = (0..25).map(|place| format!("entry {place}")).collect();
        let mut clipboard = Clipboard::words(&all.iter().map(String::as_str).collect::<Vec<_>>());

        for _ in 0..12 {
            clipboard.strikes(Key::Down, Modifiers::NONE);
        }

        clipboard.strikes(Key::Function(2), Modifiers::NONE);

        let laid = clipboard.history.laid(WHOLE, &measure());
        let (open, list) = (laid.open.unwrap(), laid.list.unwrap());

        assert!(open.rect.y >= list.view.y && open.rect.bottom() <= list.view.bottom());
    }

    #[test]
    fn a_full_list_is_as_tall_as_it_may_be_and_scrolls_to_what_is_chosen() {
        let all: Vec<_> = (0..30).map(|place| format!("entry {place}")).collect();
        let mut clipboard =
            Clipboard::words(&all.iter().map(String::as_str).collect::<Vec<_>>()[..25]);

        clipboard.strikes(Key::End, Modifiers::NONE);

        let laid = clipboard.history.laid(WHOLE, &measure());
        let last = laid.rows.iter().find(|row| row.row == 24).unwrap();

        assert!(last.rect.bottom() <= laid.list.unwrap().view.bottom() + 0.5);
    }

    #[test]
    fn the_bar_is_pulled_to_the_end_and_followed_wherever_the_pointer_goes() {
        let all: Vec<_> = (0..25).map(|place| format!("entry {place}")).collect();
        let mut clipboard = Clipboard::words(&all.iter().map(String::as_str).collect::<Vec<_>>());

        let list = clipboard.history.laid(WHOLE, &measure()).list.unwrap();
        let bar = list.bar(&measure()).unwrap();
        let held = (bar.x + 3.0, bar.y + 10.0);

        clipboard.hears(Input::Pressed(held, PointerButton::Left));

        assert_eq!(clipboard.history.scrolled, 0.0);

        clipboard.hears(Input::Pointed(Some((900.0, 790.0))));

        assert_eq!(clipboard.history.scrolled, list.most);

        clipboard.hears(Input::Released((900.0, 790.0), PointerButton::Left));
        clipboard.hears(Input::Pointed(Some(held)));

        assert_eq!(clipboard.history.scrolled, list.most);
        assert!(clipboard.given().is_empty());
        assert!(!clipboard.is_closed());

        clipboard.hears(Input::Pressed(
            (bar.x + 3.0, list.view.y),
            PointerButton::Left,
        ));

        assert_eq!(clipboard.history.scrolled, 0.0);
    }

    #[test]
    fn clipboard_history_passes_the_window_check() {
        let clipboard = Clipboard::words(&["Ferry leaves at seven", "https://example.com/ferry"]);
        let mut window = vde_toolkit::Offscreen::of(
            clipboard.history,
            &vde_toolkit::config::Settings::default(),
            vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
        );
        let exceptions = [
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Ferry leaves at s…",
                reason: "user-copied clipboard text is single-line truncated in the picker popup",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "example.com/f…",
                reason: "user-copied clipboard URL is single-line truncated in the picker popup",
            },
        ];

        window.is_sized(520, 600);
        window.check_with(&exceptions).assert_clean();
    }
}

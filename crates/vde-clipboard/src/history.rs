use std::{
    io,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Keypad, Modifiers, Picture};
use vde_toolkit::{
    Afloat, App, Desk, Element, Heeded, Input, Place, Voiced,
    document::{Action, Document, Ending, Rope},
    said_to_a_new_program,
    wayland::{Copied, Pasting, PointerButton},
    widgets::{Entry, Icon, Measure, Rect, Sketch, TextField},
};
use vde_words::common;

use crate::{
    Keeper,
    deeds::{opens, saves},
    kept::{Cleared, Kept},
    kind::{self, Sort, What},
    layout::{self, EditorPlace},
    signs::Signs,
    words,
};

pub const UNDOES_FOR: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Paste,
    PastePlain,
    Pin,
    Edit,
    OpenTheLink,
    SaveThePicture,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Card,
    Row(usize),
    Sweep,
    Undo,
    Bar(usize),
    BesideTheBar,
    Preview,
    PreviewPaste,
    PreviewPlain,
    PreviewClose,
    Editor,
    Save,
    Cancel,
    Outside,
}

#[derive(Clone, Debug)]
pub enum Message {
    Does(Deed, Arc<Copied>),
    Written(Action),
    Seen(Arc<Copied>, Picture),
    UndoIsOver(u64),
    Saved(bool),
    ThereIsMore,
}

#[derive(Debug, Default)]
pub struct Look {
    pub is_by_rest: bool,
    pub scrolled: f32,
    pub large: Option<(Arc<Copied>, Picture)>,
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
    pub from: Instant,
    pub until: Instant,
}

pub struct History {
    pub kept: Vec<Kept>,
    pub signs: Signs,
    keeper: Arc<Keeper>,
    pastes: Option<Pasting>,
    most: usize,
    pub hangs_at: (i32, i32),
    pub opening: f32,
    pub field: TextField,
    pub recent: Vec<usize>,
    pub pinned: Vec<usize>,
    pub chosen: usize,
    pub scrolled: f32,
    pub pinned_scrolled: f32,
    pub is_ringed: bool,
    pub pointed: Option<Part>,
    pub pressed: Option<Part>,
    pub bar: Option<Option<usize>>,
    pub look: Option<Look>,
    pub edit: Option<Edit>,
    pub cleared: Option<Undo>,
    pub note: Option<&'static str>,
    walked: bool,
    clearings: u64,
}

impl Deed {
    pub const fn icon(self) -> Icon {
        match self {
            Self::Paste => Icon::Paste,
            Self::PastePlain => Icon::Font,
            Self::Pin => Icon::Pin,
            Self::Edit => Icon::Pencil,
            Self::OpenTheLink => Icon::Open,
            Self::SaveThePicture => Icon::Fetch,
            Self::Remove => Icon::Trash,
        }
    }

    pub fn name(self, is_pinned: bool) -> &'static str {
        match self {
            Self::Paste => common::paste(),
            Self::PastePlain => words::paste_plain(),
            Self::Pin if is_pinned => words::unpin(),
            Self::Pin => words::pin(),
            Self::Edit => words::edit(),
            Self::OpenTheLink => words::open_the_link(),
            Self::SaveThePicture => words::save_the_picture(),
            Self::Remove => words::remove(),
        }
    }

    pub const fn chord(self) -> &'static str {
        match self {
            Self::Paste => "Enter",
            Self::PastePlain => "Shift+Enter",
            Self::Pin => "Ctrl+Enter",
            Self::Edit => "Ctrl+E",
            Self::OpenTheLink => "Ctrl+O",
            Self::SaveThePicture => "Ctrl+S",
            Self::Remove => "Delete",
        }
    }

    pub fn can_be_done_with(self, kept: &Kept) -> bool {
        match self {
            Self::Paste | Self::Pin | Self::Remove => true,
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
            opening: 0.0,
            field: TextField::default(),
            recent: Vec::new(),
            pinned: Vec::new(),
            chosen: 0,
            scrolled: 0.0,
            pinned_scrolled: 0.0,
            is_ringed: false,
            pointed: None,
            pressed: None,
            bar: None,
            look: None,
            edit: None,
            cleared: None,
            note: None,
            walked: false,
            clearings: 0,
        };

        history.arrange();
        history.opening = history.unsought_tall(1.0);
        history
    }

    pub fn query(&self) -> &str {
        self.field
            .text
            .strip_prefix('/')
            .unwrap_or(&self.field.text)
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
        }

        self.chosen = self.chosen.min(self.count().saturating_sub(1));
    }

    pub fn count(&self) -> usize {
        self.recent.len() + self.pinned.len()
    }

    pub fn at(&self, row: usize) -> Option<&Kept> {
        self.recent
            .get(row)
            .or_else(|| self.pinned.get(row.checked_sub(self.recent.len())?))
            .map(|at| &self.kept[*at])
    }

    fn row_of(&self, copied: &Arc<Copied>) -> Option<usize> {
        (0..self.count()).find(|row| self.at(*row).is_some_and(|kept| kept.copied == *copied))
    }

    fn chosen_copy(&self) -> Option<Arc<Copied>> {
        self.at(self.chosen).map(|kept| Arc::clone(&kept.copied))
    }

    pub fn deeds(&self, row: usize) -> Vec<Deed> {
        const IN_THE_BAR: [Deed; 7] = [
            Deed::Paste,
            Deed::PastePlain,
            Deed::Pin,
            Deed::Edit,
            Deed::OpenTheLink,
            Deed::SaveThePicture,
            Deed::Remove,
        ];

        let Some(kept) = self.at(row) else {
            return Vec::new();
        };

        IN_THE_BAR
            .into_iter()
            .filter(|deed| deed.can_be_done_with(kept))
            .collect()
    }

    fn menu_of(&self, row: usize) -> Vec<Vec<Entry<Message>>> {
        const GROUPS: [&[Deed]; 3] = [
            &[Deed::Paste, Deed::PastePlain],
            &[
                Deed::OpenTheLink,
                Deed::SaveThePicture,
                Deed::Edit,
                Deed::Pin,
            ],
            &[Deed::Remove],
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
        self.bar = None;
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

        match deed {
            Deed::Paste => self.take(copied, Arc::clone(copied), desk),

            Deed::PastePlain => {
                if let Some(plain) = kind::plain_of(copied) {
                    self.take(copied, Arc::new(plain), desk);
                }
            }

            Deed::Pin => {
                let done = self.keeper.shelf.lock().turn_the_pin(copied);

                tell_of(done);
                self.reload();
                self.follow(copied);
            }

            Deed::Remove => {
                let done = self.keeper.shelf.lock().takes_away(copied);

                if matches!(done, Ok(true)) {
                    self.keeper.give_nothing();
                }

                tell_of(done.map(drop));
                self.forget_what_is_by_a_row();
                self.reload();
            }

            Deed::Edit => {
                if let Some(text) = kind::text_of(copied) {
                    self.forget_what_is_by_a_row();
                    self.edit = Some(Edit {
                        copied: Arc::clone(copied),
                        document: Document::of(Rope::from(text.as_str()), Ending::Lf),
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

        self.bar = self.bar.filter(|focused| focused.is_some());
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

    fn clear(&mut self, desk: &mut Desk<Message>) {
        if !self.can_be_swept() {
            return;
        }

        let cleared = self.keeper.shelf.lock().clear();
        let now = Instant::now();
        let post = desk.post();

        self.keeper.give_nothing();
        self.clearings += 1;

        let number = self.clearings;

        self.cleared = Some(Undo {
            cleared,
            number,
            from: now,
            until: now + UNDOES_FOR,
        });
        self.forget_what_is_by_a_row();
        self.note = None;
        self.field = TextField::default();
        self.chosen = 0;
        self.scrolled = 0.0;
        self.reload();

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
        self.chosen = 0;
        self.reload();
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

    pub fn has_more_to_show(&self, row: usize, whole: Rect, measure: &Measure) -> bool {
        let Some(kept) = self.at(row) else {
            return false;
        };

        match &*kept.what {
            What::Text(written) => {
                written.lines > 1 || self.is_cut(row, whole, measure) || written.sort == Sort::Link
            }

            What::Files { count, seen, .. } => *count > 1 || seen.is_some(),
            What::Picture { seen, .. } => seen.is_some(),
            What::Other { .. } => false,
        }
    }

    fn open_the_look(&mut self, is_by_rest: bool, desk: &mut Desk<Message>) {
        let Some(kept) = self.at(self.chosen) else {
            return;
        };

        if kept.what.seen().is_some() && kind::picture_bytes(&kept.copied).is_some() {
            looked_at_closer(Arc::clone(&kept.copied), desk);
        }

        self.look = Some(Look {
            is_by_rest,
            ..Look::default()
        });
        self.bar = None;
    }

    fn choose(&mut self, row: usize, whole: Rect, measure: &Measure) {
        self.chosen = row;
        self.is_ringed = true;
        self.pointed = None;

        if let Some(look) = &mut self.look {
            look.scrolled = 0.0;
            look.large = None;
        }

        self.bar = None;
        self.keep_in_sight(whole, measure);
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
        let focused = self.bar.flatten();
        let last = self.count().saturating_sub(1);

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
            Key::Escape if focused.is_some() => self.bar = None,
            Key::Escape => desk.close(),

            Key::Up | Key::Keypad(Keypad::Up) => self.step(-1, whole, measure),
            Key::Down | Key::Keypad(Keypad::Down) => self.step(1, whole, measure),
            Key::Tab if held == Modifiers::SHIFT => self.step(-1, whole, measure),
            Key::Tab => self.step(1, whole, measure),
            Key::Letter('p') if held == Modifiers::CONTROL => self.step(-1, whole, measure),
            Key::Letter('n') if held == Modifiers::CONTROL => self.step(1, whole, measure),

            Key::PageUp => {
                self.choose(self.chosen.saturating_sub(A_PAGE), whole, measure);
            }

            Key::PageDown => self.choose((self.chosen + A_PAGE).min(last), whole, measure),
            Key::Home if self.field.text.is_empty() => self.choose(0, whole, measure),
            Key::End if self.field.text.is_empty() => self.choose(last, whole, measure),

            Key::Enter => {
                let deed = if held == Modifiers::SHIFT {
                    Some(Deed::PastePlain)
                } else if held == Modifiers::CONTROL {
                    Some(Deed::Pin)
                } else if let Some(focused) = focused {
                    self.deeds(self.chosen).get(focused).copied()
                } else {
                    Some(Deed::Paste)
                };

                if let Some((deed, copied)) = deed.zip(self.chosen_copy()) {
                    self.does(deed, &copied, desk);
                }
            }

            Key::Right if held.is_empty() && is_at_the_end && self.count() > 0 => {
                let buttons = self.deeds(self.chosen).len();
                let next = focused.map_or(0, |focused| (focused + 1).min(buttons - 1));

                self.look = None;
                self.bar = Some(Some(next));
                self.is_ringed = true;
                self.keep_in_sight(whole, measure);
            }

            Key::Left if held.is_empty() && self.look.is_some() => self.look = None,

            Key::Left if held.is_empty() && focused.is_some() => {
                self.bar = focused.and_then(|focused| focused.checked_sub(1)).map(Some);
            }

            Key::Delete if held == Modifiers::CONTROL | Modifiers::SHIFT => self.clear(desk),

            Key::Delete if held.is_empty() && is_at_the_end => {
                if let Some(copied) = self.chosen_copy() {
                    self.does(Deed::Remove, &copied, desk);
                }
            }

            Key::Letter('z') if held == Modifiers::CONTROL && self.cleared.is_some() => {
                self.undo();
            }

            Key::Letter(letter @ ('o' | 'e' | 's')) if held == Modifiers::CONTROL => {
                let deed = match letter {
                    'o' => Deed::OpenTheLink,
                    'e' => Deed::Edit,
                    _ => Deed::SaveThePicture,
                };

                if let Some(copied) = self.chosen_copy() {
                    self.does(deed, &copied, desk);
                }
            }

            Key::Letter('v') if held == Modifiers::CONTROL => desk.paste(),

            Key::Letter(' ') if self.field.text.is_empty() && held.is_empty() => {
                if self.look.is_some() {
                    self.look = None;
                } else {
                    self.open_the_look(false, desk);
                }
            }

            _ => {
                if !self.takes_a_number(event, desk) {
                    let before = self.field.text.clone();

                    self.field.typed_as_seen(event, measure);

                    if self.field.text != before {
                        self.seeks();
                    }
                }
            }
        }
    }

    fn takes_a_number(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> bool {
        let held = event.modifiers.without_locks();

        let Some(place) = digit_of(event) else {
            return false;
        };

        if held == Modifiers::ALT {
            if let Some(at) = self.pinned_in_order().get(place) {
                let copied = Arc::clone(&self.kept[*at].copied);

                self.does(Deed::Paste, &copied, desk);
            }

            return true;
        }

        let is_taken = held == Modifiers::CONTROL || held.is_empty() && self.field.text.is_empty();

        if is_taken && place < self.recent.len() {
            self.paste_the(place, desk);
        }

        is_taken
    }

    fn seeks(&mut self) {
        self.forget_what_is_by_a_row();
        self.note = None;
        self.chosen = 0;
        self.scrolled = 0.0;
        self.pinned_scrolled = 0.0;
        self.is_ringed = false;
        self.arrange();
    }

    fn is_pointed_at(&mut self, at: Option<(f32, f32)>, whole: Rect, measure: &Measure) -> Heeded {
        let part = at.map(|(x, y)| self.laid(whole, measure).part_at(x, y));

        if part == self.pointed {
            return Heeded::AsBefore;
        }

        if self.edit.is_some() {
            self.pointed = part;
            return Heeded::Anew;
        }

        let is_focused = self.bar.flatten().is_some();

        self.pointed = part;

        match part {
            Some(Part::Row(row)) => {
                if row != self.chosen && self.look.as_ref().is_some_and(|look| look.is_by_rest) {
                    self.look = None;
                }

                if row != self.chosen
                    && let Some(look) = &mut self.look
                {
                    look.scrolled = 0.0;
                    look.large = None;
                }

                self.chosen = row;
                self.is_ringed = false;
                self.bar = self.look.is_none().then_some(None);
            }

            Some(Part::Card | Part::Sweep | Part::Undo) if !is_focused => self.bar = None,

            Some(Part::Outside) | None => {
                if !is_focused {
                    self.bar = None;
                }

                if self.look.as_ref().is_some_and(|look| look.is_by_rest) {
                    self.look = None;
                }
            }

            _ => {}
        }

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
        let part = self.laid(whole, measure).part_at(x, y);

        match (part, button) {
            (Part::Editor, _) => return Heeded::Not,
            (Part::Outside, _) if self.edit.is_some() => self.edit = None,
            (Part::Outside, _) => desk.close(),

            (Part::Row(row), PointerButton::Right) if self.edit.is_none() => {
                self.chosen = row;
                self.is_ringed = false;
                self.bar = None;
                self.look = None;
                desk.offer_at(
                    self.menu_of(row),
                    ((x / measure.scale) as i32, (y / measure.scale) as i32),
                );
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
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if button != PointerButton::Left {
            return Heeded::AsBefore;
        }

        let part = self.laid(whole, measure).part_at(x, y);

        if part == Part::Editor {
            return Heeded::Not;
        }

        if self.pressed.take() != Some(part) {
            return Heeded::Anew;
        }

        match part {
            Part::Row(row) if self.edit.is_none() => self.paste_the(row, desk),

            Part::Bar(place) => {
                let deed = self.deeds(self.chosen).get(place).copied();

                if let Some((deed, copied)) = deed.zip(self.chosen_copy()) {
                    self.does(deed, &copied, desk);
                }
            }

            Part::Sweep => self.clear(desk),
            Part::Undo => self.undo(),

            Part::PreviewPaste | Part::PreviewPlain => {
                let deed = if part == Part::PreviewPaste {
                    Deed::Paste
                } else {
                    Deed::PastePlain
                };

                if let Some(copied) = self.chosen_copy() {
                    self.does(deed, &copied, desk);
                }
            }

            Part::PreviewClose => self.look = None,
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
        if self.edit.is_some() {
            return Heeded::Not;
        }

        let laid = self.laid(whole, measure);
        let by = by / measure.scale;

        if let Some(preview) = &laid.preview
            && preview.card.holds(x, y)
        {
            if let Some(look) = &mut self.look {
                look.scrolled = (preview.scrolled + by).clamp(0.0, preview.most);
            }
        } else if laid.pinned_view.holds(x, y) {
            self.pinned_scrolled = (laid.pinned_scrolled + by).clamp(0.0, laid.pinned_most);
        } else if laid.card.holds(x, y) {
            self.scrolled = (laid.scrolled + by).clamp(0.0, laid.most);
            self.bar = None;
            self.pointed = None;
            self.is_pointed_at(Some((x, y)), whole, measure);
        } else {
            return Heeded::AsBefore;
        }

        Heeded::Anew
    }

    fn is_rested_at(
        &mut self,
        (x, y): (f32, f32),
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let Part::Row(row) = self.laid(whole, measure).part_at(x, y) else {
            return Heeded::AsBefore;
        };

        if self.look.is_some() || self.edit.is_some() || !self.has_more_to_show(row, whole, measure)
        {
            return Heeded::AsBefore;
        }

        self.chosen = row;
        self.open_the_look(true, desk);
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

    fn view(&self) -> Element<Message> {
        const BESIDE: f32 = 16.0;

        let Some(edit) = &self.edit else {
            return Element::Spread;
        };
        let at = EditorPlace::of(self);
        let tall = layout::EDITOR - 2.0 * BESIDE;

        let mut editor = Element::editor("what is changed", edit.document.snapshot(), |action| {
            Message::Written(action)
        });

        if let Element::Editor(editor) = &mut editor {
            editor.tall = Some(tall);
        }

        Element::Spread.under(vec![Afloat {
            place: Rc::new(move |whole, _, measure| at.corner(whole, measure)),
            inner: Element::at_most(layout::PREVIEW_WIDE - 2.0 * BESIDE, editor),
        }])
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        self.keeper.is_looked_at(desk.post());
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        self.draw(whole, on);
    }

    fn card(&self, whole: Rect, measure: &Measure) -> Option<Rect> {
        Some(self.laid(whole, measure).card)
    }

    fn voiced(&self, whole: Rect, measure: &Measure) -> Vec<Voiced<Message>> {
        let laid = self.laid(whole, measure);
        let field = laid.field.map(|rect| Voiced::Field {
            rect,
            name: common::search().to_owned(),
            text: self.field.text.clone(),
            anchor: self.field.marked_from(),
            caret: self.field.cursor(),
        });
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

        field.into_iter().chain(rows).chain(said).collect()
    }

    fn hears(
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
            Input::Rested(at) => self.is_rested_at(at, whole, measure, desk),
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Does(deed, copied) => self.does(deed, &copied, desk),

            Message::Written(action) => {
                if let Some(edit) = &mut self.edit {
                    edit.document.apply(action);
                }
            }

            Message::Seen(copied, picture) => {
                if let Some(look) = &mut self.look {
                    look.large = Some((copied, picture));
                }
            }

            Message::ThereIsMore => {
                let chosen = self.chosen_copy().filter(|_| self.chosen > 0);

                self.signs = self.keeper.signs.lock().clone();
                self.reload();

                if let Some(row) = chosen.and_then(|chosen| self.row_of(&chosen)) {
                    self.chosen = row;
                }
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

pub fn digit_of(event: &KeyEvent) -> Option<usize> {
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

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use parking_lot::Mutex;
    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_toolkit::{
        App, Desk, Heeded, Input, Wish,
        document::Action,
        wayland::{Copied, News, Pasting, PointerButton},
        widgets::{Measure, Rect},
    };

    use super::{Deed, History, Message, Part};
    use crate::{
        Gives, Keeper,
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
    fn a_number_pastes_at_once_while_nothing_is_typed() {
        let mut clipboard = Clipboard::words(&["one", "two", "three"]);

        clipboard.strikes(Key::Letter('2'), Modifiers::NONE);

        assert_eq!(clipboard.given(), [some("two")]);
        assert!(clipboard.is_closed());
        assert_eq!(clipboard.keeper.shelf.lock().last(), Some(text("two")));
    }

    #[test]
    fn a_slash_starts_a_search_for_a_number() {
        let mut clipboard = Clipboard::words(&["one", "NT-4471-QK", "three"]);

        clipboard.types("/4471");

        assert_eq!(clipboard.shown(), ["NT-4471-QK"]);
        assert!(clipboard.given().is_empty());

        clipboard.strikes(Key::Letter('1'), Modifiers::CONTROL);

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
    fn what_is_pinned_goes_to_the_foot_and_survives_clearing_all_which_can_be_undone() {
        let mut clipboard = Clipboard::words(&["one", "two", "three"]);

        clipboard.strikes(Key::Down, Modifiers::NONE);
        clipboard.strikes(Key::Enter, Modifiers::CONTROL);

        assert_eq!(clipboard.shown(), ["one", "three", "two"]);
        assert_eq!(clipboard.history.chosen, 2);

        clipboard.strikes(Key::Delete, Modifiers::CONTROL | Modifiers::SHIFT);

        assert_eq!(clipboard.shown(), ["two"]);
        assert_eq!(clipboard.given(), [None]);

        clipboard.strikes(Key::Letter('z'), Modifiers::CONTROL);

        assert_eq!(clipboard.shown(), ["one", "three", "two"]);
        assert_eq!(clipboard.given(), [None, some("one")]);
    }

    #[test]
    fn undo_is_over_once_its_time_is() {
        let mut clipboard = Clipboard::words(&["one"]);

        clipboard.strikes(Key::Delete, Modifiers::CONTROL | Modifiers::SHIFT);
        clipboard
            .history
            .update(Message::UndoIsOver(1), &mut clipboard.desk);
        clipboard.strikes(Key::Letter('z'), Modifiers::CONTROL);

        assert!(clipboard.shown().is_empty());
        assert!(clipboard.history.is_empty_handed());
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
    fn the_right_arrow_brings_the_bar_which_the_arrows_walk() {
        let mut clipboard = Clipboard::words(&["one", "two"]);

        clipboard.strikes(Key::Right, Modifiers::NONE);
        clipboard.strikes(Key::Right, Modifiers::NONE);
        clipboard.strikes(Key::Right, Modifiers::NONE);

        assert_eq!(clipboard.history.deeds(0)[2], Deed::Pin);

        clipboard.strikes(Key::Enter, Modifiers::NONE);

        assert_eq!(clipboard.shown(), ["two", "one"]);

        clipboard.strikes(Key::Left, Modifiers::NONE);
        clipboard.strikes(Key::Left, Modifiers::NONE);
        clipboard.strikes(Key::Left, Modifiers::NONE);

        assert_eq!(clipboard.history.bar, None);
        assert!(!clipboard.is_closed());
    }

    #[test]
    fn escape_leaves_what_is_open_before_it_closes() {
        let mut clipboard = Clipboard::words(&["one\ntwo"]);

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
            Message::Written(Action::Type("Hello ".to_owned())),
            &mut clipboard.desk,
        );
        clipboard.strikes(Key::Enter, Modifiers::CONTROL);

        assert_eq!(clipboard.shown(), ["Hello one", "two"]);
        assert_eq!(clipboard.given(), [some("Hello one")]);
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
    fn the_bar_hangs_by_the_row_under_the_pointer_and_stays_on_the_way_to_it() {
        let mut clipboard = Clipboard::words(&["one", "two"]);

        let second = clipboard.row_at(1);

        clipboard.hears(Input::Pointed(Some(second)));

        let laid = clipboard.history.laid(WHOLE, &measure());
        let bar = laid.bar.unwrap();

        assert!(bar.rect.x > laid.card.right());

        clipboard.hears(Input::Pointed(Some((laid.card.right() + 3.0, second.1))));

        assert_eq!(clipboard.history.pointed, Some(Part::BesideTheBar));
        assert!(clipboard.history.bar.is_some());
        assert_eq!(clipboard.history.chosen, 1);
    }

    #[test]
    fn a_pointer_resting_on_what_is_cut_shows_the_whole_of_it() {
        let mut clipboard = Clipboard::words(&["short", "first\nsecond"]);

        let (short, long) = (clipboard.row_at(0), clipboard.row_at(1));

        clipboard.hears(Input::Rested(short));

        assert!(clipboard.history.look.is_none());

        clipboard.hears(Input::Rested(long));

        assert!(clipboard.history.look.is_some());

        clipboard.hears(Input::Pointed(Some(short)));

        assert!(clipboard.history.look.is_none());
    }

    #[test]
    fn it_grows_up_and_left_where_there_is_no_room_and_stays_within_the_screen() {
        for (at, left, top) in [
            ((100, 100), 100.0, 100.0),
            ((1150, 100), 810.0, 100.0),
            ((100, 790), 100.0, 790.0 - 140.0),
            ((1190, 800), 850.0, 792.0 - 140.0),
            ((0, 0), 8.0, 8.0),
        ] {
            let clipboard = Clipboard::at(&[text("one")], at);
            let card = clipboard.history.laid(WHOLE, &measure()).card;

            assert_eq!(card.height, 44.0 + 33.0 + 30.0, "{at:?}");
            assert!(card.right() <= 1192.0 && card.bottom() <= 792.0, "{at:?}");
            assert!((card.x - left).abs() <= 40.0, "{at:?} {card:?}");
            assert!((card.y - top).abs() <= 40.0, "{at:?} {card:?}");
        }
    }

    #[test]
    fn a_full_list_is_as_tall_as_it_may_be_and_scrolls_to_what_is_chosen() {
        let all: Vec<_> = (0..30).map(|place| format!("entry {place}")).collect();
        let mut clipboard =
            Clipboard::words(&all.iter().map(String::as_str).collect::<Vec<_>>()[..25]);

        assert_eq!(clipboard.history.laid(WHOLE, &measure()).card.height, 598.0);

        clipboard.strikes(Key::End, Modifiers::NONE);

        let laid = clipboard.history.laid(WHOLE, &measure());
        let last = laid.rows.iter().find(|row| row.row == 24).unwrap();

        assert!(last.rect.bottom() <= laid.recent_view.bottom() + 0.5);
    }
}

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
use vde_words::{common, spoken};

use crate::{
    Keeper,
    deeds::{opens, saves},
    kept::{Cleared, Kept},
    kind::{self, Filter, Sort, What},
    layout::{self, EditorPlace},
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
    Look,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Pin,
    Remove,
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Card,
    Row(usize),
    Quick(usize, Quick),
    Button(usize),
    Filter,
    Sweep,
    Keep,
    ClearNow,
    Undo,
    Preview,
    PreviewPaste,
    PreviewPlain,
    PreviewClose,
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
    ShowsOnly(Option<Filter>),
    OffersTheKinds,
    Answers(Answer),
    UndoIsOver(u64),
    Saved(bool),
    ThereIsMore,
}

#[derive(Debug)]
pub struct Look {
    pub copied: Arc<Copied>,
    pub is_by_rest: bool,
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
    pointed_since: Option<(usize, Instant)>,
    pub ringed: Option<usize>,
    pub is_folded: bool,
    pub is_scrolled_by_hand: bool,
    pub kind: Option<Filter>,
    pub asking: Option<Answer>,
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
            Self::Copy => Icon::Copy,
            Self::Pin => Icon::Pin,
            Self::Edit => Icon::Pencil,
            Self::OpenTheLink => Icon::Open,
            Self::SaveThePicture => Icon::Fetch,
            Self::Look => Icon::Eye,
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
            Self::Look => words::look(),
            Self::Remove => words::remove(),
        }
    }

    pub fn chord(self) -> &'static str {
        match self {
            Self::Paste => "Enter",
            Self::PastePlain => "Shift+Enter",
            Self::Copy => "Ctrl+C",
            Self::Pin => "Ctrl+Enter",
            Self::Edit => "Ctrl+E",
            Self::OpenTheLink => "Ctrl+O",
            Self::SaveThePicture => "Ctrl+S",
            Self::Look => words::key_space(),
            Self::Remove => "Delete",
        }
    }

    pub fn can_be_done_with(self, kept: &Kept) -> bool {
        match self {
            Self::Paste | Self::Copy | Self::Pin | Self::Look | Self::Remove => true,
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
            pointed_since: None,
            ringed: None,
            is_folded: false,
            is_scrolled_by_hand: false,
            kind: None,
            asking: None,
            look: None,
            edit: None,
            cleared: None,
            note: None,
            walked: false,
            clearings: 0,
        };

        history.arrange();
        history.opening = history.guessed_tall();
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

    pub fn name_of_the_kind(&self) -> &'static str {
        self.kind.map_or(words::all_of_them(), Filter::name)
    }

    fn arrange(&mut self) {
        let words = self.words();
        let kind = self.kind;
        let is_shown = |at: &usize| kind.is_none_or(|kind| kind.holds(&self.kept[*at].what));

        if words.is_empty() {
            self.recent = self.unpinned().filter(is_shown).collect();
            self.pinned = self
                .pinned_in_order()
                .into_iter()
                .filter(is_shown)
                .collect();
        } else {
            let whole = self.query().trim().to_lowercase();

            self.recent = (0..self.kept.len())
                .filter(is_shown)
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

    pub fn row_of(&self, copied: &Arc<Copied>) -> Option<usize> {
        (0..self.count()).find(|row| self.at(*row).is_some_and(|kept| kept.copied == *copied))
    }

    fn chosen_copy(&self) -> Option<Arc<Copied>> {
        self.at(self.chosen).map(|kept| Arc::clone(&kept.copied))
    }

    pub fn deeds(&self, row: usize) -> Vec<Deed> {
        const UNDER_WHAT_IS_OPEN: [Deed; 8] = [
            Deed::Remove,
            Deed::PastePlain,
            Deed::Edit,
            Deed::Pin,
            Deed::Copy,
            Deed::OpenTheLink,
            Deed::SaveThePicture,
            Deed::Paste,
        ];

        let Some(kept) = self.at(row) else {
            return Vec::new();
        };

        UNDER_WHAT_IS_OPEN
            .into_iter()
            .filter(|deed| deed.can_be_done_with(kept))
            .collect()
    }

    fn menu_of(&self, row: usize) -> Vec<Vec<Entry<Message>>> {
        const GROUPS: [&[Deed]; 3] = [
            &[Deed::Paste, Deed::PastePlain, Deed::Copy],
            &[
                Deed::OpenTheLink,
                Deed::SaveThePicture,
                Deed::Edit,
                Deed::Pin,
                Deed::Look,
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

    fn menu_of_kinds(&self) -> Vec<Vec<Entry<Message>>> {
        let entry = |kind: Option<Filter>| Entry {
            means: Message::ShowsOnly(kind),
            icon: if kind == self.kind {
                Icon::Check
            } else {
                kind.map_or(Icon::Paste, Filter::icon)
            },
            text: kind.map_or(words::all_kinds(), Filter::name).to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };

        vec![
            [None]
                .into_iter()
                .chain(Filter::ALL.map(Some))
                .map(entry)
                .collect(),
        ]
    }

    fn reload(&mut self) {
        self.kept = self.keeper.shelf.lock().all();
        self.arrange();
    }

    fn forget_what_is_by_a_row(&mut self) {
        self.ringed = None;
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

            Deed::Look => self.open_the_look(copied, false, desk),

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
        self.look = None;
        self.ringed = None;
    }

    fn answers(&mut self, answer: Answer, desk: &mut Desk<Message>) {
        self.asking = None;

        if answer == Answer::Clear {
            self.clear(desk);
        }
    }

    fn shows_only(&mut self, kind: Option<Filter>) {
        self.kind = kind;
        self.seeks();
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
        self.asking = None;
        self.kind = None;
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

    pub fn has_more_to_show(&self, row: usize, measure: &Measure) -> bool {
        let Some(kept) = self.at(row) else {
            return false;
        };

        match &*kept.what {
            What::Text(written) => {
                written.lines > 1 || self.is_cut(row, measure) || written.sort == Sort::Link
            }

            What::Files { count, seen, .. } => *count > 1 || seen.is_some(),
            What::Picture { seen, .. } => seen.is_some(),
            What::Other { .. } => false,
        }
    }

    fn has_more_than_is_open(&self, whole: Rect, measure: &Measure) -> bool {
        self.laid(whole, measure)
            .open
            .is_some_and(|open| open.contents.is_cut)
    }

    fn open_the_look(&mut self, copied: &Arc<Copied>, is_by_rest: bool, desk: &mut Desk<Message>) {
        let is_a_picture = self
            .kept
            .iter()
            .any(|kept| kept.copied == *copied && kept.what.seen().is_some());

        if is_a_picture && kind::picture_bytes(copied).is_some() {
            looked_at_closer(Arc::clone(copied), desk);
        }

        self.look = Some(Look {
            copied: Arc::clone(copied),
            is_by_rest,
            scrolled: 0.0,
            large: None,
        });
        self.ringed = None;
    }

    fn choose(&mut self, row: usize, whole: Rect, measure: &Measure) {
        self.chosen = row;
        self.is_ringed = true;
        self.is_folded = false;
        self.is_scrolled_by_hand = false;
        self.look = None;
        self.ringed = None;
        self.keep_in_sight(whole, measure);
    }

    fn unfolds_or_looks(&mut self, whole: Rect, measure: &Measure, desk: &mut Desk<Message>) {
        if self.look.is_some() {
            self.look = None;
        } else if self.is_folded {
            self.choose(self.chosen, whole, measure);
        } else if self.has_more_than_is_open(whole, measure) {
            if let Some(copied) = self.chosen_copy() {
                self.open_the_look(&copied, false, desk);
            }
        } else {
            self.is_folded = true;
            self.ringed = None;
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
        const FIRST_HARMLESS: usize = 1;

        let key = match event.key {
            Key::Keypad(Keypad::Enter) => Key::Enter,
            key => key,
        };
        let held = event.modifiers.without_locks();
        let is_at_the_end = self.field.before_the_cursor() == self.field.text;
        let last = self.count().saturating_sub(1);
        let (onward, back) = if spoken().is_leftward() {
            (Key::Left, Key::Right)
        } else {
            (Key::Right, Key::Left)
        };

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
            Key::Escape if self.ringed.is_some() => self.ringed = None,

            Key::Escape if !self.field.text.is_empty() => {
                self.field = TextField::default();
                self.seeks();
            }

            Key::Escape if self.kind.is_some() => self.shows_only(None),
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
                } else if let Some(ringed) = self.ringed {
                    self.deeds(self.chosen).get(ringed).copied()
                } else {
                    Some(Deed::Paste)
                };

                if let Some((deed, copied)) = deed.zip(self.chosen_copy()) {
                    self.does(deed, &copied, desk);
                }
            }

            key if key == onward && held.is_empty() && is_at_the_end && self.count() > 0 => {
                let last = self.deeds(self.chosen).len() - 1;
                let next = self
                    .ringed
                    .map_or(FIRST_HARMLESS, |ringed| (ringed + 1).min(last));

                self.choose(self.chosen, whole, measure);
                self.ringed = Some(next);
            }

            Key::Left if held.is_empty() && self.look.is_some() => self.look = None,

            key if key == back && held.is_empty() && self.ringed.is_some() => {
                self.ringed = self
                    .ringed
                    .and_then(|ringed| ringed.checked_sub(1))
                    .filter(|ringed| *ringed >= FIRST_HARMLESS);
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

            Key::Letter('c') if held == Modifiers::CONTROL => {
                if let Some(marked) = self.field.selected_text() {
                    desk.copy(marked);
                } else if let Some(copied) = self.chosen_copy() {
                    self.does(Deed::Copy, &copied, desk);
                }
            }

            Key::Letter('v') if held == Modifiers::CONTROL => desk.paste(),

            Key::Letter(' ') if self.field.text.is_empty() && held.is_empty() => {
                self.unfolds_or_looks(whole, measure, desk);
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
        self.asking = None;
        self.chosen = 0;
        self.scrolled = 0.0;
        self.pinned_scrolled = 0.0;
        self.is_ringed = false;
        self.is_folded = false;
        self.is_scrolled_by_hand = false;
        self.arrange();
    }

    fn is_pointed_at(&mut self, at: Option<(f32, f32)>, whole: Rect, measure: &Measure) -> Heeded {
        let part = at.map(|(x, y)| self.laid(whole, measure).part_at(x, y));

        if part == self.pointed {
            return Heeded::AsBefore;
        }

        self.pointed = part;

        let row = part.and_then(|part| self.row_under(part));

        if self.pointed_since.map(|(row, _)| row) != row {
            self.pointed_since = row.map(|row| (row, Instant::now()));
        }

        let is_looked_at = self.look.as_ref().is_some_and(|look| {
            let row = self.row_of(&look.copied);

            match part {
                Some(Part::Row(at) | Part::Quick(at, _)) => row == Some(at),
                Some(Part::Button(_)) => row == Some(self.chosen),

                Some(
                    Part::Preview | Part::PreviewPaste | Part::PreviewPlain | Part::PreviewClose,
                ) => true,

                _ => false,
            }
        });

        if !is_looked_at {
            self.look.take_if(|look| look.is_by_rest);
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
        let part = match self.laid(whole, measure).part_at(x, y) {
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

    fn has_shown_what_is_quick(&self, row: usize) -> bool {
        const LONG_ENOUGH_TO_BE_SEEN: Duration = Duration::from_millis(80);

        self.pointed_since
            .is_some_and(|(at, since)| at == row && since.elapsed() >= LONG_ENOUGH_TO_BE_SEEN)
    }

    pub const fn row_under(&self, part: Part) -> Option<usize> {
        match part {
            Part::Row(row) | Part::Quick(row, _) => Some(row),
            Part::Button(_) => Some(self.chosen),
            _ => None,
        }
    }

    fn does_at_once(
        &mut self,
        (row, quick): (usize, Quick),
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) {
        let Some(copied) = self.at(row).map(|kept| Arc::clone(&kept.copied)) else {
            return;
        };

        match quick {
            Quick::Pin => self.does(Deed::Pin, &copied, desk),
            Quick::Remove => self.does(Deed::Remove, &copied, desk),

            Quick::Open => {
                self.choose(row, whole, measure);
                self.is_ringed = false;
            }
        }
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

        let part = match (self.pressed.take(), part) {
            (Some(Part::Row(pressed)), Part::Quick(row, _)) if pressed == row => Part::Row(row),
            (Some(pressed), part) if pressed == part => part,
            _ => return Heeded::Anew,
        };

        match part {
            Part::Row(row) if self.edit.is_none() => self.paste_the(row, desk),

            Part::Quick(row, quick) if self.edit.is_none() => {
                self.does_at_once((row, quick), whole, measure, desk);
            }

            Part::Button(place) => {
                let deed = self.deeds(self.chosen).get(place).copied();

                if let Some((deed, copied)) = deed.zip(self.chosen_copy()) {
                    self.does(deed, &copied, desk);
                }
            }

            Part::Filter if self.edit.is_none() => self.offers_the_kinds(whole, measure, desk),
            Part::Sweep if self.edit.is_none() => self.ask_before_clearing(),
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
        } else if let Some(list) = laid.pinned.filter(|list| list.card.holds(x, y)) {
            self.pinned_scrolled = (list.scrolled + by).clamp(0.0, list.most);
            self.is_scrolled_by_hand = true;
            self.pointed = None;
            self.is_pointed_at(Some((x, y)), whole, measure);
        } else if laid.card.holds(x, y) {
            let list = laid.recent.unwrap_or_default();

            self.scrolled = (list.scrolled + by).clamp(0.0, list.most);
            self.is_scrolled_by_hand = true;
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

        let has_more = if self.is_open(row) {
            self.has_more_than_is_open(whole, measure)
        } else {
            self.has_more_to_show(row, measure)
        };
        let copied = self
            .at(row)
            .filter(|_| has_more && self.look.is_none() && self.edit.is_none())
            .map(|kept| Arc::clone(&kept.copied));

        let Some(copied) = copied else {
            return Heeded::AsBefore;
        };

        self.open_the_look(&copied, true, desk);
        Heeded::Anew
    }

    fn offers_the_kinds(&self, whole: Rect, measure: &Measure, desk: &mut Desk<Message>) {
        let Some(filter) = self.laid(whole, measure).filter else {
            return;
        };

        desk.offer_at(
            self.menu_of_kinds(),
            (
                (filter.x / measure.scale) as i32,
                (filter.bottom() / measure.scale) as i32 + 4,
            ),
        );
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

    fn view(&self) -> Element<Message> {
        const WIDE: f32 = 258.0;

        let Some(edit) = &self.edit else {
            return Element::Spread;
        };
        let at = EditorPlace::of(self);

        let mut editor = Element::editor("what is changed", edit.document.snapshot(), |action| {
            Message::Written(action)
        });

        if let Element::Editor(editor) = &mut editor {
            editor.tall = Some(layout::EDITOR);
            editor.is_written_as_the_interface = true;
        }

        Element::Spread.under(vec![Afloat {
            place: Rc::new(move |whole, _, measure| at.corner(whole, measure)),
            inner: Element::at_most(WIDE, editor),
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

        let buttons = laid.open.iter().flat_map(|open| {
            let kept = self.at(open.row);
            let of = open.buttons.len();

            open.buttons
                .iter()
                .enumerate()
                .filter_map(move |(place, (deed, rect))| {
                    let kept = kept?;

                    Some(Voiced::Item {
                        rect: *rect,
                        name: deed.name(kept.is_pinned()).to_owned(),
                        about: kept.what.name(),
                        place: (place, of),
                        is_chosen: self.ringed == Some(place),
                        means: Message::Does(*deed, Arc::clone(&kept.copied)),
                    })
                })
        });
        let filter = laid.filter.map(|rect| Voiced::Item {
            rect,
            name: self
                .kind
                .map_or(words::all_kinds(), Filter::name)
                .to_owned(),
            about: String::new(),
            place: (0, 1),
            is_chosen: false,
            means: Message::OffersTheKinds,
        });
        let answers = laid.asked.iter().flat_map(|asked| {
            [
                (asked.keep, words::keep_them(), Answer::Keep),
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

        field
            .into_iter()
            .chain(filter)
            .chain(answers)
            .chain(rows)
            .chain(buttons)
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
                if let Some(look) = self.look.as_mut().filter(|look| look.copied == copied) {
                    look.large = Some(picture);
                }
            }

            Message::ShowsOnly(kind) => self.shows_only(kind),
            Message::Answers(answer) => self.answers(answer, desk),

            Message::OffersTheKinds => {
                desk.offer(self.menu_of_kinds());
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

    use super::{Answer, Deed, History, Message, Part, Quick};
    use crate::{
        Gives, Keeper,
        kept::{Heard, Shelf, tests::text},
        kind::Filter,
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
                .find(|(x, y)| laid.part_at(*x, *y) == wanted)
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

        clipboard.clears();

        assert_eq!(clipboard.shown(), ["two"]);
        assert_eq!(clipboard.given(), [None]);

        clipboard.strikes(Key::Letter('z'), Modifiers::CONTROL);

        assert_eq!(clipboard.shown(), ["one", "three", "two"]);
        assert_eq!(clipboard.given(), [None, some("one")]);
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
    fn the_right_arrow_goes_to_the_buttons_and_never_to_the_one_that_removes() {
        let mut clipboard = Clipboard::words(&["one", "two"]);

        for _ in 0..3 {
            clipboard.strikes(Key::Right, Modifiers::NONE);
        }

        assert_eq!(clipboard.history.deeds(0)[3], Deed::Pin);

        clipboard.strikes(Key::Enter, Modifiers::NONE);

        assert_eq!(clipboard.shown(), ["two", "one"]);

        for _ in 0..3 {
            clipboard.strikes(Key::Left, Modifiers::NONE);
        }

        assert_eq!(clipboard.history.ringed, None);
        assert!(!clipboard.is_closed());

        for _ in 0..20 {
            clipboard.strikes(Key::Right, Modifiers::NONE);
        }

        clipboard.strikes(Key::Enter, Modifiers::NONE);

        assert_eq!(clipboard.given(), [some("one")]);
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

        let sweep = clipboard.part_of(Part::Sweep);

        clipboard.presses(sweep, PointerButton::Left);

        let clear = clipboard.part_of(Part::ClearNow);

        clipboard.presses(clear, PointerButton::Left);

        assert!(clipboard.shown().is_empty());

        clipboard.strikes(Key::Letter('z'), Modifiers::CONTROL);

        assert_eq!(clipboard.shown(), ["one", "two"]);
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
    fn one_kind_is_shown_alone_and_escape_goes_back_a_step_at_a_time() {
        let mut clipboard = Clipboard::words(&["one", "https://example.com/ferry", "#C4A7E7"]);

        clipboard
            .history
            .update(Message::ShowsOnly(Some(Filter::Links)), &mut clipboard.desk);

        assert_eq!(clipboard.shown(), ["example.com/ferry"]);

        clipboard.types("one");

        assert!(clipboard.shown().is_empty());

        clipboard.strikes(Key::Escape, Modifiers::NONE);

        assert_eq!(clipboard.shown(), ["example.com/ferry"]);

        clipboard.strikes(Key::Escape, Modifiers::NONE);

        assert_eq!(clipboard.shown().len(), 3);
        assert!(!clipboard.is_closed());

        clipboard.strikes(Key::Escape, Modifiers::NONE);

        assert!(clipboard.is_closed());
    }

    #[test]
    fn the_space_bar_shuts_what_is_open_and_opens_it_again_and_an_arrow_opens_too() {
        let mut clipboard = Clipboard::words(&["one", "two"]);
        let opened = |clipboard: &Clipboard| {
            clipboard
                .history
                .laid(WHOLE, &measure())
                .open
                .map(|open| open.row)
        };

        assert_eq!(opened(&clipboard), Some(0));

        clipboard.strikes(Key::Letter(' '), Modifiers::NONE);

        assert_eq!(opened(&clipboard), None);

        clipboard.strikes(Key::Letter(' '), Modifiers::NONE);

        assert_eq!(opened(&clipboard), Some(0));

        clipboard.strikes(Key::Letter(' '), Modifiers::NONE);
        clipboard.strikes(Key::Down, Modifiers::NONE);

        assert_eq!(opened(&clipboard), Some(1));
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
    fn the_pointer_opens_nothing_by_itself_and_the_row_under_it_has_buttons_of_its_own() {
        let mut clipboard = Clipboard::words(&["one", "two", "three"]);

        let second = clipboard.row_at(1);
        let before = clipboard.history.laid(WHOLE, &measure()).rows;

        clipboard.hears(Input::Pointed(Some(second)));

        assert_eq!(clipboard.history.chosen, 0);
        assert_eq!(clipboard.history.laid(WHOLE, &measure()).rows, before);

        let opens = clipboard.part_of(Part::Quick(1, Quick::Open));

        clipboard.rests_on(1);
        clipboard.presses(opens, PointerButton::Left);

        assert_eq!(clipboard.history.chosen, 1);
        assert!(clipboard.given().is_empty());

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
            ((100, 790), 100.0, 790.0 - 158.0),
            ((1190, 800), 850.0, 792.0 - 158.0),
            ((0, 0), 8.0, 8.0),
        ] {
            let clipboard = Clipboard::at(&[text("one")], at);
            let card = clipboard.history.laid(WHOLE, &measure()).card;

            assert_eq!(card.height, 46.0 + 12.0 + 96.0 + 6.0, "{at:?}");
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

        assert!(last.rect.bottom() <= laid.recent.unwrap().view.bottom() + 0.5);
    }
}

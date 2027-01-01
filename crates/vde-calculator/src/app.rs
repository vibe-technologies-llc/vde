use std::{
    path::{Path, PathBuf},
    rc::Rc,
    thread,
    time::Duration,
};

use jiff::ZonedDateTime;
use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture, Size};
use vde_dates::Dates;
use vde_programs::own_icons;
use vde_sums::{Angles, Answer, DecimalMark, Grouping, Room, Ways};
use vde_toolkit::{
    About, Alone, App, AskedAgain, Command, Desk, Element, Fitted, Heeded, Input, Keys, Leaf,
    OwnAsked, OwnSettings, Post, Resting, TitleButton, Tone,
    config::Settings,
    own_name,
    sheet::Change,
    widgets::{Entry, Icon, Measure, Question, Rect},
};
use vde_words::{Numbers, common};

use crate::{
    error::Error,
    kept::{self, Choices, Kept},
    programmer::{self, Base, is_of_a_number},
    sheet::{Book, Reading, Step, Sum, Written},
    units::{CATEGORIES, Category},
    view, words,
};

pub const LINE: &str = "line";
pub const SEARCH: &str = "search";
pub const AMOUNT: &str = "amount";
pub const ACTIVE: &str = "active";
pub const MISTAKE: &str = "mistake";
pub const WIDE_FROM: f32 = 520.0;
pub const TALL_FROM: f32 = 545.0;
pub const TRAY_BESIDE: f32 = 186.0;
const PER_LETTER: f32 = 8.6;
const AROUND_AN_ANSWER: f32 = 34.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Sheet,
    Programmer,
    Units,
}

#[derive(Clone, Debug)]
pub enum Loaded {
    Kept(Box<Kept>),
    Damaged,
    Unread,
}

#[derive(Clone, Debug)]
pub enum Message {
    AskedAgain(AskedAgain),
    Loaded(Loaded),
    OwnIcons(Option<Picture>, Option<Picture>),
    NotKept,
    Goes(Mode),
    Typed(String),
    Entered,
    Edits(usize),
    Inserts(usize),
    InsertsTheLast,
    InsertsIntoTheNewLine,
    CopiesTheAnswer,
    Copies(usize),
    Removes(usize),
    PointedAt(usize, bool),
    ClearsTheSheet,
    PutsTheSheetBack,
    AsksToClearHistory,
    ClearsHistory,
    Searches,
    Sought(String),
    StepsBack,
    TurnsAngles(Angles),
    TogglesScience,
    TogglesSecond,
    Writes(&'static str),
    Digit(&'static str),
    WritesABracket,
    ClearsTheLine,
    TogglesTheKeys,
    Erases,
    Sized(u32),
    TogglesSigned,
    Shows(Base),
    Flips(u32),
    InCategory(usize),
    From(usize),
    To(usize),
    Swaps,
    Amount(String),
    Own(OwnAsked),
    Nothing,
}

pub struct Calculator {
    pub mode: Mode,
    pub choices: Choices,
    pub sheet: Book,
    pub program: Book,
    pub live: Reading,
    pub is_second: bool,
    pub sought: Option<String>,
    pub pointed: Option<usize>,
    pub cleared_from: Option<usize>,
    pub width: f32,
    pub height: f32,
    pub text_share: f32,
    pub now: ZonedDateTime,
    pub dates: Dates,
    pub own: OwnSettings,
    pub small_icon: Option<Picture>,
    pub large_icon: Option<Picture>,
    numbers: Numbers,
    keeper: Option<Resting<String>>,
    may_keep: bool,
    to_be_served: Option<Option<Alone>>,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Sheet, Self::Programmer, Self::Units];

    pub fn called(self) -> &'static str {
        match self {
            Self::Sheet => words::sheet(),
            Self::Programmer => words::programmer(),
            Self::Units => words::units(),
        }
    }

    fn beside(self, step: isize) -> Self {
        let place = Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0);
        let next = place.cast_signed() + step;

        Self::ALL[next
            .rem_euclid(Self::ALL.len().cast_signed())
            .cast_unsigned()]
    }
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Own(OwnAsked::from(change))
    }
}

impl Default for Calculator {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            choices: Choices::default(),
            sheet: Book::default(),
            program: Book::default(),
            live: Reading::default(),
            is_second: false,
            sought: None,
            pointed: None,
            cleared_from: None,
            width: 0.0,
            height: 0.0,
            text_share: 1.0,
            now: ZonedDateTime::now(),
            dates: Dates::default(),
            own: OwnSettings::new(),
            small_icon: None,
            large_icon: None,
            numbers: vde_words::numbers(),
            keeper: None,
            may_keep: false,
            to_be_served: None,
        }
    }
}

impl Calculator {
    pub fn to_be_served(alone: Option<Alone>) -> Self {
        Self {
            to_be_served: Some(alone),
            ..Self::default()
        }
    }

    pub fn book(&self) -> &Book {
        match self.mode {
            Mode::Programmer => &self.program,
            Mode::Sheet | Mode::Units => &self.sheet,
        }
    }

    fn book_mut(&mut self) -> &mut Book {
        match self.mode {
            Mode::Programmer => &mut self.program,
            Mode::Sheet | Mode::Units => &mut self.sheet,
        }
    }

    pub fn written_now(&self) -> Written {
        match self.mode {
            Mode::Programmer => Written::Word(self.choices.word),
            Mode::Sheet | Mode::Units => Written::Plain(self.choices.angles),
        }
    }

    pub fn ways(&self, written: Written) -> Ways {
        ways_of(&self.numbers, written)
    }

    pub fn whole_number(&self, number: &str) -> String {
        let ways = self.ways(Written::Plain(self.choices.angles));

        vde_sums::reckoned(number, &ways).map_or_else(|_| number.to_owned(), |answer| answer.shown)
    }

    pub fn is_wide(&self) -> bool {
        self.width / self.text_share >= WIDE_FROM
    }

    pub const fn has_keys(&self) -> bool {
        self.choices.has_keys && self.sought.is_none()
    }

    pub fn has_a_tray_beside(&self) -> bool {
        let has_a_tray = self.mode == Mode::Sheet && self.choices.is_scientific && self.is_wide();

        has_a_tray && !self.has_a_tray_beside_the_keys()
    }

    pub fn has_a_tray_beside_the_keys(&self) -> bool {
        self.mode == Mode::Sheet
            && self.choices.is_scientific
            && self.has_keys()
            && self.is_wide()
            && self.height / self.text_share < TALL_FROM
    }

    pub fn category(&self) -> (&'static Category, usize, usize) {
        let place = self.choices.category.min(CATEGORIES.len() - 1);
        let (from, to) = self.choices.pairs[place];

        (&CATEGORIES[place], from, to)
    }

    pub fn found(&self) -> Vec<usize> {
        let Some(sought) = &self.sought else {
            return Vec::new();
        };

        let sought = folded(sought);

        self.book()
            .sums
            .iter()
            .enumerate()
            .filter(|(_, sum)| {
                folded(&sum.typed).contains(&sought)
                    || sum.answer.as_ref().is_some_and(|answer| {
                        folded(&answer.shown).contains(&sought)
                            || folded(&answer.copied).contains(&sought)
                    })
            })
            .map(|(place, _)| place)
            .collect()
    }

    fn fitted(&self, answer: &Answer, written: Written) -> String {
        const BESIDE_THE_DIGITS: usize = 6;
        const FEWEST_DIGITS: usize = 3;

        let most = self.most_letters_of_an_answer();

        if answer.shown.chars().count() <= most {
            return answer.shown.clone();
        }

        let after_the_number = answer.unit.map_or(0, |unit| unit.chars().count() + 1);
        let most = most.saturating_sub(after_the_number);
        let significant = most.saturating_sub(BESIDE_THE_DIGITS).max(FEWEST_DIGITS);

        let ways = Ways {
            room: Room {
                significant: significant as u32,
                whole: most * 3 / 4,
            },
            ..self.ways(written)
        };

        vde_sums::reckoned(&answer.copied, &ways)
            .map_or_else(|_| answer.shown.clone(), |fitted| fitted.shown)
    }

    pub fn shown_answer(&self, sum: &Sum) -> Option<String> {
        let answer = sum.answer.as_ref()?;

        Some(match (sum.written, answer.pattern) {
            (Written::Word(word), Some(pattern)) => match self.choices.base {
                Base::Decimal => answer.shown.clone(),
                base => programmer::literal(pattern, base, word),
            },
            (written, _) => self.fitted(answer, written),
        })
    }

    pub fn live_answer(&self) -> Option<String> {
        let answer = self.live.answer()?;

        Some(match (self.written_now(), answer.pattern) {
            (Written::Word(word), Some(pattern)) if self.choices.base != Base::Decimal => {
                programmer::literal(pattern, self.choices.base, word)
            }

            (written, _) => self.fitted(answer, written),
        })
    }

    pub fn pattern(&self) -> u64 {
        let of_the_last = || {
            self.book()
                .line()
                .is_empty()
                .then(|| self.book().sums[self.book().cleared..].last())
                .flatten()
                .and_then(|sum| sum.answer.as_ref()?.pattern)
        };

        let pattern = self
            .live
            .answer()
            .and_then(|answer| answer.pattern)
            .or_else(of_the_last)
            .unwrap_or_default();

        pattern & self.choices.word.mask()
    }

    pub fn copy_of(&self, answer: &Answer, written: Written) -> String {
        match (written, answer.pattern) {
            (Written::Word(word), Some(pattern)) => {
                programmer::literal(pattern, self.choices.base, word)
            }

            _ => answer.copied.clone(),
        }
    }

    pub fn answer_to_copy(&self) -> Option<String> {
        if let Some(answer) = self.live.answer() {
            return Some(self.copy_of(answer, self.written_now()));
        }

        let book = self.book();
        let last = book.sums[book.cleared..].last()?;

        book.line()
            .is_empty()
            .then(|| {
                last.answer
                    .as_ref()
                    .map(|answer| self.copy_of(answer, last.written))
            })
            .flatten()
    }

    fn copy_of_the_line(&self, place: usize) -> Option<String> {
        let sum = self.book().sums.get(place)?;

        Some(self.copy_of(sum.answer.as_ref()?, sum.written))
    }

    pub fn measured(&self, to: usize) -> Reading {
        const SHOWN: Room = Room {
            significant: 7,
            whole: 15,
        };

        let (category, from, _) = self.category();
        let amount = self.choices.amount.trim();

        let (Some(from), Some(to)) = (category.units.get(from), category.units.get(to)) else {
            return Reading::Nothing;
        };

        if amount.is_empty() {
            return Reading::Nothing;
        }

        let ways = Ways {
            room: SHOWN,
            ..self.ways(Written::Plain(self.choices.angles))
        };

        match vde_sums::converted(amount, from.name, to.name, &ways) {
            Ok(answer) => Reading::Answer(answer),
            Err(trouble) if vde_sums::is_unfinished(amount, &trouble) => Reading::Unfinished,
            Err(trouble) => Reading::Mistake(trouble),
        }
    }

    pub fn rail(&self) -> f32 {
        const USUAL: f32 = 118.0;

        let book = self.book();
        let from = if self.sought.is_some() {
            0
        } else {
            book.cleared
        };

        let longest = book.sums[from..]
            .iter()
            .filter_map(|sum| self.shown_answer(sum))
            .chain(self.live_answer())
            .map(|shown| shown.chars().count())
            .max()
            .unwrap_or(0);

        (longest as f32 * PER_LETTER * self.text_share + AROUND_AN_ANSWER)
            .min(self.widest_rail())
            .max(USUAL)
            .round()
    }

    fn widest_rail(&self) -> f32 {
        const WIDEST_SHARE: f32 = 0.56;

        let tray = if self.has_a_tray_beside() {
            TRAY_BESIDE
        } else {
            0.0
        };

        (self.width - tray).max(0.0) * WIDEST_SHARE
    }

    fn most_letters_of_an_answer(&self) -> usize {
        let room = (self.widest_rail() - AROUND_AN_ANSWER).max(0.0);

        (room / (PER_LETTER * self.text_share)) as usize
    }

    pub fn kept(&self) -> Kept {
        Kept {
            choices: self.choices.clone(),
            sheet: self.sheet.clone(),
            program: self.program.clone(),
        }
    }

    fn keep(&self) {
        if let Some(keeper) = self.keeper.as_ref().filter(|_| self.may_keep) {
            keeper.keep(self.kept().written());
        }
    }

    fn reread(&mut self) {
        let ways = self.ways(self.written_now());

        self.live = Reading::of(self.book().line(), &ways);
    }

    fn reckons_all_anew(&mut self) {
        let numbers = self.numbers;

        for sum in self.sheet.sums.iter_mut().chain(&mut self.program.sums) {
            sum.answer = Reading::of(&sum.typed, &ways_of(&numbers, sum.written))
                .answer()
                .cloned();
        }

        self.reread();
    }

    fn goes(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }

        self.mode = mode;
        self.sought = None;
        self.pointed = None;
        self.cleared_from = None;
        self.is_second = false;
        self.reread();
    }

    fn commits(&mut self, desk: &mut Desk<Message>) {
        if self.mode == Mode::Units {
            return;
        }

        if self.book().line().trim().is_empty() {
            if self.book().edited().is_some() {
                self.book_mut().remove_the_edited();
                self.keep();
            }

            self.reread();
            return;
        }

        self.reread();

        let Some(answer) = self.live.answer().cloned() else {
            return;
        };

        self.now = ZonedDateTime::now();

        let written = self.written_now();
        let at = u64::try_from(self.now.timestamp().as_second()).unwrap_or_default();

        self.book_mut().commit(answer, at, written);
        self.cleared_from = None;
        self.keep();
        self.reread();
        self.shows_the_line(desk);
    }

    pub fn decimal_mark(&self) -> DecimalMark {
        self.ways(self.written_now()).decimal_mark
    }

    pub fn has_the_digit(&self, digit: &str) -> bool {
        self.mode != Mode::Programmer || self.choices.base.has(digit)
    }

    const fn field(&self) -> &'static str {
        match self.mode {
            Mode::Sheet | Mode::Programmer => LINE,
            Mode::Units => AMOUNT,
        }
    }

    fn writes(&mut self, text: impl Into<String>, desk: &mut Desk<Message>) {
        self.sought = None;
        self.is_second = false;
        desk.write_into(self.field(), text);
        desk.give_the_keys_to_a_field(self.field());
    }

    fn writes_what_fits(
        &mut self,
        fits: impl FnOnce(&str, &str) -> Fitted + 'static,
        desk: &mut Desk<Message>,
    ) {
        self.sought = None;
        self.is_second = false;
        desk.write_fitted(self.field(), fits);
        desk.give_the_keys_to_a_field(self.field());
    }

    fn writes_a_digit(&mut self, digit: &'static str, desk: &mut Desk<Message>) {
        let begins_with = if self.mode == Mode::Programmer {
            self.choices.base.begins_with()
        } else {
            ""
        };

        self.writes_what_fits(
            move |before, after| digit_between(before, after, digit, begins_with),
            desk,
        );
    }

    fn clears_the_line(&mut self, desk: &mut Desk<Message>) {
        if self.mode == Mode::Units {
            self.choices.amount.clear();
            self.keep();
        } else if self.book().line().is_empty() {
            self.does(Message::ClearsTheSheet, desk);
        } else {
            self.book_mut().write(String::new());
            self.reread();
        }

        desk.give_the_keys_to_a_field(self.field());
    }

    fn writes_after_an_answer(&mut self, text: &'static str, desk: &mut Desk<Message>) {
        const NEEDS_A_NUMBER_BEFORE: [&str; 15] = [
            " & ", " | ", " ^ ", " << ", " >> ", " mod ", "^", "²", "³", "!", "+", "−", "×", "÷",
            "%",
        ];

        let book = self.book();
        let needs_one = self.mode != Mode::Units
            && book.line().is_empty()
            && NEEDS_A_NUMBER_BEFORE.contains(&text);

        let before = needs_one
            .then(|| book.sums[book.cleared..].last())
            .flatten()
            .and_then(|sum| sum.quoted(self.choices.base));

        match before {
            Some(before) => self.writes(format!("{before}{text}"), desk),
            None => self.writes(text, desk),
        }
    }

    fn inserts(&mut self, place: usize, desk: &mut Desk<Message>) {
        let quoted = self
            .book()
            .sums
            .get(place)
            .and_then(|sum| sum.quoted(self.choices.base));

        if let Some(quoted) = quoted {
            self.writes(quoted, desk);
            self.shows_the_line(desk);
        }
    }

    fn inserts_the_last(&mut self, desk: &mut Desk<Message>) {
        let book = self.book();
        let before = book.edited().unwrap_or(book.sums.len());

        if let Some(place) = before.checked_sub(1) {
            self.inserts(place, desk);
        }
    }

    fn inserts_into_the_new_line(&mut self, desk: &mut Desk<Message>) {
        let walked_to = match desk.who_has_the_keys() {
            Keys::Area(key) => place_of_a_row(key),
            _ => self.book().edited(),
        };

        match walked_to {
            Some(place) => {
                self.book_mut().leave();
                self.reread();
                self.inserts(place, desk);
            }

            None => self.inserts_the_last(desk),
        }
    }

    fn edits(&mut self, place: usize, desk: &mut Desk<Message>) {
        let is_searched_for = self.sought.take().is_some();
        let book = self.book();

        if is_searched_for && place < book.cleared {
            if let Some(typed) = book.sums.get(place).map(|sum| sum.typed.clone()) {
                self.writes(typed, desk);
            }
        } else {
            self.book_mut().edit(place);
            self.reread();
            desk.give_the_keys_to_a_field(LINE);
        }
    }

    fn shows_the_line(&self, desk: &mut Desk<Message>) {
        let lowest = if matches!(self.live, Reading::Mistake(_)) {
            MISTAKE
        } else {
            ACTIVE
        };

        desk.bring_into_view(lowest);
    }

    fn shows_the_latest_found(&self, desk: &mut Desk<Message>) {
        if let Some(latest) = self.found().last() {
            desk.bring_into_view(format!("sum:{latest}"));
        }
    }

    fn steps_back(&mut self, desk: &mut Desk<Message>) {
        if self.sought.is_some() {
            self.sought = None;
        } else if self.choices.is_scientific && self.mode == Mode::Sheet {
            self.choices.is_scientific = false;
            self.keep();
        } else if self.mode != Mode::Units && self.book().edited().is_some() {
            self.book_mut().leave();
            self.reread();
        } else if self.mode != Mode::Units && !self.book().line().is_empty() {
            self.book_mut().write(String::new());
            self.reread();
        } else {
            desk.close();
            return;
        }

        if self.mode != Mode::Units {
            desk.give_the_keys_to_a_field(LINE);
        }
    }

    fn flips(&mut self, bit: u32) {
        let word = self.choices.word;
        let pattern = (self.pattern() ^ (1 << bit)) & word.mask();

        let written = programmer::literal(pattern, self.choices.base, word);

        self.book_mut().write(written);
        self.reread();
    }

    fn pairs(&mut self, change: impl FnOnce((usize, usize)) -> (usize, usize)) {
        let (_, from, to) = self.category();
        let place = self.choices.category.min(CATEGORIES.len() - 1);

        let (next_from, next_to) = change((from, to));

        self.choices.pairs[place] = if next_from == next_to {
            (to, from)
        } else {
            (next_from, next_to)
        };
        self.keep();
    }

    fn learns(&mut self, loaded: Loaded, desk: &mut Desk<Message>) {
        match loaded {
            Loaded::Kept(kept) => {
                let has_news = !self.sheet.sums.is_empty() || !self.program.sums.is_empty();

                self.choices = kept.choices;
                self.sheet.take_in_the_earlier(kept.sheet);
                self.program.take_in_the_earlier(kept.program);
                self.may_keep = true;

                if has_news {
                    self.keep();
                }

                self.reread();
                self.shows_the_line(desk);
            }

            Loaded::Damaged => {
                self.may_keep = true;
                desk.say(words::history_damaged());
            }

            Loaded::Unread => desk.say(words::history_not_read()),
        }
    }

    fn does(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::AskedAgain(AskedAgain { token, .. }) => {
                if let Some(token) = token {
                    desk.come_forward(token);
                }
            }

            Message::Loaded(loaded) => self.learns(loaded, desk),

            Message::OwnIcons(small, large) => {
                self.small_icon = small;
                self.large_icon = large;
            }

            Message::NotKept => desk.say(words::history_not_kept()),

            Message::Goes(mode) => {
                self.goes(mode);
                self.shows_the_line(desk);
            }

            Message::Typed(typed) => {
                self.book_mut().write(typed);
                self.cleared_from = None;
                self.reread();
                self.shows_the_line(desk);
            }

            Message::Entered => self.commits(desk),
            Message::Edits(place) => self.edits(place, desk),
            Message::Inserts(place) => self.inserts(place, desk),
            Message::InsertsTheLast => self.inserts_the_last(desk),
            Message::InsertsIntoTheNewLine => self.inserts_into_the_new_line(desk),

            Message::CopiesTheAnswer => {
                if let Some(answer) = self.answer_to_copy() {
                    desk.copy(answer);
                    desk.say(words::copied());
                }
            }

            Message::Copies(place) => {
                if let Some(answer) = self.copy_of_the_line(place) {
                    desk.copy(answer);
                    desk.say(words::copied());
                }
            }

            Message::Removes(place) => {
                self.book_mut().edit(place);
                self.book_mut().remove_the_edited();
                self.pointed = None;
                self.keep();
                self.reread();
                desk.give_the_keys_to_a_field(LINE);
            }

            Message::PointedAt(place, is_pointed) => {
                if is_pointed {
                    self.pointed = Some(place);
                } else if self.pointed == Some(place) {
                    self.pointed = None;
                }
            }

            Message::ClearsTheSheet => {
                let has_something = self.book().sums.len() > self.book().cleared;
                let before = self.book_mut().clear_the_sheet();

                self.cleared_from = has_something.then_some(before);
                self.keep();
                self.reread();
                desk.give_the_keys_to_a_field(LINE);
            }

            Message::PutsTheSheetBack => {
                if let Some(before) = self.cleared_from.take() {
                    self.book_mut().cleared = before;
                    self.keep();
                    self.shows_the_line(desk);
                    desk.give_the_keys_to_a_field(LINE);
                }
            }

            Message::AsksToClearHistory => desk.ask(
                Question::new(
                    words::clear_history_asked().to_owned(),
                    words::clear_history_about().to_owned(),
                    words::clear_history(),
                    Message::ClearsHistory,
                )
                .deletes(),
            ),

            Message::ClearsHistory => {
                self.book_mut().forget_all();
                self.cleared_from = None;
                self.sought = None;
                self.keep();
                self.reread();
            }

            Message::Searches => {
                if self.mode == Mode::Units {
                    self.goes(Mode::Sheet);
                }

                self.sought = match self.sought {
                    Some(_) => None,
                    None => Some(String::new()),
                };

                if self.sought.is_some() {
                    desk.give_the_keys_to_a_field(SEARCH);
                    self.shows_the_latest_found(desk);
                } else {
                    desk.give_the_keys_to_a_field(LINE);
                    self.shows_the_line(desk);
                }
            }

            Message::Sought(sought) => {
                self.sought = Some(sought);
                self.shows_the_latest_found(desk);
            }

            Message::StepsBack => self.steps_back(desk),

            Message::TurnsAngles(angles) => {
                self.choices.angles = angles;
                self.keep();
                self.reread();
                desk.give_the_keys_to_a_field(LINE);
            }

            Message::TogglesScience => {
                if self.mode != Mode::Sheet {
                    self.goes(Mode::Sheet);
                    self.choices.is_scientific = true;
                } else {
                    self.choices.is_scientific = !self.choices.is_scientific;
                }

                self.keep();
                desk.give_the_keys_to_a_field(LINE);
                self.shows_the_line(desk);
            }

            Message::TogglesSecond => self.is_second = !self.is_second,
            Message::Writes(text) => self.writes_after_an_answer(text, desk),

            Message::Digit(digit) => self.writes_a_digit(digit, desk),
            Message::WritesABracket => self.writes_what_fits(bracket_between, desk),
            Message::ClearsTheLine => self.clears_the_line(desk),

            Message::TogglesTheKeys => {
                self.choices.has_keys = !self.choices.has_keys;
                self.keep();
                desk.give_the_keys_to_a_field(self.field());
            }

            Message::Erases => {
                desk.erase_in(self.field());
                desk.give_the_keys_to_a_field(self.field());
            }

            Message::Sized(bits) => {
                self.choices.word.bits = bits;
                self.keep();
                self.reread();
                self.shows_the_line(desk);
                desk.give_the_keys_to_a_field(LINE);
            }

            Message::TogglesSigned => {
                self.choices.word.is_signed = !self.choices.word.is_signed;
                self.keep();
                self.reread();
                self.shows_the_line(desk);
            }

            Message::Shows(base) => {
                self.choices.base = base;
                self.keep();
            }

            Message::Flips(bit) => self.flips(bit),

            Message::InCategory(place) => {
                self.choices.category = place;
                self.keep();
                desk.give_the_keys_to_a_field(AMOUNT);
            }

            Message::From(unit) => self.pairs(|(_, to)| (unit, to)),
            Message::To(unit) => self.pairs(|(from, _)| (from, unit)),
            Message::Swaps => self.pairs(|(from, to)| (to, from)),

            Message::Amount(amount) => {
                self.choices.amount = amount;
                self.keep();
            }

            Message::Own(asked) => self.own.update(asked, desk),
            Message::Nothing => {}
        }
    }

    fn takes_a_key(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Option<Message> {
        let held = event.modifiers.without_locks();
        let keys = desk.who_has_the_keys().clone();

        let is_in_the_line = matches!(&keys, Keys::Field(key) if key == LINE);
        let is_nowhere = keys == Keys::Nowhere;
        let takes_no_text = matches!(keys, Keys::Field(_));
        let has_lines = self.mode != Mode::Units;

        let is_control = held == Modifiers::CONTROL;
        let is_plain = held.is_empty();
        let is_text = (held & !Modifiers::SHIFT).is_empty()
            && !event.text.is_empty()
            && !event
                .text
                .chars()
                .any(|letter| letter.is_control() || letter.is_whitespace());

        let message = match event.key {
            Key::Letter('s') if is_control => Message::TogglesScience,
            Key::PageDown if is_control => Message::Goes(self.mode.beside(1)),
            Key::PageUp if is_control => Message::Goes(self.mode.beside(-1)),

            Key::Letter('c') if is_control && has_lines && !desk.has_marked_text() => {
                let of_a_row = match &keys {
                    Keys::Area(key) => place_of_a_row(key),
                    _ => None,
                };

                of_a_row.map_or(Message::CopiesTheAnswer, Message::Copies)
            }

            Key::Letter('v') if held == Modifiers::CONTROL | Modifiers::SHIFT && has_lines => {
                Message::InsertsTheLast
            }

            Key::Enter if is_control && has_lines => Message::InsertsIntoTheNewLine,
            Key::Enter if is_plain && has_lines && is_nowhere => Message::Entered,

            Key::Up | Key::Down if is_plain && is_in_the_line => {
                let step = if event.key == Key::Up {
                    Step::Earlier
                } else {
                    Step::Later
                };

                self.book_mut().walk(step);
                self.reread();
                self.shows_the_line(desk);
                Message::Nothing
            }

            _ if is_text && !takes_no_text => {
                let field = if has_lines { LINE } else { AMOUNT };

                desk.write_into(field, event.text.clone());
                desk.give_the_keys_to_a_field(field);
                Message::Nothing
            }

            _ => return None,
        };

        Some(message)
    }

    pub fn menu_of_the_window(&self) -> Vec<Vec<Entry<Message>>> {
        let has_lines = self.mode != Mode::Units;
        let chord = |modifiers, key| Chord::new(modifiers, key).to_string();

        let of_the_answer = vec![
            keyed(
                entry(Icon::Copy, words::copy_answer(), Message::CopiesTheAnswer),
                chord(Modifiers::CONTROL, Key::Letter('c')),
            ),
            keyed(
                entry(
                    Icon::Undo,
                    words::insert_last_answer(),
                    Message::InsertsTheLast,
                ),
                chord(Modifiers::CONTROL | Modifiers::SHIFT, Key::Letter('v')),
            ),
        ];
        let of_history = vec![
            keyed(
                entry(Icon::Search, words::find_in_history(), Message::Searches),
                chord(Modifiers::CONTROL, Key::Letter('f')),
            ),
            entry(
                Icon::Trash,
                words::clear_history(),
                Message::AsksToClearHistory,
            ),
        ];

        if has_lines {
            vec![of_the_answer, of_history]
        } else {
            vec![of_history]
        }
    }
}

impl App for Calculator {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        words::calculator().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.small_icon.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::calculator(),
            sentence: words::about_sentence(),
            picture: self.large_icon.clone(),
        })
    }

    fn size(&self) -> Size {
        Size {
            width: 380,
            height: 580,
        }
    }

    fn least_size(&self) -> Size {
        const TALLER_FOR_LARGE_TEXT: f32 = 90.0;

        let taller = (self.text_share - 1.0).max(0.0) * TALLER_FOR_LARGE_TEXT;

        Size {
            width: 340,
            height: 480 + taller.round() as i32,
        }
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let has_changed =
            (self.width.to_bits(), self.height.to_bits()) != (width.to_bits(), height.to_bits());

        self.width = width;
        self.height = height;
        has_changed
    }

    fn page(&self) -> String {
        if self.own.is_in_front() {
            return "settings".to_owned();
        }

        match (self.mode, &self.sought) {
            (mode, Some(_)) => format!("{mode:?} searched"),
            (mode, None) => format!("{mode:?}"),
        }
    }

    fn view(&self) -> Element<Message> {
        view::window(self)
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        self.does(message, desk);
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if self.own.is_in_front() || desk.has_a_dialog() {
            return Heeded::Not;
        }

        let message = match input {
            Input::Key(event) => self.takes_a_key(event, desk),

            Input::Text(text)
                if self.mode != Mode::Units
                    && !matches!(desk.who_has_the_keys(), Keys::Field(_)) =>
            {
                self.writes(text, desk);
                Some(Message::Nothing)
            }

            _ => None,
        };

        match message {
            Some(message) => {
                self.does(message, desk);
                Heeded::Anew
            }

            None => Heeded::Not,
        }
    }

    fn title_buttons(&self) -> Vec<TitleButton<Message>> {
        if self.own.is_in_front() {
            return Vec::new();
        }

        let mut buttons = Vec::new();

        if self.mode != Mode::Units {
            buttons.push(TitleButton {
                chord: Some(Chord::new(Modifiers::CONTROL, Key::Letter('f'))),
                means: Some(Message::Searches),
                tone: if self.sought.is_some() {
                    Tone::Accent
                } else {
                    Tone::Plain
                },
                ..TitleButton::of(Icon::Search, words::find_in_history())
            });
        }

        let entries = self.menu_of_the_window();

        buttons.push(TitleButton {
            menu: Some(Rc::new(move || entries.clone())),
            ..TitleButton::of(Icon::More, words::more())
        });
        buttons
    }

    fn menu(&self) -> Vec<Vec<Entry<Message>>> {
        if self.own.is_in_front() {
            Vec::new()
        } else {
            self.menu_of_the_window()
        }
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let mut commands = self.own.commands();

        if self.own.is_in_front() {
            return commands;
        }

        let on = |icon, name: &str, means, modifiers, key| {
            Command::new(icon, name, means).on(Chord::new(modifiers, key))
        };
        let with_control = |icon, name: &str, means, letter| {
            on(icon, name, means, Modifiers::CONTROL, Key::Letter(letter))
        };

        commands.extend([
            with_control(Icon::Rows, words::sheet(), Message::Goes(Mode::Sheet), '1'),
            with_control(
                Icon::Function,
                words::scientific_functions(),
                Message::TogglesScience,
                '2',
            ),
            with_control(
                Icon::Code,
                words::programmer(),
                Message::Goes(Mode::Programmer),
                '3',
            ),
            with_control(
                Icon::Scales,
                words::units(),
                Message::Goes(Mode::Units),
                '4',
            ),
            with_control(
                Icon::Search,
                words::find_in_history(),
                Message::Searches,
                'f',
            ),
            Command::new(Icon::Broom, words::clear_sheet(), Message::ClearsTheSheet),
            Command::new(
                Icon::Trash,
                words::clear_history(),
                Message::AsksToClearHistory,
            ),
            on(
                Icon::Close,
                common::close(),
                Message::StepsBack,
                Modifiers::NONE,
                Key::Escape,
            ),
        ]);
        commands
    }

    fn has_settings(&self) -> bool {
        true
    }

    fn opens_its_settings(&self) -> Option<Message> {
        (!self.own.is_in_front()).then_some(Message::Own(OwnAsked::Open))
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        self.own.leaf(name)
    }

    fn leaf_turned(&mut self, _name: &'static str, _is_open: bool, _desk: &mut Desk<Message>) {
        self.own.leaf_turned();
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        self.own.settled(settings);
        self.text_share = settings.text_of(&own_name()).share() as f32;
        self.dates = Dates::of_the_person(settings.time.hours);

        let numbers = vde_words::numbers();

        if numbers != self.numbers {
            self.numbers = numbers;
            self.reckons_all_anew();
        }

        desk.renew_the_commands();
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        self.now = ZonedDateTime::now();
        self.numbers = vde_words::numbers();

        let post = desk.post();

        draws_its_icons(post.clone());

        let Some(alone) = self.to_be_served.take() else {
            return;
        };

        if let Some(alone) = alone {
            let heard = post.clone();

            alone.hears(move |again| heard.send(Message::AskedAgain(again)));
        }

        match kept::place() {
            Some(path) => {
                self.keeper = Some(kept_by(path.clone(), post.clone()));
                reads_what_was_kept(path, self.numbers, post);
            }

            None => desk.say(words::history_not_kept()),
        }
    }
}

pub fn place_of_a_row(key: &str) -> Option<usize> {
    key.strip_prefix("sum:")
        .or_else(|| key.strip_prefix("answer:"))?
        .parse()
        .ok()
}

fn ways_of(numbers: &Numbers, written: Written) -> Ways {
    let (angles, word) = match written {
        Written::Plain(angles) => (angles, None),
        Written::Word(word) => (Angles::default(), Some(word)),
    };

    Ways {
        decimal_mark: if numbers.decimal_mark() == "," {
            DecimalMark::Comma
        } else {
            DecimalMark::Point
        },
        angles,
        grouping: Some(Grouping {
            between: numbers.between_groups(),
            sizes: numbers.groups(),
        }),
        room: Room {
            significant: 12,
            whole: 21,
        },
        word,
    }
}

fn digit_between(before: &str, after: &str, digit: &str, begins_with: &str) -> Fitted {
    let skips = programmer::left_of_a_beginning(before, after);
    let goes_on = skips > 0
        || before.ends_with(is_of_a_number)
        || after.starts_with(|next: char| next.is_ascii_digit());

    Fitted {
        skips,
        text: if goes_on {
            digit.to_owned()
        } else {
            format!("{begins_with}{digit}")
        },
    }
}

fn bracket_between(before: &str, after: &str) -> Fitted {
    let opened = |text: &str| text.matches('(').count();
    let closed = |text: &str| text.matches(')').count();

    let waits_to_be_closed = opened(before) > closed(before)
        && opened(before) + opened(after) > closed(before) + closed(after);
    let ends_a_number = before
        .trim_end()
        .ends_with(|last: char| last.is_alphanumeric() || matches!(last, ')' | '%' | '!'));

    let bracket = if waits_to_be_closed && ends_a_number {
        ")"
    } else {
        "("
    };

    Fitted {
        skips: 0,
        text: bracket.to_owned(),
    }
}

fn folded(text: &str) -> String {
    text.chars()
        .filter(|letter| !letter.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn entry(icon: Icon, text: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

fn keyed(entry: Entry<Message>, chord: String) -> Entry<Message> {
    Entry {
        chords: vec![chord],
        ..entry
    }
}

fn draws_its_icons(post: Post<Message>) {
    thread::spawn(move || {
        let drawn = |side| own_icons::drawn(own_icons::CALCULATOR, side, None);

        post.send(Message::OwnIcons(drawn(18), drawn(128)))
    });
}

fn kept_by(path: PathBuf, post: Post<Message>) -> Resting<String> {
    Resting::after(Duration::from_millis(300), move |written: Vec<String>| {
        let Some(latest) = written.last() else {
            return;
        };

        if let Err(error) = kept::save(&path, latest) {
            eprintln!("vde-calculator: {error}");
            post.send(Message::NotKept);
        }
    })
}

fn read(path: &Path) -> Loaded {
    match kept::load(path) {
        Ok(kept) => Loaded::Kept(Box::new(kept)),

        Err(error @ Error::Damaged { .. }) => {
            eprintln!("vde-calculator: {error}");

            match kept::put_aside(path) {
                Ok(()) => Loaded::Damaged,

                Err(error) => {
                    eprintln!("vde-calculator: {error}");
                    Loaded::Unread
                }
            }
        }

        Err(error) => {
            eprintln!("vde-calculator: {error}");
            Loaded::Unread
        }
    }
}

fn reads_what_was_kept(path: PathBuf, numbers: Numbers, post: Post<Message>) {
    thread::spawn(move || {
        let mut loaded = read(&path);

        if let Loaded::Kept(kept) = &mut loaded {
            kept.reckon(|written| ways_of(&numbers, written));
        }

        post.send(Message::Loaded(loaded))
    });
}

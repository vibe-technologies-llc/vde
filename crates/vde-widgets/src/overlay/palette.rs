use std::ops::Range;

use vde_core::{Key, KeyEvent, Modifiers, Picture, Stroke};

use super::{Room, behind_the_chosen, draw_field};
use crate::{
    Along, Coming, Entrance, Glider, Icon, Ink, Measure, Moving, Rect, Row, Size, Sketch,
    TextField, Tint,
    keycaps::{draw_chords, width_of_chords},
    words,
};

const WIDTH: f32 = 560.0;
const HUNG_WIDTH: f32 = 380.0;
const HEAD: f32 = 46.0;
const ROW: f32 = 32.0;
const ROOMY_ROW: f32 = 50.0;
const TALL_ROW: f32 = 76.0;
const FOOT: f32 = 6.0;
const ASIDE: f32 = 16.0;
const ABOVE_AND_BELOW: f32 = 9.0;
const WITHIN_THE_SWEEP: f32 = 9.0;
const MOST_ROWS: usize = 9;
const BESIDE_THE_ROWS: f32 = 6.0;
const A_ROW_AFTER_ANOTHER: f32 = 0.022;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry<T> {
    pub means: T,
    pub icon: Icon,
    pub text: String,
    pub about: String,
    pub chords: Vec<String>,
    pub marked: Option<Range<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beside<T> {
    pub icon: Icon,
    pub is_on: bool,
    pub means: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    First,
    #[default]
    AsSought,
    Last,
}

#[derive(Clone, Debug, PartialEq)]
struct Sweep<T> {
    name: &'static str,
    means: T,
    is_pointed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hung {
    at: (f32, f32),
    entries: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked<T> {
    Taken(T),
    Left,
    Moved,
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette<T> {
    pub field: TextField,
    unless_typed: &'static str,
    nothing: &'static str,
    told: String,
    is_answered: bool,
    entries: Vec<Entry<T>>,
    pictures: Vec<Option<Picture>>,
    beside: Vec<Vec<Beside<T>>>,
    standings: Vec<Standing>,
    sweep: Option<Sweep<T>>,
    hung: Option<Hung>,
    shown: Vec<usize>,
    chosen: usize,
    scrolled: f32,
    rows: usize,
    is_opening: bool,
    is_brought: bool,
    is_at_once: bool,
    is_roomy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Laid {
    card: Rect,
    field: Rect,
    icon: Rect,
    list: Rect,
    row: f32,
    beside_the_rows: f32,
    scrolled: f32,
    most: f32,
}

impl Laid {
    fn within(&self, row: usize) -> Rect {
        Rect {
            y: self.list.y - self.scrolled + self.row * row as f32,
            width: self.list.width - self.beside_the_rows,
            height: self.row,
            ..self.list
        }
    }
}

impl<T: Clone> Palette<T> {
    pub fn of(entries: Vec<Entry<T>>) -> Self {
        Self {
            field: TextField::default(),
            unless_typed: words::type_what_to_do(),
            nothing: words::nothing_is_called_that(),
            told: String::new(),
            is_answered: false,
            shown: (0..entries.len()).collect(),
            entries,
            pictures: Vec::new(),
            beside: Vec::new(),
            standings: Vec::new(),
            sweep: None,
            hung: None,
            chosen: 0,
            scrolled: 0.0,
            rows: MOST_ROWS,
            is_opening: true,
            is_brought: false,
            is_at_once: false,
            is_roomy: false,
        }
    }

    #[must_use]
    pub fn saying(self, unless_typed: &'static str, nothing: &'static str) -> Self {
        Self {
            unless_typed,
            nothing,
            ..self
        }
    }

    #[must_use]
    pub fn brought_by_the_desktop(self) -> Self {
        Self {
            is_opening: false,
            is_brought: true,
            ..self
        }
    }

    pub fn card(&self, room: &Room, measure: &Measure) -> Rect {
        self.laid_out(room, measure).card
    }

    fn has_nothing_to_search(&self) -> bool {
        self.hung.is_some() && self.entries.is_empty() && self.field.text.is_empty()
    }

    #[must_use]
    pub fn in_two_lines(self) -> Self {
        Self {
            is_roomy: true,
            ..self
        }
    }

    #[must_use]
    pub fn hung_at(self, at: (f32, f32)) -> Self {
        Self {
            hung: Some(Hung {
                at,
                entries: self.entries.len(),
            }),
            ..self
        }
    }

    pub fn put_on_the_head(&mut self, sweep: Option<(&'static str, T)>) {
        self.sweep = sweep.map(|(name, means)| Sweep {
            name,
            means,
            is_pointed: false,
        });
    }

    pub fn picture(&mut self, pictures: Vec<Option<Picture>>) {
        self.pictures = pictures;
    }

    pub fn put_beside(&mut self, beside: Vec<Vec<Beside<T>>>) {
        self.beside = beside;
    }

    pub fn stand(&mut self, standings: Vec<Standing>) {
        self.standings = standings;
    }

    pub fn renew(&mut self, entries: Vec<Entry<T>>) {
        let (chosen, scrolled) = (self.chosen, self.scrolled);

        self.entries = entries;
        self.seek();
        self.chosen = chosen.min(self.shown.len().saturating_sub(1));
        self.scroll_to(scrolled.min(self.shown.len().saturating_sub(self.rows) as f32));
    }

    pub fn answered(unless_typed: &'static str) -> Self {
        Self {
            unless_typed,
            nothing: "",
            is_answered: true,
            ..Self::of(Vec::new())
        }
    }

    pub fn answer(&mut self, entries: Vec<Entry<T>>, told: String, nothing: &'static str) {
        self.shown = (0..entries.len()).collect();
        self.entries = entries;
        self.pictures.clear();
        self.beside.clear();
        self.standings.clear();
        self.told = told;
        self.nothing = nothing;
        self.chosen = 0;
        self.scrolled = 0.0;
        self.is_opening = false;
        self.is_at_once = true;
    }

    pub(crate) fn picked(&self) -> Option<&Entry<T>> {
        self.shown
            .get(self.chosen)
            .map(|place| &self.entries[*place])
    }

    pub fn rows(&self, room: &Room, measure: &Measure) -> Vec<Row> {
        let laid = self.laid_out(room, measure);
        let first = (laid.scrolled / laid.row).max(0.0) as usize;
        let last = ((laid.scrolled + laid.list.height) / laid.row).ceil() as usize;

        (first..last.min(self.shown.len()))
            .filter_map(|row| {
                let entry = self.entries.get(*self.shown.get(row)?)?;

                Some(Row {
                    place: row,
                    of: self.shown.len(),
                    rect: laid.within(row),
                    name: entry.text.clone(),
                    about: entry.about.clone(),
                    keys: entry.chords.first().cloned().unwrap_or_default(),
                    is_chosen: row == self.chosen,
                    is_ticked: None,
                })
            })
            .collect()
    }

    pub fn sought_in(&self, room: &Room, measure: &Measure) -> Rect {
        self.written_in(self.laid_out(room, measure).field, measure)
    }

    pub fn take_the_row(&mut self, row: usize) -> Picked<T> {
        if row >= self.shown.len() {
            return Picked::Nothing;
        }

        self.chosen = row;
        self.chosen()
            .cloned()
            .map_or(Picked::Nothing, Picked::Taken)
    }

    pub fn chosen(&self) -> Option<&T> {
        self.shown
            .get(self.chosen)
            .map(|place| &self.entries[*place].means)
    }

    fn beside_the_chosen(&self) -> &[Beside<T>] {
        self.shown
            .get(self.chosen)
            .and_then(|place| self.beside.get(*place))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn meant_beside(&self, event: &KeyEvent) -> Option<&T> {
        let is_at_the_end = self.field.before_the_cursor() == self.field.text;
        let beside = self.beside_the_chosen();
        let held = event.modifiers.without_locks();

        match event.key {
            _ if event.stroke == Stroke::Release => None,

            Key::Delete if held == Modifiers::CONTROL | Modifiers::SHIFT => {
                return self.sweep.as_ref().map(|sweep| &sweep.means);
            }

            Key::Enter if held == Modifiers::CONTROL => beside.first(),
            Key::Delete if is_at_the_end && held == Modifiers::NONE => beside.last(),
            _ => None,
        }
        .map(|beside| &beside.means)
    }

    pub fn beside_at(&self, x: f32, y: f32, room: &Room, measure: &Measure) -> Option<&T> {
        if let Some((sweep, place)) = self.sweep_in(self.laid_out(room, measure).field, measure)
            && place.holds(x, y)
        {
            return Some(&sweep.means);
        }

        let row = self.row_at(x, y, room, measure)?;
        let beside = self.beside.get(*self.shown.get(row)?)?;
        let laid = self.laid_out(room, measure);

        places_beside(laid.within(row), beside.len(), measure)
            .zip(beside)
            .find(|(place, _)| place.holds(x, y))
            .map(|(_, beside)| &beside.means)
    }

    fn sweep_in(&self, head: Rect, measure: &Measure) -> Option<(&Sweep<T>, Rect)> {
        const TALL: f32 = 26.0;

        let sweep = self.sweep.as_ref()?;
        let width = measure.width_in(Size::Small, sweep.name) + measure.of(2.0 * WITHIN_THE_SWEEP);
        let place = Rect::new(head.right() - width, head.y, width, head.height);

        Some((sweep, place.centered(width, measure.of(TALL))))
    }

    pub fn fit(&mut self, room: &Room, measure: &Measure) {
        self.rows = self.rows_in(room, measure);
    }

    pub fn typed(&mut self, event: &KeyEvent) -> Picked<T> {
        let event = &*event.on_the_main_keys();

        if event.stroke == Stroke::Release {
            return Picked::Nothing;
        }

        let is_control = event.modifiers.without_locks() == Modifiers::CONTROL;
        let last = self.shown.len().saturating_sub(1);

        match event.key {
            Key::Escape => return Picked::Left,

            Key::Enter => {
                return self
                    .chosen()
                    .cloned()
                    .map_or(Picked::Nothing, Picked::Taken);
            }

            Key::Up => self.step(self.chosen.checked_sub(1).unwrap_or(last)),
            Key::Letter('p') if is_control => self.step(self.chosen.checked_sub(1).unwrap_or(last)),
            Key::Down | Key::Tab => self.step(if self.chosen == last {
                0
            } else {
                self.chosen + 1
            }),
            Key::Letter('n') if is_control => self.step((self.chosen + 1).min(last)),
            Key::PageUp => self.step(self.chosen.saturating_sub(self.rows)),
            Key::PageDown => self.step((self.chosen + self.rows).min(last)),

            _ => {
                let before = self.field.text.clone();

                self.field.typed(event);

                if self.field.text != before {
                    self.seek();
                }
            }
        }

        Picked::Moved
    }

    pub fn insert(&mut self, text: &str) {
        self.field.insert(text);
        self.seek();
    }

    pub fn paste(&mut self, text: &str) {
        self.field.paste(text);
        self.seek();
    }

    fn seek(&mut self) {
        if self.is_answered {
            return;
        }

        let words = self.field.text.to_lowercase();
        let mut found: Vec<(usize, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(place, entry)| {
                let distance = match self.standings.get(place).copied().unwrap_or_default() {
                    Standing::First => 0,
                    Standing::AsSought => entry.distance_from(&words)? + 1,
                    Standing::Last => usize::MAX,
                };

                Some((distance, place))
            })
            .collect();

        found.sort_by_key(|(distance, _)| *distance);
        self.is_opening = false;
        self.is_at_once = true;
        self.shown = found.into_iter().map(|(_, place)| place).collect();
        self.chosen = 0;
        self.scrolled = 0.0;
    }

    fn step(&mut self, to: usize) {
        let least = (to + 1).saturating_sub(self.rows) as f32;

        self.is_at_once = to.abs_diff(self.chosen) > self.rows;
        self.chosen = to;
        self.scroll_to(self.scrolled.clamp(least, to as f32));
    }

    fn scroll_to(&mut self, scrolled: f32) {
        if scrolled != self.scrolled {
            self.is_opening = false;
            self.scrolled = scrolled;
        }
    }

    pub fn scroll(
        &mut self,
        by: f32,
        (x, y): (f32, f32),
        is_by_hand: bool,
        room: &Room,
        measure: &Measure,
    ) {
        let laid = self.laid_out(room, measure);

        self.is_at_once = is_by_hand;
        self.scroll_to((self.scrolled * laid.row + by).clamp(0.0, laid.most) / laid.row);

        if let Some(row) = self.row_at(x, y, room, measure) {
            self.chosen = row;
        }
    }

    pub fn holds(&self, x: f32, y: f32, room: &Room, measure: &Measure) -> bool {
        self.laid_out(room, measure).card.holds(x, y)
    }

    fn row_at(&self, x: f32, y: f32, room: &Room, measure: &Measure) -> Option<usize> {
        let laid = self.laid_out(room, measure);
        let row = ((y - laid.list.y + laid.scrolled) / laid.row) as usize;

        (laid.list.holds(x, y) && row < self.shown.len()).then_some(row)
    }

    pub fn point(&mut self, x: f32, y: f32, room: &Room, measure: &Measure) -> bool {
        let is_on_it = self
            .sweep_in(self.laid_out(room, measure).field, measure)
            .is_some_and(|(_, place)| place.holds(x, y));
        let has_turned = self
            .sweep
            .as_mut()
            .is_some_and(|sweep| std::mem::replace(&mut sweep.is_pointed, is_on_it) != is_on_it);

        has_turned || self.point_at_a_row(x, y, room, measure)
    }

    fn point_at_a_row(&mut self, x: f32, y: f32, room: &Room, measure: &Measure) -> bool {
        match self.row_at(x, y, room, measure) {
            Some(row) if row != self.chosen => {
                self.is_at_once = false;
                self.chosen = row;
                true
            }

            _ => false,
        }
    }

    pub fn point_at_what_is_typed(
        &mut self,
        x: f32,
        y: f32,
        room: &Room,
        measure: &Measure,
    ) -> bool {
        let field = self.laid_out(room, measure).field;
        let is_over_it = !self.has_nothing_to_search()
            && field.holds(x, y)
            && self
                .sweep_in(field, measure)
                .is_none_or(|(_, place)| !place.holds(x, y));

        if is_over_it {
            self.put_the_cursor_at(x, false, room, measure);
        }

        is_over_it
    }

    pub fn put_the_cursor_at(
        &mut self,
        x: f32,
        keeps_the_other_end: bool,
        room: &Room,
        measure: &Measure,
    ) {
        let written = self.written_in(self.laid_out(room, measure).field, measure);

        self.field
            .put_the_cursor_at(written, x, keeps_the_other_end, measure);
    }

    fn written_in(&self, head: Rect, measure: &Measure) -> Rect {
        let taken = match self.sweep_in(head, measure) {
            Some((_, place)) => place.width + measure.of(WITHIN_THE_SWEEP),
            None => measure
                .width_in(Size::Small, &self.told)
                .min(head.width)
                .ceil(),
        };

        Rect {
            width: (head.width - taken).max(0.0),
            ..head
        }
    }

    pub fn pressed(&mut self, x: f32, y: f32, room: &Room, measure: &Measure) -> Picked<T> {
        if !self.holds(x, y, room, measure) {
            return Picked::Left;
        }

        match self.row_at(x, y, room, measure) {
            Some(row) => {
                self.chosen = row;
                self.chosen()
                    .cloned()
                    .map_or(Picked::Nothing, Picked::Taken)
            }

            None => Picked::Nothing,
        }
    }

    fn height_of_a_row(&self, measure: &Measure) -> f32 {
        if self.hung.is_some() {
            const LINES: f32 = 3.0;

            measure
                .of(TALL_ROW)
                .max(LINES * measure.plain.height + measure.of(2.0 * ABOVE_AND_BELOW))
        } else if self.is_roomy {
            let lines = measure.letters(Size::Plain).height + measure.letters(Size::Small).height;

            measure.of(ROOMY_ROW).max(lines)
        } else {
            measure.of(ROW).max(measure.plain.height)
        }
    }

    fn rows_in(&self, room: &Room, measure: &Measure) -> usize {
        const MOST_ROOMY_ROWS: usize = 7;
        const MOST_TALL_ROWS: usize = 6;

        let row = self.height_of_a_row(measure);
        let left = (room.window.height - measure.of(HEAD)) / row;
        let most = if self.hung.is_some() {
            MOST_TALL_ROWS
        } else if self.is_roomy {
            MOST_ROOMY_ROWS
        } else {
            MOST_ROWS
        };

        (left as usize).saturating_sub(3).clamp(1, most)
    }

    fn laid_out(&self, room: &Room, measure: &Measure) -> Laid {
        let head = if self.has_nothing_to_search() {
            0.0
        } else {
            measure.of(HEAD)
        };
        let row = self.height_of_a_row(measure);
        let foot = measure.of(FOOT);

        let rows = self.shown.len().clamp(1, self.rows_in(room, measure));
        let most = self.shown.len().saturating_sub(rows) as f32 * row;
        let tall = rows as f32 * row;
        let height = head + tall + foot;

        let card = match self.hung {
            None => room.palette(WIDTH, height, measure),

            Some(Hung { at, entries }) => {
                let rows = rows.max(entries.min(self.rows_in(room, measure)));

                room.hung_at(
                    at,
                    (HUNG_WIDTH, height),
                    head + rows as f32 * row + foot,
                    measure,
                )
            }
        };
        let aside = measure.of(ASIDE);

        let icon = Rect::new(card.x + aside, card.y, measure.of(14.0), head);
        let left = icon.right() + measure.of(9.0);

        Laid {
            card,
            icon,
            field: Rect::new(left, card.y, (card.right() - aside - left).max(0.0), head),
            list: Rect::new(card.x, card.y + head, card.width, tall),
            row,
            beside_the_rows: if most > 0.0 {
                measure.of(BESIDE_THE_ROWS)
            } else {
                0.0
            },
            scrolled: (self.scrolled * row).round().min(most),
            most,
        }
    }

    pub fn draw(&self, room: &Room, on: &mut Sketch<'_>) {
        let wear = *on.wear;
        let laid = self.laid_out(room, on.measure);

        on.come(Coming {
            is_there: self.is_brought,
            ..Coming::from(Entrance::Palette, (0.0, -14.0))
        });
        on.moving(Moving::Card {
            who: Glider::Palette,
            along: Along::Down,
            rect: laid.card,
            tint: Tint::solid(wear.raised),
            edge: wear.line,
            radius: on.of(10.0),
            width: on.thin(),
            reach: on.of(22.0),
        });
        on.moving(Moving::ClipTo(Glider::Palette));

        if self.has_nothing_to_search() {
            on.middle(laid.list, self.nothing, Ink::of(wear.faint, wear.raised));
            on.entered();
            return;
        }

        on.icon_within(laid.icon, 14.0, Icon::Search, wear.accent_ink, wear.raised);

        match self.sweep_in(laid.field, on.measure) {
            Some((sweep, place)) => sweep.draw(place, on),

            None => {
                on.right(
                    laid.field,
                    &self.told,
                    Ink::of(wear.faint, wear.raised).small(),
                );
            }
        }

        draw_field(
            &self.field,
            self.written_in(laid.field, on.measure),
            self.unless_typed,
            true,
            wear.raised,
            on,
        );
        on.fill(
            Rect {
                y: laid.list.y - on.thin(),
                height: on.thin(),
                ..laid.list
            },
            wear.line,
            0.0,
        );

        if self.shown.is_empty() {
            on.left(
                Rect {
                    x: laid.icon.x,
                    width: laid.list.width - on.of(2.0 * ASIDE),
                    ..laid.list
                },
                self.nothing,
                Ink::of(wear.faint, wear.raised),
            );
        }

        self.draw_the_rows(&laid, on);
        on.scrolled(
            "palette",
            laid.list,
            (laid.scrolled, laid.most),
            self.is_at_once,
        );
        on.entered();
    }

    fn draw_the_rows(&self, laid: &Laid, on: &mut Sketch<'_>) {
        let beyond = laid.list.height;
        let first = ((laid.scrolled - beyond) / laid.row).max(0.0) as usize;
        let last = ((laid.scrolled + 2.0 * beyond) / laid.row).ceil() as usize;

        let seen = first..last.min(self.shown.len());
        let within = |row: usize| laid.within(row);
        let outer = on.clip_within(laid.list);

        on.come(Coming {
            reach: beyond,
            fades: false,
            is_held: self.is_at_once,
            is_there: true,
            ..Coming::from(Entrance::List, (0.0, 0.0)).at((0.0, -laid.scrolled))
        });

        if seen.contains(&self.chosen) {
            on.moving(Moving::Gliding {
                who: Glider::Picked,
                along: Along::Down,
                rect: within(self.chosen).inset(on.of(3.0)),
                tint: Tint::solid(behind_the_chosen(on.wear)),
                radius: on.of(7.0),
                is_held: self.is_at_once,
            });
        }

        for row in seen {
            let place = self.shown[row];

            on.come(Coming {
                fades: false,
                is_held: !self.is_opening,
                is_there: !self.is_opening,
                ..Coming::from(Entrance::Row(place as u64), (0.0, -on.of(6.0)))
                    .after(A_ROW_AFTER_ANOTHER * row as f32)
            });

            let entry = &self.entries[place];
            let picture = self.pictures.get(place).and_then(Option::as_ref);

            let beside = self
                .beside
                .get(place)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let shown = draw_beside(beside, within(row), row == self.chosen, on);
            let within = Rect {
                width: within(row).width - shown,
                ..within(row)
            };

            if self.hung.is_some() {
                entry.draw_tall(within, row == self.chosen, picture, on);
            } else if self.is_roomy {
                entry.draw_in_two_lines(within, row == self.chosen, picture, on);
            } else {
                entry.draw(within, row == self.chosen, picture, on);
            }

            on.entered();
        }

        on.entered();
        on.clip_to(outer);
    }
}

impl<T> Entry<T> {
    fn distance_from(&self, words: &str) -> Option<usize> {
        let text = self.text.to_lowercase();
        let about = self.about.to_lowercase();

        if words.trim().is_empty() {
            return Some(0);
        }

        if text.starts_with(words.trim()) {
            return Some(1);
        }

        let of_a_word = |word: &str| {
            if text
                .split(|letter: char| !letter.is_alphanumeric())
                .any(|start| start.starts_with(word))
            {
                Some(2)
            } else if text.contains(word) {
                Some(3)
            } else {
                about.contains(word).then_some(4)
            }
        };

        words
            .split_whitespace()
            .map(of_a_word)
            .collect::<Option<Vec<usize>>>()
            .and_then(|distances| distances.into_iter().max())
            .or_else(|| runs_through(&text, words).then_some(5))
    }

    fn draw(&self, row: Rect, is_chosen: bool, picture: Option<&Picture>, on: &mut Sketch<'_>) {
        let wear = *on.wear;
        let behind = if is_chosen {
            behind_the_chosen(&wear)
        } else {
            wear.raised
        };
        let aside = on.of(ASIDE);
        let icon = Rect::new(row.x + aside, row.y, on.of(14.0), row.height);
        let left = icon.right() + on.of(9.0);

        let within = Rect {
            x: left,
            width: (row.right() - aside - left).max(0.0),
            ..row
        };

        if let Some(picture) = picture {
            let side = on.of(20.0);

            on.picture_amid(icon, side, picture);
        } else {
            on.icon_within(icon, 14.0, self.icon, wear.faint, behind);
        }

        let about_ink = if is_chosen { wear.text } else { wear.faint };
        let taken = if self.chords.is_empty() {
            on.right(within, &self.about, Ink::of(about_ink, behind).small())
        } else {
            let cap = if is_chosen { wear.raised } else { wear.lifted };

            draw_chords(&self.chords, within, cap, on.of(4.0), on);
            width_of_chords(&self.chords, on.measure)
        };

        let text = Rect {
            width: (within.width - taken - aside).max(0.0),
            ..within
        };

        if let Some(marked) = &self.marked {
            self.draw_the_mark(marked, text, on);
        }

        on.left(text, &self.text, Ink::of(wear.text, behind));
    }
}

impl<T> Sweep<T> {
    fn draw(&self, place: Rect, on: &mut Sketch<'_>) {
        let wear = *on.wear;
        let (ground, ink) = if self.is_pointed {
            (behind_the_chosen(&wear), wear.text)
        } else {
            (wear.lifted, wear.faint)
        };

        on.fill(place, ground, on.of(6.0));
        on.middle(place, self.name, Ink::of(ink, ground).small());
    }
}

impl<T> Entry<T> {
    fn draw_tall(
        &self,
        row: Rect,
        is_chosen: bool,
        picture: Option<&Picture>,
        on: &mut Sketch<'_>,
    ) {
        const WIDEST_PICTURE: f32 = 190.0;
        const AFTER_IT: f32 = 12.0;
        const SIGN: f32 = 13.0;
        const AFTER_THE_SIGN: f32 = 6.0;

        let wear = *on.wear;
        let behind = if is_chosen {
            behind_the_chosen(&wear)
        } else {
            wear.raised
        };
        let mut within = Rect {
            x: row.x + on.of(ASIDE),
            y: row.y + on.of(ABOVE_AND_BELOW),
            width: (row.width - on.of(2.0 * ASIDE)).max(0.0),
            height: row.height - on.of(2.0 * ABOVE_AND_BELOW),
        };

        if let Some(picture) = picture {
            let (width, height) = (
                picture.size.width.max(1) as f32,
                picture.size.height.max(1) as f32,
            );

            let scale = (on.of(WIDEST_PICTURE) / width)
                .min(within.height / height)
                .min(on.of(1.0).max(1.0));
            let width = (width * scale).round();
            let after = width + on.of(AFTER_IT);

            on.picture(Rect { width, ..within }, picture);
            within.x += after;
            within.width = (within.width - after).max(0.0);
        }

        let (plain, small) = (
            on.measure.letters(Size::Plain).height,
            on.measure.letters(Size::Small).height,
        );
        let below = if self.about.is_empty() { 0.0 } else { small };

        let most = ((within.height - below) / plain).floor().max(1.0) as usize;
        let lines = on
            .measure
            .wrapped(Size::Plain, &self.text, within.width, most);
        let mut line = Rect {
            y: (within.y + (within.height - plain * lines.len() as f32 - below) / 2.0).round(),
            height: plain,
            ..within
        };

        for text in &*lines {
            on.left(line, text, Ink::of(wear.text, behind));
            line.y += plain;
        }

        if !self.about.is_empty() {
            let line = Rect {
                height: small,
                ..line
            };
            let sign = Rect {
                width: on.of(SIGN),
                ..line
            };

            on.icon_within(sign, SIGN, self.icon, wear.faint, behind);
            on.left(
                Rect {
                    x: sign.right() + on.of(AFTER_THE_SIGN),
                    width: (line.width - sign.width - on.of(AFTER_THE_SIGN)).max(0.0),
                    ..line
                },
                &self.about,
                Ink::of(wear.faint, behind).small(),
            );
        }
    }

    fn draw_in_two_lines(
        &self,
        row: Rect,
        is_chosen: bool,
        picture: Option<&Picture>,
        on: &mut Sketch<'_>,
    ) {
        const PICTURE: f32 = 28.0;
        const SIGN: f32 = 20.0;
        const AFTER_IT: f32 = 14.0;

        let wear = *on.wear;
        let behind = if is_chosen {
            behind_the_chosen(&wear)
        } else {
            wear.raised
        };
        let aside = on.of(ASIDE);
        let side = on.of(PICTURE);

        let icon = Rect::new(row.x + aside, row.y, side, row.height);
        let left = icon.right() + on.of(AFTER_IT);
        let within = Rect {
            x: left,
            width: (row.right() - aside - left).max(0.0),
            ..row
        };
        let small = Ink::of(if is_chosen { wear.text } else { wear.faint }, behind).small();

        match picture {
            Some(picture) => on.picture_amid(icon, side, picture),
            None => on.icon_within(icon, SIGN, self.icon, wear.accent_ink, behind),
        }

        let sort = self
            .chords
            .first()
            .map_or(0.0, |sort| on.right(within, sort, small) + aside);
        let (name, about) = (
            on.measure.letters(Size::Plain).height,
            on.measure.letters(Size::Small).height,
        );

        let whole = if self.about.is_empty() {
            name
        } else {
            name + about
        };
        let line = Rect {
            y: (row.y + (row.height - whole) / 2.0).round(),
            width: (within.width - sort).max(0.0),
            height: name,
            ..within
        };

        on.left(line, &self.text, Ink::of(wear.text, behind));

        if !self.about.is_empty() {
            on.left(
                Rect {
                    y: line.y + name,
                    height: about,
                    ..line
                },
                &self.about,
                small,
            );
        }
    }

    fn draw_the_mark(&self, marked: &Range<usize>, within: Rect, on: &mut Sketch<'_>) {
        let up_to = |count: usize| {
            let start: String = self.text.chars().take(count).collect();

            on.measure.width_of(&start)
        };
        let (left, right) = (up_to(marked.start), up_to(marked.end));
        let tall = on.measure.plain.height;

        let mark = Rect::new(
            within.x + left,
            within.y + ((within.height - tall) / 2.0).round(),
            right - left,
            tall,
        )
        .shared_with(&within);

        on.faded(mark, on.wear.accent_ink, 0.3, on.of(3.0));
    }
}

fn places_beside(row: Rect, count: usize, measure: &Measure) -> impl Iterator<Item = Rect> {
    const SIDE: f32 = 28.0;

    let side = measure.of(SIDE);
    let left = row.right() - measure.of(ASIDE) - side * count as f32;

    (0..count).map(move |place| {
        Rect::new(left + side * place as f32, row.y, side, row.height).centered(side, side)
    })
}

fn draw_beside<T>(beside: &[Beside<T>], row: Rect, is_chosen: bool, on: &mut Sketch<'_>) -> f32 {
    const SIGN: f32 = 15.0;

    let wear = *on.wear;
    let behind = if is_chosen {
        behind_the_chosen(&wear)
    } else {
        wear.raised
    };
    let mut left = row.right();

    for (place, beside) in places_beside(row, beside.len(), on.measure).zip(beside) {
        let colour = if beside.is_on {
            wear.accent_ink
        } else {
            wear.faint
        };

        if is_chosen || beside.is_on {
            left = left.min(place.x);
            on.icon_within(place, SIGN, beside.icon, colour, behind);
        }
    }

    row.right() - left
}

fn runs_through(text: &str, typed: &str) -> bool {
    let mut letters = text.chars();

    typed
        .chars()
        .filter(|letter| !letter.is_whitespace())
        .all(|wanted| letters.any(|letter| letter == wanted))
}

#[cfg(test)]
mod tests {
    use vde_core::{Key, KeyEvent, Keypad, Modifiers};
    use vde_theme::{Appearance, Theme};

    use super::{Beside, Entry, Palette, Picked, Standing, places_beside};
    use crate::{
        Entrance, Icon, Moving, Rect, Room, Shape, Sketch, Tabs, Wear,
        overlay::tests::{WINDOW, measure, room},
    };

    fn entry(text: &str, about: &str) -> Entry<String> {
        Entry {
            means: text.to_owned(),
            icon: Icon::Terminal,
            text: text.to_owned(),
            about: about.to_owned(),
            chords: Vec::new(),
            marked: None,
        }
    }

    fn palette() -> Palette<String> {
        Palette::of(vec![
            entry("Open a tab", "action"),
            entry("Close the tab", "action"),
            entry("Split to the right", "action"),
            entry("ruby-plum", "theme"),
            entry("Command marks", "Terminal"),
        ])
    }

    fn press(key: Key) -> KeyEvent {
        KeyEvent::pressed(key, Modifiers::NONE)
    }

    fn found(typed: &str) -> Vec<String> {
        let mut palette = palette();

        palette.insert(typed);
        palette
            .shown
            .iter()
            .map(|place| palette.entries[*place].text.clone())
            .collect()
    }

    #[test]
    fn what_is_typed_finds_the_nearest_first_by_words_and_by_letters() {
        assert_eq!(found("").len(), 5);
        assert_eq!(found("close"), ["Close the tab"]);
        assert_eq!(found("tab")[..2], ["Open a tab", "Close the tab"]);
        assert_eq!(found("right split"), ["Split to the right"]);
        assert_eq!(found("theme plum"), ["ruby-plum"]);
        assert_eq!(found("cmdmk"), ["Command marks"]);
        assert!(found("zzz").is_empty());
    }

    #[test]
    fn what_was_found_elsewhere_stands_before_or_after_what_is_called_so() {
        let mut palette = palette();

        palette.stand(vec![
            Standing::Last,
            Standing::AsSought,
            Standing::AsSought,
            Standing::First,
        ]);
        palette.insert("tab");

        let shown: Vec<&str> = palette
            .shown
            .iter()
            .map(|place| palette.entries[*place].text.as_str())
            .collect();

        assert_eq!(shown, ["ruby-plum", "Close the tab", "Open a tab"]);
    }

    #[test]
    fn the_choice_goes_round_and_is_taken_by_enter() {
        let mut palette = palette();

        assert_eq!(palette.typed(&press(Key::Up)), Picked::Moved);
        assert_eq!(palette.chosen().unwrap(), "Command marks");
        assert_eq!(palette.typed(&press(Key::Down)), Picked::Moved);
        assert_eq!(
            palette.typed(&press(Key::Enter)),
            Picked::Taken("Open a tab".to_owned())
        );

        palette.insert("zzz");

        assert_eq!(palette.typed(&press(Key::Enter)), Picked::Nothing);
        assert_eq!(palette.typed(&press(Key::Down)), Picked::Moved);
        assert_eq!(palette.typed(&press(Key::Escape)), Picked::Left);
    }

    #[test]
    fn the_number_block_walks_a_search_and_takes_what_it_chose() {
        let mut palette = palette();

        assert_eq!(
            palette.typed(&press(Key::Keypad(Keypad::Up))),
            Picked::Moved
        );
        assert_eq!(palette.chosen().unwrap(), "Command marks");
        assert_eq!(
            palette.typed(&press(Key::Keypad(Keypad::Down))),
            Picked::Moved
        );
        assert_eq!(
            palette.typed(&press(Key::Keypad(Keypad::Enter))),
            Picked::Taken("Open a tab".to_owned())
        );
    }

    #[test]
    fn a_choice_out_of_sight_is_scrolled_to() {
        let entries = (0..40)
            .map(|number| entry(&number.to_string(), ""))
            .collect();
        let mut palette = Palette::of(entries);

        for _ in 0..12 {
            palette.typed(&press(Key::Down));
        }

        assert_eq!((palette.chosen, palette.scrolled), (12, 4.0));

        palette.typed(&press(Key::Up));

        assert_eq!((palette.chosen, palette.scrolled), (11, 4.0));

        let room = room(&Tabs::with_one("one".to_owned()), None);

        palette.scroll(9000.0, (0.0, 0.0), false, &room, &measure());

        assert_eq!((palette.chosen, palette.scrolled), (11, 31.0));
    }

    #[test]
    fn the_wheel_moves_the_list_by_pixels_and_chooses_what_is_under_the_pointer() {
        let entries = (0..40)
            .map(|number| entry(&number.to_string(), ""))
            .collect();
        let mut palette = Palette::of(entries);
        let room = room(&Tabs::with_one("one".to_owned()), None);
        let measure = measure();

        let laid = palette.laid_out(&room, &measure);
        let at = (laid.list.x + 40.0, laid.list.y + 1.5 * laid.row);

        for _ in 0..8 {
            palette.scroll(0.25 * laid.row, at, true, &room, &measure);
        }

        assert_eq!((palette.chosen, palette.scrolled), (3, 2.0));

        for _ in 0..10 {
            palette.scroll(0.4, at, true, &room, &measure);
        }

        assert_eq!(
            palette.laid_out(&room, &measure).scrolled,
            2.0 * laid.row + 4.0
        );
    }

    #[test]
    fn a_row_scrolled_to_is_there_at_once_and_only_an_opening_brings_them_in() {
        let entries = (0..40)
            .map(|number| entry(&number.to_string(), ""))
            .collect();
        let mut palette = Palette::of(entries);
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let room = room(&Tabs::with_one("one".to_owned()), None);
        let measure = measure();

        let rows = |palette: &Palette<String>| {
            let mut sketch = Sketch::new(&wear, &measure);

            palette.draw(&room, &mut sketch);
            sketch
                .shapes
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Moving(Moving::Enter(coming))
                        if matches!(coming.who, Entrance::Row(_)) =>
                    {
                        Some((coming.is_there, coming.fades))
                    }

                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        assert!(rows(&palette).iter().all(|row| *row == (false, false)));

        palette.scroll(40.0, (0.0, 0.0), false, &room, &measure);

        let scrolled = rows(&palette);

        assert!(scrolled.len() > palette.rows);
        assert!(scrolled.iter().all(|row| *row == (true, false)));
    }

    #[test]
    fn a_choice_stays_in_sight_in_a_window_with_room_for_few_rows() {
        let entries = (0..30)
            .map(|number| entry(&number.to_string(), ""))
            .collect();
        let mut palette = Palette::of(entries);
        let whole = room(&Tabs::with_one("one".to_owned()), None);
        let low = Room {
            window: Rect {
                height: 300.0,
                ..whole.window
            },
            ..whole
        };

        palette.fit(&low, &measure());

        for _ in 0..8 {
            palette.typed(&press(Key::Down));
        }

        let laid = palette.laid_out(&low, &measure());
        let rows = (laid.list.height / laid.row).round() as usize;

        assert!(rows < 8);
        assert_eq!(palette.scrolled, (palette.chosen + 1 - rows) as f32);

        palette.scroll(9000.0, (0.0, 0.0), false, &low, &measure());

        assert_eq!(palette.scrolled, (30 - rows) as f32);
    }

    #[test]
    fn a_row_is_taken_where_it_is_and_a_press_outside_leaves() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let tabs = Tabs::with_one("one".to_owned());
        let measure = measure();

        let room = room(&tabs, None);
        let mut palette = palette();

        let laid = palette.laid_out(&room, &measure);
        let at = (laid.list.x + 40.0, laid.list.y + 1.5 * laid.row);
        let mut sketch = Sketch::new(&wear, &measure);

        assert_eq!(laid.card.shared_with(&WINDOW), laid.card);
        assert!(palette.point(at.0, at.1, &room, &measure));
        assert!(!palette.point(at.0, at.1, &room, &measure));
        assert_eq!(
            palette.pressed(at.0, at.1, &room, &measure),
            Picked::Taken("Close the tab".to_owned())
        );
        assert_eq!(palette.pressed(990.0, 300.0, &room, &measure), Picked::Left);

        palette.draw(&room, &mut sketch);

        let written = sketch
            .shapes
            .iter()
            .filter(|shape| matches!(shape, Shape::Text { .. }))
            .count();

        assert!(written >= 11, "{written}");
    }

    #[test]
    fn what_stands_beside_a_row_is_meant_by_a_key_or_a_press_and_stays_through_a_renewal() {
        let tabs = Tabs::with_one("one".to_owned());
        let measure = measure();
        let room = room(&tabs, None);
        let mut palette = palette();

        let beside = |entry: &Entry<String>| {
            [Icon::Pin, Icon::Close]
                .map(|icon| Beside {
                    icon,
                    is_on: false,
                    means: format!("{icon:?} {}", entry.text),
                })
                .to_vec()
        };
        let all = palette.entries.iter().map(beside).collect();

        palette.put_beside(all);
        palette.typed(&press(Key::Down));

        let first = palette.entries[1].text.clone();
        let of_the_row = [format!("Pin {first}"), format!("Close {first}")];
        let control = KeyEvent {
            modifiers: Modifiers::CONTROL,
            ..press(Key::Enter)
        };

        assert_eq!(palette.meant_beside(&control), Some(&of_the_row[0]));
        assert_eq!(
            palette.meant_beside(&press(Key::Delete)),
            Some(&of_the_row[1])
        );
        assert_eq!(palette.meant_beside(&press(Key::Enter)), None);

        let row = palette.laid_out(&room, &measure).within(1);
        let places: Vec<_> = places_beside(row, 2, &measure).collect();

        for (place, means) in places.iter().zip(&of_the_row) {
            let (x, y) = (place.x + 2.0, place.y + 2.0);

            assert_eq!(palette.beside_at(x, y, &room, &measure), Some(means));
        }

        assert_eq!(
            palette.beside_at(row.x + 2.0, row.y + 2.0, &room, &measure),
            None
        );

        let mut fewer = palette.entries.clone();

        fewer.truncate(2);
        palette.renew(fewer);

        assert_eq!(palette.chosen(), Some(&palette.entries[1].means));

        palette.renew(palette.entries[..1].to_vec());

        assert_eq!(palette.chosen(), Some(&palette.entries[0].means));
    }

    #[test]
    fn a_palette_hangs_from_the_pointer_and_above_it_where_there_is_no_room_below() {
        let tabs = Tabs::with_one("one".to_owned());
        let measure = measure();
        let room = room(&tabs, None);

        let hung = |at| palette().hung_at(at).laid_out(&room, &measure).card;

        let below = hung((100.0, 20.0));
        let above = hung((WINDOW.width, WINDOW.height));

        assert_eq!((below.x, below.y), (100.0, 20.0));
        assert!(below.width < palette().laid_out(&room, &measure).card.width);
        assert!(above.right() < WINDOW.width);
        assert!(above.y >= 0.0 && above.bottom() < WINDOW.height);

        let mut searched = palette().hung_at((WINDOW.width, WINDOW.height));

        searched.insert("close");

        assert_eq!(searched.laid_out(&room, &measure).card.y, above.y);
    }

    #[test]
    fn all_is_swept_by_a_button_on_the_head_or_by_keys() {
        let tabs = Tabs::with_one("one".to_owned());
        let measure = measure();
        let room = room(&tabs, None);
        let mut palette = palette().hung_at((100.0, 20.0));
        let sweeps = KeyEvent {
            modifiers: Modifiers::CONTROL | Modifiers::SHIFT,
            ..press(Key::Delete)
        };

        assert_eq!(palette.meant_beside(&sweeps), None);

        palette.put_on_the_head(Some(("Clear all", "swept".to_owned())));

        assert_eq!(palette.meant_beside(&sweeps), Some(&"swept".to_owned()));

        let head = palette.laid_out(&room, &measure).field;
        let place = palette.sweep_in(head, &measure).unwrap().1;
        let (x, y) = (place.x + 3.0, place.y + 3.0);

        assert_eq!(
            palette.beside_at(x, y, &room, &measure),
            Some(&"swept".to_owned())
        );
        assert!(palette.point(x, y, &room, &measure));
        assert!(!palette.point(x, y, &room, &measure));
        assert!(palette.point(head.x, y, &room, &measure));
    }

    #[test]
    fn what_is_answered_from_outside_is_shown_as_it_is_given() {
        let mut palette = Palette::answered("Type");

        palette.insert("no such thing");
        palette.answer(
            vec![entry("one", ""), entry("two", "")],
            "2 in 1 tab".to_owned(),
            "",
        );

        assert_eq!(palette.chosen().map(String::as_str), Some("one"));

        palette.typed(&KeyEvent::pressed(Key::Down, Modifiers::NONE));

        assert_eq!(palette.chosen().map(String::as_str), Some("two"));
    }
}

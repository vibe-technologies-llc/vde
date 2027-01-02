use std::{collections::VecDeque, fmt, ops::Range, sync::Arc};

use unicode_segmentation::UnicodeSegmentation;
use vde_core::{Key, KeyEvent, LetterSpan, Modifiers, Secret, Stroke};

use crate::{
    Measure, Rect,
    caret::{Caret, Walk, begins_at_the_right},
    long::{can_cut, ceil_to_a_letter, floor_to_a_letter},
};

const HIDDEN: char = '•';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    Typed { at: usize },
    Erased { at: usize },
    Deleted { at: usize },
}

#[derive(Clone, Copy, Debug)]
enum Stride {
    Letter,
    Word(fn(char) -> bool),
}

#[derive(Clone, Debug)]
struct Step {
    text: String,
    cursor: usize,
    anchor: Option<usize>,
}

#[derive(Clone, Debug, Default)]
struct History {
    done: VecDeque<Step>,
    undone: Vec<Step>,
}

#[derive(Clone, Debug, Default)]
pub struct TextField {
    pub text: String,
    cursor: usize,
    anchor: Option<usize>,
    leans_ahead: bool,
    joins: Option<Join>,
    history: Option<Arc<History>>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct SecretField {
    text: Secret,
    cursor: usize,
    anchor: Option<usize>,
    leans_ahead: bool,
}

impl Stride {
    fn by(by_word: bool, parts: fn(char) -> bool) -> Self {
        if by_word {
            Self::Word(parts)
        } else {
            Self::Letter
        }
    }
}

impl PartialEq for TextField {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.caret() == other.caret() && self.anchor == other.anchor
    }
}

impl Eq for TextField {}

impl fmt::Debug for SecretField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretField")
    }
}

impl TextField {
    pub fn with(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            cursor: text.len(),
            ..Self::default()
        }
    }

    pub const fn caret(&self) -> Caret {
        Caret {
            place: self.cursor,
            leans_ahead: self.leans_ahead,
        }
    }

    pub fn break_the_line(&mut self) {
        self.keep_a_step();
        self.remove_selected();
        self.text.insert(self.cursor, '\n');
        self.stand_after(self.cursor + 1);
        self.joins = None;
    }

    pub fn before_the_cursor(&self) -> &str {
        &self.text[..self.cursor]
    }

    #[must_use]
    pub fn hidden(&self) -> Self {
        hidden_of(&self.text, self.cursor, self.anchor)
    }

    pub fn place_of_the_hidden(&self, place: usize) -> usize {
        place_of_hidden(&self.text, place)
    }

    pub fn select_all(&mut self) {
        self.cursor = self.text.len();
        self.anchor = (!self.text.is_empty()).then_some(0);
        self.leans_ahead = false;
        self.joins = None;
    }

    pub fn selected(&self) -> Option<Range<usize>> {
        selected_range(self.cursor, self.anchor)
    }

    pub const fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn marked_from(&self) -> usize {
        self.anchor.unwrap_or(self.cursor)
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selected().map(|range| &self.text[range])
    }

    pub fn put_the_cursor(&mut self, cursor: usize, keeps_the_other_end: bool) {
        let cursor = floor_to_a_letter(&self.text, cursor);

        self.anchor = keeps_the_other_end.then(|| self.anchor.unwrap_or(self.cursor));
        self.cursor = cursor;
        self.leans_ahead = false;
        self.joins = None;
    }

    pub fn put_the_cursor_at(
        &mut self,
        rect: Rect,
        x: f32,
        keeps_the_other_end: bool,
        measure: &Measure,
    ) {
        let caret = self.caret().under(&self.text, rect, x, measure);

        self.put_the_caret(caret, keeps_the_other_end);
    }

    pub fn select_word_at(&mut self, rect: Rect, x: f32, measure: &Measure) {
        if self.text.is_empty() {
            return;
        }

        let place = self
            .caret()
            .letter_under(&self.text, rect, x, measure)
            .map_or_else(
                || self.caret().under(&self.text, rect, x, measure).place,
                |span| span.start,
            );
        let at = if place == self.text.len() {
            left_of(&self.text, place, Stride::Letter)
        } else {
            floor_to_a_letter(&self.text, place)
        };
        let is_part = self.text[at..].chars().next().is_some_and(parts_two_words);

        let start = self.text[..at]
            .char_indices()
            .rfind(|(_, letter)| parts_two_words(*letter) != is_part)
            .map_or(0, |(index, letter)| index + letter.len_utf8());
        let end = at
            + self.text[at..]
                .char_indices()
                .find(|(_, letter)| parts_two_words(*letter) != is_part)
                .map_or(self.text.len() - at, |(index, _)| index);

        self.put_the_cursor(start, false);
        self.put_the_cursor(end, true);
    }

    pub fn is_chosen_at(&self, rect: Rect, x: f32, measure: &Measure) -> bool {
        let letter = self.caret().letter_under(&self.text, rect, x, measure);

        self.selected()
            .zip(letter)
            .is_some_and(|(chosen, letter)| chosen.contains(&letter.start))
    }

    pub fn x_of(&self, place: usize, rect: Rect, measure: &Measure) -> f32 {
        let landing = Caret::ahead_of(floor_to_a_letter(&self.text, place));

        self.caret().x_of(landing, &self.text, rect, measure)
    }

    pub fn carry_the_chosen_to(&mut self, place: usize, is_a_copy: bool) {
        let Some(chosen) = self.selected() else {
            return;
        };
        let place = floor_to_a_letter(&self.text, place);

        if !is_a_copy && (chosen.start..=chosen.end).contains(&place) {
            return;
        }

        self.keep_a_step();

        let text = self.text[chosen.clone()].to_owned();
        let start = if is_a_copy || place < chosen.start {
            place
        } else {
            place - chosen.len()
        };

        if !is_a_copy {
            self.text.replace_range(chosen, "");
        }

        self.text.insert_str(start, &text);
        self.put_the_cursor(start, false);
        self.put_the_cursor(start + text.len(), true);
    }

    pub fn delete_selected(&mut self) -> bool {
        if self.selected().is_none() {
            self.anchor = None;
            return false;
        }

        self.keep_a_step();
        self.remove_selected();
        self.joins = None;
        true
    }

    pub fn insert(&mut self, text: &str) {
        if text.graphemes(true).nth(1).is_some() {
            self.paste(text);
        } else {
            self.type_in(text);
        }
    }

    pub fn paste(&mut self, text: &str) {
        let shown = shown_of(text);

        if shown.is_empty() {
            return;
        }

        self.keep_a_step();
        self.remove_selected();
        self.put_in(&shown);
        self.joins = None;
    }

    pub fn can_undo(&self) -> bool {
        self.history
            .as_ref()
            .is_some_and(|history| !history.done.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        self.history
            .as_ref()
            .is_some_and(|history| !history.undone.is_empty())
    }

    pub fn undo(&mut self) {
        self.go_back_or_on(true);
    }

    pub fn redo(&mut self) {
        self.go_back_or_on(false);
    }

    pub fn typed_as_seen(&mut self, event: &KeyEvent, measure: &Measure) -> bool {
        let event = &*event.on_the_main_keys();

        if can_cut(&self.text) {
            return self.typed(event);
        }

        let walk = self.caret().walks(
            &self.text,
            || measure.letter_spans(&self.text),
            self.selected(),
            event,
        );

        match walk {
            Some(Walk::To(caret)) => {
                self.put_the_caret(caret, false);
                true
            }

            Some(Walk::By(key)) => self.typed(&KeyEvent {
                key,
                ..event.clone()
            }),

            None => self.typed(event),
        }
    }

    pub fn typed_on_its_lines(
        &mut self,
        event: &KeyEvent,
        spans_of: impl FnOnce(&str) -> Arc<[LetterSpan]>,
    ) -> bool {
        let event = &*event.on_the_main_keys();

        let start = self.before_the_cursor().rfind('\n').map_or(0, |at| at + 1);
        let end = self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |at| self.cursor + at);

        let line = &self.text[start..end];
        let chosen = self.selected();

        if chosen
            .as_ref()
            .is_some_and(|chosen| chosen.start < start || chosen.end > end)
        {
            return self.typed(event);
        }

        let here = Caret {
            place: self.cursor - start,
            ..self.caret()
        };
        let chosen = chosen.map(|chosen| chosen.start - start..chosen.end - start);

        match here.walks(line, || spans_of(line), chosen, event) {
            Some(Walk::To(caret)) if caret == here => {
                let goes_on = begins_at_the_right(line) == (event.key == Key::Left);

                self.typed(&KeyEvent {
                    key: if goes_on { Key::Right } else { Key::Left },
                    ..event.clone()
                })
            }

            Some(Walk::To(caret)) => {
                self.put_the_caret(
                    Caret {
                        place: start + caret.place,
                        ..caret
                    },
                    false,
                );
                true
            }

            Some(Walk::By(key)) => self.typed(&KeyEvent {
                key,
                ..event.clone()
            }),

            None => self.typed(event),
        }
    }

    pub fn typed(&mut self, event: &KeyEvent) -> bool {
        let event = &*event.on_the_main_keys();

        if event.stroke == Stroke::Release {
            return false;
        }

        let held = event.modifiers.without_locks();
        let by_word = held == Modifiers::CONTROL;
        let stride = Stride::by(by_word, parts_two_words);

        if held.has(Modifiers::SHIFT)
            && let Some(cursor) = led_to(
                &self.text,
                self.cursor,
                event.key,
                Stride::by(held.has(Modifiers::CONTROL), parts_two_words),
            )
        {
            self.put_the_cursor(cursor, true);
            return true;
        }

        if let Some(is_back) = goes_back_or_on(event) {
            self.go_back_or_on(is_back);
            return true;
        }

        match event.key {
            Key::Letter('a') if held == Modifiers::CONTROL => self.select_all(),

            Key::Backspace => {
                if !self.delete_selected() {
                    let start = left_of(&self.text, self.cursor, stride);
                    let goes_on = !by_word && self.joins == Some(Join::Erased { at: self.cursor });

                    self.remove(start..self.cursor, goes_on);
                    self.joins = (!by_word).then_some(Join::Erased { at: self.cursor });
                }
            }

            Key::Delete => {
                if !self.delete_selected() {
                    let end = right_of(&self.text, self.cursor, stride);
                    let goes_on = !by_word && self.joins == Some(Join::Deleted { at: self.cursor });

                    self.remove(self.cursor..end, goes_on);
                    self.joins = (!by_word).then_some(Join::Deleted { at: self.cursor });
                }
            }

            Key::Left => {
                let cursor = match self.selected() {
                    Some(range) if !by_word => range.start,
                    _ => left_of(&self.text, self.cursor, stride),
                };

                self.put_the_cursor(cursor, false);
            }

            Key::Right => {
                let cursor = match self.selected() {
                    Some(range) if !by_word => range.end,
                    _ => right_of(&self.text, self.cursor, stride),
                };

                self.put_the_cursor(cursor, false);
            }

            Key::Home => self.put_the_cursor(0, false),
            Key::End => self.put_the_cursor(self.text.len(), false),

            _ if (held & !Modifiers::SHIFT).is_empty() && !event.text.is_empty() => {
                self.type_in(&event.text);
            }

            _ => return false,
        }

        true
    }

    pub fn put_the_caret(&mut self, caret: Caret, keeps_the_other_end: bool) {
        self.put_the_cursor(caret.place, keeps_the_other_end);
        self.leans_ahead = caret.leans_ahead;
    }

    fn type_in(&mut self, text: &str) {
        let shown = shown_of(text);

        if shown.is_empty() {
            return;
        }

        let goes_on =
            self.selected().is_none() && self.joins == Some(Join::Typed { at: self.cursor });

        if !goes_on {
            self.keep_a_step();
        }

        self.remove_selected();
        self.put_in(&shown);
        self.joins = Some(Join::Typed { at: self.cursor });
    }

    fn put_in(&mut self, shown: &str) {
        self.text.insert_str(self.cursor, shown);
        self.stand_after(self.cursor + shown.len());
    }

    fn remove_selected(&mut self) {
        let Some(range) = self.selected() else {
            self.anchor = None;
            return;
        };

        self.text.replace_range(range.clone(), "");
        self.stand_after(range.start);
    }

    fn remove(&mut self, range: Range<usize>, goes_on: bool) {
        if range.is_empty() {
            return;
        }

        if !goes_on {
            self.keep_a_step();
        }

        self.text.replace_range(range.clone(), "");
        self.stand_after(range.start);
    }

    fn stand_after(&mut self, place: usize) {
        self.cursor = ceil_to_a_letter(&self.text, place);
        self.anchor = None;
        self.leans_ahead = false;
    }

    fn step_of_now(&self) -> Step {
        Step {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }

    fn keep_a_step(&mut self) {
        const STEPS_KEPT: usize = 100;

        let step = self.step_of_now();
        let history = Arc::make_mut(self.history.get_or_insert_default());

        if history.done.len() >= STEPS_KEPT {
            history.done.pop_front();
        }

        history.undone.clear();
        history.done.push_back(step);
    }

    fn go_back_or_on(&mut self, is_back: bool) {
        let now = self.step_of_now();

        let Some(history) = self.history.as_mut().map(Arc::make_mut) else {
            return;
        };
        let step = if is_back {
            history.done.pop_back()
        } else {
            history.undone.pop()
        };
        let Some(step) = step else {
            return;
        };

        if is_back {
            history.undone.push(now);
        } else {
            history.done.push_back(now);
        }

        self.text = step.text;
        self.cursor = step.cursor;
        self.anchor = step.anchor;
        self.leans_ahead = false;
        self.joins = None;
    }
}

impl SecretField {
    pub fn with(text: &Secret) -> Self {
        Self {
            cursor: text.len(),
            text: text.clone(),
            ..Self::default()
        }
    }

    pub const fn text(&self) -> &Secret {
        &self.text
    }

    pub(crate) const fn caret(&self) -> Caret {
        Caret {
            place: self.cursor,
            leans_ahead: self.leans_ahead,
        }
    }

    #[must_use]
    pub fn hidden(&self) -> TextField {
        hidden_of(self.text.reveal(), self.cursor, self.anchor)
    }

    pub fn place_of_the_hidden(&self, place: usize) -> usize {
        place_of_hidden(self.text.reveal(), place)
    }

    pub fn select_all(&mut self) {
        self.cursor = self.text.len();
        self.anchor = (!self.text.is_empty()).then_some(0);
        self.leans_ahead = false;
    }

    pub fn selected(&self) -> Option<Range<usize>> {
        selected_range(self.cursor, self.anchor)
    }

    pub fn put_the_cursor(&mut self, cursor: usize, keeps_the_other_end: bool) {
        let cursor = floor_to_a_letter(self.text.reveal(), cursor);

        self.anchor = keeps_the_other_end.then(|| self.anchor.unwrap_or(self.cursor));
        self.cursor = cursor;
        self.leans_ahead = false;
    }

    pub fn put_the_cursor_at(
        &mut self,
        is_hidden: bool,
        rect: Rect,
        x: f32,
        keeps_the_other_end: bool,
        measure: &Measure,
    ) {
        if is_hidden {
            let hidden = self.hidden();
            let caret = hidden.caret().under(&hidden.text, rect, x, measure);

            self.put_the_cursor(self.place_of_the_hidden(caret.place), keeps_the_other_end);
        } else {
            let caret = self.caret().under(self.text.reveal(), rect, x, measure);

            self.put_the_caret(caret, keeps_the_other_end);
        }
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(range) = self.selected() else {
            self.anchor = None;
            return false;
        };

        self.text.remove_range(range.clone());
        self.stand_after(range.start);
        true
    }

    pub fn insert(&mut self, text: &str) {
        if !text.chars().any(|letter| !letter.is_control()) {
            return;
        }

        self.delete_selected();

        if text.chars().all(|letter| !letter.is_control()) {
            self.text.insert_str(self.cursor, text);
            self.stand_after(self.cursor + text.len());
        } else {
            let mut shown = Secret::with_capacity(text.len());

            for letter in text.chars().filter(|letter| !letter.is_control()) {
                shown.push(letter);
            }

            self.text.insert_str(self.cursor, shown.reveal());
            self.stand_after(self.cursor + shown.len());
        }
    }

    pub fn typed_as_seen(&mut self, event: &KeyEvent, measure: &Measure) -> bool {
        let event = &*event.on_the_main_keys();

        let text = self.text.reveal();

        if can_cut(text) {
            return self.typed(event);
        }

        let walk = self
            .caret()
            .walks(text, || measure.letter_spans(text), self.selected(), event);

        match walk {
            Some(Walk::To(caret)) => {
                self.put_the_caret(caret, false);
                true
            }

            Some(Walk::By(key)) => self.typed(&KeyEvent {
                key,
                ..event.clone()
            }),

            None => self.typed(event),
        }
    }

    pub fn typed(&mut self, event: &KeyEvent) -> bool {
        let event = &*event.on_the_main_keys();

        if event.stroke == Stroke::Release {
            return false;
        }

        let held = event.modifiers.without_locks();
        let by_word = held == Modifiers::CONTROL;
        let stride = Stride::by(by_word, char::is_whitespace);

        if held.has(Modifiers::SHIFT)
            && let Some(cursor) = led_to(
                self.text.reveal(),
                self.cursor,
                event.key,
                Stride::by(held.has(Modifiers::CONTROL), char::is_whitespace),
            )
        {
            self.put_the_cursor(cursor, true);
            return true;
        }

        if goes_back_or_on(event).is_some() {
            return true;
        }

        match event.key {
            Key::Letter('a') if held == Modifiers::CONTROL => self.select_all(),

            Key::Backspace => {
                if !self.delete_selected() {
                    let start = left_of(self.text.reveal(), self.cursor, stride);

                    self.text.remove_range(start..self.cursor);
                    self.stand_after(start);
                }
            }

            Key::Delete => {
                if !self.delete_selected() {
                    let end = right_of(self.text.reveal(), self.cursor, stride);

                    self.text.remove_range(self.cursor..end);
                    self.stand_after(self.cursor);
                }
            }

            Key::Left => {
                let cursor = match self.selected() {
                    Some(range) if !by_word => range.start,
                    _ => left_of(self.text.reveal(), self.cursor, stride),
                };

                self.put_the_cursor(cursor, false);
            }

            Key::Right => {
                let cursor = match self.selected() {
                    Some(range) if !by_word => range.end,
                    _ => right_of(self.text.reveal(), self.cursor, stride),
                };

                self.put_the_cursor(cursor, false);
            }

            Key::Home => self.put_the_cursor(0, false),
            Key::End => self.put_the_cursor(self.text.len(), false),

            _ if (held & !Modifiers::SHIFT).is_empty() && !event.text.is_empty() => {
                self.insert(&event.text);
            }

            _ => return false,
        }

        true
    }

    fn put_the_caret(&mut self, caret: Caret, keeps_the_other_end: bool) {
        self.put_the_cursor(caret.place, keeps_the_other_end);
        self.leans_ahead = caret.leans_ahead;
    }

    fn stand_after(&mut self, place: usize) {
        self.cursor = ceil_to_a_letter(self.text.reveal(), place);
        self.anchor = None;
        self.leans_ahead = false;
    }
}

fn shown_of(text: &str) -> String {
    text.chars().filter(|letter| !letter.is_control()).collect()
}

fn goes_back_or_on(event: &KeyEvent) -> Option<bool> {
    let held = event.modifiers.without_locks();

    let Key::Letter(letter) = event.key else {
        return None;
    };
    let letter = event
        .on_a_latin_layout
        .filter(|_| !letter.is_ascii())
        .unwrap_or(letter)
        .to_ascii_lowercase();

    match letter {
        'z' if held == Modifiers::CONTROL => Some(true),
        'z' if held == Modifiers::CONTROL | Modifiers::SHIFT => Some(false),
        'y' if held == Modifiers::CONTROL => Some(false),
        _ => None,
    }
}

fn hidden_of(text: &str, cursor: usize, anchor: Option<usize>) -> TextField {
    let place = |place: usize| text[..place].graphemes(true).count() * HIDDEN.len_utf8();

    TextField {
        text: text.graphemes(true).map(|_| HIDDEN).collect(),
        cursor: place(cursor),
        anchor: anchor.map(place),
        ..TextField::default()
    }
}

fn place_of_hidden(text: &str, place: usize) -> usize {
    text.grapheme_indices(true)
        .nth(place / HIDDEN.len_utf8())
        .map_or(text.len(), |(place, _)| place)
}

fn selected_range(cursor: usize, anchor: Option<usize>) -> Option<Range<usize>> {
    let anchor = anchor?;

    (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
}

fn led_to(text: &str, cursor: usize, key: Key, stride: Stride) -> Option<usize> {
    match key {
        Key::Left => Some(left_of(text, cursor, stride)),
        Key::Right => Some(right_of(text, cursor, stride)),
        Key::Home => Some(0),
        Key::End => Some(text.len()),
        _ => None,
    }
}

const fn parts_two_words(letter: char) -> bool {
    letter.is_whitespace() || letter.is_ascii_punctuation() && letter != '_'
}

fn left_of(text: &str, cursor: usize, stride: Stride) -> usize {
    let before = &text[..cursor];

    match stride {
        Stride::Word(parts) => {
            let start = before
                .trim_end_matches(parts)
                .char_indices()
                .rfind(|(_, letter)| parts(*letter))
                .map_or(0, |(place, parting)| place + parting.len_utf8());

            floor_to_a_letter(text, start)
        }

        Stride::Letter => before
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(place, _)| place),
    }
}

fn right_of(text: &str, cursor: usize, stride: Stride) -> usize {
    let after = &text[cursor..];

    match stride {
        Stride::Word(parts) => {
            let word = after.trim_start_matches(parts);
            let skipped = after.len() - word.len();

            let end = cursor + skipped + word.find(parts).unwrap_or(word.len());

            ceil_to_a_letter(text, end)
        }

        Stride::Letter => after
            .graphemes(true)
            .next()
            .map_or(cursor, |letter| cursor + letter.len()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use unicode_segmentation::UnicodeSegmentation;
    use vde_core::{Key, KeyEvent, LetterSpan, Modifiers, Secret};

    use super::{SecretField, TextField};
    use crate::{Measure, Rect, Ruler, Size, caret::runs_of};

    const FAMILY: &str = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";

    #[derive(Debug)]
    struct BothWays;

    impl Ruler for BothWays {
        fn width_of(&self, text: &str, _: Size, _: bool) -> f32 {
            text.graphemes(true).count() as f32 * 10.0
        }

        fn letter_spans(&self, text: &str, _: Size, _: bool) -> Option<Arc<[LetterSpan]>> {
            let letters: Vec<(usize, &str)> = text.grapheme_indices(true).collect();
            let is_hebrew = |letter: &str| {
                letter
                    .chars()
                    .any(|part| ('\u{590}'..='\u{5ff}').contains(&part))
            };

            let is_leftward: Vec<bool> = letters
                .iter()
                .map(|(_, letter)| is_hebrew(letter))
                .collect();

            let mut spans = Vec::new();
            let mut from = 0;

            while from < letters.len() {
                let run = is_leftward[from..]
                    .iter()
                    .take_while(|leftward| **leftward == is_leftward[from])
                    .count();

                for (nth, &(start, letter)) in letters.iter().enumerate().skip(from).take(run) {
                    let across = if is_leftward[from] {
                        from + run - 1 - (nth - from)
                    } else {
                        nth
                    };

                    spans.push(LetterSpan {
                        start,
                        end: start + letter.len(),
                        left: across as f32 * 10.0,
                        right: (across + 1) as f32 * 10.0,
                        is_leftward: is_leftward[from],
                    });
                }

                from += run;
            }

            Some(spans.into())
        }
    }

    fn both_ways() -> Measure {
        Measure {
            ruler: Some(Arc::new(BothWays)),
            ..Measure::like(1.0, 10.0, 20.0)
        }
    }

    fn type_each(field: &mut TextField, text: &str) {
        for letter in text.chars() {
            let event = KeyEvent {
                text: letter.to_string(),
                ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
            };

            assert!(field.typed(&event));
        }
    }

    fn undo(field: &mut TextField) {
        press(field, Key::Letter('z'), Modifiers::CONTROL);
    }

    fn redo(field: &mut TextField) {
        press(
            field,
            Key::Letter('z'),
            Modifiers::CONTROL | Modifiers::SHIFT,
        );
    }

    fn press(field: &mut TextField, key: Key, held: Modifiers) {
        assert!(field.typed(&KeyEvent::pressed(key, held)));
    }

    #[test]
    fn a_field_is_edited_by_letter_and_by_word() {
        let mut field = TextField::with("one twö three");

        press(&mut field, Key::Backspace, Modifiers::CONTROL);

        assert_eq!(field.text, "one twö ");

        press(&mut field, Key::Left, Modifiers::NONE);
        press(&mut field, Key::Backspace, Modifiers::NONE);

        assert_eq!(field.text, "one tw ");

        press(&mut field, Key::Home, Modifiers::NONE);
        press(&mut field, Key::Right, Modifiers::CONTROL);
        press(&mut field, Key::Delete, Modifiers::NONE);

        assert_eq!(field.text, "onetw ");
        assert_eq!(field.before_the_cursor(), "one");

        field.insert("a\nb\x1b");

        assert_eq!(field.text, "oneabtw ");
    }

    #[test]
    fn shift_stretches_what_is_selected_and_a_letter_takes_its_place() {
        let mut field = TextField::with("one twö");

        press(&mut field, Key::Left, Modifiers::SHIFT);
        press(&mut field, Key::Left, Modifiers::SHIFT);

        assert_eq!(field.selected_text(), Some("wö"));

        press(&mut field, Key::Right, Modifiers::SHIFT);

        assert_eq!(field.selected_text(), Some("ö"));

        press(&mut field, Key::Home, Modifiers::SHIFT);

        assert_eq!(field.selected_text(), Some("one twö"));

        field.insert("xö");

        assert_eq!(field.text, "xö");

        field.put_the_cursor(2, false);

        assert_eq!(field.before_the_cursor(), "x");
        assert_eq!(field.selected(), None);
    }

    #[test]
    fn a_path_is_erased_a_folder_at_a_time() {
        let mut field = TextField::with("/home/new_folder/song.mp3");
        let mut left = Vec::new();

        while !field.text.is_empty() {
            press(&mut field, Key::Backspace, Modifiers::CONTROL);
            left.push(field.text.clone());
        }

        assert_eq!(
            left,
            [
                "/home/new_folder/song.",
                "/home/new_folder/",
                "/home/",
                "/",
                ""
            ]
        );

        field.insert("/home/sage");
        press(&mut field, Key::Home, Modifiers::NONE);
        press(&mut field, Key::Right, Modifiers::CONTROL);

        assert_eq!(field.before_the_cursor(), "/home");
    }

    #[test]
    fn a_space_of_any_length_parts_two_words() {
        let mut field = TextField::with("a\u{3000}b");

        press(&mut field, Key::Left, Modifiers::CONTROL);

        assert_eq!(field.before_the_cursor(), "a\u{3000}");

        press(&mut field, Key::Backspace, Modifiers::CONTROL);

        assert_eq!(field.text, "b");
    }

    #[test]
    fn a_key_with_a_modifier_is_left_to_others() {
        let mut field = TextField::default();
        let event = KeyEvent {
            text: "c".to_owned(),
            ..KeyEvent::pressed(Key::Letter('c'), Modifiers::CONTROL)
        };

        assert!(!field.typed(&event));
        assert_eq!(field.text, "");
    }

    #[test]
    fn selecting_all_replaces_or_clears_the_whole_field() {
        let mut field = TextField::with("initial");

        field.select_all();

        assert_eq!(field.selected(), Some(0..7));

        field.insert("new");

        assert_eq!(field.text, "new");
        assert_eq!(field.selected(), None);

        press(&mut field, Key::Letter('a'), Modifiers::CONTROL);

        assert_eq!(field.selected(), Some(0..3));

        press(&mut field, Key::Backspace, Modifiers::NONE);

        assert_eq!(field.text, "");
        assert_eq!(field.selected(), None);
    }

    #[test]
    fn a_hidden_text_is_as_long_and_its_cursor_is_where_it_was() {
        let mut field = TextField::with("pässword");

        field.put_the_cursor(3, false);

        let hidden = field.hidden();

        assert_eq!(hidden.text, "••••••••");
        assert_eq!(hidden.before_the_cursor(), "••");
        assert_eq!(field.place_of_the_hidden(6), 3);
        assert_eq!(field.place_of_the_hidden(24), field.text.len());
    }

    #[test]
    fn a_secret_field_grows_edits_and_never_tells_its_text_in_debug() {
        let mut field = SecretField::default();
        let long = "p".repeat(120);

        for letter in long.chars() {
            let event = KeyEvent {
                text: letter.to_string(),
                ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
            };

            assert!(field.typed(&event));
        }

        assert_eq!(field.text().reveal(), long);
        assert_eq!(format!("{field:?}"), "SecretField");
        assert!(!format!("{field:?}").contains('p'));

        field.insert("x\ny");

        assert_eq!(field.text().reveal(), format!("{long}xy"));
        assert!(field.typed(&KeyEvent::pressed(Key::Letter('a'), Modifiers::CONTROL)));
        assert!(field.typed(&KeyEvent::pressed(Key::Backspace, Modifiers::NONE)));
        assert!(field.text().is_empty());

        let mut field = SecretField::with(&Secret::of("pässword"));

        field.put_the_cursor(3, false);

        let hidden = field.hidden();

        assert_eq!(hidden.text, "••••••••");
        assert_eq!(hidden.before_the_cursor(), "••");
        assert_eq!(field.place_of_the_hidden(6), 3);
    }

    #[test]
    fn a_letter_as_it_is_seen_is_passed_selected_and_erased_whole() {
        let written = format!("a{FAMILY}e\u{301}\u{1f1ee}\u{1f1f9}");
        let mut field = TextField::with(&written);

        press(&mut field, Key::Left, Modifiers::NONE);

        assert_eq!(field.before_the_cursor(), format!("a{FAMILY}e\u{301}"));

        press(&mut field, Key::Left, Modifiers::NONE);
        press(&mut field, Key::Left, Modifiers::SHIFT);

        assert_eq!(field.selected_text(), Some(FAMILY));

        press(&mut field, Key::Right, Modifiers::NONE);
        press(&mut field, Key::Right, Modifiers::NONE);
        press(&mut field, Key::Backspace, Modifiers::NONE);

        assert_eq!(field.text, format!("a{FAMILY}\u{1f1ee}\u{1f1f9}"));

        press(&mut field, Key::Delete, Modifiers::NONE);

        assert_eq!(field.text, format!("a{FAMILY}"));

        field.put_the_cursor(6, false);

        assert_eq!(field.before_the_cursor(), "a");
    }

    #[test]
    fn a_letter_put_before_a_mark_joins_it_and_the_cursor_stays_outside() {
        let mut field = TextField::with("\u{301}b");

        field.put_the_cursor(0, false);
        field.insert("e");

        assert_eq!(field.before_the_cursor(), "e\u{301}");

        let mut field = TextField::with("\u{1f1ee} \u{1f1f9}");

        field.put_the_cursor(5, false);
        press(&mut field, Key::Backspace, Modifiers::NONE);

        assert_eq!(field.text, "\u{1f1ee}\u{1f1f9}");
        assert_eq!(field.before_the_cursor(), field.text);
    }

    #[test]
    fn a_hidden_letter_of_several_parts_is_one_dot() {
        let mut field = SecretField::with(&Secret::of(&format!("a{FAMILY}e\u{301}")));

        assert_eq!(field.hidden().text, "•••");

        field.put_the_cursor_at(
            true,
            Rect::new(0.0, 0.0, 200.0, 20.0),
            11.0,
            false,
            &Measure::like(1.0, 10.0, 20.0),
        );

        assert!(field.typed(&KeyEvent::pressed(Key::Delete, Modifiers::NONE)));
        assert_eq!(field.text().reveal(), "ae\u{301}");
    }

    #[test]
    fn what_is_typed_in_one_go_is_undone_as_one_step_and_a_paste_as_another() {
        let mut field = TextField::with("a ");

        type_each(&mut field, "one two");
        field.paste(" pasted");
        type_each(&mut field, "!?");

        undo(&mut field);

        assert_eq!(field.text, "a one two pasted");

        undo(&mut field);

        assert_eq!(field.text, "a one two");

        undo(&mut field);

        assert_eq!(field.text, "a ");

        undo(&mut field);

        assert_eq!(field.text, "a ");

        redo(&mut field);

        assert_eq!(field.text, "a one two");

        press(&mut field, Key::Letter('y'), Modifiers::CONTROL);

        assert_eq!(field.text, "a one two pasted");
        assert_eq!(field.before_the_cursor(), "a one two pasted");

        type_each(&mut field, ".");
        redo(&mut field);

        assert_eq!(field.text, "a one two pasted.");
    }

    #[test]
    fn a_move_a_run_of_erasing_and_what_replaces_a_selection_are_steps_of_their_own() {
        let mut field = TextField::default();

        type_each(&mut field, "ab");
        press(&mut field, Key::Left, Modifiers::NONE);
        press(&mut field, Key::Right, Modifiers::NONE);
        type_each(&mut field, "cd");

        undo(&mut field);

        assert_eq!(field.text, "ab");

        redo(&mut field);
        press(&mut field, Key::Backspace, Modifiers::NONE);
        press(&mut field, Key::Backspace, Modifiers::NONE);
        press(&mut field, Key::Backspace, Modifiers::NONE);
        undo(&mut field);

        assert_eq!(field.text, "abcd");

        press(&mut field, Key::Home, Modifiers::NONE);
        press(&mut field, Key::Delete, Modifiers::NONE);
        press(&mut field, Key::Delete, Modifiers::NONE);
        undo(&mut field);

        assert_eq!(field.text, "abcd");

        press(&mut field, Key::Letter('a'), Modifiers::CONTROL);
        type_each(&mut field, "xy");
        undo(&mut field);

        assert_eq!(field.text, "abcd");
        assert_eq!(field.selected_text(), Some("abcd"));

        assert!(field.delete_selected());

        undo(&mut field);

        assert_eq!(field.text, "abcd");
    }

    #[test]
    fn a_letter_of_another_alphabet_undoes_by_where_it_lies() {
        let mut field = TextField::default();

        type_each(&mut field, "ab");

        let event = KeyEvent {
            on_a_latin_layout: Some('z'),
            ..KeyEvent::pressed(Key::Letter('я'), Modifiers::CONTROL)
        };

        assert!(field.typed(&event));
        assert_eq!(field.text, "");
    }

    #[test]
    fn a_field_that_hides_has_nothing_to_undo() {
        let mut field = SecretField::default();

        field.insert("hunter2");

        for (letter, held) in [
            ('z', Modifiers::CONTROL),
            ('z', Modifiers::CONTROL | Modifiers::SHIFT),
            ('y', Modifiers::CONTROL),
        ] {
            assert!(field.typed(&KeyEvent::pressed(Key::Letter(letter), held)));
            assert_eq!(field.text().reveal(), "hunter2");
        }
    }

    #[test]
    fn the_arrows_go_as_seen_through_text_from_right_to_left() {
        let measure = both_ways();
        let mut field = TextField::with("ab \u{5d0}\u{5d1}\u{5d2} cd");
        let caret_at =
            |field: &TextField| field.caret().x_among(&measure.letter_spans(&field.text));

        press(&mut field, Key::Home, Modifiers::NONE);

        for wanted in 1..=9 {
            assert!(field.typed_as_seen(&KeyEvent::pressed(Key::Right, Modifiers::NONE), &measure));
            assert_eq!(caret_at(&field), wanted as f32 * 10.0);
        }

        assert_eq!(field.before_the_cursor(), field.text);

        for wanted in (0..9).rev() {
            assert!(field.typed_as_seen(&KeyEvent::pressed(Key::Left, Modifiers::NONE), &measure));
            assert_eq!(caret_at(&field), wanted as f32 * 10.0);
        }

        assert_eq!(field.before_the_cursor(), "");

        field.put_the_cursor("ab \u{5d0}".len(), false);

        assert_eq!(caret_at(&field), 50.0);

        field.typed_as_seen(&KeyEvent::pressed(Key::Right, Modifiers::SHIFT), &measure);

        assert_eq!(field.selected_text(), Some("\u{5d1}"));

        field.typed_as_seen(&KeyEvent::pressed(Key::Right, Modifiers::NONE), &measure);

        assert_eq!(field.selected(), None);
        assert_eq!(caret_at(&field), 50.0);
    }

    #[test]
    fn shift_takes_one_more_letter_of_what_is_read_with_every_press() {
        let measure = both_ways();

        for (written, onwards) in [
            ("ab \u{5d0}\u{5d1}\u{5d2} 12 cd", Key::Right),
            ("\u{5d0}\u{5d1} 12 cd \u{5d2}", Key::Left),
        ] {
            let mut field = TextField::with(written);

            press(&mut field, Key::Home, Modifiers::NONE);

            for letters in 1..=written.chars().count() {
                field.typed_as_seen(&KeyEvent::pressed(onwards, Modifiers::SHIFT), &measure);

                let wanted: String = written.chars().take(letters).collect();

                assert_eq!(field.selected_text(), Some(&*wanted));
            }
        }
    }

    #[test]
    fn a_click_lands_where_it_is_seen_and_a_selection_is_marked_where_it_is_seen() {
        let measure = both_ways();
        let rect = Rect::new(100.0, 0.0, 400.0, 20.0);
        let mut field = TextField::with("ab \u{5d0}\u{5d1}\u{5d2} 12");
        let caret_at =
            |field: &TextField| field.caret().x_among(&measure.letter_spans(&field.text));

        for x in [1.0, 9.0, 34.0, 41.0, 49.0, 56.0, 72.0, 88.0, 300.0] {
            field.put_the_cursor_at(rect, rect.x + x, false, &measure);

            let nearest_edge = (x / 10.0_f32).round().min(9.0) * 10.0;

            assert_eq!(caret_at(&field), nearest_edge, "{x}");
        }

        field.put_the_cursor_at(rect, rect.x + 59.0, false, &measure);
        type_each(&mut field, "\u{5d3}");

        assert_eq!(field.text, "ab \u{5d3}\u{5d0}\u{5d1}\u{5d2} 12");

        field.put_the_cursor(0, false);
        field.put_the_cursor("ab \u{5d3}\u{5d0}".len(), true);

        let mut marked = Vec::new();

        runs_of(
            &measure.letter_spans(&field.text),
            field.selected().unwrap(),
            |left, right| marked.push((left, right)),
        );

        assert_eq!(marked, [(0.0, 30.0), (50.0, 70.0)]);
    }

    #[test]
    fn what_is_read_from_the_right_begins_there_and_follows_the_caret_once_it_is_long() {
        const CARET: f32 = 2.0;

        let measure = both_ways();
        let written = "\u{5d0}\u{5d1}\u{5d2}";
        let field = TextField::with(written);
        let wide = Rect::new(100.0, 0.0, 200.0, 20.0);
        let narrow = Rect::new(100.0, 0.0, 22.0, 20.0);

        assert_eq!(field.x_of(0, wide, &measure), wide.right() - CARET);
        assert_eq!(
            field.x_of(written.len(), wide, &measure),
            wide.right() - CARET - 30.0
        );
        assert_eq!(field.x_of(written.len(), narrow, &measure), narrow.x);

        let mut at_the_start = field;

        at_the_start.put_the_cursor(0, false);

        assert_eq!(
            at_the_start.x_of(0, narrow, &measure),
            narrow.right() - CARET
        );
        assert_eq!(TextField::with("abc").x_of(0, wide, &measure), wide.x);
    }

    #[test]
    fn the_arrows_go_from_line_to_line_where_one_is_read_from_right_to_left() {
        const LINES: &str = "ab\nשל\ncd";

        let leftward = |line: &str| -> Arc<[LetterSpan]> {
            let wide = line.chars().count() as f32;

            line.char_indices()
                .enumerate()
                .map(|(place, (start, letter))| LetterSpan {
                    start,
                    end: start + letter.len_utf8(),
                    left: wide - place as f32 - 1.0,
                    right: wide - place as f32,
                    is_leftward: true,
                })
                .collect()
        };
        let mut field = TextField::with(LINES);

        field.put_the_cursor(3, false);

        for place in [5, 7, 8] {
            assert!(
                field.typed_on_its_lines(&KeyEvent::pressed(Key::Left, Modifiers::NONE), leftward)
            );
            assert_eq!(field.cursor(), place);
        }
    }
}

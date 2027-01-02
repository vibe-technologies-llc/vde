use std::{
    cell::RefCell,
    ops::Range,
    sync::{Arc, Weak},
};

use unicode_segmentation::GraphemeCursor;
use vde_core::{Secret, is_read_leftward};

use crate::{
    Measure, Ruler,
    caret::{Caret, begins_at_the_right},
};

pub const LONGEST_PIECE: usize = 256;
pub const LONGEST_UNSPLIT: usize = 512;

const MOST_KEPT: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Piece {
    pub start: usize,
    pub end: usize,
    pub left: f32,
    pub width: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct LongLine {
    text: Secret,
    pieces: Vec<Piece>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    ruler_addr: usize,
    scale: u32,
    width: u32,
    height: u32,
}

struct Entry {
    key: Key,
    ruler: Option<Weak<dyn Ruler>>,
    line: Arc<LongLine>,
}

#[derive(Default)]
struct LongFields {
    entries: Vec<Entry>,
}

thread_local! {
    static LONG_FIELDS: RefCell<LongFields> = RefCell::new(LongFields::default());
}

impl Key {
    fn of(measure: &Measure) -> Self {
        Self {
            ruler_addr: measure
                .ruler
                .as_ref()
                .map_or(0, |ruler| Arc::as_ptr(ruler).cast::<()>() as usize),
            scale: measure.scale.to_bits(),
            width: measure.plain.width.to_bits(),
            height: measure.plain.height.to_bits(),
        }
    }
}

impl Entry {
    fn matches(&self, key: Key, ruler: Option<&Arc<dyn Ruler>>) -> bool {
        if self.key != key {
            return false;
        }

        match (&self.ruler, ruler) {
            (Some(kept), Some(now)) => {
                kept.strong_count() > 0 && kept.as_ptr().cast::<()>() == Arc::as_ptr(now).cast()
            }

            (None, None) => true,
            _ => false,
        }
    }
}

impl LongLine {
    pub(crate) fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    pub(crate) fn piece_of(&self, at: usize) -> usize {
        self.pieces
            .partition_point(|piece| piece.end <= at)
            .min(self.pieces.len() - 1)
    }

    pub(crate) fn piece_at_x(&self, x: f32) -> usize {
        self.pieces
            .partition_point(|piece| piece.left + piece.width <= x)
            .min(self.pieces.len() - 1)
    }

    pub(crate) fn visible_pieces(&self, from: f32, to: f32) -> Range<usize> {
        let start = self
            .pieces
            .partition_point(|piece| piece.left + piece.width <= from);
        let end = self.pieces.partition_point(|piece| piece.left < to);

        start..end.max(start)
    }

    pub(crate) fn caret_x(&self, caret: Caret, measure: &Measure) -> f32 {
        let piece = &self.pieces[self.piece_of(caret.place)];

        if caret.place <= piece.start {
            return piece.left;
        }

        if caret.place >= piece.end {
            return piece.left + piece.width;
        }

        let spans = measure.letter_spans(&self.text.reveal()[piece.start..piece.end]);
        let local = Caret {
            place: caret.place - piece.start,
            leans_ahead: caret.leans_ahead,
        };

        piece.left + local.x_among(&spans)
    }
}

pub fn break_within_a_piece(held: &str, is_leftward: bool) -> Option<usize> {
    let after_breaks = || {
        held.rmatch_indices([' ', '\t', ',', ';', '>', '}'])
            .map(|(at, _)| at + 1)
            .filter(|after| *after < held.len())
    };
    let goes_the_way_of_the_line = |after: &usize| {
        let reads = |letter: char| is_read_leftward(letter.encode_utf8(&mut [0; 4]));
        let before = held[..*after].chars().rev().find_map(reads);

        before.unwrap_or(is_leftward) == is_leftward
            && is_read_leftward(&held[*after..]).unwrap_or(is_leftward) == is_leftward
    };

    after_breaks()
        .find(goes_the_way_of_the_line)
        .or_else(|| after_breaks().next())
}

pub(crate) fn can_cut(text: &str) -> bool {
    text.len() > LONGEST_UNSPLIT && !has_leftward_or_bidi(text) && !begins_at_the_right(text)
}

pub(crate) fn has_leftward_or_bidi(text: &str) -> bool {
    if text.is_ascii() {
        return false;
    }

    text.chars().any(|letter| {
        matches!(
            u32::from(letter),
            0x0590..=0x08FF
                | 0x200E..=0x200F
                | 0x202A..=0x202E
                | 0x2066..=0x2069
                | 0xFB1D..=0xFDFF
                | 0xFE70..=0xFEFF
                | 0x10800..=0x10FFF
                | 0x1E800..=0x1EFFF
        )
    })
}

pub(crate) fn floor_to_a_letter(text: &str, at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }

    if at == 0 {
        return 0;
    }

    let at = text.floor_char_boundary(at);

    if at == 0 {
        return 0;
    }

    let bytes = text.as_bytes();

    if bytes[at - 1] < 0x80 && bytes[at] < 0x80 && !(bytes[at - 1] == b'\r' && bytes[at] == b'\n') {
        return at;
    }

    let mut cursor = GraphemeCursor::new(at, text.len(), true);

    if cursor.is_boundary(text, 0).unwrap_or(true) {
        at
    } else {
        cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0)
    }
}

pub(crate) fn ceil_to_a_letter(text: &str, at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }

    if at == 0 {
        return 0;
    }

    let at = text.ceil_char_boundary(at);

    if at >= text.len() {
        return text.len();
    }

    let bytes = text.as_bytes();

    if bytes[at - 1] < 0x80 && bytes[at] < 0x80 && !(bytes[at - 1] == b'\r' && bytes[at] == b'\n') {
        return at;
    }

    let mut cursor = GraphemeCursor::new(at, text.len(), true);

    if cursor.is_boundary(text, 0).unwrap_or(true) {
        at
    } else {
        cursor
            .next_boundary(text, 0)
            .ok()
            .flatten()
            .unwrap_or(text.len())
    }
}

fn is_between_letters(text: &str, at: usize) -> bool {
    if at == 0 || at == text.len() {
        return true;
    }

    if !text.is_char_boundary(at) {
        return false;
    }

    let bytes = text.as_bytes();

    if bytes[at - 1] < 0x80 && bytes[at] < 0x80 && !(bytes[at - 1] == b'\r' && bytes[at] == b'\n') {
        return true;
    }

    GraphemeCursor::new(at, text.len(), true)
        .is_boundary(text, 0)
        .unwrap_or(false)
}

pub fn is_long_line(text: &str, measure: &Measure) -> bool {
    long_line(text, measure).is_some()
}

pub(crate) fn long_line(text: &str, measure: &Measure) -> Option<Arc<LongLine>> {
    if !can_cut(text) {
        return None;
    }

    let key = Key::of(measure);
    let ruler = measure.ruler.as_ref();

    let (exact, base) = LONG_FIELDS.with(|kept| {
        let mut kept = kept.borrow_mut();

        kept.entries.retain(|entry| {
            entry
                .ruler
                .as_ref()
                .is_none_or(|weak| weak.strong_count() > 0)
        });

        if let Some(entry) = kept
            .entries
            .iter()
            .find(|entry| entry.matches(key, ruler) && entry.line.text.reveal() == text)
        {
            return (Some(Arc::clone(&entry.line)), None);
        }

        let best = kept
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.matches(key, ruler))
            .filter_map(|(index, entry)| {
                let shared = shared_length(entry.line.text.reveal(), text);

                (shared > 0).then_some((index, shared, Arc::clone(&entry.line)))
            })
            .max_by_key(|(_, shared, _)| *shared);

        (None, best.map(|(index, _, line)| (index, line)))
    });

    if let Some(line) = exact {
        return Some(line);
    }

    let pieces = match &base {
        Some((_, known)) => pieces_after(text, known, measure),
        None => pieces_of(text, 0..text.len(), measure),
    };

    let line = Arc::new(LongLine {
        text: Secret::of(text),
        pieces,
    });

    LONG_FIELDS.with(|kept| {
        let mut kept = kept.borrow_mut();

        if let Some((index, known)) = base
            && let Some(slot) = kept
                .entries
                .get_mut(index)
                .filter(|entry| Arc::ptr_eq(&entry.line, &known))
        {
            slot.line = Arc::clone(&line);
            return;
        }

        if kept.entries.len() >= MOST_KEPT {
            kept.entries.remove(0);
        }

        kept.entries.push(Entry {
            key,
            ruler: ruler.map(Arc::downgrade),
            line: Arc::clone(&line),
        });
    });

    Some(line)
}

fn shared_length(before: &str, after: &str) -> usize {
    let prefix = common_prefix_len(before.as_bytes(), after.as_bytes());
    let suffix = common_suffix_len(&before.as_bytes()[prefix..], &after.as_bytes()[prefix..]);

    prefix + suffix
}

fn common_prefix_len(a: &[u8], b: &[u8]) -> usize {
    let shared = a.len().min(b.len());
    let mut at = 0;

    while at + 8 <= shared && a[at..at + 8] == b[at..at + 8] {
        at += 8;
    }

    while at < shared && a[at] == b[at] {
        at += 1;
    }

    at
}

fn common_suffix_len(a: &[u8], b: &[u8]) -> usize {
    let shared = a.len().min(b.len());
    let (mut left, mut right) = (a.len(), b.len());
    let mut matched = 0;

    while matched + 8 <= shared && a[left - 8..left] == b[right - 8..right] {
        left -= 8;
        right -= 8;
        matched += 8;
    }

    while matched < shared && a[left - 1] == b[right - 1] {
        left -= 1;
        right -= 1;
        matched += 1;
    }

    matched
}

fn pieces_after(text: &str, known: &LongLine, measure: &Measure) -> Vec<Piece> {
    let before = known.text.reveal().as_bytes();
    let after = text.as_bytes();

    let begins = common_prefix_len(before, after);
    let suffix = common_suffix_len(&before[begins..], &after[begins..]);
    let ended = before.len() - suffix;
    let delta = after.len() as isize - before.len() as isize;

    let kept = known.pieces.partition_point(|piece| piece.end < begins);
    let moved = known.pieces.partition_point(|piece| piece.start <= ended);

    let start = known
        .pieces
        .get(kept)
        .map_or(known.text.len(), |piece| piece.start);
    let end = known
        .pieces
        .get(moved)
        .map_or(text.len(), |piece| (piece.start as isize + delta) as usize);

    let mut pieces = Vec::with_capacity(kept + (known.pieces.len() - moved) + 2);

    pieces.extend_from_slice(&known.pieces[..kept]);
    pieces.extend(pieces_of(text, start..end, measure));
    pieces.extend(known.pieces[moved..].iter().map(|piece| Piece {
        start: (piece.start as isize + delta) as usize,
        end: (piece.end as isize + delta) as usize,
        left: 0.0,
        width: piece.width,
    }));

    let mut left = 0.0;

    for piece in &mut pieces {
        piece.left = left;
        left += piece.width;
    }

    pieces
}

fn pieces_of(text: &str, within: Range<usize>, measure: &Measure) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut start = within.start;
    let mut left = 0.0;

    while start < within.end {
        let end = end_of_a_piece(text, start..within.end, false);
        let spans = measure.letter_spans(&text[start..end]);
        let width = spans.iter().map(|span| span.right).fold(0.0, f32::max);

        pieces.push(Piece {
            start,
            end,
            left,
            width,
        });
        left += width;
        start = end;
    }

    pieces
}

fn end_of_a_piece(text: &str, within: Range<usize>, is_leftward: bool) -> usize {
    if within.len() <= LONGEST_PIECE {
        return within.end;
    }

    let furthest = (1..)
        .map(|times| within.start + times * LONGEST_PIECE)
        .take_while(|at| *at < within.end)
        .map(|at| floor_to_a_letter(text, at))
        .find(|at| *at > within.start)
        .unwrap_or(within.end);
    let from = floor_to_a_letter(
        text,
        furthest.saturating_sub(LONGEST_PIECE / 2).max(within.start),
    );

    let held = &text[from..furthest];

    break_within_a_piece(held, is_leftward)
        .map(|after| from + after)
        .filter(|end| *end > within.start && is_between_letters(text, *end))
        .unwrap_or(furthest)
}

#[cfg(test)]
mod tests {
    use vde_core::{Key, KeyEvent, Modifiers, Secret};
    use vde_theme::{Appearance, Theme, Wear};

    use super::{LONGEST_PIECE, long_line};
    use crate::{
        Measure, Rect, SecretField, Shape, Sketch, TextField, cursor_at, draw_field,
        draw_secret_field, secret_cursor_at,
    };

    fn measure() -> Measure {
        Measure::like(1.0, 8.0, 17.0)
    }

    fn long_text() -> String {
        "alpha beta gamma delta epsilon ".repeat(40)
    }

    #[test]
    fn the_cursor_moves_across_pieces_by_keys_and_by_clicks() {
        let text = long_text();
        let measure = measure();

        let long = long_line(&text, &measure).unwrap();
        let border = long.pieces()[0].end;

        assert!(long.pieces().len() > 3);

        let mut field = TextField::with(&text);

        field.put_the_cursor(border - 1, false);

        assert!(field.typed_as_seen(&KeyEvent::pressed(Key::Right, Modifiers::NONE), &measure));
        assert_eq!(field.cursor(), border);
        assert!(field.typed_as_seen(&KeyEvent::pressed(Key::Right, Modifiers::NONE), &measure));
        assert_eq!(field.cursor(), border + 1);
        assert!(field.typed_as_seen(&KeyEvent::pressed(Key::Left, Modifiers::NONE), &measure));
        assert_eq!(field.cursor(), border);
        assert!(field.typed_as_seen(&KeyEvent::pressed(Key::Left, Modifiers::NONE), &measure));
        assert_eq!(field.cursor(), border - 1);

        assert!(field.typed_as_seen(&KeyEvent::pressed(Key::Home, Modifiers::NONE), &measure));
        assert_eq!(field.cursor(), 0);
        assert!(field.typed_as_seen(&KeyEvent::pressed(Key::End, Modifiers::NONE), &measure));
        assert_eq!(field.cursor(), text.len());

        let wide = Rect::new(10.0, 0.0, 50_000.0, 32.0);
        let at_border = 10.0 + border as f32 * 8.0;

        field.put_the_cursor(0, false);

        assert_eq!(cursor_at(&field, wide, at_border + 1.0, &measure), border);

        field.put_the_cursor_at(wide, at_border + 16.0, false, &measure);

        assert_eq!(field.cursor(), border + 2);

        let narrow = Rect::new(10.0, 0.0, 160.0, 32.0);

        field.put_the_cursor(text.len(), false);

        let near_end = cursor_at(&field, narrow, narrow.right() - 18.0, &measure);

        assert!(near_end < text.len() && near_end > text.len() - 6);
    }

    #[test]
    fn selection_and_deletion_work_across_a_border_of_two_pieces() {
        let text = long_text();
        let measure = measure();
        let wear = Wear::of(Theme::of(Appearance::Dark));

        let long = long_line(&text, &measure).unwrap();
        let border = long.pieces()[0].end;

        let mut field = TextField::with(&text);

        field.put_the_cursor(border - 3, false);

        for _ in 0..6 {
            field.typed_as_seen(&KeyEvent::pressed(Key::Right, Modifiers::SHIFT), &measure);
        }

        assert_eq!(field.selected(), Some(border - 3..border + 3));

        let wide = Rect::new(0.0, 0.0, 50_000.0, 32.0);

        assert!(field.is_chosen_at(wide, (border - 2) as f32 * 8.0 + 2.0, &measure));
        assert!(field.is_chosen_at(wide, (border + 1) as f32 * 8.0 + 2.0, &measure));
        assert!(!field.is_chosen_at(wide, (border + 5) as f32 * 8.0 + 2.0, &measure));

        let mut sketch = Sketch::new(&wear, &measure);

        draw_field(&field, wide, "", true, wear.ground, &mut sketch);

        let selection_fills: Vec<Rect> = sketch
            .shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Fill { rect, radius, .. } if *radius > 0.0 => Some(*rect),
                _ => None,
            })
            .collect();

        assert_eq!(selection_fills.len(), 1);
        assert_eq!(selection_fills[0].x, ((border - 3) * 8) as f32);
        assert_eq!(selection_fills[0].width, 48.0);

        let expected = format!("{}{}", &text[..border - 3], &text[border + 3..]);

        assert!(field.delete_selected());
        assert_eq!(field.text, expected);
        assert_eq!(field.cursor(), border - 3);

        field.put_the_cursor(border, false);
        field.typed_as_seen(
            &KeyEvent::pressed(Key::Backspace, Modifiers::NONE),
            &measure,
        );
        field.typed_as_seen(&KeyEvent::pressed(Key::Delete, Modifiers::NONE), &measure);

        let after_edits = long_line(&field.text, &measure).unwrap();

        assert_eq!(after_edits.pieces().last().unwrap().end, field.text.len());
        assert_eq!(
            cursor_at(&field, wide, (border - 1) as f32 * 8.0 + 1.0, &measure),
            border - 1
        );
    }

    #[test]
    fn a_long_password_field_draws_dots_and_places_the_cursor_by_a_click() {
        let raw = "s3cr3t-passphrase-".repeat(50);
        let mut secret = Secret::with_capacity(raw.len());

        secret.push_str(&raw);

        let measure = measure();
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let mut field = SecretField::with(&secret);
        let rect = Rect::new(0.0, 0.0, 200.0, 32.0);

        field.put_the_cursor(0, false);

        let mut sketch = Sketch::new(&wear, &measure);

        draw_secret_field(&field, true, rect, "", true, wear.ground, &mut sketch);

        let drawn: String = sketch
            .shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();

        assert!(!drawn.is_empty());
        assert!(drawn.chars().all(|letter| letter == '•'));
        assert!(drawn.chars().count() < secret.len());

        let wide = Rect::new(0.0, 0.0, 50_000.0, 32.0);

        assert_eq!(secret_cursor_at(&field, true, wide, 80.0, &measure), 10);

        field.put_the_cursor_at(true, wide, 2400.0, false, &measure);

        assert_eq!(field.caret().place, 300);

        field.typed_as_seen(
            &KeyEvent {
                text: "!".to_owned(),
                ..KeyEvent::pressed(Key::Letter('!'), Modifiers::NONE)
            },
            &measure,
        );

        assert_eq!(field.caret().place, 301);
        assert_eq!(&field.text().reveal()[300..301], "!");
    }

    #[test]
    fn composed_letters_in_a_long_field_shift_following_pieces_and_underline_at_the_cursor() {
        let text = long_text();
        let measure = measure();
        let wear = Wear::of(Theme::of(Appearance::Dark));

        let long = long_line(&text, &measure).unwrap();
        let border = long.pieces()[0].end;
        let at = border - 5;

        let mut field = TextField::with(&text);

        field.put_the_cursor(at, false);

        let wide = Rect::new(0.0, 0.0, 50_000.0, 32.0);
        let composing = "XYZ";
        let mut sketch = Sketch::new(&wear, &measure);

        sketch.composing = composing;
        draw_field(&field, wide, "", true, wear.ground, &mut sketch);

        let texts: Vec<(f32, &str)> = sketch
            .shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Text { x, text, .. } => Some((*x, text.as_str())),
                _ => None,
            })
            .collect();

        assert!(texts[0].1.contains(composing));
        assert!(texts.len() >= 2);
        assert_eq!(texts[1].0, (border + composing.len()) as f32 * 8.0);

        let underline = sketch.shapes.iter().find(|shape| {
            matches!(
                shape,
                Shape::Fill { rect, radius, .. }
                    if *radius == 0.0 && (rect.width - 24.0).abs() < 0.5
            )
        });

        assert!(underline.is_some());
        assert_eq!(sketch.typed_at.unwrap().x, (at * 8) as f32);
        assert!(texts[0].1.len() <= LONGEST_PIECE + composing.len());
    }
}

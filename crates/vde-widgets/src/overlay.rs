mod menu;
mod message;
mod palette;
mod question;
mod rename;
mod search;

use std::ops::Range;

use vde_core::{LetterSpan, Rgb, Secret};

pub use self::{
    menu::Menu,
    message::Message,
    palette::{Beside, Entry, Palette, Picked, Standing},
    question::{Answer, Question, draw_the_foot},
    rename::{Rename, Renamed},
    search::{Search, Searched},
};
use crate::{
    Chrome, Glider, Ink, Measure, Part, Rect, SecretField, Sketch, TabId, TextField, Wear,
    caret::{Caret, begins_at_the_right, runs_of, scrolled_to_show},
    long::{LongLine, long_line},
    mixed,
};

const PALETTE_TOP: f32 = 56.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub window: Rect,
    pub body: Rect,
    pub chrome: Rect,
    from: Option<Rect>,
    above: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Weight {
    Bare,
    Quiet,
    Main,
    Deletes,
}

impl Room {
    pub fn within(chrome: Option<&Chrome>, window: Rect, body: Rect) -> Self {
        Self {
            window,
            body,
            chrome: chrome.map_or(Rect::default(), |chrome| chrome.whole),
            from: None,
            above: 0.0,
        }
    }

    #[must_use]
    pub const fn lowered(self, above: f32) -> Self {
        Self { above, ..self }
    }

    #[must_use]
    pub const fn over(self, body: Rect) -> Self {
        Self { body, ..self }
    }

    pub fn hung_from(self, chrome: Option<&Chrome>, tab: Option<TabId>) -> Self {
        let from = chrome.and_then(|chrome| {
            tab.and_then(|tab| chrome.tab_rect(tab))
                .or_else(|| chrome.part_rect(Part::Close))
        });

        Self { from, ..self }
    }

    pub(crate) fn hung_at(
        &self,
        (x, y): (f32, f32),
        (width, height): (f32, f32),
        at_its_tallest: f32,
        measure: &Measure,
    ) -> Rect {
        const FROM_THE_EDGE: f32 = 8.0;

        let edge = measure.of(FROM_THE_EDGE);
        let (right, bottom) = (self.window.width - edge, self.window.height - edge);

        let width = measure.of(width).min(right - edge).round();
        let below = measure.of(y);
        let above = below.min(bottom) - at_its_tallest;

        let top = if below + at_its_tallest <= bottom {
            below
        } else if above >= edge {
            above
        } else {
            bottom - at_its_tallest
        };

        Rect::new(
            measure.of(x).min(right - width).max(edge),
            top.max(edge),
            width,
            height,
        )
    }

    pub(crate) fn palette(&self, width: f32, height: f32, measure: &Measure) -> Rect {
        let width = measure
            .of(width)
            .min(self.window.width - measure.of(32.0))
            .round();

        Rect::new(
            ((self.window.width - width) / 2.0).round(),
            measure
                .of(PALETTE_TOP)
                .max(self.above)
                .min((self.window.height - height).max(0.0)),
            width,
            height,
        )
    }
}

pub(crate) fn behind_the_chosen(wear: &Wear) -> Rgb {
    const SHARE: f32 = 0.2;

    mixed(wear.raised, wear.accent, SHARE)
}

pub fn draw_field(
    field: &TextField,
    rect: Rect,
    unless_typed: &str,
    is_focused: bool,
    behind: Rgb,
    on: &mut Sketch<'_>,
) {
    draw_field_as(
        field,
        rect,
        unless_typed,
        is_focused,
        Ink::of(on.wear.text, behind),
        on,
    );
}

pub fn draw_field_as(
    field: &TextField,
    rect: Rect,
    unless_typed: &str,
    is_focused: bool,
    ink: Ink,
    on: &mut Sketch<'_>,
) {
    let composing = if is_focused { on.composing } else { "" };

    draw_written(
        &field.text,
        field.caret(),
        field.selected(),
        composing,
        rect,
        unless_typed,
        is_focused,
        ink,
        on,
    );
}

pub fn draw_secret_field(
    field: &SecretField,
    is_hidden: bool,
    rect: Rect,
    unless_typed: &str,
    is_focused: bool,
    behind: Rgb,
    on: &mut Sketch<'_>,
) {
    let composing = if is_focused { on.composing } else { "" };
    let ink = Ink::of(on.wear.text, behind);

    if is_hidden {
        let hidden = field.hidden();
        let masked: String = composing.chars().map(|_| '•').collect();

        draw_written(
            &hidden.text,
            hidden.caret(),
            hidden.selected(),
            &masked,
            rect,
            unless_typed,
            is_focused,
            ink,
            on,
        );
    } else {
        draw_written(
            field.text().reveal(),
            field.caret(),
            field.selected(),
            composing,
            rect,
            unless_typed,
            is_focused,
            ink,
            on,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_written(
    raw: &str,
    cursor: Caret,
    selected: Option<Range<usize>>,
    composing: &str,
    rect: Rect,
    unless_typed: &str,
    is_focused: bool,
    ink: Ink,
    on: &mut Sketch<'_>,
) {
    let measure = on.measure.as_plain(ink.size, ink.is_bold);

    if let Some(long) = long_line(raw, &measure) {
        draw_long_written(
            &long, raw, cursor, selected, composing, rect, is_focused, ink, &measure, on,
        );
        return;
    }

    let island = on.island_within(rect);
    let wear = *on.wear;
    let letters = measure.plain;
    let y = letters.top_within(rect.y, rect.height);

    let caret = on.of(2.0).max(1.0);

    let (before, after) = raw.split_at(cursor.place);

    let joined = (!composing.is_empty()).then(|| {
        let mut joined = Secret::with_capacity(raw.len() + composing.len());

        joined.push_str(before);
        joined.push_str(composing);
        joined.push_str(after);
        joined
    });
    let text = joined.as_ref().map_or(raw, Secret::reveal);

    let tells_what_to_type = text.is_empty() && !unless_typed.is_empty();

    if tells_what_to_type {
        let faint = Ink::of(wear.faint, ink.behind).sized(ink.size);

        if begins_at_the_right(text) {
            on.right(rect, unless_typed, faint);
        } else {
            on.left(rect, unless_typed, faint);
        }
    }

    let spans = measure.letter_spans(text);
    let (composes_from, before) = if composing.is_empty() {
        let at = cursor.x_among(&spans);

        (at, at)
    } else {
        let end = before.len() + composing.len();

        (
            Caret::behind(before.len()).x_among(&spans),
            Caret::behind(end).x_among(&spans),
        )
    };

    let scrolled = scrolled_to_show(text, &spans, before, rect, &measure);
    let before_the_hint = if tells_what_to_type && !begins_at_the_right(text) {
        caret
    } else {
        0.0
    };

    let outer = on.clip_within(Rect {
        x: rect.x - before_the_hint,
        width: rect.width + before_the_hint,
        ..rect
    });

    if is_focused
        && composing.is_empty()
        && let Some(selected) = selected
    {
        let above = on.of(3.0);
        let top = y + letters.baseline - letters.capital.round() - above;
        let tall = letters.capital.round() + 2.0 * above;

        runs_of(&spans, selected, |left, right| {
            let start = (rect.x + left - scrolled).round();
            let end = (rect.x + right - scrolled).round();

            on.fill(
                Rect::new(start, top, (end - start).max(0.0), tall),
                mixed(ink.behind, wear.accent, 0.35),
                on.of(3.0),
            );
        });
    }

    on.write(rect.x - scrolled, y, text, ink);

    if is_focused {
        let above = on.of(3.0);
        let top = y + letters.baseline - letters.capital.round() - above;
        let tall = letters.capital.round() + 2.0 * above;
        let start = (rect.x + composes_from - scrolled).max(rect.x).round();
        let end = (rect.x + before - scrolled - before_the_hint).round();

        on.typed_at = Some(Rect::new(start, top, caret, tall));
        on.fill(Rect::new(end, top, caret, tall), wear.accent_ink, 0.0);

        if !composing.is_empty() {
            let thin = on.thin();

            on.fill(
                Rect::new(start.min(end), top + tall - thin, (end - start).abs(), thin),
                wear.accent_ink,
                0.0,
            );
        }
    }

    on.clip_to(outer);
    on.island_to(island);
}

#[allow(clippy::too_many_arguments)]
fn draw_long_written(
    long: &LongLine,
    raw: &str,
    cursor: Caret,
    selected: Option<Range<usize>>,
    composing: &str,
    rect: Rect,
    is_focused: bool,
    ink: Ink,
    measure: &Measure,
    on: &mut Sketch<'_>,
) {
    const TOUCHING: f32 = 0.5;

    let island = on.island_within(rect);
    let wear = *on.wear;
    let letters = measure.plain;
    let y = letters.top_within(rect.y, rect.height);
    let caret = on.of(2.0).max(1.0);

    let typed_in = long.piece_of(cursor.place);
    let typed_piece = &long.pieces()[typed_in];

    let composed = (!composing.is_empty()).then(|| {
        let split = cursor.place - typed_piece.start;
        let part = &raw[typed_piece.start..typed_piece.end];

        let (before, after) = part.split_at(split);
        let mut joined = Secret::with_capacity(part.len() + composing.len());

        joined.push_str(before);
        joined.push_str(composing);
        joined.push_str(after);

        let spans = measure.letter_spans(joined.reveal());
        let width = spans.iter().map(|span| span.right).fold(0.0, f32::max);
        let from = typed_piece.left + Caret::behind(split).x_among(&spans);
        let to = typed_piece.left + Caret::behind(split + composing.len()).x_among(&spans);

        (joined, width - typed_piece.width, from, to)
    });

    let (composes_from, before, shift) = match &composed {
        Some((_, shift, from, to)) => (*from, *to, *shift),

        None => {
            let at = long.caret_x(cursor, measure);

            (at, at, 0.0)
        }
    };

    let scrolled = (before + caret - rect.width).max(0.0);
    let (from, to) = (scrolled, scrolled + rect.width);

    let outer = on.clip_within(rect);
    let above = on.of(3.0);
    let top = y + letters.baseline - letters.capital.round() - above;
    let tall = letters.capital.round() + 2.0 * above;

    let range = if shift == 0.0 {
        long.visible_pieces(from, to)
    } else {
        let start = long.pieces().partition_point(|piece| {
            let extra = if piece.start > typed_piece.start {
                shift
            } else {
                0.0
            };
            let width = if piece.start == typed_piece.start {
                piece.width + shift
            } else {
                piece.width
            };

            piece.left + extra + width <= from
        });
        let end = long.pieces().partition_point(|piece| {
            let extra = if piece.start > typed_piece.start {
                shift
            } else {
                0.0
            };

            piece.left + extra < to
        });

        start..end.max(start)
    };

    if is_focused
        && composing.is_empty()
        && let Some(selected) = &selected
    {
        let mut open: Option<(f32, f32)> = None;
        let fill = mixed(ink.behind, wear.accent, 0.35);
        let radius = on.of(3.0);

        for nth in range.clone() {
            let piece = &long.pieces()[nth];

            if selected.start >= piece.end || selected.end <= piece.start {
                continue;
            }

            let slice = &raw[piece.start..piece.end];
            let spans = measure.letter_spans(slice);
            let within = selected.start.saturating_sub(piece.start)
                ..(selected.end - piece.start).min(slice.len());

            runs_of(&spans, within, |run_left, run_right| {
                let (left, right) = (piece.left + run_left, piece.left + run_right);

                open = Some(match open {
                    Some((open_left, open_right))
                        if left <= open_right + TOUCHING && right >= open_left - TOUCHING =>
                    {
                        (open_left.min(left), open_right.max(right))
                    }

                    Some((open_left, open_right)) => {
                        let start = (rect.x + open_left - scrolled).round();
                        let end = (rect.x + open_right - scrolled).round();

                        on.fill(
                            Rect::new(start, top, (end - start).max(0.0), tall),
                            fill,
                            radius,
                        );
                        (left, right)
                    }

                    None => (left, right),
                });
            });
        }

        if let Some((open_left, open_right)) = open {
            let start = (rect.x + open_left - scrolled).round();
            let end = (rect.x + open_right - scrolled).round();

            on.fill(
                Rect::new(start, top, (end - start).max(0.0), tall),
                fill,
                radius,
            );
        }
    }

    for nth in range {
        let piece = &long.pieces()[nth];
        let left = piece.left + if nth > typed_in { shift } else { 0.0 };

        let slice = match composed.as_ref().filter(|_| nth == typed_in) {
            Some((joined, ..)) => joined.reveal(),
            None => &raw[piece.start..piece.end],
        };

        on.write(rect.x + left - scrolled, y, slice, ink);
    }

    if is_focused {
        let start = (rect.x + composes_from - scrolled).max(rect.x).round();
        let end = (rect.x + before - scrolled).round();

        on.typed_at = Some(Rect::new(start, top, caret, tall));
        on.fill(Rect::new(end, top, caret, tall), wear.accent_ink, 0.0);

        if !composing.is_empty() {
            let thin = on.thin();

            on.fill(
                Rect::new(start.min(end), top + tall - thin, (end - start).abs(), thin),
                wear.accent_ink,
                0.0,
            );
        }
    }

    on.clip_to(outer);
    on.island_to(island);
}

pub fn letters_in_a_field(
    field: &TextField,
    rect: Rect,
    measure: &Measure,
) -> (Rect, Vec<LetterSpan>) {
    let letters = measure.plain;
    let line = Rect::new(
        rect.x,
        letters.top_within(rect.y, rect.height),
        rect.width,
        letters.height,
    );

    if let Some(long) = long_line(&field.text, measure) {
        let caret = measure.of(2.0).max(1.0);
        let at = long.caret_x(field.caret(), measure);

        let scrolled = (at + caret - rect.width).max(0.0);
        let mut shown = Vec::new();

        for piece in long.pieces() {
            let spans = measure.letter_spans(&field.text[piece.start..piece.end]);

            shown.extend(spans.iter().map(|span| LetterSpan {
                start: piece.start + span.start,
                end: piece.start + span.end,
                left: rect.x + piece.left + span.left - scrolled,
                right: rect.x + piece.left + span.right - scrolled,
                is_leftward: span.is_leftward,
            }));
        }

        return (line, shown);
    }

    let spans = measure.letter_spans(&field.text);
    let at = field.caret().x_among(&spans);

    let scrolled = scrolled_to_show(&field.text, &spans, at, rect, measure);

    let shown = spans
        .iter()
        .map(|span| LetterSpan {
            left: rect.x + span.left - scrolled,
            right: rect.x + span.right - scrolled,
            ..*span
        })
        .collect();

    (line, shown)
}

pub fn cursor_at(field: &TextField, rect: Rect, x: f32, measure: &Measure) -> usize {
    field.caret().under(&field.text, rect, x, measure).place
}

pub fn secret_cursor_at(
    field: &SecretField,
    is_hidden: bool,
    rect: Rect,
    x: f32,
    measure: &Measure,
) -> usize {
    if is_hidden {
        field.place_of_the_hidden(cursor_at(&field.hidden(), rect, x, measure))
    } else {
        field
            .caret()
            .under(field.text().reveal(), rect, x, measure)
            .place
    }
}

fn draw_choice(
    rect: Rect,
    text: &str,
    weight: Weight,
    is_chosen: bool,
    radius: f32,
    on: &mut Sketch<'_>,
) {
    const DANGER: f32 = 0.15;

    let wear = *on.wear;
    let (behind, colour) = match weight {
        Weight::Bare => (wear.bar, wear.text),
        Weight::Main => (wear.accent, wear.on_accent),
        Weight::Deletes => (mixed(wear.ground, wear.danger, DANGER), wear.danger),
        Weight::Quiet => (wear.lifted, wear.text),
    };

    on.fill(rect, behind, radius);
    on.middle(
        rect,
        text,
        Ink::of(colour, behind).bold_if(weight == Weight::Main),
    );

    if is_chosen {
        on.ring(Glider::Answer, rect, radius);
    }
}

#[cfg(test)]
pub mod tests {
    use super::{Room, cursor_at};
    use crate::{Chrome, ChromeLook, Measure, Rect, TabId, Tabs, TextField};

    pub const WINDOW: Rect = Rect::new(0.0, 0.0, 1000.0, 600.0);

    pub fn measure() -> Measure {
        Measure::like(1.0, 8.0, 17.0)
    }

    #[test]
    fn a_cursor_goes_to_the_edge_of_a_letter_nearest_to_the_press() {
        let field = TextField::with("abcd");
        let wide = Rect::new(10.0, 0.0, 200.0, 20.0);
        let narrow = Rect::new(10.0, 0.0, 18.0, 20.0);

        for (x, cursor) in [(0.0, 0), (13.0, 0), (15.0, 1), (27.0, 2), (150.0, 4)] {
            assert_eq!(cursor_at(&field, wide, x, &measure()), cursor, "{x}");
        }

        assert_eq!(cursor_at(&field, narrow, 11.0, &measure()), 2);
    }

    pub fn room(tabs: &Tabs, about: Option<TabId>) -> Room {
        let look = ChromeLook {
            can_maximize: true,
            can_minimize: true,
            ..ChromeLook::default()
        };
        let chrome = Chrome::laid_out(tabs, WINDOW, &measure(), look);
        Room::within(Some(&chrome), WINDOW, chrome.body).hung_from(Some(&chrome), about)
    }
}

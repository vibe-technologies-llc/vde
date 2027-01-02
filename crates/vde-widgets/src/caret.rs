use std::{ops::Range, sync::Arc};

use vde_core::{Key, KeyEvent, LetterSpan, Modifiers, Stroke, is_read_leftward};
use vde_words::spoken;

use crate::{Measure, Rect, long::long_line};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caret {
    pub place: usize,
    pub leans_ahead: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    To(Caret),
    By(Key),
}

impl Caret {
    pub const fn ahead_of(place: usize) -> Self {
        Self {
            place,
            leans_ahead: true,
        }
    }

    pub const fn behind(place: usize) -> Self {
        Self {
            place,
            leans_ahead: false,
        }
    }

    pub fn under(self, text: &str, rect: Rect, x: f32, measure: &Measure) -> Self {
        if let Some(long) = long_line(text, measure) {
            let caret = measure.of(2.0).max(1.0);
            let scrolled = (long.caret_x(self, measure) + caret - rect.width).max(0.0);
            let within = x - rect.x + scrolled;
            let piece = &long.pieces()[long.piece_at_x(within)];
            let spans = measure.letter_spans(&text[piece.start..piece.end]);

            let local = Self::nearest(&spans, within - piece.left);

            return Self {
                place: piece.start + local.place,
                leans_ahead: local.leans_ahead,
            };
        }

        let spans = measure.letter_spans(text);
        let scrolled = scrolled_to_show(text, &spans, self.x_among(&spans), rect, measure);

        Self::nearest(&spans, x - rect.x + scrolled)
    }

    pub fn letter_under(
        self,
        text: &str,
        rect: Rect,
        x: f32,
        measure: &Measure,
    ) -> Option<LetterSpan> {
        if let Some(long) = long_line(text, measure) {
            let caret = measure.of(2.0).max(1.0);
            let scrolled = (long.caret_x(self, measure) + caret - rect.width).max(0.0);
            let within = x - rect.x + scrolled;
            let piece = &long.pieces()[long.piece_at_x(within)];
            let spans = measure.letter_spans(&text[piece.start..piece.end]);

            let local = within - piece.left;

            return spans
                .iter()
                .find(|span| (span.left..span.right).contains(&local))
                .map(|span| LetterSpan {
                    start: piece.start + span.start,
                    end: piece.start + span.end,
                    left: piece.left + span.left,
                    right: piece.left + span.right,
                    is_leftward: span.is_leftward,
                });
        }

        let spans = measure.letter_spans(text);
        let scrolled = scrolled_to_show(text, &spans, self.x_among(&spans), rect, measure);
        let within = x - rect.x + scrolled;

        spans
            .iter()
            .find(|span| (span.left..span.right).contains(&within))
            .copied()
    }

    pub fn x_of(self, other: Self, text: &str, rect: Rect, measure: &Measure) -> f32 {
        if let Some(long) = long_line(text, measure) {
            let caret = measure.of(2.0).max(1.0);
            let scrolled = (long.caret_x(self, measure) + caret - rect.width).max(0.0);

            return rect.x + long.caret_x(other, measure) - scrolled;
        }

        let spans = measure.letter_spans(text);
        let scrolled = scrolled_to_show(text, &spans, self.x_among(&spans), rect, measure);

        rect.x + other.x_among(&spans) - scrolled
    }

    pub fn x_among(self, spans: &[LetterSpan]) -> f32 {
        let ahead = self.letter_ahead(spans).map(leading_edge);
        let behind = self.letter_behind(spans).map(trailing_edge);

        let x = if self.leans_ahead {
            ahead.or(behind)
        } else {
            behind.or(ahead)
        };

        x.unwrap_or(0.0)
    }

    pub fn leaning_on(self, spans: &[LetterSpan]) -> Option<&LetterSpan> {
        let (ahead, behind) = (self.letter_ahead(spans), self.letter_behind(spans));

        if self.leans_ahead {
            ahead.or(behind)
        } else {
            behind.or(ahead)
        }
    }

    pub fn nearest(spans: &[LetterSpan], x: f32) -> Self {
        let away = |span: &LetterSpan| (span.left - x).max(x - span.right).max(0.0);
        let under = spans
            .iter()
            .find(|span| (span.left..span.right).contains(&x))
            .or_else(|| spans.iter().min_by(|a, b| away(a).total_cmp(&away(b))));

        match under {
            Some(span) if 2.0 * x > span.left + span.right => on_the_right_of(span),
            Some(span) => on_the_left_of(span),
            None => Self::default(),
        }
    }

    pub fn beside(spans: &[LetterSpan], x: f32, is_leftwards: bool) -> Option<Self> {
        const SAME_PLACE: f32 = 0.25;

        let wide = spans.iter().filter(|span| span.right > span.left);

        if is_leftwards {
            wide.filter(|span| span.left < x - SAME_PLACE)
                .max_by(|a, b| a.left.total_cmp(&b.left))
                .map(on_the_left_of)
        } else {
            wide.filter(|span| span.right > x + SAME_PLACE)
                .min_by(|a, b| a.right.total_cmp(&b.right))
                .map(on_the_right_of)
        }
    }

    pub fn walks(
        self,
        text: &str,
        spans: impl FnOnce() -> Arc<[LetterSpan]>,
        selected: Option<Range<usize>>,
        event: &KeyEvent,
    ) -> Option<Walk> {
        let held = event.modifiers.without_locks();

        let (is_leftwards, the_other_way) = match event.key {
            Key::Left => (true, Key::Right),
            Key::Right => (false, Key::Left),
            _ => return None,
        };

        if event.stroke == Stroke::Release
            || !(held & !(Modifiers::SHIFT | Modifiers::CONTROL)).is_empty()
        {
            return None;
        }

        let spans = spans();

        if !spans.iter().any(|span| span.is_leftward) {
            return None;
        }

        if held.has(Modifiers::SHIFT) {
            let is_read_leftwards = spans
                .iter()
                .find(|span| text[span.start..].starts_with(char::is_alphabetic))
                .is_some_and(|span| span.is_leftward);

            return is_read_leftwards.then_some(Walk::By(the_other_way));
        }

        if held.has(Modifiers::CONTROL) {
            let is_among_leftward_ones = self.leaning_on(&spans)?.is_leftward;

            return is_among_leftward_ones.then_some(Walk::By(the_other_way));
        }

        if let Some(range) = selected {
            let (start, end) = (Self::ahead_of(range.start), Self::behind(range.end));

            let is_the_start_further_left = start.x_among(&spans) < end.x_among(&spans);

            return Some(Walk::To(if is_leftwards == is_the_start_further_left {
                start
            } else {
                end
            }));
        }

        let beside = Self::beside(&spans, self.x_among(&spans), is_leftwards);

        Some(Walk::To(beside.unwrap_or(self)))
    }

    fn letter_ahead(self, spans: &[LetterSpan]) -> Option<&LetterSpan> {
        spans.iter().find(|span| span.start == self.place)
    }

    fn letter_behind(self, spans: &[LetterSpan]) -> Option<&LetterSpan> {
        spans.iter().find(|span| span.end == self.place)
    }
}

pub(crate) fn begins_at_the_right(text: &str) -> bool {
    is_read_leftward(text).unwrap_or_else(|| spoken().is_leftward())
}

pub(crate) fn scrolled_to_show(
    text: &str,
    spans: &[LetterSpan],
    caret_at: f32,
    rect: Rect,
    measure: &Measure,
) -> f32 {
    let caret = measure.of(2.0).max(1.0);

    if !begins_at_the_right(text) {
        return (caret_at + caret - rect.width).max(0.0);
    }

    let whole = spans.iter().map(|span| span.right).fold(0.0, f32::max);

    (whole + caret - rect.width).min(caret_at)
}

pub fn runs_of(spans: &[LetterSpan], within: Range<usize>, mut run: impl FnMut(f32, f32)) {
    const TOUCHING: f32 = 0.5;

    let mut open: Option<(f32, f32)> = None;

    for span in spans
        .iter()
        .filter(|span| span.start >= within.start && span.end <= within.end)
    {
        open = Some(match open {
            Some((left, right))
                if span.left <= right + TOUCHING && span.right >= left - TOUCHING =>
            {
                (left.min(span.left), right.max(span.right))
            }

            Some((left, right)) => {
                run(left, right);
                (span.left, span.right)
            }

            None => (span.left, span.right),
        });
    }

    if let Some((left, right)) = open {
        run(left, right);
    }
}

fn leading_edge(span: &LetterSpan) -> f32 {
    if span.is_leftward {
        span.right
    } else {
        span.left
    }
}

fn trailing_edge(span: &LetterSpan) -> f32 {
    if span.is_leftward {
        span.left
    } else {
        span.right
    }
}

fn on_the_left_of(span: &LetterSpan) -> Caret {
    if span.is_leftward {
        Caret::behind(span.end)
    } else {
        Caret::ahead_of(span.start)
    }
}

fn on_the_right_of(span: &LetterSpan) -> Caret {
    if span.is_leftward {
        Caret::ahead_of(span.start)
    } else {
        Caret::behind(span.end)
    }
}

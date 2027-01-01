use std::{ops::Range, sync::Arc};

use vde_core::{Columns, LetterSpan, columns, is_read_leftward, stands_in_columns};
use vde_document::{Advances, Piece, Rope, Row};
use vde_widgets::{Caret, RowFont, runs_of};

use super::{
    Board,
    kept::{Manner, Written},
};

pub const LONGEST_SET: usize = 8 * 1024;

#[derive(Clone, Debug)]
pub struct SetRow {
    pub row: Row,
    pub text: Arc<str>,
    pub spans: Arc<[LetterSpan]>,
    pub columns: Columns,
    pub offset: f32,
    pub composed: Range<usize>,
    pub is_bold: bool,
}

impl SetRow {
    pub fn shown_at(&self, at: usize) -> usize {
        let along = at.clamp(self.row.start, self.row.end) - self.row.start;

        if along >= self.composed.start {
            along + self.composed.len()
        } else {
            along
        }
    }

    pub fn shown_to(&self, at: usize) -> usize {
        let along = at.clamp(self.row.start, self.row.end) - self.row.start;

        if along > self.composed.start {
            along + self.composed.len()
        } else {
            along
        }
    }

    fn place_of(&self, shown: usize) -> usize {
        let along = if shown >= self.composed.end {
            shown - self.composed.len()
        } else {
            shown.min(self.composed.start)
        };

        self.row.start + along
    }

    pub fn letters(&self) -> impl Iterator<Item = (Range<usize>, f32, f32)> {
        self.spans
            .iter()
            .filter(|span| !self.composed.contains(&span.start))
            .map(|span| {
                (
                    self.place_of(span.start)..self.place_of(span.end),
                    self.offset + span.left,
                    self.offset + span.right,
                )
            })
    }

    pub fn caret(&self, at: usize, leans_ahead: bool) -> Caret {
        Caret {
            place: self.shown_at(at),
            leans_ahead,
        }
    }

    pub fn place_from(&self, caret: Caret) -> (usize, bool) {
        (self.place_of(caret.place), caret.leans_ahead)
    }

    pub fn x_of(&self, at: usize, leans_ahead: bool) -> f32 {
        self.offset + self.caret(at, leans_ahead).x_among(&self.spans)
    }

    pub fn x_where_it_is_composed(&self) -> f32 {
        self.offset + Caret::behind(self.composed.start).x_among(&self.spans)
    }

    pub fn place_at(&self, x: f32) -> (usize, bool) {
        self.place_from(Caret::nearest(&self.spans, x - self.offset))
    }

    pub fn width(&self) -> f32 {
        self.spans.iter().map(|span| span.right).fold(0.0, f32::max)
    }

    pub fn right(&self) -> f32 {
        self.offset + self.width()
    }

    pub fn left(&self) -> f32 {
        let leftmost = self.spans.iter().map(|span| span.left);

        self.offset + leftmost.reduce(f32::min).unwrap_or(0.0)
    }

    pub fn has_leftward_letters(&self) -> bool {
        self.spans.iter().any(|span| span.is_leftward)
    }

    pub fn runs_shown(&self, shown: Range<usize>, mut run: impl FnMut(f32, f32)) {
        if shown.is_empty() {
            return;
        }

        let start = self
            .spans
            .iter()
            .find(|span| span.end > shown.start)
            .map_or(shown.start, |span| span.start);
        let end = self
            .spans
            .iter()
            .rev()
            .find(|span| span.start < shown.end)
            .map_or(shown.end, |span| span.end);

        runs_of(&self.spans, start..end, |left, right| {
            run(self.offset + left, self.offset + right);
        });
    }

    pub fn runs(&self, within: Range<usize>, run: impl FnMut(f32, f32)) {
        let from = within.start.max(self.row.start);
        let to = within.end.min(self.row.end);

        if from < to {
            self.runs_shown(self.shown_at(from)..self.shown_to(to), run);
        }
    }
}

impl Board {
    pub fn is_leftward(&self, text: &Rope, line: usize) -> bool {
        const LOOKED_AT: usize = 1024;

        if self.is_code {
            return false;
        }

        text.chunks(text.line_start(line)..text.line_end(line))
            .scan(0, |read, chunk| {
                let is_near = *read < LOOKED_AT;

                *read += chunk.len();
                is_near.then_some(chunk)
            })
            .find_map(is_read_leftward)
            == Some(true)
    }

    pub fn font(&self) -> RowFont {
        if self.is_of_the_interface {
            RowFont::Interface
        } else {
            RowFont::Cells(self.share)
        }
    }

    pub fn manner_of(&self, text: &Rope, line: usize) -> Manner {
        Manner {
            tab: text.tab_stop().columns(),
            is_leftward: self.is_leftward(text, line),
            is_bold: self.is_a_heading(text, line),
        }
    }

    fn is_a_heading(&self, text: &Rope, line: usize) -> bool {
        self.headings
            .as_ref()
            .is_some_and(|colouring| colouring.is_a_heading(text, line))
    }

    fn columns_of(&self, manner: Manner) -> Columns {
        Columns {
            width: self.cell,
            tab: manner.tab,
            are_kept: !self.is_of_the_interface,
            is_leftward: manner.is_leftward,
        }
    }

    fn spans(&self, text: &str, manner: Manner) -> Option<Arc<[LetterSpan]>> {
        let ruler = self.ruler.as_ref()?;
        let (font, columns) = (self.font(), self.columns_of(manner));

        if manner.is_bold
            && let Some(spans) = ruler.bold_spans_in_columns(text, font, columns)
        {
            return Some(spans);
        }

        ruler.spans_in_columns(text, font, columns)
    }

    pub fn written(&self, text: &str, manner: Manner) -> Option<Written> {
        if let Some(known) = self.kept.written.lock().find(manner, text) {
            return Some(known);
        }

        let written = Written {
            text: Arc::from(text),
            spans: self.spans(text, manner)?,
        };

        self.kept
            .written
            .lock()
            .put(manner, Box::from(text), written.clone());
        Some(written)
    }

    pub fn set(&self, text: &Rope, row: Row, (at, composing): (usize, &str)) -> Option<SetRow> {
        self.ruler.as_ref()?;

        if row.end - row.start > LONGEST_SET {
            return self.piece_of_the_long(text, row, (at, composing));
        }

        let is_plain = !self.is_of_the_interface
            && stands_in_columns(composing)
            && text.stands_in_columns(row.start..row.end);

        if is_plain
            && (self.columns.is_none()
                || is_a_whole_line(text, row)
                || !self.is_leftward(text, row.line))
        {
            return None;
        }

        self.set_as(text, row, (at, composing), self.manner_of(text, row.line))
    }

    pub fn sets_in_sight(
        &self,
        text: &Rope,
        row: Row,
        typed: (usize, &str),
        across: f32,
    ) -> Vec<SetRow> {
        if row.end - row.start > LONGEST_SET {
            return self.pieces_in_sight(text, row, typed, (across, across + self.area.width));
        }

        self.set(text, row, typed).into_iter().collect()
    }

    pub fn set_as(
        &self,
        text: &Rope,
        row: Row,
        (at, composing): (usize, &str),
        manner: Manner,
    ) -> Option<SetRow> {
        let mut held = text.slice(row.start..row.end);

        let from = if composing.is_empty() {
            held.len()
        } else {
            at.clamp(row.start, row.end) - row.start
        };

        held.insert_str(from, composing);

        let Written { text, spans } = self.written(&held, manner)?;

        let offset = if manner.is_leftward {
            self.offset_from_the_right(&held, &spans)
        } else {
            0.0
        };

        Some(SetRow {
            row,
            text,
            spans,
            columns: self.columns_of(manner),
            offset,
            composed: from..from + composing.len(),
            is_bold: manner.is_bold,
        })
    }

    fn is_plain(&self, text: &str) -> bool {
        !self.is_of_the_interface && stands_in_columns(text)
    }

    fn offset_from_the_right(&self, held: &str, spans: &[LetterSpan]) -> f32 {
        let written = held.trim_end().len();
        let seen = || spans.iter().filter(|span| span.start < written);

        let left = seen().map(|span| span.left).reduce(f32::min).unwrap_or(0.0);
        let right = seen().map(|span| span.right).fold(0.0, f32::max);

        (self.text.width - self.spacing - right).max(-left)
    }
}

impl Advances for Board {
    fn advances(&self, piece: Piece<'_>) -> Option<Vec<f32>> {
        self.ruler.as_ref()?;

        if self.is_plain(piece.text) {
            return None;
        }

        let is_bold = self.is_a_heading(piece.of, piece.line);
        let mut advances = Vec::new();

        for word in words_of(piece.text) {
            if !self.is_of_the_interface && word.is_ascii() {
                advances.extend(std::iter::repeat_n(1.0, word.len()));
                continue;
            }

            let manner = Manner {
                tab: piece.of.tab_stop().columns(),
                is_leftward: is_read_leftward(word) == Some(true),
                is_bold,
            };

            advances.extend(
                self.spans(word, manner)?
                    .iter()
                    .map(|span| (span.right - span.left) / self.cell),
            );
        }

        Some(advances)
    }

    fn kept(&self, piece: Piece<'_>, cut: &dyn Fn() -> Vec<usize>) -> Arc<[usize]> {
        let is_plain = self.is_plain(piece.text);
        let fits = || {
            self.columns
                .is_some_and(|columns| piece.text.len() <= columns)
        };

        if is_plain && fits() {
            return Arc::from(cut());
        }

        let manner = Manner {
            tab: piece.of.tab_stop().columns(),
            is_leftward: false,
            is_bold: !is_plain && self.is_a_heading(piece.of, piece.line),
        };

        if let Some(known) = self.kept.cuts.lock().find(manner, piece.text) {
            return known;
        }

        let rows = Arc::from(cut());

        self.kept
            .cuts
            .lock()
            .put(manner, Box::from(piece.text), Arc::clone(&rows));
        rows
    }
}

fn is_a_whole_line(text: &Rope, row: Row) -> bool {
    let begins_it = row.start == 0 || text.byte(row.start - 1) == Some(b'\n');

    begins_it && matches!(text.byte(row.end), None | Some(b'\n' | b'\r'))
}

fn words_of(piece: &str) -> impl Iterator<Item = &str> {
    let mut rest = piece;

    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }

        let end = rest
            .match_indices([' ', '\t'])
            .map(|(at, _)| at + 1)
            .find(|end| {
                rest[*end..]
                    .chars()
                    .next()
                    .is_none_or(|next| columns(next) > 0)
            })
            .unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);

        rest = after;
        Some(word)
    })
}

#[cfg(test)]
mod tests {
    use super::words_of;

    #[test]
    fn a_piece_is_measured_by_its_words_and_no_letter_is_cut_in_two() {
        let words: Vec<&str> = words_of("one  two\tthree \u{301}x").collect();

        assert_eq!(words, ["one ", " ", "two\t", "three \u{301}x"]);
    }
}

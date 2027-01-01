use std::{collections::HashMap, mem, ops::Range, sync::Arc};

use vde_core::is_read_leftward;
use vde_document::{Change, Rope, Row, advanced};

use super::{
    Board,
    kept::Manner,
    set::{LONGEST_SET, SetRow},
};

const LONGEST_IN_PIECES: usize = 128 * 1024;
const LONGEST_PIECE: usize = 768;

#[derive(Clone, Debug, PartialEq)]
struct Piece {
    start: usize,
    end: usize,
    width: f32,
}

#[derive(Clone, Debug)]
pub struct LongRow {
    start: usize,
    end: usize,
    manner: Manner,
    pieces: Vec<Piece>,
}

#[derive(Debug, Default)]
pub struct LongRows {
    text: Rope,
    rows: HashMap<usize, Arc<LongRow>>,
}

impl LongRow {
    fn width(&self) -> f32 {
        self.pieces.iter().map(|piece| piece.width).sum()
    }

    fn piece_of(&self, at: usize) -> usize {
        self.pieces
            .partition_point(|piece| piece.end <= at)
            .min(self.pieces.len() - 1)
    }

    fn lefts(&self, widths: &[f32], room: f32) -> Vec<f32> {
        let mut reached = if self.manner.is_leftward {
            widths.iter().sum::<f32>().max(room)
        } else {
            0.0
        };

        widths
            .iter()
            .map(|width| {
                if self.manner.is_leftward {
                    reached -= width;
                    return reached;
                }

                reached += width;
                reached - width
            })
            .collect()
    }

    fn moved(&self, change: &Change) -> Self {
        let pieces = self
            .pieces
            .iter()
            .map(|piece| Piece {
                start: change.moved(piece.start),
                end: change.moved(piece.end),
                width: piece.width,
            })
            .collect();

        Self {
            start: change.moved(self.start),
            end: change.moved(self.end),
            pieces,
            ..*self
        }
    }
}

impl LongRows {
    fn known(&self, row: Row, manner: Manner) -> Option<Arc<LongRow>> {
        let known = self.rows.get(&row.start)?;

        (known.end == row.end && known.manner == manner).then(|| Arc::clone(known))
    }

    fn follow(&mut self, board: &Board, text: &Rope) {
        if self.text.is_the_same_as(text) {
            return;
        }

        let before = mem::replace(&mut self.text, text.clone());

        if self.rows.is_empty() {
            return;
        }

        let change = before.change_into(text);

        self.rows = mem::take(&mut self.rows)
            .into_values()
            .filter_map(|known| {
                if known.end < change.begins {
                    return Some(known);
                }

                if known.start > change.ended {
                    return Some(Arc::new(known.moved(&change)));
                }

                board.pieces_after(text, &known, &change).map(Arc::new)
            })
            .map(|known| (known.start, known))
            .collect();
    }

    fn keep(&mut self, known: Arc<LongRow>) {
        const MOST_KEPT: usize = 256;

        if self.rows.len() >= MOST_KEPT {
            self.rows.clear();
        }

        self.rows.insert(known.start, known);
    }
}

impl Board {
    pub fn long(&self, text: &Rope, row: Row) -> Option<Arc<LongRow>> {
        let length = row.end - row.start;

        if length <= LONGEST_SET
            || length > LONGEST_IN_PIECES
            || self.ruler.is_none()
            || !self.is_of_the_interface && text.stands_in_columns(row.start..row.end)
        {
            return None;
        }

        let manner = self.manner_of(text, row.line);
        let mut long = self.kept.long.lock();

        long.follow(self, text);

        if let Some(known) = long.known(row, manner) {
            return Some(known);
        }

        let known = Arc::new(LongRow {
            start: row.start,
            end: row.end,
            manner,
            pieces: self.pieces_of(text, row.start..row.end, manner)?,
        });

        long.keep(Arc::clone(&known));
        Some(known)
    }

    pub fn width_of_the_long(&self, text: &Rope, row: Row) -> Option<f32> {
        self.long(text, row).map(|long| long.width())
    }

    pub fn piece_of_the_long(
        &self,
        text: &Rope,
        row: Row,
        (at, composing): (usize, &str),
    ) -> Option<SetRow> {
        let long = self.long(text, row)?;
        let nth = long.piece_of(at);

        self.pieces_set((text, row.line), &long, (at, composing), |place, _, _| {
            place == nth
        })
        .pop()
    }

    pub fn piece_under(&self, text: &Rope, row: Row, x: f32) -> Option<SetRow> {
        let long = self.long(text, row)?;
        let widths: Vec<f32> = long.pieces.iter().map(|piece| piece.width).collect();

        let away = |left: f32, width: f32| (left - x).max(x - left - width).max(0.0);
        let lefts = long.lefts(&widths, self.room());

        let (nth, _) = lefts
            .into_iter()
            .zip(widths)
            .map(|(left, width)| away(left, width))
            .enumerate()
            .min_by(|(_, one), (_, two)| one.total_cmp(two))?;

        self.pieces_set((text, row.line), &long, (row.start, ""), |place, _, _| {
            place == nth
        })
        .pop()
    }

    pub fn pieces_in_sight(
        &self,
        text: &Rope,
        row: Row,
        typed: (usize, &str),
        (from, to): (f32, f32),
    ) -> Vec<SetRow> {
        self.long(text, row)
            .map(|long| {
                self.pieces_set((text, row.line), &long, typed, |_, left, right| {
                    left < to && right > from
                })
            })
            .unwrap_or_default()
    }

    fn room(&self) -> f32 {
        self.text.width - self.spacing
    }

    fn pieces_set(
        &self,
        (text, line): (&Rope, usize),
        long: &LongRow,
        (at, composing): (usize, &str),
        is_wanted: impl Fn(usize, f32, f32) -> bool,
    ) -> Vec<SetRow> {
        let typed_in = long.piece_of(at);

        let set = |nth: usize| {
            let piece = &long.pieces[nth];
            let row = Row {
                start: piece.start,
                end: piece.end,
                line,
            };
            let composed = if nth == typed_in { composing } else { "" };

            self.set_as(text, row, (at, composed), long.manner)
        };
        let mut widths: Vec<f32> = long.pieces.iter().map(|piece| piece.width).collect();

        if !composing.is_empty()
            && let Some(typed) = set(typed_in)
        {
            widths[typed_in] = typed.width();
        }

        long.lefts(&widths, self.room())
            .into_iter()
            .zip(widths)
            .enumerate()
            .filter(|(nth, (left, width))| is_wanted(*nth, *left, left + width))
            .filter_map(|(nth, (left, _))| {
                set(nth).map(|set| SetRow {
                    offset: left,
                    ..set
                })
            })
            .collect()
    }

    fn pieces_after(&self, text: &Rope, known: &LongRow, change: &Change) -> Option<LongRow> {
        let kept = known
            .pieces
            .partition_point(|piece| piece.end < change.begins);
        let moved = known
            .pieces
            .partition_point(|piece| piece.start <= change.ended);

        let start = known
            .pieces
            .get(kept)
            .map_or(known.end, |piece| piece.start);

        if known.start > change.begins || known.end < change.ended {
            return None;
        }

        let row_ends = change.moved(known.end);
        let end = known
            .pieces
            .get(moved)
            .map_or(row_ends, |piece| change.moved(piece.start));

        if text.line_end(text.line_of(known.start)) != row_ends {
            return None;
        }

        let mut pieces = known.pieces[..kept].to_vec();

        pieces.append(&mut self.pieces_of(text, start..end, known.manner)?);
        pieces.extend(known.pieces[moved..].iter().map(|piece| Piece {
            start: change.moved(piece.start),
            end: change.moved(piece.end),
            width: piece.width,
        }));

        (!pieces.is_empty()).then_some(LongRow {
            start: known.start,
            end: row_ends,
            manner: known.manner,
            pieces,
        })
    }

    fn pieces_of(&self, text: &Rope, within: Range<usize>, manner: Manner) -> Option<Vec<Piece>> {
        let mut pieces = Vec::new();
        let mut start = within.start;

        while start < within.end {
            let end = end_of_a_piece(text, start..within.end, manner.is_leftward);
            let held = text.slice(start..end);

            let width = if held.is_ascii() && !self.is_of_the_interface {
                let columns = held.chars().fold(0, |column, letter| {
                    advanced(column, letter, text.tab_stop())
                });

                columns as f32 * self.cell
            } else {
                self.written(&held, manner)?
                    .spans
                    .iter()
                    .map(|span| span.right)
                    .fold(0.0, f32::max)
            };

            pieces.push(Piece { start, end, width });
            start = end;
        }

        Some(pieces)
    }
}

fn end_of_a_piece(text: &Rope, within: Range<usize>, is_leftward: bool) -> usize {
    if within.len() <= LONGEST_PIECE {
        return within.end;
    }

    let furthest = (1..)
        .map(|times| within.start + times * LONGEST_PIECE)
        .take_while(|at| *at < within.end)
        .map(|at| text.floor_to_a_shown_letter(at))
        .find(|at| *at > within.start)
        .unwrap_or(within.end);
    let from = text.floor_to_a_letter(furthest.saturating_sub(LONGEST_PIECE / 2).max(within.start));

    let held = text.slice(from..furthest);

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
        .map(|after| from + after)
        .filter(|end| *end > within.start && text.is_between_letters(*end))
        .unwrap_or(furthest)
}

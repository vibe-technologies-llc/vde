use std::{cell::RefCell, fmt, sync::Arc};

use unicode_segmentation::UnicodeSegmentation;

use crate::{
    rope::Rope,
    span::{TabStop, advanced},
};

const PIECE: usize = 4096;
const PARTS: usize = 256;

pub trait Advances: fmt::Debug {
    fn advances(&self, piece: Piece<'_>) -> Option<Vec<f32>>;

    fn kept(&self, _piece: Piece<'_>, cut: &dyn Fn() -> Vec<usize>) -> Arc<[usize]> {
        Arc::from(cut())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Piece<'a> {
    pub of: &'a Rope,
    pub line: usize,
    pub text: &'a str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub start: usize,
    pub end: usize,
    pub line: usize,
}

#[derive(Debug, Default)]
struct Cut {
    line: usize,
    start: usize,
    end: usize,
    rows: Arc<[usize]>,
}

impl Cut {
    fn row_at(&self, at: usize) -> Row {
        let place = self
            .rows
            .partition_point(|begins| self.start + begins <= at)
            - 1;
        let end = self
            .rows
            .get(place + 1)
            .map_or(self.end, |next| self.start + next);

        Row {
            start: self.start + self.rows[place],
            end,
            line: self.line,
        }
    }
}

#[derive(Debug)]
pub struct Rows<'a> {
    pub text: &'a Rope,
    wraps_at: Option<f32>,
    measured: Option<&'a dyn Advances>,
    last: RefCell<Cut>,
}

impl<'a> Rows<'a> {
    pub fn new(text: &'a Rope, wraps_at: Option<usize>) -> Self {
        Self {
            text,
            wraps_at: wraps_at.map(|columns| columns as f32),
            measured: None,
            last: RefCell::default(),
        }
    }

    #[must_use]
    pub fn measured_by(self, measured: &'a dyn Advances, wraps_at: Option<f32>) -> Self {
        Self {
            wraps_at,
            measured: Some(measured),
            last: RefCell::default(),
            ..self
        }
    }

    pub fn of(&self, at: usize) -> Row {
        let line = self.text.line_of(at);
        let (from, to) = (self.text.line_start(line), self.text.line_end(line));

        let at = at.clamp(from, to);

        let Some(columns) = self.wraps_at else {
            return Row {
                start: from,
                end: to,
                line,
            };
        };
        let mut last = self.last.borrow_mut();

        let is_in_the_last = !last.rows.is_empty()
            && last.line == line
            && last.start <= at
            && (at < last.end || last.end == to);

        if !is_in_the_last {
            let (start, end) = self.piece_around(at, from, to);

            *last = Cut {
                line,
                start,
                end,
                rows: self.cut(line, (start, end), columns),
            };
        }

        last.row_at(at)
    }

    fn piece_around(&self, at: usize, from: usize, to: usize) -> (usize, usize) {
        let cut = |piece: usize| {
            if piece == 0 {
                from
            } else if piece * PIECE >= to - from {
                to
            } else {
                self.after_a_blank(from + piece * PIECE, to)
            }
        };
        let mut piece = (at - from).min((to - from).saturating_sub(1)) / PIECE;

        if at < to {
            let next = cut(piece + 1);

            if next <= at {
                piece = (self.text.next_letter(next) - from).div_ceil(PIECE) - 1;
            }
        }

        while piece > 0 && (cut(piece) > at || cut(piece) >= to) {
            piece -= 1;
        }

        (cut(piece), cut(piece + 1))
    }

    fn after_a_blank(&self, at: usize, to: usize) -> usize {
        const LOOKED_AT: usize = 256;

        let from = self.text.floor_to_a_letter(at - 1);
        let end = self.text.floor_to_a_letter(to.min(at + LOOKED_AT));

        let around = self.text.slice(from..end);

        let blank = around
            .match_indices([' ', '\t'])
            .map(|(found, _)| found + 1)
            .find(|after| !around[*after..].starts_with([' ', '\t']))
            .map(|after| from + after)
            .filter(|after| *after >= at && self.text.is_between_letters(*after));

        blank.unwrap_or_else(|| self.text.floor_to_a_shown_letter(at))
    }

    fn cut(&self, line: usize, (start, end): (usize, usize), columns: f32) -> Arc<[usize]> {
        const OF_ROUNDING: f32 = 0.01;

        let held = self.text.slice(start..end);
        let piece = Piece {
            of: self.text,
            line,
            text: &held,
        };

        let cut = || {
            let each = self.measured.and_then(|measured| measured.advances(piece));

            let parts: Option<Vec<usize>> = each.map(|each| {
                each.into_iter()
                    .map(|advance| (advance * PARTS as f32).round() as usize)
                    .collect()
            });
            let width = match parts {
                Some(_) => ((columns + OF_ROUNDING) * PARTS as f32) as usize,
                None => columns as usize,
            };

            wrapped(&held, width, self.text.tab_stop(), parts.as_deref())
        };

        match self.measured {
            Some(measured) => measured.kept(piece, &cut),
            None => Arc::from(cut()),
        }
    }

    pub fn after(&self, row: Row) -> Option<Row> {
        if row.end < self.text.line_end(row.line) {
            return Some(self.of(row.end));
        }

        (row.line + 1 < self.text.lines()).then(|| self.of(self.text.line_start(row.line + 1)))
    }

    pub fn before(&self, row: Row) -> Option<Row> {
        if row.start > self.text.line_start(row.line) {
            return Some(self.of(self.text.previous_letter(row.start)));
        }

        (row.line > 0).then(|| self.of(self.text.line_end(row.line - 1)))
    }

    pub fn is_the_first_of_its_line(&self, row: Row) -> bool {
        row.start == self.text.line_start(row.line)
    }

    pub fn end_of(&self, row: Row) -> usize {
        if row.end < self.text.line_end(row.line) {
            self.text.previous_letter(row.end).max(row.start)
        } else {
            row.end
        }
    }

    pub fn column_of(&self, row: Row, at: usize) -> usize {
        let at = at.clamp(row.start, row.end);

        if self.wraps_at.is_none() {
            return self.text.column_of(at);
        }

        let stop = self.text.tab_stop();

        self.text
            .chunks(row.start..at)
            .flat_map(str::chars)
            .fold(0, |column, letter| advanced(column, letter, stop))
    }

    pub fn at_column(&self, row: Row, column: usize) -> usize {
        if self.wraps_at.is_none() {
            let at = self.text.byte_at_column(row.line, column);

            return self.text.floor_to_a_shown_letter(at);
        }

        let held = self.text.slice(row.start..row.end);
        let mut reached = 0;

        for (at, letter) in held.grapheme_indices(true) {
            reached = advanced_over(reached, letter, self.text.tab_stop());

            if reached > column {
                return row.start + at;
            }
        }

        self.end_of(row)
    }
}

fn advanced_over(column: usize, text: &str, stop: TabStop) -> usize {
    text.chars()
        .fold(column, |column, letter| advanced(column, letter, stop))
}

fn reached_after(
    column: usize,
    letter: &str,
    stop: TabStop,
    parts: Option<&[usize]>,
    nth: usize,
) -> usize {
    match parts {
        None => advanced_over(column, letter, stop),
        Some(_) if letter == "\t" => stop.next_after(column / PARTS) * PARTS,
        Some(parts) => column + parts.get(nth).copied().unwrap_or(0),
    }
}

fn wrapped(text: &str, width: usize, stop: TabStop, parts: Option<&[usize]>) -> Vec<usize> {
    let width = width.max(1);

    if parts.is_none() && text.len() <= width && text.is_ascii() && !text.contains('\t') {
        return vec![0];
    }

    let mut starts = vec![0];
    let mut row = 0;
    let (mut after_a_space, mut after_a_space_from) = (0, 0);
    let mut reached = 0;
    let mut nth = 0;

    for (at, letter) in text.grapheme_indices(true) {
        let is_blank = letter.chars().all(char::is_whitespace);
        let mut next = match parts {
            None => advanced_over(reached, letter, stop),
            Some(_) => reached_after(reached, letter, stop, parts, nth),
        };

        if next > width && at > row && !is_blank {
            let from;

            (row, from) = if after_a_space > row {
                (after_a_space, after_a_space_from)
            } else {
                (at, nth)
            };
            reached = 0;

            for (along, letter) in text[row..at].graphemes(true).enumerate() {
                reached = reached_after(reached, letter, stop, parts, from + along);
            }

            next = reached_after(reached, letter, stop, parts, nth);

            if next > width && at > row {
                starts.push(row);
                row = at;
                next = reached_after(0, letter, stop, parts, nth);
            }

            starts.push(row);
        }

        reached = next;
        nth += 1;

        if is_blank {
            (after_a_space, after_a_space_from) = (at + letter.len(), nth);
        }
    }

    starts
}

#[cfg(test)]
mod tests {
    use super::{Advances, PIECE, Piece, Row, Rows, wrapped};
    use crate::{rope::Rope, span::TabStop};

    fn all(rows: &Rows<'_>) -> Vec<Row> {
        std::iter::successors(Some(rows.of(0)), |row| rows.after(*row)).collect()
    }

    fn shown(rows: &Rows<'_>) -> Vec<String> {
        all(rows)
            .iter()
            .map(|row| rows.text.slice(row.start..row.end))
            .collect()
    }

    #[test]
    fn a_line_is_broken_after_a_space_and_a_word_too_long_where_it_must_be() {
        let text = Rope::from("the quick brown fox\n\nextraordinarily\n漢字漢字x");
        let rows = Rows::new(&text, Some(7));

        assert_eq!(
            shown(&rows),
            [
                "the ",
                "quick ",
                "brown ",
                "fox",
                "",
                "extraor",
                "dinaril",
                "y",
                "漢字漢",
                "字x"
            ]
        );

        let eight = |text, columns| wrapped(text, columns, TabStop::Eight, None);

        assert_eq!(eight("ab cdefghij", 7), [0, 3, 10]);
        assert_eq!(eight("a       b", 4), [0, 8]);
        assert_eq!(eight("\t\tx", 4), [0, 2]);
    }

    #[test]
    fn letters_of_their_own_widths_are_broken_where_they_fill_the_row() {
        #[derive(Debug)]
        struct WideM;

        impl Advances for WideM {
            fn advances(&self, piece: Piece<'_>) -> Option<Vec<f32>> {
                Some(
                    piece
                        .text
                        .chars()
                        .map(|letter| if letter == 'm' { 2.5 } else { 0.5 })
                        .collect(),
                )
            }
        }

        let text = Rope::from("mm mm iiii iiii mmmmm\tm");
        let rows = Rows::new(&text, Some(3)).measured_by(&WideM, Some(6.0));

        assert_eq!(
            shown(&rows),
            ["mm ", "mm ", "iiii iiii ", "mm", "mm", "m\t", "m"]
        );
    }

    #[test]
    fn a_row_is_found_again_from_any_of_its_places_and_both_ways() {
        let text = Rope::from("one two three four\r\nfive\n");

        for wraps_at in [None, Some(1), Some(6), Some(80)] {
            let rows = Rows::new(&text, wraps_at);
            let forward = all(&rows);

            let mut back: Vec<Row> =
                std::iter::successors(forward.last().copied(), |row| rows.before(*row)).collect();

            back.reverse();

            assert_eq!(back, forward, "{wraps_at:?}");

            for row in forward {
                for at in row.start..row.end.max(row.start + 1) {
                    assert_eq!(rows.of(at), row, "{wraps_at:?} {at}");
                }
            }
        }
    }

    #[test]
    fn a_column_of_a_row_is_a_place_and_back() {
        let text = Rope::from("\tab漢 cd ef").with_tab_stop(TabStop::Eight);
        let rows = Rows::new(&text, Some(12));
        let first = rows.of(0);

        assert_eq!(rows.at_column(first, 0), 0);
        assert_eq!(rows.at_column(first, 7), 0);
        assert_eq!(rows.at_column(first, 8), 1);
        assert_eq!(rows.at_column(first, 11), 3);
        assert_eq!(rows.column_of(first, 6), 12);
        assert_eq!(rows.at_column(first, 100), rows.end_of(first));
        assert!(rows.end_of(first) < first.end);
    }

    #[test]
    fn a_letter_with_more_marks_than_a_piece_holds_is_one_row_and_what_follows_it_is_seen() {
        let marked = format!("e{}", "\u{301}".repeat(5 * PIECE));

        for before in ["", "ab ", &"word ".repeat(PIECE / 5)] {
            let text = Rope::from(&*format!("{before}{marked}bcd efg\nnext"));
            let rows = Rows::new(&text, Some(4));
            let marked_row = rows.of(before.len());

            assert!(marked_row.end >= before.len() + marked.len());

            let forward = all(&rows);

            let mut back: Vec<Row> =
                std::iter::successors(forward.last().copied(), |row| rows.before(*row)).collect();

            back.reverse();

            assert!(forward.iter().all(|row| row.start < row.end));
            assert!(forward.windows(2).all(|two| {
                two[1].start == two[0].end + usize::from(two[1].line > two[0].line)
            }));
            assert_eq!(shown(&rows).last().unwrap(), "next");
            assert_eq!(back, forward);

            let within = before.len() + marked.len() / 2;

            assert!((rows.of(within).start..rows.of(within).end).contains(&within));
        }
    }

    #[test]
    fn a_long_line_is_cut_between_words_so_that_a_letter_typed_moves_few_rows() {
        let words: String = (0..4000).map(|nth| format!("word{nth} ")).collect();
        let text = Rope::from(&*words);
        let typed = text.replaced(4..4, "x");

        let (before, after) = (Rows::new(&text, Some(80)), Rows::new(&typed, Some(80)));

        let (before, after) = (shown(&before), shown(&after));

        let moved = before.iter().filter(|row| !after.contains(row)).count();

        assert!(before.iter().all(|row| row.ends_with(' ')));
        assert!(moved < before.len() / 3, "{moved} of {}", before.len());
    }

    #[test]
    fn a_line_of_a_million_letters_is_wrapped_only_where_it_is_looked_at() {
        let text = Rope::from(&*"word ".repeat(200_000));
        let rows = Rows::new(&text, Some(80));
        let middle = rows.of(500_000);

        let next = rows.after(middle).unwrap();
        let last = rows.of(text.len());

        assert!(middle.start <= 500_000 && 500_000 < middle.end);
        assert!(middle.end - middle.start <= 80);
        assert_eq!(next.start, middle.end);
        assert_eq!(rows.before(next), Some(middle));
        assert_eq!(last.end, text.len());
        assert_eq!(rows.after(last), None);

        let around_a_cut = rows.of(PIECE - 1);

        assert_eq!(rows.after(around_a_cut).unwrap().start, around_a_cut.end);
    }
}

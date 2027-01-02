use std::{ops::Range, rc::Rc};

use vde_core::Rgb;
use vde_document::{Row, Rows};
use vde_widgets::{Coming, Entrance, Ink, Measure, Rect, Size, Word, mixed, named};

use super::{
    super::{Deed, Pen, tall},
    Coloured, Line, Written, board_of, is_found, struck_through,
};
use crate::{
    editor::{Becoming, Between, Board, EdgeMark, Hung, Noting, Tint, Viewport},
    element::Editor,
};

pub(super) const ROUND_A_FOUND: f32 = 3.0;
pub(super) const SIGN: usize = 2;
const SHARE_OF_A_NUMBER: f32 = 12.0 / 13.0;
const QUIET: f32 = 0.34;

struct Run {
    noting: Noting,
    top: f32,
    bottom: f32,
    begins: bool,
    last: usize,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn tinted(&self, tint: Tint) -> Rgb {
        let colour = match tint {
            Tint::Removed | Tint::Wrong => self.on.wear.danger,
            Tint::Added => self.on.wear.success,
        };

        mixed(self.behind, colour, 0.11)
    }

    fn struck_ground(&self) -> Rgb {
        mixed(self.behind, self.on.wear.danger, 0.16)
    }

    pub(super) fn as_it_changes(&self, colour: Rgb, is_changing: bool) -> (Rgb, Option<Rgb>) {
        let wear = self.on.wear;

        match (is_changing, colour == wear.accent) {
            (false, _) => (colour, None),
            (true, true) => (colour, Some(wear.on_accent)),
            (true, false) => (self.struck_ground(), Some(wear.text)),
        }
    }

    fn colour_of_a_note(&self, noting: Noting) -> Rgb {
        match noting {
            Noting::Changed => self.on.wear.accent_ink,
            Noting::New => self.on.wear.success,
            Noting::Gone => self.on.wear.danger,
        }
    }

    pub(super) fn write_the_numbers(
        &mut self,
        words: Vec<Word>,
        board: &Board,
        share: f32,
        top: f32,
    ) {
        let share_of_a_number = share * SHARE_OF_A_NUMBER;
        let letters = self.on.measure.cells(share);
        let small = self.on.measure.cells(share_of_a_number);
        let spacing = board.row - small.height;

        let baseline = 2.0 * (board.spacing / 2.0).floor() + letters.baseline;
        let of_a_number = 2.0 * (spacing / 2.0).floor() + small.baseline;
        let wide = (board.digits + SIGN) as f32 * small.width;

        let at = (
            (board.area.x + board.gutter - wide).round(),
            top + baseline - of_a_number,
        );

        self.write_in_cells(words, (board.area.width, spacing), share_of_a_number, at);
    }

    pub(super) fn mark_what_is_noted(
        &mut self,
        editor: &Editor<M>,
        board: &Board,
        rows: &Rows<'_>,
        (top, shown, places): (f32, &[Row], &[usize]),
    ) {
        const ASIDE: f32 = 10.0;
        const WIDE: f32 = 2.0;
        const SHORTER: f32 = 2.0;
        const DOT: f32 = 6.0;

        let notes = &editor.margin.notes;

        if notes.is_empty() {
            return;
        }

        let x = board.area.x + board.gutter + self.on.of(ASIDE);
        let (wide, shorter, dot) = (
            self.on.of(WIDE).max(1.0),
            self.on.of(SHORTER),
            self.on.of(DOT),
        );
        let mut runs: Vec<Run> = Vec::new();
        let mut dots = Vec::new();

        for (row, place) in shown.iter().zip(places) {
            let y = top + *place as f32 * board.row;
            let is_first = rows.is_the_first_of_its_line(*row);

            if is_first && notes.is_gone_before(row.line) {
                dots.push(y);
            }

            if row.end == rows.text.len() && notes.is_gone_before(row.line + 1) {
                dots.push(y + board.row);
            }

            let Some(noting) = notes.at(row.line) else {
                continue;
            };

            match runs.last_mut() {
                Some(run) if run.noting == noting && run.bottom == y => {
                    run.bottom += board.row;
                    run.last = row.line;
                }

                _ => runs.push(Run {
                    noting,
                    top: y,
                    bottom: y + board.row,
                    begins: is_first
                        && row
                            .line
                            .checked_sub(1)
                            .is_none_or(|before| notes.at(before) != Some(noting)),
                    last: row.line,
                }),
            }
        }

        for run in runs {
            let above = if run.begins { shorter } else { 0.0 };
            let below = if notes.at(run.last + 1) == Some(run.noting) {
                0.0
            } else {
                shorter
            };

            let mark = Rect::new(
                x,
                run.top + above,
                wide,
                (run.bottom - run.top - above - below).max(1.0),
            );

            self.on
                .fill(mark, self.colour_of_a_note(run.noting), wide / 2.0);
        }

        for y in dots {
            let mark = Rect::new(x + (wide - dot) / 2.0, (y - dot / 2.0).round(), dot, dot);

            self.on
                .fill(mark, self.colour_of_a_note(Noting::Gone), dot / 2.0);
        }
    }

    pub(super) fn write_a_row_that_changes(
        &self,
        editor: &Editor<M>,
        (board, rows, row): (&Board, &Rows<'_>, Row),
        (becoming, found): (&Becoming, Vec<Range<usize>>),
        (coloured, across, (place, y)): (&Coloured, f32, (usize, f32)),
        (written, marks): (&mut Line, &mut Written),
    ) {
        let wear = *self.on.wear;
        let text = rows.text;
        let chosen = editor.shown.selection.range();
        let line_start = text.line_start(row.line);
        let inks = (coloured, row.line, wear.text);
        let (radius, thin) = (self.on.of(ROUND_A_FOUND), self.on.thin());

        let mut reached = row.start;
        let mut column = 0;

        for found in found {
            column = written.write_coloured(
                &text.slice(reached..found.start),
                reached - line_start,
                place,
                column,
                inks,
            );

            let is_the_current = found == chosen;
            let (ground, ink) = if is_the_current {
                (wear.accent, wear.on_accent)
            } else {
                (self.struck_ground(), wear.text)
            };
            let from = column;
            let old = text.slice(found.clone());

            column = written.write(&old, place, column, ink);

            let over = Rect::new(
                board.text.x - across + from as f32 * board.cell,
                y,
                (column - from) as f32 * board.cell,
                board.row,
            );

            marks.lay(over, ground, Some((board, radius)));
            marks.strikes.push((struck_through(over, thin), ink));

            let first = written.words.len();

            column = written.write(&becoming.with, place, column, wear.success);

            for word in &mut written.words[first..] {
                word.is_bold = true;
            }

            reached = found.end;
        }

        written.write_coloured(
            &text.slice(reached..row.end),
            reached - line_start,
            place,
            column,
            inks,
        );
    }

    pub(super) fn write_the_lines_between(
        &mut self,
        between: &Between,
        board: &Board,
        (top, across): (f32, f32),
        (shown, places): (&[Row], &[usize]),
        editor: &Editor<M>,
    ) {
        let wear = *self.on.wear;
        let other = Editor {
            shown: between.shown.clone(),
            colouring: between.colouring.clone(),
            marked: None,
            margin: Rc::default(),
            ..editor.clone()
        };
        let whole_lines = board.clone().in_whole_lines().keeping_in(self.look.rows);
        let view = Viewport {
            across,
            ..Viewport::default()
        };
        let text = &other.shown.text;

        let rows = whole_lines.rows(text);
        let (ground, ink) = (self.tinted(Tint::Added), quiet(wear.text, self.behind));
        let mut written = Line {
            stop: text.tab_stop(),
            ..Line::default()
        };
        let mut signs = Line::default();
        let mut marks = Written::default();
        let mut named_rows = Vec::new();
        let behind = std::mem::replace(&mut self.behind, ground);

        for (place, row) in places.iter().zip(shown) {
            let lines = between.lines_after(row.line);

            if lines.is_empty() || row.end != editor.shown.text.line_end(row.line) {
                continue;
            }

            let in_sight = ((board.area.bottom() - top) / board.row).ceil() as usize;
            let added: Vec<Row> = lines
                .take(in_sight.saturating_sub(place + 1))
                .map(|line| rows.of(text.line_start(line)))
                .collect();
            let coloured = self.coloured(&other, (&whole_lines, &view), &added);

            for (nth, row) in added.into_iter().enumerate() {
                let place = place + 1 + nth;
                let y = top + place as f32 * board.row;
                let whole = Rect::new(board.area.x, y, board.area.width, board.row);

                self.on.fill(whole, ground, 0.0);
                signs.write(sign_of(Tint::Added), place, board.digits + SIGN - 1, ink);

                if nth == 0 {
                    named_rows.push(whole);
                }

                let sets = whole_lines.sets_in_sight(text, row, (row.start, ""), across);

                for set in &sets {
                    let at = (board.text.x - across, y);

                    self.write_a_set_row(&other, &whole_lines, set, (&coloured, at), &mut marks);
                }

                if sets.is_empty() {
                    let seen = whole_lines.shown_of(&view, &rows, row);

                    written.write_coloured(
                        &text.slice(row.start..seen.end),
                        0,
                        place,
                        0,
                        (&coloured, row.line, wear.text),
                    );
                }
            }
        }

        let outer = self.on.clip_within(Rect::new(
            board.area.x + board.gutter,
            board.area.y,
            board.area.width - board.gutter,
            board.area.height,
        ));

        self.write_in_cells(
            written.words,
            (board.area.width, board.spacing),
            editor.share,
            (board.text.x - across, top),
        );
        self.on.shapes.append(&mut marks.lines);
        self.on.clip_to(outer);

        if editor.is_numbered {
            self.write_the_numbers(signs.words, board, editor.share, top);
        }

        for row in named_rows {
            self.name_a_row(&between.named, row, ground);
        }

        self.behind = behind;
    }

    pub(super) fn name_a_row(&mut self, name: &str, row: Rect, ground: Rgb) {
        const CLEAR: f32 = 20.0;
        const AROUND: f32 = 10.0;

        if name.is_empty() {
            return;
        }

        let (clear, around) = (self.on.of(CLEAR), self.on.of(AROUND));
        let wide = self.on.measure.width_in(Size::Small, name).ceil();

        let plate = Rect {
            x: row.right() - clear - wide - around,
            width: wide + 2.0 * around,
            ..row
        };
        let ink = Ink::of(self.on.wear.faint, ground).sized(Size::Small);

        self.on.fill(plate, ground, 0.0);

        let within = Rect {
            x: plate.x + around,
            width: wide,
            ..plate
        };

        self.on.right(within, name, ink);
    }

    pub(super) fn draw_what_hangs_by_a_line(
        &mut self,
        hung: &Hung<M>,
        editor: &Editor<M>,
        (board, view): (&Board, &Viewport),
        who: u64,
    ) {
        const ASIDE: f32 = 16.0;
        const BELOW: f32 = 2.0;
        const CLEAR: f32 = 8.0;
        const ROUND: f32 = 10.0;
        const RISES: f32 = 4.0;

        let rows = board.rows(&editor.shown.text);
        let (top, shown) = board.rows_shown(view, &editor.shown.text);

        let places = board.places_of(&rows, &shown);
        let of_the_line = || {
            shown
                .iter()
                .zip(&places)
                .filter(|(row, _)| row.line == hung.line)
                .map(|(row, place)| (*place, place + board.rows_taken_by(&rows, *row)))
        };
        let (Some((first, _)), Some((_, last))) = (of_the_line().next(), of_the_line().last())
        else {
            return;
        };

        let (below, clear) = (self.on.of(BELOW), self.on.of(CLEAR));
        let y_of = |place: usize| top + place as f32 * board.row;
        let x = (board.area.x + board.gutter + self.on.of(ASIDE)).round();

        let wide = self
            .on
            .of(hung.wide)
            .min(board.area.right() - x - clear)
            .max(1.0);
        let thin = self.on.thin();

        let (of_the_head, of_the_body) = (
            tall(&hung.head, wide, self.on.measure).ceil() + thin,
            tall(&hung.body, wide, self.on.measure).ceil(),
        );

        let high = of_the_head + of_the_body;

        let under = y_of(last) + below;
        let over = y_of(first) - below - high;
        let has_room_below = under + high <= board.area.bottom() + clear;

        let y = if has_room_below || over < board.area.y {
            under
        } else {
            over
        };
        let card = Rect::new(x, y.round(), wide, high);

        let (ground, radius, rises) = (self.on.wear.raised, self.on.of(ROUND), self.on.of(RISES));
        let behind = std::mem::replace(&mut self.behind, ground);
        let who = named((who, "hangs", hung.line));

        self.on.come(Coming::from(Entrance::Of(who), (0.0, -rises)));
        self.on.mainland(card);
        self.on.card(card, ground, radius);
        self.target(named((who, "ground")), card, Deed::Nothing, None);

        let head = Rect {
            height: of_the_head - thin,
            ..card
        };
        let body = Rect {
            y: card.y + of_the_head,
            height: of_the_body,
            ..card
        };
        let square = Rect {
            height: of_the_body - radius,
            ..body
        };
        let (written_on, line) = (self.on.wear.ground, self.on.wear.line);

        self.draw(&hung.head, head, who);
        self.on.fill(body, written_on, radius);
        self.on.fill(square, written_on, 0.0);
        self.behind = written_on;
        self.draw(&hung.body, body, named((who, "body")));
        self.on.fill(
            Rect {
                y: head.bottom(),
                height: thin,
                ..head
            },
            line,
            0.0,
        );
        self.on.border(card, line, radius, thin);
        self.on.entered();
        self.behind = behind;
    }

    pub(super) fn draw_the_bars(&mut self, board: &Board, view: &Viewport, editor: &Editor<M>) {
        let wear = *self.on.wear;
        let measure = self.on.measure;
        let text = &editor.shown.text;
        let colour = mixed(wear.ground, wear.text, 0.22);

        let down = board.bar_down(view, text, measure);
        let across = board.bar_across(view, text, measure);

        for bar in [down, across].into_iter().flatten() {
            let radius = bar.thumb.width.min(bar.thumb.height) / 2.0;

            self.on.fill(bar.thumb, colour, radius);
        }

        let Some(bar) = down else {
            return;
        };
        let has_a_current_find = is_found(editor);
        let other_find = if has_a_current_find {
            mixed(wear.ground, wear.accent_ink, 0.6)
        } else {
            wear.accent_ink
        };

        for mark in editor.margin.edges.iter().flat_map(|marks| marks.iter()) {
            let colour = mark
                .noting
                .map_or(other_find, |noting| self.colour_of_a_note(noting));

            self.mark_the_edge(bar.track, *mark, board.columns.is_some(), colour);
        }

        if has_a_current_find && !editor.margin.edges.is_empty() {
            let at = editor.shown.selection.range().start;
            let here = EdgeMark {
                by_bytes: at as f32 / text.len().max(1) as f32,
                by_lines: text.line_of(at) as f32 / text.lines().max(1) as f32,
                noting: None,
            };

            self.mark_the_edge(bar.track, here, board.columns.is_some(), wear.accent_ink);
        }
    }

    fn mark_the_edge(&mut self, track: Rect, mark: EdgeMark, by_bytes: bool, colour: Rgb) {
        const ASIDE: f32 = 3.0;
        const WIDE: f32 = 6.0;
        const TALL: f32 = 3.0;

        let share = if by_bytes {
            mark.by_bytes
        } else {
            mark.by_lines
        };
        let (wide, tall) = (self.on.of(WIDE), self.on.of(TALL));

        let here = Rect::new(
            track.right() - self.on.of(ASIDE) - wide,
            (track.y + (track.height - tall) * share.clamp(0.0, 1.0)).round(),
            wide,
            tall,
        );

        self.on.fill(here, colour, tall / 2.0);
    }
}

pub(super) fn quiet(text: Rgb, behind: Rgb) -> Rgb {
    mixed(behind, text, QUIET)
}

pub(super) const fn sign_of(tint: Tint) -> &'static str {
    match tint {
        Tint::Removed => "−",
        Tint::Added => "+",
        Tint::Wrong => "",
    }
}

pub(in crate::page) fn tall_with_a_few_rows<M>(
    editor: &Editor<M>,
    most: usize,
    width: f32,
    measure: &Measure,
) -> f32 {
    const BELOW: f32 = 8.0;

    let area = Rect::new(0.0, 0.0, width, f32::MAX);
    let board = board_of(editor, area, measure);
    let rows = board.rows(&editor.shown.text);
    let count = std::iter::successors(Some(rows.of(0)), |row| rows.after(*row))
        .take(most)
        .count();

    board.text.y + count as f32 * board.row + measure.of(BELOW)
}

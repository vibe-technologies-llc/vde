use std::{ops::Range, sync::Arc};

use vde_aloud::{SeenLetter, SeenRow};
use vde_core::Rgb;
use vde_document::{Rope, Row, TabStop, advanced};
use vde_syntax::{Kind, Language, Span, is_in_prose, matching_bracket};
use vde_theme::CodeColours;
use vde_widgets::{Lettered, Measure, POINTS_OF_A_CELL, Rect, SetLine, Shape, Word, mixed, named};

use super::{Deed, Pen, RADIUS};
use crate::{
    editor::{Becoming, Board, SetRow, Viewport},
    element::Editor,
    heard::{Label, told_of_a_row},
};

mod margin;

pub(super) use margin::tall_with_a_few_rows;

#[derive(Default)]
struct Line {
    words: Vec<Word>,
    column: usize,
    stop: TabStop,
}

#[derive(Default)]
struct Coloured {
    first_line: usize,
    spans: Vec<Vec<Span>>,
    colours: Option<CodeColours>,
}

#[derive(Default)]
struct Written {
    fills: Vec<(Rect, Rgb, f32)>,
    lines: Vec<Shape>,
    underlines: Vec<Rect>,
    strikes: Vec<(Rect, Rgb)>,
    caret: Option<(Rect, Rect)>,
}

type Marks = Vec<(Range<usize>, Rgb)>;

struct Marked {
    within: Range<usize>,
    colour: Rgb,
    is_found: bool,
}

impl Coloured {
    fn of_the_line(&self, line: usize) -> &[Span] {
        line.checked_sub(self.first_line)
            .and_then(|at| self.spans.get(at))
            .map_or(&[], Vec::as_slice)
    }

    fn colour_of(&self, kind: Kind, plain: Rgb) -> Rgb {
        let Some(colours) = &self.colours else {
            return plain;
        };

        match kind {
            Kind::Comment => colours.comment,
            Kind::String => colours.string,
            Kind::Escape => colours.escape,
            Kind::Number => colours.number,
            Kind::Keyword => colours.keyword,
            Kind::Type => colours.kind,
            Kind::Constant => colours.constant,
            Kind::Function => colours.function,
            Kind::Attribute => colours.attribute,
            Kind::Key => colours.key,
            Kind::Operator => colours.operator,
            Kind::Heading => colours.heading,
            Kind::Emphasis => colours.emphasis,
            Kind::Link => colours.link,
            Kind::Added => colours.added,
            Kind::Removed => colours.removed,
        }
    }
}

impl Line {
    fn write_coloured(
        &mut self,
        text: &str,
        along: usize,
        row: usize,
        mut column: usize,
        (coloured, line, plain): (&Coloured, usize, Rgb),
    ) -> usize {
        let spans = coloured.of_the_line(line);
        let first = spans.partition_point(|span| span.end <= along);
        let end = along + text.len();
        let mut reached = along;

        for span in spans[first..].iter().take_while(|span| span.start < end) {
            let (from, to) = (span.start.max(reached), span.end.min(end));

            column = self.write(&text[reached - along..from - along], row, column, plain);
            column = self.write(
                &text[from - along..to - along],
                row,
                column,
                coloured.colour_of(span.kind, plain),
            );

            if span.kind == Kind::Heading
                && let Some(word) = self.words.last_mut()
            {
                word.is_bold = true;
            }

            reached = to;
        }

        self.write(&text[reached - along..], row, column, plain)
    }

    fn recolour(&mut self, row: usize, columns: &Range<usize>, colour: Rgb) {
        for word in std::mem::take(&mut self.words) {
            if word.row != row {
                self.words.push(word);
                continue;
            }

            let mut column = word.column;
            let first = self.words.len();

            for letter in word.text.chars() {
                let colour = if columns.contains(&column) {
                    colour
                } else {
                    word.colour
                };

                match self.words[first..].last_mut() {
                    Some(last) if last.colour == colour => last.text.push(letter),

                    _ => self.words.push(Word {
                        row,
                        column,
                        text: letter.to_string(),
                        colour,
                        is_bold: word.is_bold,
                    }),
                }

                column = advanced(column, letter, self.stop);
            }
        }
    }

    fn write(&mut self, text: &str, row: usize, mut column: usize, colour: Rgb) -> usize {
        let mut word = String::new();

        self.column = column;

        for letter in text.chars() {
            if letter == '\t' {
                self.end_a_word(&mut word, row, colour);
                column = advanced(column, letter, self.stop);
                self.column = column;
                continue;
            }

            match letter {
                '\r' | '\n' => {}
                letter if letter.is_control() => word.push('·'),
                letter => word.push(letter),
            }

            column = advanced(column, letter, self.stop);
        }

        self.end_a_word(&mut word, row, colour);
        column
    }

    fn end_a_word(&mut self, word: &mut String, row: usize, colour: Rgb) {
        if !word.is_empty() {
            self.words.push(Word {
                row,
                column: self.column,
                text: std::mem::take(word),
                colour,
                is_bold: false,
            });
        }
    }
}

impl Written {
    fn lay(&mut self, rect: Rect, colour: Rgb, as_found: Option<(&Board, f32)>) {
        let Some((board, radius)) = as_found else {
            self.fills.push((rect, colour, 0.0));
            return;
        };
        let above = (board.spacing / 2.0).floor();

        let rect = Rect {
            y: rect.y + above,
            height: rect.height - board.spacing,
            ..rect
        };

        self.fills.push((rect, colour, radius));
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_editor(&mut self, editor: &Editor<M>, rect: Rect) {
        let who = named(("editor", &editor.key));
        let is_focused = self.look.focused == Some(who);
        let becoming = editor
            .margin
            .becomes
            .as_ref()
            .zip(editor.marked.as_ref())
            .filter(|_| !is_focused && self.hearing.is_none())
            .map(|(with, needle)| {
                Arc::new(Becoming::of(
                    needle.clone(),
                    with.clone(),
                    editor.shown.text.tab_stop(),
                ))
            });
        let board = board_of(editor, rect, self.on.measure).showing_what_it_becomes(becoming);
        let view = self
            .look
            .editors
            .get(&editor.key)
            .copied()
            .unwrap_or_default();

        let board = board.pushed_down(view.pushed).keeping_in(self.look.rows);

        let behind = self.behind;

        if editor.tall.is_some() {
            self.draw_a_box(rect, is_focused);
        }

        let outer = self.on.clip_within(rect);
        let island = self.on.island_within(rect);

        let mut seen = self.hearing.is_some().then(Vec::new);

        self.draw_the_text(editor, &board, &view, is_focused, seen.as_mut());
        self.draw_the_bars(&board, &view, editor);
        self.on.island_to(island);
        self.on.clip_to(outer);
        self.behind = behind;

        self.call(who, || {
            let selection = editor.shown.selection;
            let mut seen = seen.unwrap_or_default();

            for row in &mut seen {
                lies_from(row, rect);
            }

            Label::default().written_in(
                &editor.shown.text,
                (selection.anchor, selection.head),
                board.columns,
                seen,
            )
        });
        self.target(
            who,
            rect,
            Deed::Edit {
                key: editor.key.clone(),
                board: board.clone(),
            },
            editor.menu.clone(),
        );

        if let Some(hung) = &editor.margin.hung {
            self.draw_what_hangs_by_a_line(hung, editor, (&board, &view), who);
        }
    }

    fn draw_a_box(&mut self, rect: Rect, is_focused: bool) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);

        self.on.fill(rect, wear.raised, radius);

        if is_focused {
            let thin = self.on.thin();

            self.on.border(rect, wear.accent_ink, radius, thin);
        }

        self.behind = wear.raised;
    }

    fn draw_the_text(
        &mut self,
        editor: &Editor<M>,
        board: &Board,
        view: &Viewport,
        is_focused: bool,
        mut seen: Option<&mut Vec<SeenRow>>,
    ) {
        let wear = *self.on.wear;
        let snapshot = &editor.shown;
        let text = &snapshot.text;
        let rows = board.rows(text);
        let selection = snapshot.selection;
        let chosen = selection.range();

        let is_found = is_found(editor);
        let head_line = text.line_of(selection.head);
        let head_row = rows.of(selection.head);
        let composing = if is_focused { self.on.composing } else { "" };

        let (top, shown) = board.rows_shown(view, text);
        let top = top.round();
        let across = view.across.round();
        let first_column = (across / board.cell) as usize;

        let origin = board.text.x - across + first_column as f32 * board.cell;
        let stop = text.tab_stop();
        let coloured = self.coloured(editor, (board, view), &shown);
        let line = || Line {
            stop,
            ..Line::default()
        };
        let (mut written, mut changing, mut numbers) = (line(), line(), Line::default());
        let mut marks = Written::default();
        let mut lit_words = Vec::new();

        let places = board.places_of(&rows, &shown);
        let is_a_page = editor.tall.is_none() && editor.margin.shows_at_most.is_none();
        let mut named_rows = Vec::new();
        let becomes_another = board.becoming.is_some();
        let found_radius = self.on.of(margin::ROUND_A_FOUND);

        for (place, row) in places.iter().copied().zip(shown.iter().copied()) {
            let y = top + place as f32 * board.row;
            let is_of_the_head = row.line == head_line;
            let is_lit = is_of_the_head && is_a_page;
            let tint = editor.margin.tint_of(row.line);

            if is_lit || tint.is_some() {
                let mut ground = tint.map_or(self.behind, |(tint, _)| self.tinted(tint));

                if is_lit {
                    ground = mixed(ground, wear.text, 0.04);
                }

                let whole = Rect::new(board.area.x, y, board.area.width, board.row);

                self.on.fill(whole, ground, 0.0);

                if tint.is_some_and(|(_, is_first)| is_first) && rows.is_the_first_of_its_line(row)
                {
                    named_rows.push((whole, ground));
                }
            }

            if editor.is_numbered && rows.is_the_first_of_its_line(row) {
                let number = (row.line + 1).to_string();
                let ends = board.digits + margin::SIGN;

                let aside = number.len() + if tint.is_some() { margin::SIGN } else { 0 };
                let ink = if is_lit && tint.is_none() {
                    wear.text
                } else {
                    margin::quiet(wear.text, self.behind)
                };

                numbers.write(&number, place, ends.saturating_sub(aside), ink);

                if let Some((tint, _)) = tint {
                    numbers.write(margin::sign_of(tint), place, ends - 1, ink);
                }
            }

            let has_the_caret = row.start == head_row.start && row.line == head_row.line;
            let typed = if has_the_caret { composing } else { "" };

            let sets = board.sets_in_sight(text, row, (selection.head, typed), across);

            if let (Some(first), Some(last)) = (sets.first(), sets.last()) {
                let at = (board.text.x - across, y);
                let lean = view.leans_ahead == Some(selection.head);
                let shown = first.row.start..last.row.end;

                for set in &sets {
                    self.write_a_set_row(editor, board, set, (&coloured, at), &mut marks);
                }

                if let Some(seen) = &mut seen {
                    let letters = sets
                        .iter()
                        .flat_map(SetRow::letters)
                        .map(|(range, left, right)| SeenLetter {
                            start: range.start,
                            end: range.end,
                            left: at.0 + left,
                            right: at.0 + right,
                        })
                        .collect();

                    seen.push(seen_row(text, row, shown, (y, board), letters));
                }

                let holds_the_caret = |set: &&SetRow| {
                    set.row.start <= selection.head
                        && (selection.head < set.row.end || set.row.end == row.end)
                };

                if has_the_caret
                    && is_focused
                    && let Some(set) = sets.iter().find(holds_the_caret)
                {
                    self.mark_the_caret_of_a_set_row(board, set, at, lean, &mut marks, editor);
                }

                continue;
            }

            if let Some(becomes) = board.what_it_becomes_in(&rows, row) {
                let at = (place, y);

                self.write_a_row_that_changes(
                    editor,
                    (board, &rows, row),
                    becomes,
                    (&coloured, across, at),
                    (&mut changing, &mut marks),
                );
                continue;
            }

            let shown = board.shown_of(view, &rows, row);
            let base = rows.column_of(row, shown.start);
            let held = text.slice(shown.clone());

            if let Some(seen) = &mut seen {
                let left_of = |column: usize| board.text.x - across + column as f32 * board.cell;
                let starts =
                    std::iter::successors(Some(shown.start), |at| Some(text.next_letter(*at)))
                        .take_while(|at| *at < shown.end);

                let letters = starts
                    .scan(base, |column, start| {
                        let end = text.next_letter(start).min(shown.end);
                        let begins = *column;

                        *column = held[start - shown.start..end - shown.start]
                            .chars()
                            .fold(begins, |column, letter| advanced(column, letter, stop));

                        Some(SeenLetter {
                            start,
                            end,
                            left: left_of(begins),
                            right: left_of(*column),
                        })
                    })
                    .collect();

                seen.push(seen_row(text, row, shown.clone(), (y, board), letters));
            }

            let column_of = |place: usize| {
                held[..place - shown.start]
                    .chars()
                    .fold(base, |column, letter| advanced(column, letter, stop))
            };
            let mut struck = Vec::new();
            let mut lay = |from: usize, to: usize, colour: Rgb, is_found: bool| {
                if to > from {
                    let fill = Rect::new(
                        board.text.x - across + from as f32 * board.cell,
                        y,
                        (to - from) as f32 * board.cell,
                        board.row,
                    );

                    marks.lay(fill, colour, is_found.then_some((board, found_radius)));
                }
            };

            for marked in self.marked_in(editor, row, &shown) {
                let Marked {
                    within,
                    colour,
                    is_found,
                } = marked;
                let (from, to) = (column_of(within.start), column_of(within.end));

                let (colour, ink) = self.as_it_changes(colour, is_found && becomes_another);

                lay(from, to, colour, is_found);

                if let Some(ink) = ink {
                    struck.push((from..to, ink));
                }
            }

            if let Some(colour) = self.marked_break(editor, row, &shown) {
                let end = column_of(row.end);

                lay(end, end + 1, colour, false);
            }

            for (columns, ink) in struck {
                let over = Rect::new(
                    board.text.x - across + columns.start as f32 * board.cell,
                    y,
                    columns.len() as f32 * board.cell,
                    board.row,
                );

                marks
                    .strikes
                    .push((struck_through(over, self.on.thin()), ink));
            }

            let lit = chosen.start.max(shown.start)..chosen.end.min(shown.end);

            if is_found && !lit.is_empty() {
                let column_of = |at| rows.column_of(row, at).saturating_sub(first_column);

                lit_words.push((place, column_of(lit.start)..column_of(lit.end)));
            }

            let cut = if has_the_caret {
                selection.head.clamp(shown.start, shown.end)
            } else {
                shown.end
            };
            let column_on_screen = |column: usize| column.saturating_sub(first_column);
            let before = text.slice(shown.start..cut);
            let after = text.slice(cut..shown.end);
            let line_start = text.line_start(row.line);
            let inks = (&coloured, row.line, wear.text);
            let reached = |column, held: &str| {
                held.chars()
                    .fold(column, |column, letter| advanced(column, letter, stop))
            };

            written.write_coloured(
                &before,
                shown.start - line_start,
                place,
                column_on_screen(base),
                inks,
            );

            let caret_column = reached(base, &before);
            let mut next = caret_column;

            if has_the_caret {
                let x = board.text.x + caret_column as f32 * board.cell - across;

                if !composing.is_empty() {
                    next = reached(next, composing);
                    marks.underlines.push(Rect::new(
                        x,
                        y + board.row - self.on.thin() - 1.0,
                        (next - caret_column) as f32 * board.cell,
                        self.on.thin(),
                    ));
                    written.write(composing, place, column_on_screen(caret_column), wear.text);
                }

                if is_focused {
                    let end = board.text.x + next as f32 * board.cell - across;

                    marks.caret = Some(self.caret_at((end, x), y, board));
                }
            }

            written.write_coloured(
                &after,
                cut - line_start,
                place,
                column_on_screen(next),
                inks,
            );
        }

        for (place, columns) in lit_words {
            written.recolour(place, &columns, wear.on_accent);
        }

        let text_area = Rect::new(
            board.area.x + board.gutter,
            board.area.y,
            board.area.width - board.gutter,
            board.area.height,
        );
        let outer = self.on.clip_within(text_area);

        let laid = (board.area.width, board.spacing);

        for (rect, colour, radius) in marks.fills {
            self.on.fill(rect, colour, radius);
        }

        if is_focused && chosen.is_empty() {
            self.mark_the_brackets(editor, (board, view, &coloured), (top, &shown, &places));
        }

        self.write_in_cells(written.words, laid, editor.share, (origin, top));
        self.write_in_cells(
            changing.words,
            laid,
            editor.share,
            (board.text.x - across, top),
        );
        self.on.shapes.append(&mut marks.lines);

        for (strike, colour) in marks.strikes {
            self.on.fill(strike, colour, 0.0);
        }

        for underline in marks.underlines {
            self.on.fill(underline, wear.accent_ink, 0.0);
        }

        if let Some((caret, typed_at)) = marks.caret {
            self.on.typed_at = Some(typed_at);
            self.on.fill(caret, wear.accent_ink, 0.0);
        }

        if let Some(at) = view.landing.and_then(|at| board.caret_of(view, text, at)) {
            let wide = self.on.of(2.0).max(1.0);

            self.on.fill(
                Rect::new(at.x.round(), at.y.round() + 1.0, wide, board.row - 2.0),
                wear.text,
                0.0,
            );
        }

        self.on.clip_to(outer);

        if let Some(between) = &board.between {
            self.write_the_lines_between(between, board, (top, across), (&shown, &places), editor);
        }

        self.mark_what_is_noted(editor, board, &rows, (top, &shown, &places));

        for (row, ground) in named_rows {
            self.name_a_row(&editor.margin.tints_named, row, ground);
        }

        if editor.is_numbered {
            self.write_the_numbers(numbers.words, board, editor.share, top);
        }
    }

    fn coloured(
        &self,
        editor: &Editor<M>,
        (board, view): (&Board, &Viewport),
        shown: &[Row],
    ) -> Coloured {
        let (Some(colouring), Some(first), Some(last)) =
            (&editor.colouring, shown.first(), shown.last())
        else {
            return Coloured::default();
        };

        let text = &editor.shown.text;

        let seen = |line: usize| {
            let start = text.line_start(line);
            let seen = shown
                .iter()
                .filter(|row| row.line == line)
                .map(|row| looked_at(board, view, text, *row))
                .reduce(|first, next| first.start..next.end);

            seen.map_or(0..0, |seen| seen.start - start..seen.end - start)
        };

        Coloured {
            first_line: first.line,
            spans: colouring.lines(text, first.line..last.line + 1, &seen),
            colours: Some(CodeColours::of(self.on.wear)),
        }
    }

    fn mark_the_brackets(
        &mut self,
        editor: &Editor<M>,
        (board, view, coloured): (&Board, &Viewport, &Coloured),
        (top, shown, places): (f32, &[Row], &[usize]),
    ) {
        let text = &editor.shown.text;
        let rows = board.rows(text);

        let looked_at: Vec<Range<usize>> = shown
            .iter()
            .map(|row| looked_at(board, view, text, *row))
            .collect();
        let found = matching_bracket(text, editor.shown.selection.head, &looked_at, |at| {
            let line = text.line_of(at);

            is_in_prose(coloured.of_the_line(line), at - text.line_start(line))
        });
        let Some((one, other)) = found else {
            return;
        };
        let wear = *self.on.wear;
        let (thin, radius) = (self.on.thin(), self.on.of(3.0));
        let lit = mixed(self.behind, wear.accent, 0.2);

        for at in [one, other] {
            let Some(place) = shown
                .iter()
                .position(|row| (row.start..row.end).contains(&at))
            else {
                continue;
            };
            let row = shown[place];
            let origin = board.text.x - view.across.round();
            let mut span = None;

            match board.set(text, row, (at, "")) {
                Some(set) => set.runs(at..text.next_letter(at), |left, right| {
                    span = Some((origin + left, right - left));
                }),

                None => {
                    let column = rows.column_of(row, at);

                    span = Some((origin + column as f32 * board.cell, board.cell));
                }
            }

            let Some((x, width)) = span else {
                continue;
            };

            let rect = Rect::new(
                x.round(),
                top + places[place] as f32 * board.row,
                width.round(),
                board.row,
            );

            self.on.fill(rect, lit, radius);
            self.on.border(rect, wear.accent_ink, radius, thin);
        }
    }

    fn caret_at(&self, (at, typed_at): (f32, f32), y: f32, board: &Board) -> (Rect, Rect) {
        let wide = self.on.of(2.0).max(1.0);
        let caret = |x: f32| Rect::new(x.round(), y + 1.0, wide, board.row - 2.0);

        (caret(at), caret(typed_at))
    }

    fn marked_in(&self, editor: &Editor<M>, row: Row, shown: &Range<usize>) -> Vec<Marked> {
        let wear = self.on.wear;
        let text = &editor.shown.text;
        let chosen = editor.shown.selection.range();
        let mut marks = Vec::new();

        if let Some(needle) = &editor.marked {
            const BYTES_OF_A_LETTER: usize = 4;

            let reach = needle.sought().len() * BYTES_OF_A_LETTER;
            let line = text.line_start(row.line)..text.line_end(row.line);

            let start = text.floor_to_a_letter(shown.start.saturating_sub(reach).max(line.start));
            let end = text.floor_to_a_letter((shown.end + reach).min(line.end));

            let around = text.slice(start..end);
            let colour = mixed(self.behind, wear.accent, 0.26);

            for found in needle.matches_in(&around) {
                let is_chosen =
                    start + found.start == chosen.start && start + found.end == chosen.end;
                let from = (start + found.start).max(shown.start);
                let to = (start + found.end).min(shown.end);

                if from < to && !is_chosen {
                    marks.push(Marked {
                        within: from..to,
                        colour,
                        is_found: true,
                    });
                }
            }
        }

        let from = chosen.start.clamp(shown.start, shown.end);
        let to = chosen.end.clamp(shown.start, shown.end);

        if from < to {
            marks.push(Marked {
                within: from..to,
                colour: self.selected_colour(editor),
                is_found: is_found(editor),
            });
        }

        marks
    }

    fn marked_break(&self, editor: &Editor<M>, row: Row, shown: &Range<usize>) -> Option<Rgb> {
        let chosen = editor.shown.selection.range();

        let breaks_after = chosen.start <= row.end
            && chosen.end > row.end
            && shown.end == row.end
            && row.end == editor.shown.text.line_end(row.line);

        breaks_after.then(|| self.selected_colour(editor))
    }

    fn selected_colour(&self, editor: &Editor<M>) -> Rgb {
        let wear = self.on.wear;

        if is_found(editor) {
            wear.accent
        } else {
            mixed(self.behind, wear.accent, 0.3)
        }
    }

    fn write_a_set_row(
        &mut self,
        editor: &Editor<M>,
        board: &Board,
        set: &SetRow,
        (coloured, (x, y)): (&Coloured, (f32, f32)),
        marks: &mut Written,
    ) {
        let wear = *self.on.wear;
        let row = set.row;
        let text = &editor.shown.text;
        let shown = row.start..row.end;

        let radius = self.on.of(margin::ROUND_A_FOUND);
        let is_changing = board.becoming.is_some();
        let thin = self.on.thin();
        let over = |left: f32, right: f32| Rect::new(x + left, y, right - left, board.row);

        for marked in self.marked_in(editor, row, &shown) {
            let Marked {
                within,
                colour,
                is_found,
            } = marked;

            let (colour, ink) = self.as_it_changes(colour, is_found && is_changing);

            set.runs(within, |left, right| {
                let rect = over(left, right);

                marks.lay(rect, colour, is_found.then_some((board, radius)));

                if let Some(ink) = ink {
                    marks.strikes.push((struck_through(rect, thin), ink));
                }
            });
        }

        if let Some(colour) = self.marked_break(editor, row, &shown) {
            let end = if set.columns.is_leftward {
                set.left() - board.cell
            } else {
                set.right()
            };

            marks.lay(over(end, end + board.cell), colour, None);
        }

        let line_start = text.line_start(row.line);
        let head = editor.shown.selection.head;
        let spans = coloured.of_the_line(row.line);
        let mut inks = Vec::new();

        for span in spans {
            let start = (line_start + span.start).max(row.start);
            let end = (line_start + span.end).min(row.end);

            let cut = head.clamp(start, end.max(start));

            for part in [start..cut, cut..end] {
                if !part.is_empty() {
                    let colour = coloured.colour_of(span.kind, wear.text);

                    inks.push((set.shown_at(part.start)..set.shown_to(part.end), colour));
                }
            }
        }

        let chosen = editor.shown.selection.range();
        let lit = chosen.start.max(row.start)..chosen.end.min(row.end);

        if is_found(editor) && !lit.is_empty() {
            let lit = set.shown_at(lit.start)..set.shown_to(lit.end);

            inks = overlaid(inks, lit, wear.on_accent);
        }

        set.runs_shown(set.composed.clone(), |left, right| {
            let below = Rect::new(x + left, y + board.row - thin - 1.0, right - left, thin);

            marks.underlines.push(below);
        });

        marks.lines.push(Shape::Line {
            rect: Rect::new(
                x + set.offset,
                y + (board.spacing / 2.0).floor(),
                set.right() - set.offset,
                board.row,
            ),
            line: SetLine {
                text: Arc::clone(&set.text),
                font: board.font(),
                columns: set.columns,
                colour: wear.text,
                inks,
                is_bold: set.is_bold,
            },
            behind: self.behind,
            opacity: 1.0,
        });
    }

    fn mark_the_caret_of_a_set_row(
        &self,
        board: &Board,
        set: &SetRow,
        (x, y): (f32, f32),
        leans_ahead: bool,
        marks: &mut Written,
        editor: &Editor<M>,
    ) {
        let at = x + set.x_of(editor.shown.selection.head, leans_ahead);
        let typed_at = if set.composed.is_empty() {
            at
        } else {
            x + set.x_where_it_is_composed()
        };

        marks.caret = Some(self.caret_at((at, typed_at), y, board));
    }

    fn write_in_cells(
        &mut self,
        words: Vec<Word>,
        (width, spacing): (f32, f32),
        share: f32,
        (x, y): (f32, f32),
    ) {
        const PLAIN: u16 = 400;
        const BOLD: u16 = 700;

        if words.is_empty() {
            return;
        }

        self.on.shapes.push(Shape::Specimen {
            rect: Rect::new(x, y + (spacing / 2.0).floor(), width, 0.0),
            words,
            lettered: Lettered {
                family: Arc::from(""),
                points: POINTS_OF_A_CELL * share,
                weight: PLAIN,
                bold_weight: BOLD,
                bold: None,
                features: Arc::default(),
                letter_spacing: 0.0,
                line_spacing: spacing,
                joins: false,
            },
            behind: self.behind,
            opacity: 1.0,
        });
    }
}

fn board_of<M>(editor: &Editor<M>, rect: Rect, measure: &Measure) -> Board {
    let is_code = editor.colouring.as_ref().is_some_and(|colouring| {
        !matches!(colouring.language(), Language::Plain | Language::Markdown)
    });
    let board = Board::laid_out(
        rect,
        measure,
        editor.share,
        editor.wraps,
        editor.is_numbered,
        editor.shown.text.lines(),
    )
    .of_code(is_code)
    .with_headings_of(editor.colouring.as_ref())
    .with_room_for_notes(editor.margin.has_room_for_notes, measure)
    .with_lines_between(editor.margin.between.clone());

    if editor.is_written_as_the_interface {
        board.in_the_letters_of_the_interface(measure)
    } else {
        board
    }
}

fn struck_through(rect: Rect, thin: f32) -> Rect {
    Rect {
        y: (rect.y + rect.height * 0.5).round(),
        height: thin,
        ..rect
    }
}

fn looked_at(board: &Board, view: &Viewport, text: &Rope, row: Row) -> Range<usize> {
    const LOOKED_BESIDE: usize = 4096;

    if board.columns.is_some() {
        return row.start..row.end;
    }

    let seen = board.shown_of(view, &board.rows(text), row);
    let start = seen.start.saturating_sub(LOOKED_BESIDE).max(row.start);
    let end = (seen.end + LOOKED_BESIDE).min(row.end);

    text.floor_to_a_letter(start)..text.floor_to_a_letter(end)
}

fn seen_row(
    text: &Rope,
    row: Row,
    shown: Range<usize>,
    (top, board): (f32, &Board),
    mut letters: Vec<SeenLetter>,
) -> SeenRow {
    let range = told_of_a_row(text, row, shown.start);

    if shown.end == row.end && range.end >= row.end {
        let after = letters
            .iter()
            .map(|letter| letter.right)
            .reduce(f32::max)
            .unwrap_or(board.text.x);

        letters.push(SeenLetter {
            start: row.end,
            end: range.end,
            left: after,
            right: after,
        });
    }

    SeenRow {
        range,
        top,
        height: board.row,
        letters,
    }
}

fn lies_from(row: &mut SeenRow, rect: Rect) {
    row.top -= rect.y;

    for letter in &mut row.letters {
        letter.left -= rect.x;
        letter.right -= rect.x;
    }
}

fn is_found<M>(editor: &Editor<M>) -> bool {
    editor
        .marked
        .as_ref()
        .is_some_and(|needle| needle.is_at(&editor.shown.text, editor.shown.selection.range()))
}

fn overlaid(inks: Marks, over: Range<usize>, colour: Rgb) -> Marks {
    let mut laid: Marks = inks
        .into_iter()
        .flat_map(|(part, ink)| {
            [
                (part.start..part.end.min(over.start), ink),
                (part.start.max(over.end)..part.end, ink),
            ]
        })
        .filter(|(part, _)| !part.is_empty())
        .chain([(over.clone(), colour)])
        .collect();

    laid.sort_unstable_by_key(|(part, _)| part.start);
    laid
}

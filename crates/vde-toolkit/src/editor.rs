use std::{collections::HashMap, ops::Range, sync::Arc};

use vde_document::{Rope, Row, Rows};
use vde_syntax::{Colouring, Language};
use vde_widgets::{Measure, Rect, Ruler};

use self::kept::{Kept, Setting};
pub use self::{
    kept::KeptRows,
    margin::{Becoming, Between, EdgeMark, Hung, Margin, Moved, Noted, Notes, Noting, Tint},
    set::SetRow,
};

mod kept;
mod long;
mod margin;
mod set;

const ASIDE: f32 = 14.0;
const ASIDE_WITH_NOTES: f32 = 22.0;
const BEFORE_THE_NUMBERS: f32 = 20.0;
const ABOVE: f32 = 6.0;
const BAR: f32 = 12.0;
const LEAST_THUMB: f32 = 24.0;

pub type Viewports = HashMap<String, Viewport>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viewport {
    pub top: usize,
    pub below: f32,
    pub across: f32,
    pub goal: Option<f32>,
    pub leans_ahead: Option<usize>,
    pub followed: Option<u64>,
    pub pushed: f32,
    pub kept_from: Option<Rect>,
    pub landing: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Board {
    pub area: Rect,
    pub gutter: f32,
    pub text: Rect,
    pub cell: f32,
    pub row: f32,
    pub spacing: f32,
    pub columns: Option<usize>,
    pub digits: usize,
    pub covered: Option<Rect>,
    pub share: f32,
    pub is_code: bool,
    pub is_of_the_interface: bool,
    pub ruler: Option<Arc<dyn Ruler>>,
    pub between: Option<Arc<Between>>,
    pub becoming: Option<Arc<Becoming>>,
    headings: Option<Colouring>,
    kept: Arc<Kept>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub track: Rect,
    pub thumb: Rect,
}

impl Board {
    pub fn laid_out(
        area: Rect,
        measure: &Measure,
        share: f32,
        wraps: bool,
        is_numbered: bool,
        lines: usize,
    ) -> Self {
        const LEAST_DIGITS: usize = 3;

        let letters = measure.cells(share);
        let cell = letters.width.max(1.0);
        let spacing = measure.of(2.0);
        let digits = (lines.max(1).ilog10() as usize + 1).max(LEAST_DIGITS);

        let gutter = if is_numbered {
            (digits + 2) as f32 * cell
        } else {
            0.0
        };

        let (aside, above) = (measure.of(ASIDE), measure.of(ABOVE));

        let text = Rect::new(
            area.x + gutter + aside,
            area.y + above,
            (area.width - gutter - aside - measure.of(BAR)).max(cell),
            (area.height - above).max(1.0),
        );

        Self {
            area,
            gutter,
            text,
            cell,
            row: (letters.height + spacing).max(1.0),
            spacing,
            columns: wraps.then(|| (text.width / cell).floor().max(1.0) as usize),
            digits,
            covered: None,
            share,
            is_code: false,
            is_of_the_interface: false,
            ruler: measure.ruler.clone(),
            between: None,
            becoming: None,
            headings: None,
            kept: Arc::default(),
        }
    }

    #[must_use]
    pub fn with_room_for_notes(self, has_room: bool, measure: &Measure) -> Self {
        if !has_room {
            return self;
        }

        let gutter = if self.gutter > 0.0 {
            (self.digits as f32 * self.cell).round() + measure.of(BEFORE_THE_NUMBERS)
        } else {
            0.0
        };
        let x = self.area.x + gutter + measure.of(ASIDE_WITH_NOTES);
        let wide = (self.area.right() - measure.of(BAR) - x).max(self.cell);

        Self {
            gutter,
            text: Rect {
                x,
                width: wide,
                ..self.text
            },
            columns: self
                .columns
                .map(|_| (wide / self.cell).floor().max(1.0) as usize),
            ..self
        }
    }

    #[must_use]
    pub fn with_lines_between(self, between: Option<Arc<Between>>) -> Self {
        Self {
            between: between.filter(|between| !between.after.is_empty()),
            ..self
        }
    }

    #[must_use]
    pub fn in_whole_lines(self) -> Self {
        Self {
            columns: None,
            between: None,
            becoming: None,
            ..self
        }
    }

    #[must_use]
    pub fn showing_what_it_becomes(self, becoming: Option<Arc<Becoming>>) -> Self {
        Self { becoming, ..self }
    }

    pub fn what_it_becomes_in(
        &self,
        rows: &Rows<'_>,
        row: Row,
    ) -> Option<(&Becoming, Vec<Range<usize>>)> {
        let becoming = self.becoming.as_deref()?;
        let found = becoming.in_the_row(rows.text, row);

        let wide = rows.column_of(row, row.end) + found.len() * becoming.wide;
        let has_room = self.columns.is_none_or(|columns| wide <= columns);

        (has_room && !found.is_empty()).then_some((becoming, found))
    }

    pub fn noted_at(
        &self,
        view: &Viewport,
        text: &Rope,
        notes: &Notes,
        (x, y): (f32, f32),
    ) -> Option<usize> {
        let from = self.area.x + self.gutter;
        let is_beside_the_text = x >= from && x < self.text.x;

        if notes.is_empty() || !is_beside_the_text {
            return None;
        }

        let (row, top) = self.row_at(view, text, y);

        if notes.at(row.line).is_some() {
            return Some(row.line);
        }

        let is_in_the_lower_half = y - top > self.row / 2.0;
        let nearest = row.line + usize::from(is_in_the_lower_half);

        [nearest, row.line, row.line + 1]
            .into_iter()
            .find(|line| notes.is_gone_before(*line))
    }

    pub fn rows_taken_by(&self, rows: &Rows<'_>, row: Row) -> usize {
        1 + self
            .between
            .as_ref()
            .map_or(0, |between| between.rows_after(rows, row))
    }

    fn tall_of(&self, rows: &Rows<'_>, row: Row) -> f32 {
        self.rows_taken_by(rows, row) as f32 * self.row
    }

    pub fn places_of(&self, rows: &Rows<'_>, shown: &[Row]) -> Vec<usize> {
        shown
            .iter()
            .scan(0, |place, row| {
                let here = *place;

                *place += self.rows_taken_by(rows, *row);
                Some(here)
            })
            .collect()
    }

    #[must_use]
    pub fn of_code(self, is_code: bool) -> Self {
        Self { is_code, ..self }
    }

    #[must_use]
    pub fn in_the_letters_of_the_interface(self, measure: &Measure) -> Self {
        if self.ruler.is_none() {
            return self;
        }

        let cell = measure.plain.width.max(1.0);

        Self {
            cell,
            row: (measure.plain.height + self.spacing).max(1.0),
            columns: self
                .columns
                .map(|_| (self.text.width / cell).floor().max(1.0) as usize),
            is_of_the_interface: true,
            ..self
        }
    }

    #[must_use]
    pub fn with_headings_of(self, colouring: Option<&Colouring>) -> Self {
        Self {
            headings: colouring
                .filter(|colouring| colouring.language() == Language::Markdown)
                .cloned(),
            ..self
        }
    }

    #[must_use]
    pub fn keeping_in(self, rows: &KeptRows) -> Self {
        let Some(ruler) = self.ruler.clone() else {
            return self;
        };
        let setting = Setting {
            ruler,
            font: self.font(),
            cell: self.cell,
            wraps_at: self.wraps_at(),
        };

        Self {
            kept: rows.of(setting),
            ..self
        }
    }

    fn wraps_at(&self) -> Option<f32> {
        self.columns.map(|columns| {
            if self.is_of_the_interface {
                self.text.width / self.cell
            } else {
                columns as f32
            }
        })
    }

    #[must_use]
    pub fn pushed_down(self, by: f32) -> Self {
        Self {
            text: Rect {
                y: self.text.y + by,
                height: (self.text.height - by).max(1.0),
                ..self.text
            },
            ..self
        }
    }

    pub fn rows<'a>(&'a self, text: &'a Rope) -> Rows<'a> {
        let rows = Rows::new(text, self.columns);

        if self.ruler.is_none() {
            return rows;
        }

        rows.measured_by(self, self.wraps_at())
    }

    pub fn x_of(&self, rows: &Rows<'_>, row: Row, at: usize, leans_ahead: bool) -> f32 {
        match self.set(rows.text, row, (at, "")) {
            Some(set) => set.x_of(at, leans_ahead),

            None => {
                let inserted = self
                    .what_it_becomes_in(rows, row)
                    .map_or(0, |(becoming, found)| becoming.inserted_before(&found, at));

                (rows.column_of(row, at) + inserted) as f32 * self.cell
            }
        }
    }

    pub fn place_in(&self, rows: &Rows<'_>, row: Row, x: f32) -> (usize, bool) {
        let set = self
            .piece_under(rows.text, row, x)
            .or_else(|| self.set(rows.text, row, (row.start, "")));
        let Some(set) = set else {
            let column = (x / self.cell).round().max(0.0) as usize;
            let column = self
                .what_it_becomes_in(rows, row)
                .map_or(column, |(becoming, found)| {
                    becoming.without_what_is_inserted(&found, column, |at| rows.column_of(row, at))
                });

            return (rows.at_column(row, column), false);
        };
        let (place, leans_ahead) = set.place_at(x);

        if place >= row.end && row.end < rows.text.line_end(row.line) {
            (rows.end_of(row), true)
        } else {
            (place, leans_ahead)
        }
    }

    pub fn rows_in_sight(&self) -> usize {
        (self.text.height / self.row).floor().max(1.0) as usize
    }

    fn furthest(&self, text: &Rope) -> (Row, f32) {
        let rows = self.rows(text);
        let mut row = rows.of(text.len());

        let mut taken = self.rows_taken_by(&rows, row);

        while (taken as f32) * self.row < self.text.height {
            match rows.before(row) {
                Some(before) => row = before,
                None => return (row, 0.0),
            }

            taken += self.rows_taken_by(&rows, row);
        }

        (row, taken as f32 * self.row - self.text.height)
    }

    pub fn can_scroll(&self, view: &Viewport, text: &Rope) -> (bool, bool) {
        let (furthest, below) = self.furthest(text);

        (
            view.top > 0 || view.below > 0.0,
            view.top < furthest.start || view.top == furthest.start && view.below < below,
        )
    }

    pub fn furthest_across(&self, view: &Viewport, text: &Rope) -> f32 {
        if self.columns.is_some() {
            return 0.0;
        }

        let counted = (text.widest() + 1) as f32 * self.cell;
        let widest = if self.is_plain_in_sight(view, text) {
            counted
        } else {
            self.rows_shown(view, text)
                .1
                .into_iter()
                .filter_map(|row| {
                    self.width_of_the_long(text, row)
                        .or_else(|| self.set(text, row, (row.start, "")).map(|set| set.right()))
                })
                .fold(counted, |widest, right| widest.max(right + self.cell))
        };

        (widest - self.text.width).max(0.0)
    }

    fn is_plain_in_sight(&self, view: &Viewport, text: &Rope) -> bool {
        if self.is_of_the_interface {
            return false;
        }

        let top = view.top.min(text.len());
        let last = (text.line_of(top) + self.rows_in_sight() + 2).min(text.lines() - 1);

        text.stands_in_columns(top..text.line_end(last).max(top))
    }

    pub fn row_at(&self, view: &Viewport, text: &Rope, y: f32) -> (Row, f32) {
        let rows = self.rows(text);
        let mut row = rows.of(view.top);
        let mut top = self.text.y - view.below;

        while y < top {
            let Some(before) = rows.before(row) else {
                break;
            };

            row = before;
            top -= self.tall_of(&rows, before);
        }

        loop {
            let tall = self.tall_of(&rows, row);

            if y < top + tall {
                break;
            }

            let Some(after) = rows.after(row) else {
                break;
            };

            row = after;
            top += tall;
        }

        (row, top)
    }

    pub fn caret_at(&self, view: &Viewport, text: &Rope, (x, y): (f32, f32)) -> (usize, bool) {
        let (row, _) = self.row_at(view, text, y);

        self.place_in(&self.rows(text), row, x - self.text.x + view.across)
    }

    pub fn place_at(&self, view: &Viewport, text: &Rope, point: (f32, f32)) -> usize {
        self.caret_at(view, text, point).0
    }

    pub fn rows_shown(&self, view: &Viewport, text: &Rope) -> (f32, Vec<Row>) {
        let rows = self.rows(text);
        let mut first = rows.of(view.top);
        let mut top = self.text.y - view.below;

        while top > self.area.y {
            let Some(before) = rows.before(first) else {
                break;
            };

            first = before;
            top -= self.tall_of(&rows, before);
        }

        let most = ((self.area.bottom() - top) / self.row).ceil().max(0.0) as usize;
        let mut taken = 0;

        let shown = std::iter::successors(Some(first), |row| rows.after(*row))
            .take_while(|row| {
                let is_in_sight = taken < most;

                taken += self.rows_taken_by(&rows, *row);
                is_in_sight
            })
            .collect();

        (top, shown)
    }

    pub fn shown_of(&self, view: &Viewport, rows: &Rows<'_>, row: Row) -> Range<usize> {
        if self.columns.is_some() {
            return row.start..row.end;
        }

        let sets = self.sets_in_sight(rows.text, row, (row.start, ""), view.across);

        if let (Some(first), Some(last)) = (sets.first(), sets.last()) {
            return first.row.start..last.row.end;
        }

        let first = (view.across / self.cell) as usize;
        let wide = (self.text.width / self.cell) as usize + 2;

        let start = rows.at_column(row, first);
        let last = rows.at_column(row, first + wide);

        start..rows.text.next_letter(last).min(row.end).max(start)
    }

    pub fn caret_of(&self, view: &Viewport, text: &Rope, at: usize) -> Option<Rect> {
        let rows = self.rows(text);
        let wanted = rows.of(at);
        let (top, shown) = self.rows_shown(view, text);

        let place = shown.iter().position(|row| row.start == wanted.start)?;
        let place = self.places_of(&rows, &shown)[place];

        let x = self.x_of(&rows, wanted, at, view.leans_ahead == Some(at));

        Some(Rect::new(
            self.text.x + x - view.across,
            top + place as f32 * self.row,
            self.cell,
            self.row,
        ))
    }

    fn whole_height(&self, text: &Rope) -> f32 {
        let rows = match self.columns {
            Some(columns) => text.lines().max(text.len() / columns),
            None => text.lines(),
        };

        let between = self.between.as_ref().map_or(0, |between| between.whole());

        (rows + between) as f32 * self.row
    }

    const fn is_measured_in_lines(&self) -> bool {
        self.columns.is_none() && self.between.is_none()
    }

    fn share_down(&self, view: &Viewport, text: &Rope) -> Option<f32> {
        let (furthest, below) = self.furthest(text);

        if furthest.start == 0 && below <= 0.0 {
            return None;
        }

        let share = if self.is_measured_in_lines() {
            let place =
                |line: usize, below: f32| line as f64 * f64::from(self.row) + f64::from(below);
            let line = text.line_of(view.top);

            (place(line, view.below) / place(furthest.line, below)) as f32
        } else if furthest.start == 0 {
            view.below / below
        } else if view.top >= furthest.start {
            1.0
        } else {
            (view.top as f64 / furthest.start as f64) as f32
        };

        Some(share.clamp(0.0, 1.0))
    }

    pub fn bar_down(&self, view: &Viewport, text: &Rope, measure: &Measure) -> Option<Bar> {
        const CLEAR_OF_THE_CORNERS: f32 = 3.0;

        let share = self.share_down(view, text)?;
        let area = self.area;
        let wide = measure.of(BAR);

        let clear = measure.of(CLEAR_OF_THE_CORNERS);
        let track = Rect::new(
            area.right() - wide,
            area.y + clear,
            wide,
            (area.height - 2.0 * clear).max(0.0),
        );
        let tall = (track.height * area.height / self.whole_height(text).max(area.height))
            .max(measure.of(LEAST_THUMB))
            .min(track.height);

        let thumb = Rect::new(
            track.x + measure.of(4.0),
            (track.y + (track.height - tall) * share).round(),
            wide - measure.of(8.0),
            tall.round(),
        );

        Some(Bar { track, thumb })
    }

    pub fn bar_across(&self, view: &Viewport, text: &Rope, measure: &Measure) -> Option<Bar> {
        let furthest = self.furthest_across(view, text);

        if furthest <= 0.0 {
            return None;
        }

        let tall = measure.of(BAR);
        let track = Rect::new(
            self.area.x + self.gutter,
            self.area.bottom() - tall,
            (self.area.width - self.gutter - measure.of(BAR)).max(1.0),
            tall,
        );

        let wide = (track.width * self.text.width / (self.text.width + furthest))
            .max(measure.of(LEAST_THUMB))
            .min(track.width);
        let thumb = Rect::new(
            (track.x + (track.width - wide) * (view.across / furthest).clamp(0.0, 1.0)).round(),
            track.y + measure.of(4.0),
            wide.round(),
            tall - measure.of(6.0),
        );

        Some(Bar { track, thumb })
    }
}

impl Viewport {
    pub const fn forgets_its_way(&mut self) {
        self.goal = None;
        self.leans_ahead = None;
    }

    pub fn settle(&mut self, board: &Board, text: &Rope) -> bool {
        let before = *self;
        let start = board.rows(text).of(self.top.min(text.len())).start;
        let (furthest, below) = board.furthest(text);

        if start > furthest.start || start == furthest.start && self.below > below {
            self.top = furthest.start;
            self.below = below;
        } else {
            self.top = start;

            let rows = board.rows(text);
            let tall = board.tall_of(&rows, rows.of(start));

            self.below = self.below.clamp(0.0, tall);
        }

        if self.across != 0.0 {
            self.across = self.across.clamp(0.0, board.furthest_across(self, text));
        }

        *self != before
    }

    pub fn scroll_down(&mut self, board: &Board, text: &Rope, by: f32) {
        let taken_back = by.clamp(0.0, self.pushed);
        let by = by - taken_back;

        self.pushed -= taken_back;

        let rows = board.rows(text);
        let mut row = rows.of(self.top.min(text.len()));
        let mut below = self.below + by;

        loop {
            let tall = board.tall_of(&rows, row);

            if below < tall {
                break;
            }

            let Some(after) = rows.after(row) else {
                break;
            };

            row = after;
            below -= tall;
        }

        while below < 0.0 {
            let Some(before) = rows.before(row) else {
                below = 0.0;
                break;
            };

            row = before;
            below += board.tall_of(&rows, before);
        }

        self.top = row.start;
        self.below = below;
        self.settle(board, text);
    }

    pub fn scroll_across(&mut self, board: &Board, text: &Rope, by: f32) {
        self.across = (self.across + by).clamp(0.0, board.furthest_across(self, text));
    }

    pub fn drag_down(&mut self, board: &Board, text: &Rope, share: f32) {
        let share = share.clamp(0.0, 1.0);
        let (furthest, below) = board.furthest(text);

        if board.is_measured_in_lines() {
            let row = f64::from(board.row);
            let place = f64::from(share) * (furthest.line as f64 * row + f64::from(below));

            let line = (place / row).floor();

            self.top = text.line_start(line as usize);
            self.below = (place - line * row) as f32;
        } else if share >= 1.0 {
            self.top = furthest.start;
            self.below = below;
        } else if furthest.start == 0 {
            self.top = 0;
            self.below = share * below;
        } else {
            let place = (f64::from(share) * furthest.start as f64) as usize;

            self.top = text.floor_to_a_letter(place);
            self.below = 0.0;
        }

        self.settle(board, text);
    }

    pub fn drag_across(&mut self, board: &Board, text: &Rope, share: f32) {
        self.across = share.clamp(0.0, 1.0) * board.furthest_across(self, text);
    }

    pub fn keep_uncovered(&mut self, board: &Board, text: &Rope, shown: Range<usize>) -> bool {
        let before = *self;
        let Some(covered) = board.covered else {
            return false;
        };
        let (Some(first), Some(last)) = (
            board.caret_of(self, text, shown.start),
            board.caret_of(self, text, shown.end),
        ) else {
            return false;
        };

        let (left, right) = if first.y == last.y {
            (first.x.min(last.x), first.x.max(last.x))
        } else {
            (board.text.x, board.text.right())
        };
        let hidden = covered.bottom() - first.y;

        if hidden <= 0.0 || right <= covered.x || left >= covered.right() {
            return false;
        }

        let scrolled = self.pixels_from_the_top(board, text, hidden);

        if scrolled > 0.0 {
            self.scroll_down(board, text, -scrolled);
        }

        self.pushed += (hidden - scrolled).max(0.0);
        *self != before
    }

    fn pixels_from_the_top(&self, board: &Board, text: &Rope, most: f32) -> f32 {
        let rows = board.rows(text);
        let mut row = rows.of(self.top.min(text.len()));
        let mut above = self.below;

        while above < most {
            let Some(before) = rows.before(row) else {
                break;
            };

            row = before;
            above += board.tall_of(&rows, before);
        }

        above.min(most)
    }

    pub fn reveal(&mut self, board: &Board, text: &Rope, at: usize) -> bool {
        const NEAR: usize = 3;
        const BESIDE: f32 = 4.0;

        let before = *self;
        let rows = board.rows(text);
        let wanted = rows.of(at);
        let top = rows.of(self.top.min(text.len()));
        let sight = board.rows_in_sight();
        let mut centres = false;

        if wanted.start < top.start || wanted.start == top.start && self.below > 0.0 {
            if rows
                .after(wanted)
                .is_some_and(|after| after.start >= top.start)
            {
                self.top = wanted.start;
                self.below = 0.0;
            } else {
                centres = true;
            }
        } else {
            let mut row = top;
            let mut place = 0;

            while row.start < wanted.start && place < sight + NEAR {
                let Some(after) = rows.after(row) else {
                    break;
                };

                place += board.rows_taken_by(&rows, row);
                row = after;
            }

            let bottom = (place + 1) as f32 * board.row - self.below;

            if row.start != wanted.start {
                centres = true;
            } else if bottom > board.text.height {
                self.scroll_down(board, text, bottom - board.text.height);
            }
        }

        if centres {
            let mut row = wanted;

            for _ in 0..sight / 3 {
                row = rows.before(row).unwrap_or(row);
            }

            self.top = row.start;
            self.below = 0.0;
        }

        if board.columns.is_none() {
            let left = board.x_of(&rows, wanted, at, self.leans_ahead == Some(at));
            let room = (BESIDE * board.cell).min(board.text.width / 4.0);

            if left < self.across {
                self.across = (left - room).max(0.0);
            } else if left + board.cell > self.across + board.text.width {
                self.across = left + board.cell + room - board.text.width;
            }
        }

        self.settle(board, text);
        *self != before
    }
}

#[cfg(test)]
mod tests {
    use vde_document::Rope;
    use vde_widgets::{Measure, Rect};

    use super::{Board, Viewport};

    fn board(wraps: bool, lines: usize) -> Board {
        let measure = Measure::like(1.0, 10.0, 18.0);
        let area = Rect::new(0.0, 0.0, 420.0, 204.0);

        Board::laid_out(area, &measure, 1.0, wraps, false, lines)
    }

    fn numbered() -> Rope {
        Rope::from(
            &*(0..1000)
                .map(|line| format!("line {line}\n"))
                .collect::<String>(),
        )
    }

    #[test]
    fn a_place_under_the_pointer_is_found_and_shown_again() {
        let text = numbered();
        let board = board(true, text.lines());
        let view = Viewport::default();
        let pointed = (
            board.text.x + 3.8 * board.cell,
            board.text.y + 2.5 * board.row,
        );

        let at = board.place_at(&view, &text, pointed);
        let caret = board.caret_of(&view, &text, at).unwrap();

        assert_eq!(text.slice(at..at + 2), " 2");
        assert_eq!(text.line_of(at), 2);
        assert_eq!(caret.x, board.text.x + 4.0 * board.cell);
        assert_eq!(caret.y, board.text.y + 2.0 * board.row);
    }

    #[test]
    fn scrolling_goes_by_pixels_and_never_past_either_end() {
        let text = numbered();
        let board = board(true, text.lines());
        let mut view = Viewport::default();

        view.scroll_down(&board, &text, 2.5 * board.row);

        assert_eq!(
            (view.top, view.below),
            (text.line_start(2), board.row / 2.0)
        );

        view.scroll_down(&board, &text, -100.0 * board.row);

        assert_eq!((view.top, view.below), (0, 0.0));

        view.scroll_down(&board, &text, 1e6);

        let last = board.caret_of(&view, &text, text.len()).unwrap();

        assert_eq!(last.bottom(), board.text.bottom());

        let before = view;

        view.drag_down(&board, &text, 1.0);

        assert_eq!(view, before);

        view.drag_down(&board, &text, 0.0);

        assert_eq!(view.top, 0);
    }

    #[test]
    fn a_cursor_out_of_sight_is_brought_into_it_and_one_just_below_moves_little() {
        let text = numbered();
        let board = board(true, text.lines());
        let sight = board.rows_in_sight();
        let mut view = Viewport::default();

        assert!(!view.reveal(&board, &text, text.line_start(1)));

        assert!(view.reveal(&board, &text, text.line_start(sight)));

        let caret = board
            .caret_of(&view, &text, text.line_start(sight))
            .unwrap();

        assert_eq!(caret.bottom(), board.text.bottom());

        view.reveal(&board, &text, text.line_start(500));

        assert_eq!(text.line_of(view.top), 500 - sight / 3);

        view.reveal(&board, &text, text.line_start(499 - sight / 3));

        assert_eq!(view.top, text.line_start(499 - sight / 3));
    }

    #[test]
    fn a_long_line_without_wrapping_is_shown_where_the_cursor_is() {
        let text = Rope::from(&*"abcdefghij".repeat(100_000));
        let board = board(false, 1);
        let mut view = Viewport::default();

        view.reveal(&board, &text, 500_000);

        let rows = board.rows(&text);
        let shown = board.shown_of(&view, &rows, rows.of(0));

        assert!(shown.contains(&500_000));
        assert!(shown.len() < 60, "{shown:?}");
        assert!(view.across > 0.0);

        view.drag_across(&board, &text, 1.0);

        assert_eq!(view.across, board.furthest_across(&view, &text));
    }
}

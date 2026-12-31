mod look;
mod open;

use vde_toolkit::widgets::{Measure, Rect, Size};
use vde_words::{common, spoken};

pub use self::{
    look::{AROUND, Body, LINE as LINE_OF_A_LOOK, Preview},
    open::{
        BESIDE_THE_TEXT, Contents, EDITOR, NAME, NAME_AFTER_ITS_ICON, Open, SWATCH, Shows, WELL,
        WELL_BESIDE, line_tall, tall_of_a_name,
    },
};
use crate::{
    history::{History, Part, Quick},
    kind::{Sort, What},
    words,
};

pub const WIDE: f32 = 340.0;
pub const TALLEST: f32 = 598.0;
pub const HEAD: f32 = 46.0;
pub const ROW: f32 = 34.0;
pub const PICTURE_ROW: f32 = 52.0;
pub const EMPTY_WIDE: f32 = 300.0;
pub const EMPTY_TALL: f32 = 190.0;
pub const NOTHING: f32 = 104.0;
pub const PINNED_HEAD: f32 = 24.0;
const AROUND_THE_OPEN: f32 = 2.0;
const AROUND_THE_ROWS: f32 = 6.0;
const ASKED: f32 = 52.0;
const FOUND: f32 = 22.0;
const UNDO: f32 = 40.0;
const NOTE: f32 = 18.0;
const BESIDE: f32 = 6.0;
const BELOW: f32 = 6.0;
const PINNED_ROWS: f32 = 5.0;
const EDGE: f32 = 8.0;
const BETWEEN: f32 = 6.0;
const BETWEEN_CARDS: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub row: usize,
    pub rect: Rect,
    pub quick: [(Quick, Rect); 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Asked {
    pub rect: Rect,
    pub keep: Rect,
    pub clear: Rect,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct List {
    pub card: Rect,
    pub view: Rect,
    pub scrolled: f32,
    pub most: f32,
}

#[derive(Debug)]
pub struct Layout {
    pub card: Rect,
    pub field: Option<Rect>,
    pub filter: Option<Rect>,
    pub sweep: Option<Rect>,
    pub asked: Option<Asked>,
    pub found: Option<Rect>,
    pub nothing: Option<Rect>,
    pub recent: Option<List>,
    pub pinned: Option<List>,
    pub rows: Vec<Row>,
    pub open: Option<Open>,
    pub undo: Option<(Rect, Rect)>,
    pub note: Option<Rect>,
    pub preview: Option<Preview>,
}

#[derive(Clone, Debug)]
pub struct Frame {
    hangs_at: (i32, i32),
    opening: f32,
    recent: Vec<f32>,
    pinned: Vec<f32>,
    is_asked: bool,
    is_searching: bool,
    is_undoable: bool,
    is_noted: bool,
    scrolled: f32,
    pinned_scrolled: f32,
    edited: Option<usize>,
}

struct Placed {
    card: Rect,
    asked: Option<Rect>,
    found: Option<Rect>,
    nothing: Option<Rect>,
    recent: Option<List>,
    pinned: Option<List>,
    undo: Option<Rect>,
    note: Option<Rect>,
}

#[derive(Clone, Debug)]
pub struct EditorPlace {
    frame: Frame,
    chosen: usize,
}

impl List {
    fn of((card, above): (Rect, f32), whole: f32, scrolled: f32, measure: &Measure) -> Self {
        let around = measure.of(AROUND_THE_ROWS).round();
        let view = Rect::new(
            card.x + around,
            card.y + above,
            card.width - 2.0 * around,
            (card.height - above - around).max(0.0),
        );
        let most = (whole - view.height).max(0.0) / measure.scale;

        Self {
            card,
            view,
            scrolled: scrolled.clamp(0.0, most),
            most,
        }
    }
}

impl Frame {
    fn placed(&self, whole: Rect, measure: &Measure) -> Placed {
        const LEAST_RECENT: f32 = 3.0;

        let of = |length: f32| measure.of(length).round();
        let sum = |rows: &[f32]| rows.iter().map(|tall| of(*tall)).sum::<f32>();
        let when = |is_there: bool, tall: f32| if is_there { of(tall) } else { 0.0 };

        let (recent, pinned) = (sum(&self.recent), sum(&self.pinned));

        let (has_recent, has_pinned) = (recent > 0.0, pinned > 0.0);
        let largest = self.pinned.iter().copied().fold(0.0, f32::max);
        let most_pinned = pinned.min((of(ROW) * PINNED_ROWS).max(of(largest) + of(ROW)));

        let above = of(HEAD)
            + when(self.is_asked, ASKED + BETWEEN_CARDS)
            + when(self.is_searching && (has_recent || has_pinned), FOUND);
        let below = when(self.is_undoable, BETWEEN + UNDO)
            + when(self.is_noted, BETWEEN_CARDS + NOTE)
            + of(BELOW);
        let around = when(has_recent, 2.0 * AROUND_THE_ROWS)
            + when(has_pinned, PINNED_HEAD + AROUND_THE_ROWS)
            + when(has_recent && has_pinned, BETWEEN_CARDS)
            + when(!has_recent && !has_pinned, NOTHING);

        let wanted = above + around + recent + most_pinned + below;
        let tall = fitting(wanted / measure.scale, whole, measure);
        let card = hung(self.hangs_at, self.opening, (WIDE, tall), whole, measure);

        let room = (card.height - above - around - below).max(0.0);
        let least_recent = recent.min(of(ROW) * LEAST_RECENT);

        let pinned_shown = most_pinned.min((room - least_recent).max(0.0));
        let recent_shown = recent.min((room - pinned_shown).max(0.0));

        let within = Rect::new(
            card.x + of(BESIDE),
            card.y + of(HEAD),
            card.width - 2.0 * of(BESIDE),
            0.0,
        );
        let mut top = within.y;

        let mut takes = |tall: f32, after: f32| {
            let rect = Rect {
                y: top,
                height: tall,
                ..within
            };

            top += tall + after;
            rect
        };

        let asked = self.is_asked.then(|| takes(of(ASKED), of(BETWEEN_CARDS)));
        let found =
            (self.is_searching && (has_recent || has_pinned)).then(|| takes(of(FOUND), 0.0));
        let nothing = (!has_recent && !has_pinned).then(|| takes(of(NOTHING), 0.0));
        let recent = has_recent.then(|| {
            let around = of(AROUND_THE_ROWS);
            let after = when(has_pinned, BETWEEN_CARDS);

            let card = takes(recent_shown + 2.0 * around, after);

            List::of((card, around), recent, self.scrolled, measure)
        });
        let pinned = has_pinned.then(|| {
            let tall = of(PINNED_HEAD) + pinned_shown + of(AROUND_THE_ROWS);

            List::of(
                (takes(tall, 0.0), of(PINNED_HEAD)),
                pinned,
                self.pinned_scrolled,
                measure,
            )
        });

        takes(0.0, when(self.is_undoable, BETWEEN));

        let undo = self.is_undoable.then(|| takes(of(UNDO), 0.0));

        takes(0.0, when(self.is_noted, BETWEEN_CARDS));

        let note = self.is_noted.then(|| takes(of(NOTE), 0.0));

        let mut placed = Placed {
            card,
            asked,
            found,
            nothing,
            recent,
            pinned,
            undo,
            note,
        };

        if let Some(row) = self.edited {
            self.brings_into_sight(row, &mut placed, measure);
        }

        placed
    }

    fn brings_into_sight(&self, row: usize, placed: &mut Placed, measure: &Measure) {
        const FADED: f32 = 30.0;

        let Some(rect) = self.row_in(row, placed, measure) else {
            return;
        };
        let list = if row < self.recent.len() {
            &mut placed.recent
        } else {
            &mut placed.pinned
        };

        if let Some(list) = list {
            let above = (rect.y - list.view.y) / measure.scale + list.scrolled;
            let below = above + rect.height / measure.scale;
            let seen = list.view.height / measure.scale;

            list.scrolled = list
                .scrolled
                .clamp((below + FADED - seen).min(above).max(0.0), above)
                .min(list.most);
        }
    }

    fn row_in(&self, row: usize, placed: &Placed, measure: &Measure) -> Option<Rect> {
        let of = |length: f32| measure.of(length).round();

        let (list, rows, row) = match row.checked_sub(self.recent.len()) {
            None => (placed.recent?, &self.recent, row),
            Some(row) => (placed.pinned?, &self.pinned, row),
        };

        let above: f32 = rows[..row].iter().map(|tall| of(*tall)).sum();

        Some(Rect {
            y: list.view.y + above - of(list.scrolled),
            height: of(rows[row]),
            ..list.view
        })
    }
}

impl EditorPlace {
    pub fn of(history: &History) -> Self {
        let open = history
            .at(history.chosen)
            .map_or(0.0, |_| whole_tall_of_an_editor());

        Self {
            frame: history.frame(Some(open)),
            chosen: history.chosen,
        }
    }

    pub fn corner(&self, page: Rect, measure: &Measure) -> (f32, f32) {
        const AROUND_A_PAGE: f32 = 16.0;

        let of = |length: f32| measure.of(length).round();
        let whole = page.inset(-measure.of(AROUND_A_PAGE));

        let placed = self.frame.placed(whole, measure);
        let row = self
            .frame
            .row_in(self.chosen, &placed, measure)
            .unwrap_or(placed.card);

        (
            row.x + of(BESIDE_THE_TEXT),
            row.y + of(AROUND_THE_OPEN) + of(open::TOP),
        )
    }
}

impl History {
    pub fn is_empty_handed(&self) -> bool {
        self.kept.is_empty() && self.cleared.is_none()
    }

    pub const fn is_open(&self, row: usize) -> bool {
        row == self.chosen && (!self.is_folded || self.edit.is_some())
    }

    fn row_tall(&self, row: usize) -> f32 {
        let is_pictured = self.at(row).is_some_and(|kept| kept.what.seen().is_some());

        if is_pictured { PICTURE_ROW } else { ROW }
    }

    fn frame(&self, open: Option<f32>) -> Frame {
        let tall_of = |row: usize| match open.filter(|_| self.is_open(row)) {
            Some(open) => open + 2.0 * AROUND_THE_OPEN,
            None => self.row_tall(row),
        };

        Frame {
            hangs_at: self.hangs_at,
            opening: self.opening,
            recent: (0..self.recent.len()).map(tall_of).collect(),
            pinned: (self.recent.len()..self.count()).map(tall_of).collect(),
            is_asked: self.asking.is_some(),
            is_searching: self.is_searching(),
            is_undoable: self.cleared.is_some() && !self.is_searching(),
            is_noted: self.note.is_some(),
            scrolled: self.scrolled,
            pinned_scrolled: self.pinned_scrolled,
            edited: self.edit.is_some().then_some(self.chosen),
        }
    }

    pub fn guessed_tall(&self) -> f32 {
        const OF_WORDS: f32 = 60.0;
        const OF_A_PICTURE: f32 = 230.0;

        let rows: f32 = (0..self.count()).map(|row| self.row_tall(row)).sum();
        let is_a_picture = self
            .at(self.chosen)
            .is_some_and(|kept| matches!(*kept.what, What::Picture { .. }));

        HEAD + rows + if is_a_picture { OF_A_PICTURE } else { OF_WORDS }
    }

    fn contents(&self, measure: &Measure) -> Option<Contents> {
        let kept = self.at(self.chosen).filter(|_| self.is_open(self.chosen))?;
        let of = |length: f32| measure.of(length).round();

        Some(Contents::of(
            self,
            kept,
            of(WIDE) - 2.0 * of(BESIDE) - 2.0 * of(AROUND_THE_ROWS),
            measure,
        ))
    }

    pub fn laid(&self, whole: Rect, measure: &Measure) -> Layout {
        let of = |length: f32| measure.of(length).round();

        let mut laid = Layout {
            card: Rect::default(),
            field: None,
            filter: None,
            sweep: None,
            asked: None,
            found: None,
            nothing: None,
            recent: None,
            pinned: None,
            rows: Vec::new(),
            open: None,
            undo: None,
            note: None,
            preview: None,
        };

        if self.is_empty_handed() {
            let size = (EMPTY_WIDE, EMPTY_TALL);

            laid.card = hung(self.hangs_at, EMPTY_TALL, size, whole, measure);
            return laid;
        }

        let contents = self.contents(measure);
        let frame = self.frame(contents.as_ref().map(Contents::whole_tall));
        let placed = frame.placed(whole, measure);

        laid.card = placed.card;
        laid.found = placed.found;
        laid.nothing = placed.nothing;
        laid.recent = placed.recent;
        laid.pinned = placed.pinned;
        laid.note = placed.note;
        self.lay_the_head(&mut laid, measure);

        laid.asked = placed.asked.map(|rect| asked_in(rect, measure));
        laid.undo = placed.undo.map(|strip| {
            let wide = of(9.0 + 13.0 + 6.0 + 6.0 + 9.0 + 8.0)
                + measure.width_in(Size::Small, common::undo()).ceil()
                + measure.width_in(Size::Code, "Ctrl+Z").ceil();

            let button = Rect::new(
                strip.right() - of(6.0) - wide,
                strip.y + of(6.0),
                wide,
                of(28.0),
            );

            (strip, button)
        });

        for row in 0..self.count() {
            let list = if row < self.recent.len() {
                placed.recent
            } else {
                placed.pinned
            };
            let Some((rect, list)) = frame.row_in(row, &placed, measure).zip(list) else {
                continue;
            };

            if rect.bottom() <= list.view.y || rect.y >= list.view.bottom() {
                continue;
            }

            let rect = if self.is_open(row) {
                Rect {
                    y: rect.y + of(AROUND_THE_OPEN),
                    height: rect.height - 2.0 * of(AROUND_THE_OPEN),
                    ..rect
                }
            } else {
                rect
            };

            laid.rows.push(Row {
                row,
                rect,
                quick: quick_in(rect, measure),
            });
        }

        let open = laid.rows.iter().find(|row| self.is_open(row.row));

        laid.open = open
            .zip(contents)
            .map(|(row, contents)| Open::laid(self, (row.row, row.rect), contents, measure));
        laid.preview = self.looked_at_beside(laid.card, &laid.rows, whole, measure);
        laid
    }

    fn lay_the_head(&self, laid: &mut Layout, measure: &Measure) {
        let of = |length: f32| measure.of(length).round();

        let head = Rect::new(
            laid.card.x + of(BESIDE),
            laid.card.y + of(7.0),
            laid.card.width - 2.0 * of(BESIDE),
            of(32.0),
        );

        laid.sweep = (self.field.text.is_empty() && self.can_be_swept()).then(|| {
            let wide = of(10.0 + 13.0 + 6.0 + 10.0)
                + measure.width_in(Size::Small, words::clear_all()).ceil();

            Rect::new(head.right() - wide, head.y, wide, head.height)
        });

        let field = Rect {
            width: head.width - laid.sweep.map_or(0.0, |sweep| sweep.width + of(6.0)),
            ..head
        };
        let wide = of(9.0 + 4.0 + 11.0 + 7.0)
            + measure
                .width_in(Size::Small, self.name_of_the_kind())
                .ceil();

        laid.filter = Some(Rect::new(
            field.right() - of(3.0) - wide,
            field.y + of(3.0),
            wide,
            field.height - 2.0 * of(3.0),
        ));
        laid.field = Some(field);
    }

    pub fn keep_in_sight(&mut self, whole: Rect, measure: &Measure) {
        let contents = self.contents(measure);
        let frame = self.frame(contents.as_ref().map(Contents::whole_tall));
        let mut placed = frame.placed(whole, measure);

        frame.brings_into_sight(self.chosen, &mut placed, measure);

        let (list, scrolled) = if self.chosen < self.recent.len() {
            (placed.recent, &mut self.scrolled)
        } else {
            (placed.pinned, &mut self.pinned_scrolled)
        };

        if let Some(list) = list {
            *scrolled = list.scrolled;
        }
    }

    pub fn is_cut(&self, row: usize, measure: &Measure) -> bool {
        const BESIDE_THE_LINE: f32 = 100.0;

        let Some(kept) = self.at(row) else {
            return false;
        };
        let size = match &*kept.what {
            What::Text(written) if matches!(written.sort, Sort::Code(_)) => Size::Code,
            _ => Size::Plain,
        };

        measure.width_in(size, &kept.what.name()) > measure.of(WIDE - BESIDE_THE_LINE)
    }
}

impl Layout {
    pub fn part_at(&self, x: f32, y: f32) -> Part {
        let is_on = |rect: Option<Rect>| rect.is_some_and(|rect| rect.holds(x, y));

        if let Some(preview) = &self.preview {
            if preview.paste.holds(x, y) {
                return Part::PreviewPaste;
            }

            if is_on(preview.plain) {
                return Part::PreviewPlain;
            }

            if preview.close.holds(x, y) {
                return Part::PreviewClose;
            }

            if preview.card.holds(x, y) {
                return Part::Preview;
            }
        }

        if let Some(asked) = &self.asked {
            if asked.keep.holds(x, y) {
                return Part::Keep;
            }

            if asked.clear.holds(x, y) {
                return Part::ClearNow;
            }
        }

        if self.undo.is_some_and(|(_, button)| button.holds(x, y)) {
            return Part::Undo;
        }

        if is_on(self.filter) {
            return Part::Filter;
        }

        if is_on(self.sweep) {
            return Part::Sweep;
        }

        if let Some(part) = self.part_of_a_row(x, y) {
            return part;
        }

        if self.card.holds(x, y) {
            return Part::Card;
        }

        if let Some(preview) = &self.preview {
            let (from, to) = if preview.card.x >= self.card.right() {
                (self.card.right(), preview.card.x)
            } else {
                (preview.card.right(), self.card.x)
            };

            if Rect::new(from, preview.card.y, to - from, preview.card.height).holds(x, y) {
                return Part::Preview;
            }
        }

        Part::Outside
    }

    fn part_of_a_row(&self, x: f32, y: f32) -> Option<Part> {
        let is_in_a_view = [self.recent, self.pinned]
            .into_iter()
            .flatten()
            .any(|list| list.view.holds(x, y));
        let row = self
            .rows
            .iter()
            .find(|row| is_in_a_view && row.rect.holds(x, y))?;
        let Some(open) = self.open.as_ref().filter(|open| open.row == row.row) else {
            let quick = row.quick.iter().find(|(_, rect)| rect.holds(x, y));

            return Some(quick.map_or(Part::Row(row.row), |(quick, _)| {
                Part::Quick(row.row, *quick)
            }));
        };

        if let Some((cancel, save)) = open.answers {
            return Some(if cancel.holds(x, y) {
                Part::Cancel
            } else if save.holds(x, y) {
                Part::Save
            } else if open.body.holds(x, y) {
                Part::Editor
            } else {
                Part::Card
            });
        }

        let button = open.buttons.iter().position(|(_, rect)| rect.holds(x, y));

        Some(button.map_or(Part::Row(row.row), Part::Button))
    }
}

fn whole_tall_of_an_editor() -> f32 {
    Contents::of_an_editor().whole_tall()
}

fn quick_in(row: Rect, measure: &Measure) -> [(Quick, Rect); 3] {
    const SIDE: f32 = 28.0;
    const FROM_THE_END: f32 = 2.0;

    let side = measure.of(SIDE).round();
    let end = row.right() - measure.of(FROM_THE_END).round();

    [(Quick::Pin, 3.0), (Quick::Remove, 2.0), (Quick::Open, 1.0)].map(|(quick, from_the_end)| {
        let rect = Rect {
            x: end - side * from_the_end,
            width: side,
            ..row
        };

        (quick, rect.centered(side, side))
    })
}

fn asked_in(rect: Rect, measure: &Measure) -> Asked {
    let of = |length: f32| measure.of(length).round();

    let (tall, end) = (of(28.0), of(8.0));
    let top = (rect.y + (rect.height - tall) / 2.0).round();

    let clear =
        of(10.0 + 13.0 + 6.0 + 10.0) + measure.width_in(Size::Small, words::clear_all()).ceil();
    let keep = 2.0 * of(12.0) + measure.width_in(Size::Small, words::keep_them()).ceil();
    let clear = Rect::new(rect.right() - end - clear, top, clear, tall);

    Asked {
        rect,
        keep: Rect::new(clear.x - of(4.0) - keep, top, keep, tall),
        clear,
    }
}

fn fitting(tall: f32, whole: Rect, measure: &Measure) -> f32 {
    tall.min(TALLEST)
        .min(whole.height / measure.scale - 2.0 * EDGE)
}

pub fn from_the_start(x: f32, whole: Rect, is_leftward: bool) -> f32 {
    if is_leftward {
        whole.right() - (x - whole.x)
    } else {
        x
    }
}

pub fn hung(
    (x, y): (i32, i32),
    opening: f32,
    (wide, tall): (f32, f32),
    whole: Rect,
    measure: &Measure,
) -> Rect {
    let of = |length: f32| measure.of(length).round();

    let edge = of(EDGE);
    let (right, bottom) = (whole.right() - edge, whole.bottom() - edge);
    let (wide, tall) = (of(wide).min(whole.width - 2.0 * edge), of(tall));
    let x = from_the_start(whole.x + of(x as f32), whole, spoken().is_leftward());
    let y = whole.y + of(y as f32);

    let left = if x + wide <= right { x } else { x - wide };
    let grows_up = y + of(fitting(opening, whole, measure)) > bottom;
    let top = if grows_up { y.min(bottom) - tall } else { y };

    Rect::new(
        left.min(right - wide).max(whole.x + edge),
        top.min(bottom - tall).max(whole.y + edge),
        wide,
        tall,
    )
}

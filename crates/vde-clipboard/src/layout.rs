mod look;
mod open;

use vde_toolkit::{
    config::Settings,
    widgets::{Measure, Rect, Size},
};
use vde_words::{common, spoken};

pub use self::{
    look::{AROUND, Body, LINE as LINE_OF_A_LOOK, Preview},
    open::{BESIDE_THE_TEXT, EDITOR, Open},
};
use crate::{
    history::{History, Part, Quick},
    words,
};

pub const WIDE: f32 = 344.0;
pub const TALLEST: f32 = 504.0;
pub const HEAD: f32 = 44.0;
pub const ROW: f32 = 38.0;
pub const EMPTY_WIDE: f32 = 300.0;
pub const EMPTY_TALL: f32 = 190.0;
pub const NOTHING: f32 = 104.0;
const BETWEEN_ROWS: f32 = 2.0;
const AFTER_THE_PINNED: f32 = 6.0;
pub const AROUND_THE_ROWS: f32 = 6.0;
const BESIDE_THE_BAR: f32 = 6.0;
const ASKED: f32 = 52.0;
const UNDO: f32 = 40.0;
const NOTE: f32 = 18.0;
const BESIDE: f32 = 6.0;
const BELOW: f32 = 6.0;
const EDGE: f32 = 8.0;
const BETWEEN: f32 = 6.0;
const BETWEEN_CARDS: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub row: usize,
    pub rect: Rect,
    pub quick: [(Quick, Rect); 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Asked {
    pub rect: Rect,
    pub keep: Rect,
    pub clear: Rect,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct List {
    pub view: Rect,
    pub scrolled: f32,
    pub most: f32,
}

#[derive(Debug)]
pub struct Layout {
    pub card: Rect,
    pub field: Option<Rect>,
    pub sweep: Option<Rect>,
    pub asked: Option<Asked>,
    pub question: Option<Asked>,
    pub nothing: Option<Rect>,
    pub list: Option<List>,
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
    rows: Vec<f32>,
    pinned: usize,
    is_asked: bool,
    is_undoable: bool,
    is_noted: bool,
    scrolled: f32,
    edited: Option<usize>,
    grows: f32,
}

struct Placed {
    card: Rect,
    asked: Rect,
    nothing: Option<Rect>,
    list: Option<List>,
    undo: Option<Rect>,
    note: Option<Rect>,
}

#[derive(Clone, Debug)]
pub struct EditorPlace {
    frame: Frame,
    chosen: usize,
}

impl List {
    fn of(view: Rect, whole: f32, scrolled: f32, measure: &Measure) -> Self {
        let most = (whole - view.height).max(0.0) / measure.scale;

        Self {
            view,
            scrolled: scrolled.clamp(0.0, most),
            most,
        }
    }

    fn beside(&self, measure: &Measure) -> Rect {
        let wide = measure.of(BESIDE_THE_BAR).round();

        Rect {
            x: self.view.right() - wide,
            width: wide,
            ..self.view
        }
    }

    pub fn track(&self, measure: &Measure) -> Rect {
        const ABOVE: f32 = 4.0;
        const CLEAR_OF_THE_CORNER: f32 = 8.0;

        let above = measure.of(ABOVE).round();
        let below = measure.of(CLEAR_OF_THE_CORNER).round();
        let beside = self.beside(measure);

        Rect {
            y: beside.y + above,
            height: (beside.height - above - below).max(0.0),
            ..beside
        }
    }

    pub fn bar(&self, measure: &Measure) -> Option<Rect> {
        const LEAST: f32 = 32.0;

        let track = self.track(measure);
        let height = track.height;
        let most = measure.of(self.most);

        (most > 0.0).then(|| {
            let tall = (height * height / (height + most)).max(measure.of(LEAST));

            Rect {
                y: track.y + (height - tall) * self.scrolled / self.most,
                height: tall,
                ..track
            }
        })
    }
}

impl Frame {
    fn after(&self, row: usize) -> f32 {
        if row + 1 == self.rows.len() {
            0.0
        } else if row + 1 == self.pinned {
            BETWEEN_ROWS + AFTER_THE_PINNED
        } else {
            BETWEEN_ROWS
        }
    }

    fn above(&self, row: usize, measure: &Measure) -> f32 {
        let of = |length: f32| measure.of(length).round();

        let rows: f32 = self.rows[..row]
            .iter()
            .enumerate()
            .map(|(row, tall)| of(*tall) + of(self.after(row)))
            .sum();

        of(AROUND_THE_ROWS) + rows
    }

    fn placed(&self, whole: Rect, measure: &Measure) -> Placed {
        let of = |length: f32| measure.of(length).round();
        let when = |is_there: bool, tall: f32| if is_there { of(tall) } else { 0.0 };

        let rows = self.above(self.rows.len(), measure) + of(AROUND_THE_ROWS);
        let has_rows = !self.rows.is_empty();

        let above = of(HEAD) + when(self.is_asked, BETWEEN + ASKED + BETWEEN);
        let below =
            when(self.is_undoable, UNDO + BELOW) + when(self.is_noted, NOTE + BETWEEN_CARDS);

        let wanted = above + below + if has_rows { rows } else { of(NOTHING) };

        let tall = fitting(wanted / measure.scale, whole, measure);
        let size = (WIDE * self.grows, tall);
        let card = hung(self.hangs_at, self.opening, size, whole, measure);
        let room = (card.height - above - below).max(0.0);

        let within = Rect::new(
            card.x + of(BESIDE),
            card.y,
            card.width - 2.0 * of(BESIDE),
            0.0,
        );
        let asked = Rect {
            y: card.y + above - of(BETWEEN + ASKED),
            height: of(ASKED),
            ..within
        };
        let middle = Rect {
            y: card.y + above,
            height: room,
            ..card
        };

        let undo = self.is_undoable.then(|| Rect {
            y: middle.bottom(),
            height: of(UNDO),
            ..within
        });
        let note = self.is_noted.then(|| Rect {
            y: card.bottom() - of(BETWEEN_CARDS + NOTE),
            height: of(NOTE),
            ..within
        });

        let mut placed = Placed {
            card,
            asked,
            nothing: (!has_rows).then_some(middle),
            list: has_rows.then(|| List::of(middle, rows, self.scrolled, measure)),
            undo,
            note,
        };

        if let Some(row) = self.edited {
            self.brings_into_sight(row, &mut placed, measure);
        }

        placed
    }

    fn brings_into_sight(&self, row: usize, placed: &mut Placed, measure: &Measure) {
        const FADED: f32 = 22.0;

        let Some(rect) = self.row_in(row, placed, measure) else {
            return;
        };

        if let Some(list) = &mut placed.list {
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

        let list = placed.list?;
        let view = list.view;

        Some(Rect {
            x: view.x + of(AROUND_THE_ROWS),
            y: view.y + self.above(row, measure) - of(list.scrolled),
            width: view.width - 2.0 * of(AROUND_THE_ROWS),
            height: of(*self.rows.get(row)?),
        })
    }
}

impl EditorPlace {
    pub fn of(history: &History) -> Self {
        Self {
            frame: history.frame(),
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

        (row.x + of(BESIDE_THE_TEXT), row.y + of(open::TOP))
    }
}

impl History {
    pub fn is_empty_handed(&self) -> bool {
        self.kept.is_empty() && self.cleared.is_none()
    }

    pub const fn is_open(&self, row: usize) -> bool {
        row == self.chosen && self.edit.is_some()
    }

    fn row_tall(&self, row: usize) -> f32 {
        if self.is_open(row) {
            open::WHOLE_TALL
        } else {
            ROW
        }
    }

    fn frame(&self) -> Frame {
        Frame {
            hangs_at: self.hangs_at,
            opening: self.opening,
            rows: (0..self.count()).map(|row| self.row_tall(row)).collect(),
            pinned: self.pinned.len(),
            is_asked: self.asking.is_some(),
            is_undoable: self.cleared.is_some() && !self.is_searching(),
            is_noted: self.note.is_some(),
            scrolled: self.scrolled,
            edited: self.edit.is_some().then_some(self.chosen),
            grows: self.grows,
        }
    }

    pub fn guessed_tall(&self) -> f32 {
        HEAD + 2.0 * AROUND_THE_ROWS + (ROW + BETWEEN_ROWS) * self.count() as f32
    }

    pub fn laid(&self, whole: Rect, measure: &Measure) -> Layout {
        let of = |length: f32| measure.of(length).round();

        let mut laid = Layout {
            card: Rect::default(),
            field: None,
            sweep: None,
            asked: None,
            question: None,
            nothing: None,
            list: None,
            rows: Vec::new(),
            open: None,
            undo: None,
            note: None,
            preview: None,
        };

        if self.is_empty_handed() {
            let size = (EMPTY_WIDE * self.grows, EMPTY_TALL);

            laid.card = hung(self.hangs_at, EMPTY_TALL, size, whole, measure);
            return laid;
        }

        let frame = self.frame();
        let placed = frame.placed(whole, measure);

        laid.card = placed.card;
        laid.nothing = placed.nothing;
        laid.list = placed.list;
        laid.note = placed.note;
        self.lay_the_head(&mut laid, measure);

        let question = asked_in(placed.asked, measure);

        laid.asked = self.asking.is_some().then_some(question);
        laid.question = Some(question);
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
            let Some((rect, list)) = frame.row_in(row, &placed, measure).zip(placed.list) else {
                continue;
            };

            if rect.bottom() <= list.view.y || rect.y >= list.view.bottom() {
                continue;
            }

            laid.rows.push(Row {
                row,
                rect,
                quick: quick_in(rect, measure),
            });
        }

        laid.open = laid
            .rows
            .iter()
            .find(|row| self.is_open(row.row))
            .map(|row| Open::laid(row.row, row.rect, measure));
        laid.preview = self.looked_at_beside(laid.card, &laid.rows, whole, measure);
        laid
    }

    fn lay_the_head(&self, laid: &mut Layout, measure: &Measure) {
        const AROUND_THE_HEAD: f32 = 10.0;
        const SWEEP: f32 = 26.0;

        let of = |length: f32| measure.of(length).round();

        let head = Rect {
            x: laid.card.x + of(AROUND_THE_HEAD),
            width: laid.card.width - 2.0 * of(AROUND_THE_HEAD),
            height: of(HEAD),
            ..laid.card
        };

        laid.sweep = (self.field.text.is_empty() && self.can_be_swept()).then(|| {
            let side = of(SWEEP);

            Rect {
                x: head.right() - side,
                width: side,
                ..head
            }
            .centered(side, side)
        });
        laid.field = Some(Rect {
            width: head.width - laid.sweep.map_or(0.0, |sweep| sweep.width + of(BETWEEN)),
            ..head
        });
    }

    pub fn keep_in_sight(&mut self, whole: Rect, measure: &Measure) {
        let frame = self.frame();
        let mut placed = frame.placed(whole, measure);

        frame.brings_into_sight(self.chosen, &mut placed, measure);

        if let Some(list) = placed.list {
            self.scrolled = list.scrolled;
        }
    }
}

impl Layout {
    pub fn part_at(&self, (x, y): (f32, f32), measure: &Measure) -> Part {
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

        if is_on(self.sweep) {
            return Part::Sweep;
        }

        if let Some(list) = self.list
            && list.most > 0.0
            && list.beside(measure).holds(x, y)
        {
            return Part::Bar;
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
        let is_in_sight = self.list.is_some_and(|list| list.view.holds(x, y));
        let row = self
            .rows
            .iter()
            .find(|row| is_in_sight && row.rect.holds(x, y))?;

        if let Some(open) = self.open.as_ref().filter(|open| open.row == row.row) {
            return Some(if open.cancel.holds(x, y) {
                Part::Cancel
            } else if open.save.holds(x, y) {
                Part::Save
            } else if open.body.holds(x, y) {
                Part::Editor
            } else {
                Part::Card
            });
        }

        let quick = row.quick.iter().find(|(_, rect)| rect.holds(x, y));

        Some(quick.map_or(Part::Row(row.row), |(quick, _)| {
            Part::Quick(row.row, *quick)
        }))
    }
}

fn quick_in(row: Rect, measure: &Measure) -> [(Quick, Rect); 2] {
    const SIDE: f32 = 26.0;
    const FROM_THE_END: f32 = 4.0;
    const BETWEEN: f32 = 2.0;

    let side = measure.of(SIDE).round();
    let end = row.right() - measure.of(FROM_THE_END).round();

    let removes = Rect {
        x: end - side,
        width: side,
        ..row
    }
    .centered(side, side);
    let pins = removes.moved(-side - measure.of(BETWEEN).round(), 0.0);

    [(Quick::Pin, pins), (Quick::Remove, removes)]
}

fn asked_in(rect: Rect, measure: &Measure) -> Asked {
    let of = |length: f32| measure.of(length).round();

    let tall = of(28.0);
    let top = (rect.y + (rect.height - tall) / 2.0).round();
    let end = top - rect.y;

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

pub fn growth_of(settings: &Settings) -> f32 {
    const MOST: f32 = 1.5;

    (settings.text.share() as f32).clamp(1.0, MOST)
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

#[cfg(test)]
mod tests {
    use vde_toolkit::{
        config::{Settings, Text},
        widgets::{Measure, Rect},
    };

    use super::{asked_in, growth_of};

    #[test]
    fn the_card_grows_with_the_text_up_to_half_again_and_never_shrinks() {
        let growth_at = |size| {
            growth_of(&Settings {
                text: Text {
                    size,
                    ..Text::default()
                },
                ..Settings::default()
            })
        };

        assert_eq!(growth_at(0.7), 1.0);
        assert_eq!(growth_at(1.25), 1.25);
        assert_eq!(growth_at(2.0), 1.5);
        assert_eq!(growth_of(&Settings::default()), 1.0);
    }

    #[test]
    fn the_answers_in_the_question_have_the_same_gap_at_their_side_above_and_below() {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let rect = Rect::new(5.0, 40.0, 332.0, 52.0);

        let clear = asked_in(rect, &measure).clear;

        assert_eq!(clear.y - rect.y, rect.right() - clear.right());
        assert_eq!(rect.bottom() - clear.bottom(), rect.right() - clear.right());
    }
}

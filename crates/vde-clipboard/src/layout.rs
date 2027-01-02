mod look;
mod open;

use vde_toolkit::{
    config::Settings,
    widgets::{Measure, Rect, Size},
};
use vde_words::{common, spoken};

pub use self::{
    look::{AROUND as AROUND_A_LOOK, Body, LINE as LINE_OF_A_LOOK, Preview},
    open::{EDITOR, Open},
};
use crate::{
    days::Group,
    history::{History, Part, Quick},
    words,
};

pub const WIDE: f32 = 372.0;
pub const TALL: f32 = 520.0;
pub const AROUND: f32 = 10.0;
pub const INSIDE_A_ROW: f32 = 10.0;
pub const SIGN: f32 = 18.0;
pub const BESIDE_THE_TEXT: f32 = INSIDE_A_ROW + SIGN + 12.0;
pub const PICTURE: (f32, f32) = (150.0, 64.0);
const FIELD: f32 = 34.0;
const HEAD: f32 = AROUND + FIELD + 6.0;
const ABOVE_THE_LIST: f32 = 4.0;
const ROW: f32 = 38.0;
const PICTURED: f32 = 76.0;
const FIRST_HEADING: f32 = 26.0;
const HEADING: f32 = 32.0;
const ASKED: f32 = 100.0;
const BELOW_THE_QUESTION: f32 = 4.0;
const TOLD: f32 = 44.0;
const BUTTON: f32 = 30.0;
const IN_A_BUTTON: f32 = 13.0;
const BESIDE_THE_BAR: f32 = 10.0;
const EDGE: f32 = 8.0;
const BETWEEN: f32 = 8.0;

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
    pub field: Rect,
    pub end_of_the_field: Rect,
    pub asked: Option<Asked>,
    pub question: Asked,
    pub nothing: Option<Rect>,
    pub list: Option<List>,
    pub headings: Vec<(Group, Rect)>,
    pub rows: Vec<Row>,
    pub open: Option<Open>,
    pub told: Option<Rect>,
    pub undo: Option<Rect>,
    pub preview: Option<Preview>,
}

#[derive(Clone, Copy, Debug)]
enum Line {
    Heading(Group),
    Row(usize),
}

#[derive(Clone, Copy, Debug)]
struct Stands {
    line: Line,
    top: f32,
    tall: f32,
}

#[derive(Clone, Debug)]
pub struct Frame {
    hangs_at: (f32, f32),
    lines: Vec<Stands>,
    is_asked: bool,
    is_told: bool,
    scrolled: f32,
    edited: Option<usize>,
}

struct Placed {
    card: Rect,
    middle: Rect,
    list: Option<List>,
}

#[derive(Clone, Debug)]
pub struct EditorPlace {
    frame: Frame,
    chosen: usize,
    grows: f32,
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
        let wide = measure.of(BESIDE_THE_BAR);

        Rect {
            x: self.view.right() - wide,
            width: wide,
            ..self.view
        }
    }

    pub fn track(&self, measure: &Measure) -> Rect {
        const CLEAR_OF_THE_CORNER: f32 = 8.0;

        let above = measure.of(ABOVE_THE_LIST);
        let below = measure.of(CLEAR_OF_THE_CORNER);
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
    fn placed(&self, whole: Rect, measure: &Measure) -> Placed {
        let of = |length: f32| measure.of(length);
        let card = hung(self.hangs_at, (WIDE, TALL), whole, measure);

        let above = of(HEAD)
            + if self.is_asked {
                of(ABOVE_THE_LIST + ASKED + BELOW_THE_QUESTION)
            } else {
                0.0
            };
        let below = if self.is_told {
            of(ABOVE_THE_LIST + TOLD + AROUND)
        } else {
            0.0
        };

        let middle = Rect {
            y: card.y + above,
            height: (card.height - above - below).max(0.0),
            ..card
        };

        let list = self.lines.last().map(|last| {
            let tall = of(last.top + last.tall + AROUND);

            List::of(middle, tall, self.scrolled, measure)
        });
        let mut placed = Placed { card, middle, list };

        if let Some(row) = self.edited {
            self.brings_into_sight(row, &mut placed, measure);
        }

        placed
    }

    fn brings_into_sight(&self, row: usize, placed: &mut Placed, measure: &Measure) {
        const FADED: f32 = 22.0;

        let Some(list) = &mut placed.list else {
            return;
        };
        let Some(at) = self.lines.iter().position(|stands| stands.is_of(row)) else {
            return;
        };

        let stands = self.lines[at];
        let heading = at
            .checked_sub(1)
            .map(|before| self.lines[before])
            .filter(|before| matches!(before.line, Line::Heading(_)));
        let above = heading.map_or(stands.top, |heading| heading.top) - ABOVE_THE_LIST;
        let below = stands.top + stands.tall + FADED;
        let seen = list.view.height / measure.scale;

        list.scrolled = list
            .scrolled
            .clamp((below - seen).min(above).max(0.0), above.max(0.0))
            .min(list.most);
    }

    fn rect_of(stands: &Stands, list: &List, measure: &Measure) -> Rect {
        let aside = measure.of(AROUND);
        let top = measure.of(stands.top);

        Rect {
            x: list.view.x + aside,
            y: list.view.y + top - measure.of(list.scrolled),
            width: list.view.width - 2.0 * aside,
            height: measure.of(stands.top + stands.tall) - top,
        }
    }
}

impl Stands {
    fn is_of(&self, wanted: usize) -> bool {
        matches!(self.line, Line::Row(row) if row == wanted)
    }
}

impl EditorPlace {
    pub fn of(history: &History) -> Self {
        Self {
            frame: history.frame(),
            chosen: history.chosen,
            grows: history.grows,
        }
    }

    pub fn corner(&self, page: Rect, measure: &Measure) -> (f32, f32) {
        const AROUND_A_PAGE: f32 = 16.0;

        let whole = page.inset(-measure.of(AROUND_A_PAGE));
        let measure = larger(measure, self.grows);

        let placed = self.frame.placed(whole, &measure);

        let row = placed
            .list
            .zip(self.frame.lines.iter().find(|line| line.is_of(self.chosen)))
            .map_or(placed.card, |(list, stands)| {
                Frame::rect_of(stands, &list, &measure)
            });
        let open = Open::laid(self.chosen, row, &measure);

        (open.body.x, open.body.y)
    }
}

impl History {
    pub const fn is_open(&self, row: usize) -> bool {
        row == self.chosen && self.edit.is_some()
    }

    fn row_tall(&self, row: usize) -> f32 {
        let is_pictured = || self.at(row).is_some_and(|kept| kept.what.seen().is_some());

        if self.is_open(row) {
            open::WHOLE_TALL
        } else if is_pictured() {
            PICTURED
        } else {
            ROW
        }
    }

    fn frame(&self) -> Frame {
        let mut lines: Vec<Stands> = Vec::new();
        let mut group = None;
        let mut top = ABOVE_THE_LIST;

        let mut stand = |line: Line, tall: f32| {
            lines.push(Stands { line, top, tall });
            top += tall;
        };

        for row in 0..self.count() {
            let of_it = self.group_of(row);

            if let Some(new) = of_it.filter(|_| of_it != group) {
                let tall = if group.is_none() {
                    FIRST_HEADING
                } else {
                    HEADING
                };

                stand(Line::Heading(new), tall);
                group = of_it;
            }

            stand(Line::Row(row), self.row_tall(row));
        }

        let (x, y) = self.hangs_at;

        Frame {
            hangs_at: (x as f32 / self.grows, y as f32 / self.grows),
            lines,
            is_asked: self.asking.is_some(),
            is_told: self.offers_to_undo() || self.note.is_some(),
            scrolled: self.scrolled,
            edited: self.edit.is_some().then_some(self.chosen),
        }
    }

    pub fn offers_to_undo(&self) -> bool {
        self.cleared.is_some() && !self.is_searching()
    }

    pub fn laid(&self, whole: Rect, measure: &Measure) -> Layout {
        let of = |length: f32| measure.of(length);

        let frame = self.frame();
        let placed = frame.placed(whole, measure);
        let card = placed.card;

        let within = Rect {
            x: card.x + of(AROUND),
            width: card.width - 2.0 * of(AROUND),
            ..card
        };
        let field = Rect {
            y: card.y + of(AROUND),
            height: of(FIELD),
            ..within
        };
        let question = asked_in(
            Rect {
                y: card.y + of(HEAD + ABOVE_THE_LIST),
                height: of(ASKED),
                ..within
            },
            measure,
        );

        let told = frame.is_told.then(|| Rect {
            y: card.bottom() - of(AROUND + TOLD),
            height: of(TOLD),
            ..within
        });
        let undo = told.filter(|_| self.offers_to_undo()).map(|told| {
            let aside = ((told.height - of(BUTTON)) / 2.0).round();

            button_before(
                told.right() - aside,
                told.y + aside,
                (common::undo(), false),
                measure,
            )
        });

        let mut laid = Layout {
            card,
            field,
            end_of_the_field: end_of(field, measure),
            asked: self.asking.is_some().then_some(question),
            question,
            nothing: placed.list.is_none().then_some(placed.middle),
            list: placed.list,
            headings: Vec::new(),
            rows: Vec::new(),
            open: None,
            told,
            undo,
            preview: None,
        };

        if let Some(list) = placed.list {
            for stands in &frame.lines {
                let rect = Frame::rect_of(stands, &list, measure);

                if rect.bottom() <= list.view.y {
                    continue;
                }

                if rect.y >= list.view.bottom() {
                    break;
                }

                match stands.line {
                    Line::Heading(group) => laid.headings.push((group, rect)),
                    Line::Row(row) => laid.rows.push(Row {
                        row,
                        rect,
                        quick: quick_in(rect, measure),
                    }),
                }
            }
        }

        laid.open = laid
            .rows
            .iter()
            .find(|row| self.is_open(row.row))
            .map(|row| Open::laid(row.row, row.rect, measure));
        laid.preview = self.looked_at_beside(card, &laid.rows, whole, measure);
        laid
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
        if let Some(preview) = &self.preview {
            if preview.paste.holds(x, y) {
                return Part::PreviewPaste;
            }

            if preview.plain.is_some_and(|plain| plain.holds(x, y)) {
                return Part::PreviewPlain;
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

        if self.undo.is_some_and(|button| button.holds(x, y)) {
            return Part::Undo;
        }

        if self.end_of_the_field.holds(x, y) {
            return Part::EndOfTheField;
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

pub fn larger(measure: &Measure, by: f32) -> Measure {
    Measure {
        scale: measure.scale * by,
        ..measure.clone()
    }
}

pub fn end_of(field: Rect, measure: &Measure) -> Rect {
    const SIDE: f32 = 26.0;

    let aside = (field.height - measure.of(SIDE)) / 2.0;

    Rect {
        x: field.right() - field.height,
        width: field.height,
        ..field
    }
    .inset(aside)
}

fn button_before(right: f32, top: f32, (name, is_bold): (&str, bool), measure: &Measure) -> Rect {
    let wide = measure.width_as(Size::Plain, is_bold, name).ceil() + 2.0 * measure.of(IN_A_BUTTON);

    Rect::new(right - wide, top, wide, measure.of(BUTTON))
}

fn quick_in(row: Rect, measure: &Measure) -> [(Quick, Rect); 2] {
    const SIDE: f32 = 28.0;
    const FROM_THE_END: f32 = 4.0;

    let side = measure.of(SIDE);
    let end = row.right() - measure.of(FROM_THE_END);

    let removes = Rect {
        x: end - side,
        width: side,
        ..row
    }
    .centered(side, side);

    [
        (Quick::Pin, removes.moved(-side, 0.0)),
        (Quick::Remove, removes),
    ]
}

fn asked_in(rect: Rect, measure: &Measure) -> Asked {
    const INSIDE: f32 = 12.0;

    let inside = measure.of(INSIDE);
    let top = rect.bottom() - inside - measure.of(BUTTON);

    let clear = button_before(
        rect.right() - inside,
        top,
        (words::clear_all(), false),
        measure,
    );
    let keep = button_before(
        clear.x - measure.of(BETWEEN),
        top,
        (common::cancel(), false),
        measure,
    );

    Asked { rect, keep, clear }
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

pub fn hung((x, y): (f32, f32), (wide, tall): (f32, f32), whole: Rect, measure: &Measure) -> Rect {
    let of = |length: f32| measure.of(length);

    let edge = of(EDGE);
    let (right, bottom) = (whole.right() - edge, whole.bottom() - edge);
    let wide = of(wide).min(whole.width - 2.0 * edge);
    let tall = of(tall).min(whole.height - 2.0 * edge);
    let x = from_the_start(whole.x + of(x), whole, spoken().is_leftward());
    let y = whole.y + of(y);

    let left = if x + wide <= right { x } else { x - wide };
    let top = if y + tall <= bottom { y } else { y - tall };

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

    use super::{asked_in, end_of, growth_of, hung, larger};

    const WHOLE: Rect = Rect::new(0.0, 0.0, 1920.0, 1080.0);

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
    fn the_answers_in_the_question_have_the_same_gap_at_their_side_and_below() {
        for scale in [1.0, 1.25, 1.5] {
            let measure = Measure::like(scale, 8.0 * scale, 17.0 * scale);
            let rect = Rect::new(5.0, 40.0, 352.0 * scale, 100.0 * scale);

            let asked = asked_in(rect, &measure);

            assert_eq!(
                rect.bottom() - asked.clear.bottom(),
                rect.right() - asked.clear.right()
            );
            assert_eq!(asked.keep.bottom(), asked.clear.bottom());
        }
    }

    #[test]
    fn what_ends_the_field_is_as_far_from_its_side_as_from_above_and_below() {
        for scale in [1.0, 1.25, 1.5] {
            let measure = Measure::like(scale, 8.0, 17.0);
            let field = Rect::new(0.0, 0.0, 352.0, measure.of(34.0));

            let end = end_of(field, &measure);

            assert_eq!(field.right() - end.right(), end.y);
            assert_eq!(field.bottom() - end.bottom(), end.y);
        }
    }

    #[test]
    fn it_turns_to_the_other_side_of_the_pointer_where_there_is_no_room() {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let at = |at| {
            let card = hung(at, (372.0, 520.0), WHOLE, &measure);

            (card.x, card.y)
        };

        assert_eq!(at((300.0, 200.0)), (300.0, 200.0));
        assert_eq!(at((1800.0, 200.0)), (1428.0, 200.0));
        assert_eq!(at((300.0, 900.0)), (300.0, 380.0));
        assert_eq!(at((1800.0, 1000.0)), (1428.0, 480.0));
        assert_eq!(at((300.0, 560.0)), (300.0, 40.0));
    }

    #[test]
    fn larger_text_moves_nothing_away_from_the_pointer() {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let grown = larger(&measure, 1.5);

        let card = hung((200.0, 100.0), (372.0, 520.0), WHOLE, &grown);

        assert_eq!((card.x, card.y), (300.0, 150.0));
        assert_eq!((card.width, card.height), (558.0, 780.0));
    }
}

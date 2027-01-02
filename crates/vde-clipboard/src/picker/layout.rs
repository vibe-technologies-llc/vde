use vde_core::Rect as Lies;
use vde_toolkit::{
    wayland::Caret,
    widgets::{Measure, Rect},
};

use super::{
    Choice, Part, Picker, choices,
    shown::{COLUMNS, Line, Tab},
};
use crate::layout::{AROUND, WIDE, end_of, from_the_start, hung, larger};

pub const ABOVE_THE_LINES: f32 = 4.0;
pub const VIEW: f32 = TALL - HEAD - FOOT;
const TALL: f32 = 460.0;
const FIELD: f32 = 34.0;
const STRIP: f32 = 36.0;
const HEAD: f32 = AROUND + FIELD + 4.0 + STRIP;
const FOOT: f32 = 38.0;
const ROW: f32 = 40.0;
const EDGE: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpensAt {
    Pointer((i32, i32)),
    Caret(Caret),
    Window(Lies),
}

#[derive(Debug)]
pub struct TonesLaid {
    pub card: Rect,
    pub tones: Vec<Rect>,
    pub switch: Rect,
}

#[derive(Debug)]
pub struct Laid {
    pub card: Rect,
    pub field: Rect,
    pub end_of_the_field: Option<Rect>,
    pub strip: Rect,
    pub tabs: Vec<Rect>,
    pub view: Rect,
    pub lane: Rect,
    pub headings: Vec<(usize, Rect)>,
    pub letters: Vec<(char, Rect)>,
    pub cells: Vec<(usize, Rect)>,
    pub foot: Option<Rect>,
    pub tones: Option<TonesLaid>,
    pub scrolled: f32,
    pub most: f32,
}

impl OpensAt {
    pub fn of(caret: Option<Caret>, window: Option<Lies>, pointed: (i32, i32)) -> Self {
        caret
            .map(Self::Caret)
            .or_else(|| window.map(Self::Window))
            .unwrap_or(Self::Pointer(pointed))
    }

    fn card(self, whole: Rect, grows: f32, measure: &Measure) -> Rect {
        const BEFORE_THE_CARET: f32 = 30.0;
        const FROM_THE_LINE: f32 = 6.0;

        let of = |length: f32| measure.of(length);
        let at = |length: f32| measure.of(length / grows);
        let edge = of(EDGE);
        let (wide, tall) = (of(WIDE), of(TALL));

        let within = |left: f32, top: f32| {
            Rect::new(
                left.round()
                    .min(whole.right() - edge - wide)
                    .max(whole.x + edge),
                top.round()
                    .min(whole.bottom() - edge - tall)
                    .max(whole.y + edge),
                wide,
                tall,
            )
        };

        match self {
            Self::Pointer((x, y)) => hung(
                (x as f32 / grows, y as f32 / grows),
                (WIDE, TALL),
                whole,
                measure,
            ),

            Self::Window(Lies { origin, size }) => {
                let across = whole.x + at(origin.x as f32 + size.width as f32 / 2.0);
                let down = whole.y + at(origin.y as f32 + size.height as f32 / 2.0);
                let middle = from_the_start(across, whole, vde_words::spoken().is_leftward());

                within(middle - wide / 2.0, down - tall / 2.0)
            }

            Self::Caret(Caret { x, y, height, .. }) => {
                let above = whole.y + at(y as f32) - of(FROM_THE_LINE) - tall;
                let below = whole.y + at((y + height) as f32) + of(FROM_THE_LINE);

                let top = if below + tall <= whole.bottom() - edge || above < whole.y + edge {
                    below
                } else {
                    above
                };
                let caret = whole.x + at(x as f32);
                let left = from_the_start(caret, whole, vde_words::spoken().is_leftward())
                    - of(BEFORE_THE_CARET);

                within(left, top)
            }
        }
    }
}

impl Picker {
    pub fn laid(&self, whole: Rect, measure: &Measure) -> Laid {
        self.laid_by(whole, &larger(measure, self.grows))
    }

    pub fn laid_by(&self, whole: Rect, measure: &Measure) -> Laid {
        const TAB: f32 = 28.0;
        const LANE: f32 = 10.0;

        let of = |length: f32| measure.of(length);

        let card = self.opens_at.card(whole, self.grows, measure);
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
        let strip = Rect {
            y: card.y + of(HEAD) - of(STRIP),
            height: of(STRIP),
            ..within
        };

        let between = (strip.width - of(TAB)) / (Tab::ALL.len() - 1) as f32;
        let tabs: Vec<Rect> = (0..Tab::ALL.len())
            .map(|tab| Rect {
                x: (strip.x + between * tab as f32).round(),
                width: of(TAB),
                ..strip
            })
            .collect();
        let is_empty = self.shown().cells.is_empty();
        let view = Rect {
            y: card.y + of(HEAD),
            height: card.height - of(HEAD) - if is_empty { 0.0 } else { of(FOOT) },
            ..card
        };
        let most = self.most_scrolled();
        let scrolled = self.scrolled.clamp(0.0, most);
        let beyond = if self.glides { VIEW } else { 0.0 };

        let mut laid = Laid {
            card,
            field,
            end_of_the_field: (!self.field.text.is_empty()).then(|| end_of(field, measure)),
            strip,
            tabs,
            view,
            lane: Rect {
                x: view.right() - of(LANE),
                width: of(LANE),
                ..view
            },
            headings: Vec::new(),
            letters: Vec::new(),
            cells: Vec::new(),
            foot: (!is_empty).then(|| Rect {
                y: card.bottom() - of(FOOT),
                height: of(FOOT),
                ..card
            }),
            tones: None,
            scrolled,
            most,
        };
        let shown_from = view.y + of(ABOVE_THE_LINES) - of(scrolled);

        for (place, line) in self.shown().lines.iter().enumerate() {
            if line.top + line.tall + ABOVE_THE_LINES < scrolled - beyond {
                continue;
            }

            if line.top > scrolled + VIEW + beyond {
                break;
            }

            let row = Rect {
                y: shown_from + of(line.top),
                height: of(line.tall),
                ..within
            };
            let edge_of =
                |column: usize| row.x + (row.width * column as f32 / COLUMNS as f32).round();

            let cell = |column: usize| Rect {
                x: edge_of(column),
                width: edge_of(column + 1) - edge_of(column),
                ..row
            };

            match &line.line {
                Line::Heading(_) => laid.headings.push((place, row)),
                Line::Letters(Some(letter), _) => laid.letters.push((*letter, cell(0))),
                Line::Letters(None, _) | Line::Cells(_) | Line::Lately(_) => {}
            }

            laid.cells.extend(line.line.cells().map(|at| {
                let column = self.shown().cells[at].column.min(COLUMNS - 1);

                (at, cell(column))
            }));
        }

        laid.tones = self.toning.as_ref().and_then(|toning| {
            let (_, cell) = laid.cells.iter().find(|(at, _)| *at == toning.cell)?;

            let takes = self.cell(toning.cell)?.takes;

            Some(tones_beside(*cell, &choices(takes), &laid, of))
        });
        laid
    }
}

impl Laid {
    pub fn part_at(&self, x: f32, y: f32) -> Part {
        if let Some(tones) = &self.tones
            && tones.card.holds(x, y)
        {
            return if tones.switch.holds(x, y) {
                Part::ForEvery
            } else {
                tones
                    .tones
                    .iter()
                    .position(|tone| tone.holds(x, y))
                    .map_or(Part::Tones, Part::Tone)
            };
        }

        if !self.card.holds(x, y) {
            return Part::Outside;
        }

        if self.end_of_the_field.is_some_and(|end| end.holds(x, y)) {
            return Part::EndOfTheField;
        }

        if let Some(tab) = self.tabs.iter().position(|tab| tab.holds(x, y)) {
            return Part::Tab(tab);
        }

        if !self.view.holds(x, y) {
            return Part::Card;
        }

        if self.most > 0.0 && self.lane.holds(x, y) {
            return Part::Lane;
        }

        self.cells
            .iter()
            .find(|(_, cell)| cell.holds(x, y))
            .map_or(Part::Card, |(at, _)| Part::Cell(*at))
    }

    pub fn scrolled_at(&self, y: f32, tall: f32) -> f32 {
        let share = (y - self.view.y) / self.view.height.max(1.0);

        share * tall - VIEW / 2.0
    }
}

fn tones_beside(cell: Rect, choices: &[Choice], laid: &Laid, of: impl Fn(f32) -> f32) -> TonesLaid {
    const ASIDE: f32 = 6.0;
    const INSIDE: f32 = 6.0;
    const TONE: f32 = 53.0;
    const TONES_IN_A_ROW: f32 = 6.0;
    const ABOVE_THE_SWITCH: f32 = 4.0;
    const SWITCH: f32 = 36.0;

    let rows = choices
        .iter()
        .map(|choice| choice.row + 1)
        .max()
        .unwrap_or(1);
    let grid = ROW * rows as f32;
    let tall = of(INSIDE + grid + ABOVE_THE_SWITCH + SWITCH + INSIDE);
    let (above, below) = (cell.y - of(ASIDE) - tall, cell.bottom() + of(ASIDE));

    let top = if below + tall <= laid.card.bottom() {
        below
    } else if above >= laid.card.y {
        above
    } else {
        laid.card.bottom() - of(ASIDE) - tall
    };
    let card = Rect::new(
        laid.card.x + of(ASIDE),
        top,
        of(2.0 * INSIDE + TONE * TONES_IN_A_ROW),
        tall,
    );
    let tones = choices
        .iter()
        .map(|choice| {
            Rect::new(
                card.x + of(INSIDE + TONE * choice.column as f32),
                card.y + of(INSIDE + ROW * choice.row as f32),
                of(TONE),
                of(ROW),
            )
        })
        .collect();

    TonesLaid {
        card,
        tones,
        switch: Rect::new(
            card.x + of(INSIDE),
            card.bottom() - of(INSIDE + SWITCH),
            card.width - 2.0 * of(INSIDE),
            of(SWITCH),
        ),
    }
}

use vde_core::Rect as Lies;
use vde_toolkit::{
    wayland::Caret,
    widgets::{Measure, Rect},
};

use super::{
    Choice, Part, Picker, choices,
    shown::{COLUMNS, Line, Tab},
};
use crate::layout::{from_the_start, hung};

pub const VIEW: f32 = 266.0;
pub const FOOT: f32 = 36.0;
const WIDE: f32 = 340.0;
const HEAD: f32 = 79.0;
const TALL: f32 = HEAD + VIEW + FOOT;
const AT_THE_SIDES: f32 = 9.0;
const CELL: f32 = 40.0;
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
    pub tabs: Vec<Rect>,
    pub parting: Rect,
    pub view: Rect,
    pub lane: Rect,
    pub headings: Vec<(usize, Rect)>,
    pub letters: Vec<(char, Rect)>,
    pub cells: Vec<(usize, Rect)>,
    pub is_numbered: Option<usize>,
    pub foot: Rect,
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

        let of = |length: f32| measure.of(length).round();
        let (wide, tall) = (WIDE * grows, TALL * grows);

        match self {
            Self::Pointer((x, y)) => {
                hung((x as f32, y as f32), (wide, tall), whole, measure)
            }

            Self::Window(Lies { origin, size }) => {
                let edge = of(EDGE);
                let (wide, tall) = (of(wide), of(tall));
                let across = whole.x + of(origin.x as f32 + size.width as f32 / 2.0);
                let down = whole.y + of(origin.y as f32 + size.height as f32 / 2.0);
                let middle = from_the_start(across, whole, vde_words::spoken().is_leftward());

                Rect::new(
                    (middle - wide / 2.0)
                        .round()
                        .min(whole.right() - edge - wide)
                        .max(whole.x + edge),
                    (down - tall / 2.0)
                        .round()
                        .min(whole.bottom() - edge - tall)
                        .max(whole.y + edge),
                    wide,
                    tall,
                )
            }

            Self::Caret(Caret { x, y, height, .. }) => {
                let edge = of(EDGE);
                let (wide, tall) = (of(wide), of(tall));
                let (above, below) = (
                    whole.y + of(y as f32 - FROM_THE_LINE) - tall,
                    whole.y + of((y + height) as f32 + FROM_THE_LINE),
                );

                let top = if below + tall <= whole.bottom() - edge || above < whole.y + edge {
                    below
                } else {
                    above
                };
                let caret = whole.x + of(x as f32);
                let left = from_the_start(caret, whole, vde_words::spoken().is_leftward())
                    - of(BEFORE_THE_CARET);

                Rect::new(
                    left.min(whole.right() - edge - wide).max(whole.x + edge),
                    top.min(whole.bottom() - edge - tall).max(whole.y + edge),
                    wide,
                    tall,
                )
            }
        }
    }
}

impl Picker {
    pub fn laid(&self, whole: Rect, measure: &Measure) -> Laid {
        const TAB: f32 = 28.0;
        const PARTING: f32 = 10.0;
        const LANE: f32 = 10.0;

        let of = |length: f32| measure.of(length * self.grows).round();

        let card = self.opens_at.card(whole, self.grows, measure);
        let side = of(AT_THE_SIDES);

        let field = Rect::new(
            card.x + side,
            card.y + of(8.0),
            card.width - 2.0 * side,
            of(32.0),
        );
        let symbols = Tab::ALL
            .iter()
            .position(|tab| *tab == Tab::Symbols)
            .unwrap_or(0);
        let strip = card.y + of(46.0);

        let tabs: Vec<Rect> = (0..Tab::ALL.len())
            .map(|tab| {
                let after_the_line = if tab >= symbols { PARTING } else { 0.0 };

                Rect::new(
                    field.x + of(TAB * tab as f32 + after_the_line),
                    strip,
                    of(TAB),
                    of(TAB),
                )
            })
            .collect();
        let parting = Rect::new(
            field.x + of(TAB * symbols as f32 + PARTING / 2.0),
            strip + of(6.0),
            of(1.0).max(1.0),
            of(16.0),
        );
        let view = Rect::new(card.x, card.y + of(HEAD), card.width, of(VIEW));
        let most = self.most_scrolled();
        let scrolled = self.scrolled.clamp(0.0, most);
        let beyond = if self.glides { VIEW } else { 0.0 };

        let mut laid = Laid {
            card,
            field,
            tabs,
            parting,
            view,
            lane: Rect {
                x: view.right() - of(LANE),
                width: of(LANE),
                ..view
            },
            headings: Vec::new(),
            letters: Vec::new(),
            cells: Vec::new(),
            is_numbered: None,
            foot: Rect::new(card.x, card.bottom() - of(FOOT), card.width, of(FOOT)),
            tones: None,
            scrolled,
            most,
        };

        for (place, line) in self.shown().lines.iter().enumerate() {
            if line.top + line.tall < scrolled - beyond {
                continue;
            }

            if line.top > scrolled + VIEW + beyond {
                break;
            }

            let row = Rect::new(
                field.x,
                view.y + of(line.top - scrolled),
                field.width,
                of(line.tall),
            );
            let cell = |column: usize| Rect {
                x: row.x + of(CELL * column as f32),
                width: of(CELL),
                ..row
            };

            match &line.line {
                Line::Heading(_) => laid.headings.push((place, row)),
                Line::Numbered(cells) => laid.is_numbered = Some(cells.end),
                Line::Letters(Some(letter), _) => laid.letters.push((*letter, cell(0))),
                Line::Letters(None, _) | Line::Cells(_) => {}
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
    const ABOVE_THE_TONES: f32 = 4.0;
    const UNDER_THE_TONES: f32 = 36.0;
    const TONE: f32 = 52.0;
    const INSIDE: f32 = 5.0;

    let rows = choices
        .iter()
        .map(|choice| choice.row + 1)
        .max()
        .unwrap_or(1);
    let grid = CELL * rows as f32;
    let tall = of(ABOVE_THE_TONES + grid + UNDER_THE_TONES);
    let (above, below) = (cell.y - tall, cell.bottom());

    let top = if above >= laid.view.y {
        above
    } else if rows == 1 || below + tall <= laid.card.bottom() {
        below
    } else if above >= laid.card.y {
        above
    } else {
        laid.card.bottom() - of(INSIDE) - tall
    };
    let card = Rect::new(laid.field.x - of(1.0), top, of(322.0), tall);
    let tones = choices
        .iter()
        .map(|choice| {
            Rect::new(
                card.x + of(INSIDE + TONE * choice.column as f32),
                card.y + of(ABOVE_THE_TONES + CELL * choice.row as f32),
                of(TONE),
                of(CELL),
            )
        })
        .collect();
    let switch = card.y + of(ABOVE_THE_TONES + grid + 1.0);

    TonesLaid {
        card,
        tones,
        switch: Rect::new(card.x, switch, card.width, card.bottom() - switch),
    }
}

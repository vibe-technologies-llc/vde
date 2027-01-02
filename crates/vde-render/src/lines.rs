use std::{collections::HashMap, mem, ops::Range, rc::Rc};

use vde_color::Matrix;
use vde_core::{Columns, Point, Rgb};
use vde_text::Voice;
use vde_widgets::SetLine;

use crate::{
    cells::set::{SetInk, SetRow},
    letters::MarkId,
    sketched::Ink,
};

const LETTERS_KEPT: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Way {
    Whole,
    InCells { width: f32 },
    InColumns(Columns),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Dyes<'a> {
    pub line: &'a SetLine,
    pub behind: Rgb,
    pub into_light: &'a Matrix,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked<'a> {
    pub text: &'a str,
    pub voice: &'a Voice,
    pub way: Way,
    pub left: f32,
    pub top: f32,
    pub dyes: Option<Dyes<'a>>,
}

#[derive(Debug, PartialEq)]
struct Dyed {
    colour: Rgb,
    inks: Box<[(Range<usize>, Rgb)]>,
    behind: Rgb,
    into_light: Matrix,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Moves {
    pub across_as_far_as: Option<f32>,
    pub down: bool,
}

#[derive(Debug)]
struct Kept {
    voice: Voice,
    way: Way,
    moves: Moves,
    left: u32,
    top: u32,
    dyed: Option<Dyed>,
    row: Rc<SetRow>,
    is_used: bool,
}

#[derive(Debug)]
pub(crate) struct KeptLines {
    written: u64,
    lines: HashMap<Box<str>, Vec<Kept>>,
    icons: HashMap<MarkId, Rc<SetRow>>,
    letters: usize,
    most: usize,
    #[cfg(test)]
    times_set: usize,
}

impl Dyed {
    fn is_by(&self, dyes: &Dyes<'_>) -> bool {
        self.colour == dyes.line.colour
            && self.behind == dyes.behind
            && *self.inks == *dyes.line.inks
            && self.into_light == *dyes.into_light
    }
}

impl From<Dyes<'_>> for Dyed {
    fn from(dyes: Dyes<'_>) -> Self {
        Self {
            colour: dyes.line.colour,
            inks: dyes.line.inks.as_slice().into(),
            behind: dyes.behind,
            into_light: *dyes.into_light,
        }
    }
}

impl Kept {
    fn is_for(&self, asked: &Asked<'_>) -> bool {
        let is_near_enough = self
            .moves
            .across_as_far_as
            .is_some_and(|farthest| asked.left.abs() <= farthest);

        (is_near_enough || self.left == asked.left.to_bits())
            && (self.moves.down || self.top == asked.top.to_bits())
            && self.way == asked.way
            && self.voice == *asked.voice
            && match (&self.dyed, &asked.dyes) {
                (Some(dyed), Some(dyes)) => dyed.is_by(dyes),
                (None, None) => true,
                _ => false,
            }
    }

    fn weight(&self) -> usize {
        self.row.inks.len().max(1)
    }
}

impl Default for KeptLines {
    fn default() -> Self {
        Self {
            written: 0,
            lines: HashMap::new(),
            icons: HashMap::new(),
            letters: 0,
            most: LETTERS_KEPT,
            #[cfg(test)]
            times_set: 0,
        }
    }
}

impl KeptLines {
    pub fn are_written_as(&mut self, written: u64) {
        if self.written != written {
            *self = Self {
                written,
                ..Self::default()
            };
        }
    }

    pub fn line(&mut self, asked: &Asked<'_>) -> Option<Rc<SetRow>> {
        let kept = self
            .lines
            .get_mut(asked.text)?
            .iter_mut()
            .find(|kept| kept.is_for(asked))?;

        kept.is_used = true;
        Some(Rc::clone(&kept.row))
    }

    pub fn keep(&mut self, asked: &Asked<'_>, row: &Rc<SetRow>, moves: Moves) {
        let kept = Kept {
            voice: asked.voice.clone(),
            way: asked.way,
            moves,
            left: asked.left.to_bits(),
            top: asked.top.to_bits(),
            dyed: asked.dyes.map(Dyed::from),
            row: Rc::clone(row),
            is_used: true,
        };

        self.letters += kept.weight();

        #[cfg(test)]
        {
            self.times_set += 1;
        }

        match self.lines.get_mut(asked.text) {
            Some(known) => known.push(kept),

            None => {
                self.lines.insert(Box::from(asked.text), vec![kept]);
            }
        }

        if self.letters > self.most {
            self.forget_what_is_not_used();
        }
    }

    #[cfg(test)]
    pub const fn times_set(&self) -> usize {
        self.times_set
    }

    fn forget_what_is_not_used(&mut self) {
        self.letters = 0;
        self.lines.retain(|_, known| {
            known.retain_mut(|kept| mem::take(&mut kept.is_used));
            self.letters += known.iter().map(Kept::weight).sum::<usize>();
            !known.is_empty()
        });
        self.most = self.letters + LETTERS_KEPT;
    }

    pub fn icon(&mut self, mark: MarkId) -> Rc<SetRow> {
        const MOST_KEPT: usize = 512;

        if self.icons.len() >= MOST_KEPT {
            self.icons.clear();
        }

        let row = self.icons.entry(mark).or_insert_with(|| {
            Rc::new(SetRow::of(vec![SetInk {
                mark,
                at: Point::default(),
                column: 0,
                ink: Ink::default(),
            }]))
        });

        Rc::clone(row)
    }
}

#[cfg(test)]
mod tests {
    use std::{rc::Rc, sync::Arc};

    use vde_color::Matrix;
    use vde_core::{Columns, Point, Rgb};
    use vde_text::{Family, Voice};
    use vde_widgets::{Icon, RowFont, SetLine};

    use super::{Asked, Dyes, KeptLines, LETTERS_KEPT, Moves, Way};
    use crate::{
        cells::set::{SetInk, SetRow},
        letters::{Mark, Marks},
        sketched::Ink,
    };

    const COLUMNS: Columns = Columns {
        width: 8.0,
        tab: 4,
        are_kept: true,
        is_leftward: false,
    };

    const NOWHERE: Moves = Moves {
        across_as_far_as: None,
        down: false,
    };
    const DOWN: Moves = Moves {
        down: true,
        ..NOWHERE
    };

    fn row(letters: usize) -> Rc<SetRow> {
        let ink = SetInk {
            mark: Marks::default().id_of(Mark::Icon(Icon::Close, 1)),
            at: Point::default(),
            column: 0,
            ink: Ink::default(),
        };

        Rc::new(SetRow::of(vec![ink; letters]))
    }

    #[test]
    fn a_line_is_known_again_only_as_it_was_written() {
        let voice = Voice::of(Family::Interface, 13.0);
        let bold = voice.clone().bold_if(true);
        let asked = Asked {
            text: "words",
            voice: &voice,
            way: Way::Whole,
            left: 4.0,
            top: 9.0,
            dyes: None,
        };
        let set = row(5);
        let mut lines = KeptLines::default();

        lines.keep(&asked, &set, DOWN);

        let mut is_known = |asked: &Asked<'_>| lines.line(asked).is_some();

        assert!(is_known(&asked));
        assert!(is_known(&Asked { top: 50.0, ..asked }));
        assert!(!is_known(&Asked {
            text: "word",
            ..asked
        }));
        assert!(!is_known(&Asked { left: 5.0, ..asked }));
        assert!(!is_known(&Asked {
            voice: &bold,
            ..asked
        }));
        assert!(!is_known(&Asked {
            way: Way::InCells { width: 8.0 },
            ..asked
        }));
        assert!(!is_known(&Asked {
            way: Way::InColumns(COLUMNS),
            ..asked
        }));
    }

    #[test]
    fn a_line_whose_marks_leave_the_baseline_is_known_again_only_where_it_stood() {
        let voice = Voice::of(Family::Interface, 13.0);
        let asked = Asked {
            text: "words",
            voice: &voice,
            way: Way::Whole,
            left: 4.0,
            top: 9.0,
            dyes: None,
        };
        let mut lines = KeptLines::default();

        lines.keep(&asked, &row(5), NOWHERE);

        assert!(lines.line(&asked).is_some());
        assert!(lines.line(&Asked { top: 50.0, ..asked }).is_none());
    }

    #[test]
    fn a_line_whose_marks_stay_the_same_is_known_again_as_far_as_they_do() {
        let voice = Voice::of(Family::Interface, 13.0);
        let asked = Asked {
            text: "words",
            voice: &voice,
            way: Way::Whole,
            left: 4.0,
            top: 9.0,
            dyes: None,
        };
        let moves = Moves {
            across_as_far_as: Some(4000.0),
            ..DOWN
        };
        let mut lines = KeptLines::default();

        lines.keep(&asked, &row(5), moves);

        let mut is_known_at = |left| lines.line(&Asked { left, ..asked }).is_some();

        assert!(is_known_at(-700.0));
        assert!(is_known_at(4000.0));
        assert!(!is_known_at(4001.0));
    }

    #[test]
    fn a_line_in_other_colours_is_another() {
        let voice = Voice::of(Family::Fixed, 13.0);
        let line = SetLine {
            text: Arc::from("words"),
            font: RowFont::Interface,
            columns: COLUMNS,
            colour: Rgb::new(1, 2, 3),
            inks: vec![(0..2, Rgb::new(4, 5, 6))],
            is_bold: false,
        };
        let recoloured = SetLine {
            inks: vec![(0..3, Rgb::new(4, 5, 6))],
            ..line.clone()
        };
        let into_light = Matrix::diagonal([1.0; 3]);
        let into_other_light = Matrix::diagonal([0.5; 3]);

        let dyes = Dyes {
            line: &line,
            behind: Rgb::new(0, 0, 0),
            into_light: &into_light,
        };
        let asked = |dyes| Asked {
            text: &line.text,
            voice: &voice,
            way: Way::InColumns(COLUMNS),
            left: 0.0,
            top: 0.0,
            dyes: Some(dyes),
        };
        let mut lines = KeptLines::default();

        lines.keep(&asked(dyes), &row(5), DOWN);

        assert!(lines.line(&asked(dyes)).is_some());

        for other in [
            Dyes {
                line: &recoloured,
                ..dyes
            },
            Dyes {
                behind: Rgb::new(9, 9, 9),
                ..dyes
            },
            Dyes {
                into_light: &into_other_light,
                ..dyes
            },
        ] {
            assert!(lines.line(&asked(other)).is_none());
        }
    }

    #[test]
    fn lines_nobody_draws_any_more_are_forgotten_and_those_in_use_stay() {
        const LETTERS: usize = 64;

        let voice = Voice::of(Family::Interface, 13.0);
        let asked = |text| Asked {
            text,
            voice: &voice,
            way: Way::Whole,
            left: 0.0,
            top: 0.0,
            dyes: None,
        };
        let names: Vec<String> = (0..10 * LETTERS_KEPT / LETTERS)
            .map(|nth| nth.to_string())
            .collect();
        let set = row(LETTERS);
        let mut lines = KeptLines::default();

        lines.keep(&asked("in use"), &set, DOWN);

        for name in &names {
            lines.keep(&asked(name), &set, DOWN);

            assert!(lines.line(&asked("in use")).is_some());
            assert!(lines.letters <= 2 * (LETTERS_KEPT + LETTERS));
        }

        assert!(lines.line(&asked("0")).is_none());
    }

    #[test]
    fn what_was_written_in_another_font_is_forgotten() {
        let voice = Voice::of(Family::Interface, 13.0);
        let asked = Asked {
            text: "words",
            voice: &voice,
            way: Way::Whole,
            left: 0.0,
            top: 0.0,
            dyes: None,
        };
        let mut lines = KeptLines::default();

        lines.keep(&asked, &row(5), DOWN);
        lines.are_written_as(0);

        assert!(lines.line(&asked).is_some());

        lines.are_written_as(1);

        assert!(lines.line(&asked).is_none());
    }
}

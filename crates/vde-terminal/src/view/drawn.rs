use std::{rc::Rc, time::Duration};

use vde_core::Rgb;
use vde_toolkit::{
    GridLaid, GridPen,
    render::Cells,
    theme::{Wear, luminance, mixed},
    widgets::{Ink, Landing, Lettered, Rect, Shape, Sketch, Word},
};
use vde_vt::{Colours, Ended};

use crate::{app::lasted, cells::Dress, labels::Label, words};

const AT_THE_END: f32 = 12.0;

#[derive(Clone)]
pub struct Said {
    pub cells: Rc<Cells>,
    pub ended: Rc<[(usize, Ended)]>,
    pub labels: Rc<[Label]>,
    pub first_line: u64,
    pub found: Vec<f32>,
    pub found_here: Option<f32>,
    pub landing: Option<Landing>,
    pub steps_back: bool,
    pub covered_by: f32,
    pub dress: Rc<Dress>,
}

#[derive(Clone, Copy)]
struct Tones {
    ground: Rgb,
    letters: Rgb,
    quiet: Rgb,
    danger: Rgb,
}

impl Tones {
    fn of(colours: &Colours, wear: &Wear) -> Self {
        const QUIET: f32 = 0.45;
        const RED: usize = 1;

        let ground = colours.background;

        if ground == wear.ground {
            return Self {
                ground,
                letters: colours.foreground,
                quiet: wear.faint,
                danger: wear.danger,
            };
        }

        Self {
            ground,
            letters: colours.foreground,
            quiet: mixed(colours.foreground, ground, QUIET),
            danger: colours.indexed[RED],
        }
    }

    fn step_back(self, share: f32, laid: GridLaid, on: &mut Sketch<'_>) {
        const LEAST_APART: f32 = 0.01;

        let [letters, ground, wanted] = [
            self.letters,
            self.ground,
            mixed(self.letters, self.ground, share),
        ]
        .map(luminance);

        let apart = letters - ground;

        let covers = if apart.abs() < LEAST_APART {
            share
        } else {
            (letters - wanted) / apart
        };

        on.faded(laid.whole, self.ground, covers, 0.0);
    }
}

pub fn over(said: Said) -> GridPen {
    const STEPPED_BACK: f32 = 0.38;

    Rc::new(move |laid, on| {
        let tones = Tones::of(&said.dress.colours, &said.dress.wear);

        say_how_it_went(&said, tones, laid, on);
        hide_what_is_half_covered(said.covered_by, tones.ground, laid, on);
        mark_what_was_found(&said, laid, on);

        if !said.labels.is_empty() {
            letter_the_links(&said, tones, laid, on);
        } else if said.steps_back {
            tones.step_back(STEPPED_BACK, laid, on);
        }

        if let Some(landing) = said.landing {
            let side = match landing {
                Landing::Beside(_, side) => Some(side),
                Landing::InPlaceOf(_) => None,
            };

            Landing::draw(side.map_or(laid.whole, |side| side.half_of(laid.whole)), on);
        }
    })
}

pub fn beneath(
    first_line: u64,
    dress: &Dress,
    lines: impl Fn() -> Option<std::ops::RangeInclusive<u64>> + 'static,
) -> GridPen {
    const TINTED_BY: f32 = 0.03;
    const FROM_THE_EDGE: f32 = 4.0;
    const WIDE: f32 = 2.0;

    let tint = mixed(
        dress.colours.background,
        dress.colours.foreground,
        TINTED_BY,
    );
    let accent = dress.wear.accent;

    Rc::new(move |laid, on| {
        if !laid.has_its_menu_open {
            return;
        }

        let Some(lines) = lines() else {
            return;
        };
        let row = |line: u64| {
            let down = line as f32 - first_line as f32;

            laid.rows.y + down * laid.cell.1 - laid.shift
        };

        let (top, bottom) = (row(*lines.start()), row(*lines.end() + 1));
        let inset = on.of(WIDE);

        on.fill(
            Rect {
                y: top,
                height: bottom - top,
                ..laid.whole
            },
            tint,
            0.0,
        );
        on.fill(
            Rect::new(
                laid.whole.x + on.of(FROM_THE_EDGE).round(),
                top + inset,
                inset.round().max(1.0),
                (bottom - top - 2.0 * inset).max(0.0),
            ),
            accent,
            inset / 2.0,
        );
    })
}

pub fn in_words(ended: Ended) -> Option<(String, bool)> {
    const INTERRUPTED: i32 = 130;
    const NOBODY_LISTENED: i32 = 141;
    const WORTH_SAYING: Duration = Duration::from_secs(2);
    const COUNTS: Duration = Duration::from_secs(1);

    let took = Duration::from_millis(u64::from(ended.tenths) * 100);
    let has_failed = !matches!(ended.code, 0 | INTERRUPTED | NOBODY_LISTENED);

    if has_failed {
        let said = if took < COUNTS {
            words::failed().to_owned()
        } else {
            words::failed_after(lasted(took))
        };

        return Some((said, true));
    }

    (took >= WORTH_SAYING).then(|| (lasted(took), false))
}

fn say_how_it_went(said: &Said, tones: Tones, laid: GridLaid, on: &mut Sketch<'_>) {
    const BEFORE_IT: f32 = 16.0;

    let right = laid.whole.right() - on.of(AT_THE_END);

    for (place, ended) in said.ended.iter() {
        let Some((text, has_failed)) = in_words(*ended) else {
            continue;
        };
        let written = said
            .cells
            .rows
            .get(*place)
            .and_then(|row| row.letters.last())
            .map_or(0, |last| last.columns.end);
        let row = laid.row(*place);
        let wide = on
            .measure
            .width_as(vde_toolkit::widgets::Size::Small, false, &text);

        let is_in_the_way =
            row.x + f32::from(written) * laid.cell.0 + on.of(BEFORE_IT) > right - wide;

        if is_in_the_way {
            continue;
        }

        let colour = if has_failed {
            tones.danger
        } else {
            tones.quiet
        };

        on.left(
            Rect {
                x: right - wide,
                width: wide,
                ..row
            },
            &text,
            Ink::of(colour, tones.ground).small(),
        );
    }
}

fn hide_what_is_half_covered(by: f32, ground: Rgb, laid: GridLaid, on: &mut Sketch<'_>) {
    if by <= 0.0 {
        return;
    }

    let edge = laid.whole.y + on.of(by);
    let first = laid.rows.y - laid.shift;

    let rows = ((edge - first) / laid.cell.1).ceil().max(0.0);
    let begins = first + rows * laid.cell.1;

    if rows > 0.0 && begins > edge {
        on.fill(
            Rect {
                y: edge,
                height: begins - edge,
                ..laid.whole
            },
            ground,
            0.0,
        );
    }
}

fn mark_what_was_found(said: &Said, laid: GridLaid, on: &mut Sketch<'_>) {
    const WIDE: f32 = 6.0;
    const TALL: f32 = 3.0;
    const FROM_THE_EDGE: f32 = 3.0;
    const OTHERS_BY: f32 = 0.6;

    let (wide, tall) = (on.of(WIDE).round(), on.of(TALL).round());
    let accent = said.dress.wear.accent;
    let others = mixed(said.dress.colours.background, accent, OTHERS_BY);

    let mark = |at: f32| {
        Rect::new(
            laid.whole.right() - on.of(FROM_THE_EDGE) - wide,
            (laid.whole.y + at * (laid.whole.height - tall)).round(),
            wide,
            tall,
        )
    };

    let all: Vec<(Rect, Rgb)> = said
        .found
        .iter()
        .map(|at| (mark(*at), others))
        .chain(said.found_here.map(|at| (mark(at), accent)))
        .collect();

    for (rect, colour) in all {
        on.fill(rect, colour, tall / 2.0);
    }
}

fn letter_the_links(said: &Said, tones: Tones, laid: GridLaid, on: &mut Sketch<'_>) {
    const DIMMED_BY: f32 = 0.5;
    const BESIDE: f32 = 4.0;
    const ABOVE: f32 = 1.0;
    const CORNER: f32 = 4.0;
    const TYPED_BY: f32 = 0.6;

    let wear = &said.dress.wear;
    let (wide, tall) = laid.cell;
    let beside = on.of(BESIDE).round();
    let above = on.of(ABOVE).round();

    tones.step_back(DIMMED_BY, laid, on);

    for label in said.labels.iter() {
        let Some(row) = label
            .line
            .checked_sub(said.first_line)
            .and_then(|row| usize::try_from(row).ok())
            .filter(|row| *row < said.cells.rows.len())
        else {
            continue;
        };
        let row = laid.row(row);
        let width = label.text.len() as f32 * wide + 2.0 * beside;

        let left = (row.x + f32::from(label.column) * wide - beside / 2.0)
            .min(laid.whole.right() - width)
            .max(laid.whole.x);

        on.fill(
            Rect::new(left, row.y + above, width, tall - above),
            wear.accent,
            on.of(CORNER),
        );

        let words = label
            .text
            .to_uppercase()
            .chars()
            .enumerate()
            .map(|(column, letter)| Word {
                row: 0,
                column,
                text: letter.to_string(),
                colour: if column < label.typed {
                    mixed(wear.on_accent, wear.accent, TYPED_BY)
                } else {
                    wear.on_accent
                },
                is_bold: true,
            })
            .collect();

        write_in_cells(
            words,
            &said.dress.lettered,
            (Rect::new(left + beside, row.y, width, 0.0), wear.accent),
            on,
        );
    }
}

pub fn write_in_cells(
    words: Vec<Word>,
    lettered: &Lettered,
    (rect, behind): (Rect, Rgb),
    on: &mut Sketch<'_>,
) {
    on.shapes.push(Shape::Specimen {
        rect,
        words,
        lettered: lettered.clone(),
        behind,
        opacity: 1.0,
    });
}

#[cfg(test)]
mod tests {
    use vde_vt::Ended;

    use super::in_words;

    fn said(code: i32, tenths: u32) -> Option<(String, bool)> {
        in_words(Ended { code, tenths })
    }

    #[test]
    fn a_command_says_how_long_it_took_or_that_it_failed_in_one_quiet_word() {
        assert_eq!(said(0, 3), None);
        assert_eq!(said(0, 380), Some(("38 s".to_owned(), false)));
        assert_eq!(said(1, 60), Some(("Failed · 6 s".to_owned(), true)));
        assert_eq!(said(127, 1), Some(("Failed".to_owned(), true)));
    }

    #[test]
    fn a_command_that_was_interrupted_did_not_fail() {
        assert_eq!(said(130, 5), None);
        assert_eq!(said(130, 50), Some(("5 s".to_owned(), false)));
        assert_eq!(said(141, 1), None);
    }
}

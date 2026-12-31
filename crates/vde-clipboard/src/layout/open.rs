use vde_core::{Picture, Rgb, Size as Extent};
use vde_toolkit::{
    syntax::Language,
    widgets::{Measure, Rect, Size},
};
use vde_words::common;

use crate::{
    history::{Deed, History},
    kept::Kept,
    kind::{Sort, What, Written},
};

pub const NAME: f32 = 24.0;
pub const WELL: f32 = 6.0;
pub const WELL_BESIDE: f32 = 8.0;
pub const SWATCH: f32 = 44.0;
pub const EDITOR: f32 = 170.0;
pub const TOP: f32 = 34.0;
pub const BESIDE_THE_TEXT: f32 = 50.0;
pub const NAME_AFTER_ITS_ICON: f32 = 24.0;
const AFTER_THE_TEXT: f32 = 8.0;
const AROUND_A_PICTURE: f32 = 6.0;
const ABOVE_THE_BUTTONS: f32 = 6.0;
const BUTTON: f32 = 28.0;
const BELOW_THE_BUTTONS: f32 = 6.0;
const MOST_LINES: usize = 5;

#[derive(Debug)]
pub enum Shows {
    Words(Vec<String>),
    Link(Vec<String>),
    Code(Language, Vec<String>),
    Files {
        names: Vec<Vec<String>>,
        more: usize,
    },
    Picture(Picture, Extent),
    Colour(Rgb),
    Editor,
}

#[derive(Debug)]
pub struct Contents {
    pub shows: Shows,
    pub is_cut: bool,
    tall: f32,
}

#[derive(Debug)]
pub struct Open {
    pub row: usize,
    pub rect: Rect,
    pub top: Rect,
    pub body: Rect,
    pub contents: Contents,
    pub buttons: Vec<(Deed, Rect)>,
    pub answers: Option<(Rect, Rect)>,
}

impl Contents {
    pub fn of(history: &History, kept: &Kept, wide: f32, measure: &Measure) -> Self {
        let across = wide - measure.of(BESIDE_THE_TEXT + AFTER_THE_TEXT).round();

        if history.edit.is_some() {
            return Self::of_an_editor();
        }

        match &*kept.what {
            What::Text(written) => Self::of_text(written, &history.words(), across, measure),
            What::Files { names, count, .. } => Self::of_files(names, *count, across, measure),

            What::Picture {
                seen: Some(seen),
                size,
            } => {
                let wide = wide - 2.0 * measure.of(AROUND_A_PICTURE);

                Self {
                    tall: tall_of_a_picture(&seen.large, wide, measure),
                    shows: Shows::Picture(seen.large.clone(), *size),
                    is_cut: false,
                }
            }

            What::Picture { seen: None, .. } | What::Other { .. } => {
                Self::of_words(vec![kept.what.name()], false, measure)
            }
        }
    }

    pub const fn of_an_editor() -> Self {
        Self {
            shows: Shows::Editor,
            is_cut: false,
            tall: EDITOR,
        }
    }

    fn of_words(lines: Vec<String>, is_cut: bool, measure: &Measure) -> Self {
        Self {
            tall: line_tall(measure) * lines.len() as f32,
            shows: Shows::Words(lines),
            is_cut,
        }
    }

    fn of_text(written: &Written, sought: &[String], across: f32, measure: &Measure) -> Self {
        match written.sort {
            Sort::Colour(colour) => Self {
                shows: Shows::Colour(colour),
                is_cut: false,
                tall: SWATCH + line_tall(measure) + 4.0,
            },

            Sort::Code(language) => {
                let within = across - 2.0 * measure.of(WELL_BESIDE).round();
                let first = first_to_show(&written.whole, sought);

                let whole: Vec<String> = written
                    .whole
                    .lines()
                    .skip(first)
                    .take(MOST_LINES)
                    .map(|line| start_of(line).replace('\t', "    "))
                    .collect();
                let lines: Vec<String> = whole
                    .iter()
                    .map(|line| measure.fitted_in(Size::Code, line, within))
                    .collect();

                Self {
                    tall: line_tall(measure) * lines.len() as f32 + 2.0 * WELL,
                    is_cut: written.lines > lines.len() || lines != whole,
                    shows: Shows::Code(language, lines),
                }
            }

            Sort::Link => {
                let (lines, is_cut) = few_lines([written.whole.trim()], across, measure);

                Self {
                    tall: line_tall(measure) * lines.len() as f32,
                    shows: Shows::Link(lines),
                    is_cut,
                }
            }

            Sort::Short | Sort::Long => {
                let first = first_to_show(&written.whole, sought);
                let (lines, is_cut) = few_lines(written.whole.lines().skip(first), across, measure);

                Self::of_words(lines, is_cut || first > 0, measure)
            }
        }
    }

    fn of_files(names: &[String], count: usize, across: f32, measure: &Measure) -> Self {
        const MOST_LINES_OF_A_NAME: usize = 2;

        let within = across - measure.of(NAME_AFTER_ITS_ICON).round();
        let shown: Vec<Vec<String>> = names
            .iter()
            .take(MOST_LINES)
            .map(|name| measure.wrapped(Size::Plain, name, within, MOST_LINES_OF_A_NAME))
            .collect();
        let more = count - shown.len();

        let tall: f32 = shown
            .iter()
            .map(|lines| tall_of_a_name(lines, measure))
            .sum();

        Self {
            tall: if more > 0 {
                tall + line_tall(measure)
            } else {
                tall
            },
            shows: Shows::Files { names: shown, more },
            is_cut: more > 0,
        }
    }

    pub fn whole_tall(&self) -> f32 {
        TOP + self.tall + ABOVE_THE_BUTTONS + BUTTON + BELOW_THE_BUTTONS
    }
}

impl Open {
    pub fn laid(
        history: &History,
        (row, rect): (usize, Rect),
        contents: Contents,
        measure: &Measure,
    ) -> Self {
        const BESIDE_THE_BUTTONS: f32 = 8.0;
        const BEFORE_REMOVE: f32 = 6.0;
        const BETWEEN: f32 = 2.0;
        const BEFORE_THE_LAST: f32 = 6.0;
        const AROUND_WORDS: f32 = 14.0;

        let of = |length: f32| measure.of(length).round();

        let top = Rect {
            height: of(TOP),
            ..rect
        };
        let line = Rect {
            y: rect.bottom() - of(BELOW_THE_BUTTONS + BUTTON),
            height: of(BUTTON),
            ..rect
        };

        let is_a_picture = matches!(contents.shows, Shows::Picture(..));
        let (before, after) = if is_a_picture {
            (AROUND_A_PICTURE, AROUND_A_PICTURE)
        } else {
            (BESIDE_THE_TEXT, AFTER_THE_TEXT)
        };

        let body = Rect {
            x: rect.x + of(before),
            y: top.bottom(),
            width: rect.width - of(before) - of(after),
            height: of(contents.tall),
        };

        let named = |name: &str, right: f32| {
            let wide = measure.width_as(Size::Plain, true, name).ceil() + 2.0 * of(AROUND_WORDS);

            Rect::new(right - wide, line.y, wide, line.height)
        };
        let end = rect.right() - of(BESIDE_THE_BUTTONS);

        if history.edit.is_some() {
            let save = named(common::save(), end);
            let cancel = named(common::cancel(), save.x - of(BEFORE_THE_LAST));

            return Self {
                row,
                rect,
                top,
                body,
                contents,
                buttons: Vec::new(),
                answers: Some((cancel, save)),
            };
        }

        let paste = named(common::paste(), end);
        let mut right = paste.x - of(BEFORE_THE_LAST);

        let mut buttons: Vec<(Deed, Rect)> = history
            .deeds(row)
            .into_iter()
            .rev()
            .map(|deed| {
                let place = match deed {
                    Deed::Paste => paste,

                    Deed::Remove => Rect {
                        x: rect.x + of(BEFORE_REMOVE),
                        width: line.height,
                        ..line
                    },

                    _ => {
                        let button = Rect {
                            x: right - line.height,
                            width: line.height,
                            ..line
                        };

                        right = button.x - of(BETWEEN);
                        button
                    }
                };

                (deed, place)
            })
            .collect();

        buttons.reverse();

        Self {
            row,
            rect,
            top,
            body,
            contents,
            buttons,
            answers: None,
        }
    }
}

pub fn line_tall(measure: &Measure) -> f32 {
    const LEAST: f32 = 18.0;

    let letters = measure.plain.height.max(measure.code.height);

    LEAST.max(letters / measure.scale)
}

pub fn tall_of_a_name(lines: &[String], measure: &Measure) -> f32 {
    NAME + line_tall(measure) * lines.len().saturating_sub(1) as f32
}

fn tall_of_a_picture(picture: &Picture, wide: f32, measure: &Measure) -> f32 {
    const TALLEST: f32 = 200.0;
    const SHORTEST: f32 = 60.0;

    let (width, height) = (
        picture.size.width.max(1) as f32,
        picture.size.height.max(1) as f32,
    );
    let scale = (wide / width).min(measure.scale);

    (height * scale / measure.scale).clamp(SHORTEST, TALLEST)
}

fn first_to_show(whole: &str, sought: &[String]) -> usize {
    let found = whole.lines().position(|line| {
        let line = line.to_lowercase();

        sought.iter().any(|word| line.contains(word))
    });

    found.map_or(0, |found| found.saturating_sub(1))
}

fn start_of(line: &str) -> &str {
    const MOST_LOOKED_AT: usize = 600;

    line.char_indices()
        .nth(MOST_LOOKED_AT)
        .map_or(line, |(end, _)| &line[..end])
}

fn few_lines<'a>(
    whole: impl IntoIterator<Item = &'a str>,
    across: f32,
    measure: &Measure,
) -> (Vec<String>, bool) {
    let mut lines = Vec::new();

    for line in whole {
        let wrapped = measure.wrapped(
            Size::Plain,
            start_of(line),
            across,
            MOST_LINES + 1 - lines.len(),
        );

        if wrapped.is_empty() {
            lines.push(String::new());
        } else {
            lines.extend(wrapped);
        }

        if lines.len() > MOST_LINES {
            break;
        }
    }

    let is_cut = lines.len() > MOST_LINES;

    lines.truncate(MOST_LINES);

    while lines.last().is_some_and(String::is_empty) && lines.len() > 1 {
        lines.pop();
    }

    if let Some(last) = lines.last_mut().filter(|_| is_cut) {
        *last = measure.fitted_in(Size::Plain, &format!("{last}…"), across);
    }

    (lines, is_cut)
}

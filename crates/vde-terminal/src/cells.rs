use std::{collections::HashMap, num::NonZeroU32, rc::Rc, sync::Arc};

use vde_core::{Picture, Pixels, Rgb, Seen, Size};
use vde_toolkit::{
    Grid, GridAloud, GridDown, GridPen, GridSaid, GridScroll, Menus, Turned,
    render::{
        CellCursor, CellCursorShape, CellGround, CellLetter, CellLine, CellPicture, CellPlace,
        CellRow, CellText, Cells, Underlined,
    },
    theme::{Wear, contrast, mixed},
    widgets::{Lettered, Rect, Word},
};
use vde_vt::{
    Attributes, Cell, CellSize, Colours, CursorShape, Ended, GridSize, Highlight, PLACEHOLDER,
    Reason, Row, RowSeen, Shown, Span, Underline, View,
};

use crate::{labels::Label, view::drawn::Said};

const LEAST_CONTRAST: f32 = 1.6;

#[derive(Clone, Debug, PartialEq)]
pub struct Dress {
    pub colours: Colours,
    pub wear: Wear,
    pub lettered: Lettered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ink {
    letter: Rgb,
    behind: Rgb,
}

struct Inking<'a> {
    view: &'a View,
    dress: &'a Dress,
}

pub struct Screen {
    pub view: View,
    place: CellPlace,
    cells: Rc<Cells>,
    pictures: HashMap<u64, Picture>,
    dressed_in: Option<Dress>,
    ended: Rc<[(usize, Ended)]>,
    labels: Rc<[Label]>,
    first_line: u64,
}

pub struct Showing<M> {
    pub key: String,
    pub name: String,
    pub takes_the_keys: bool,
    pub takes_the_pointer: bool,
    pub follows_the_pointer: bool,
    pub glides: bool,
    pub around: (f32, f32),
    pub down: GridDown,
    pub beneath: Option<GridPen>,
    pub over: Option<GridPen>,
    pub pointer: &'static str,
    pub said: Turned<M, GridSaid>,
    pub menu: Option<Menus<M>>,
    pub aloud: Option<Rc<dyn Fn() -> GridAloud>>,
}

impl Screen {
    pub fn new(dress: &Dress) -> Self {
        const ONE: CellSize = CellSize {
            width: NonZeroU32::MIN,
            height: NonZeroU32::MIN,
        };

        let mut view = View::new(GridSize::CLASSIC, ONE);

        view.colours = dress.colours.clone();

        Self {
            view,
            place: CellPlace::new(),
            cells: Rc::new(Cells {
                rows: Vec::new(),
                columns: GridSize::CLASSIC.columns.get(),
                lettered: dress.lettered.clone(),
                shift: 0.0,
                cursor: None,
                pictures: Vec::new(),
            }),
            pictures: HashMap::new(),
            dressed_in: None,
            ended: Rc::default(),
            labels: Rc::default(),
            first_line: 0,
        }
    }

    pub fn wears_labels(&mut self, labels: Vec<Label>) {
        self.labels = labels.into();
    }

    pub fn shows_what_was_seen(&mut self, dress: &Dress, has_the_keys: bool) {
        let is_dressed_anew = self.dressed_in.as_ref() != Some(dress);

        if is_dressed_anew {
            self.dressed_in = Some(dress.clone());
        }

        let inking = Inking {
            view: &self.view,
            dress,
        };
        let before = &self.cells.rows;
        let moved = self.view.first_line.wrapping_sub(self.first_line) as usize;

        let rows = self
            .view
            .rows
            .iter()
            .enumerate()
            .map(|(place, seen)| {
                before
                    .get(place)
                    .filter(|_| !seen.has_changed && !is_dressed_anew)
                    .map_or_else(
                        || {
                            let row = inking.row(seen);

                            before
                                .get(place.wrapping_add(moved))
                                .filter(|known| ***known == row)
                                .map_or_else(|| Arc::new(row), Arc::clone)
                        },
                        Arc::clone,
                    )
            })
            .collect();

        let cursor = inking.cursor(has_the_keys);
        let ended: Vec<(usize, Ended)> = self
            .view
            .rows
            .iter()
            .enumerate()
            .filter_map(|(place, seen)| Some((place, seen.row.ended()?)))
            .collect();

        if *self.ended != *ended {
            self.ended = ended.into();
        }

        self.first_line = self.view.first_line;
        self.pictures.retain(|serial, _| {
            self.view
                .pictures
                .iter()
                .any(|shown| shown.serial == *serial)
        });

        let pictures = self
            .view
            .pictures
            .iter()
            .filter_map(|shown| pictured(shown, &mut self.pictures))
            .collect();

        self.cells = Rc::new(Cells {
            rows,
            columns: self.view.size.columns.get(),
            lettered: dress.lettered.clone(),
            shift: self.view.shift as f32,
            cursor,
            pictures,
        });
    }

    pub fn said(&self, dress: &Rc<Dress>) -> Said {
        Said {
            cells: Rc::clone(&self.cells),
            ended: Rc::clone(&self.ended),
            labels: Rc::clone(&self.labels),
            first_line: self.view.first_line,
            found: self.view.found.clone(),
            found_here: self.view.found_here,
            landing: None,
            steps_back: false,
            covered_by: 0.0,
            dress: Rc::clone(dress),
        }
    }

    pub fn free_rows(&self, covered: f32) -> f32 {
        let view = &self.view;
        let rows = view.rows.len();

        if view.lines_above > 0.0 {
            return (covered - (view.lines_kept as f32 - view.lines_above)).max(0.0);
        }

        let written = view.rows.iter().rposition(|seen| !seen.row.is_blank());
        let typed = view.cursor.map(|cursor| usize::from(cursor.at.row));

        written
            .max(typed)
            .map_or(rows, |last| rows - 1 - last.min(rows - 1)) as f32
    }

    pub fn in_coloured_words(&self, row: &Row, dress: &Dress) -> Vec<Word> {
        let mut seen = RowSeen::default();

        seen.row = row.clone();

        let inking = Inking {
            view: &self.view,
            dress,
        };
        let has_its_own_ground = dress.colours.background != dress.wear.ground;

        inking
            .row(&seen)
            .letters
            .into_iter()
            .map(|letter| Word {
                row: 0,
                column: usize::from(letter.columns.start),
                text: match letter.text {
                    CellText::Letter(letter) => letter.to_string(),
                    CellText::Joined(text) | CellText::Run(text) => text.to_string(),
                },
                colour: if has_its_own_ground {
                    dress.wear.text
                } else {
                    letter.colour
                },
                is_bold: letter.is_bold,
            })
            .collect()
    }

    pub fn lights_the_cursor(&mut self, is_lit: bool, dress: &Dress, has_the_keys: bool) {
        let inking = Inking {
            view: &self.view,
            dress,
        };
        let cursor = is_lit.then(|| inking.cursor(has_the_keys)).flatten();

        Rc::make_mut(&mut self.cells).cursor = cursor;
    }

    #[cfg(test)]
    pub fn cells(&self) -> &Rc<Cells> {
        &self.cells
    }

    pub fn ground(&self) -> Rgb {
        ground_of(&self.view)
    }

    pub fn grid<M>(&self, showing: Showing<M>) -> Grid<M> {
        Grid {
            key: showing.key,
            name: showing.name,
            place: self.place.clone(),
            cells: Rc::clone(&self.cells),
            ground: self.ground(),
            around: showing.around,
            down: showing.down,
            tall: None,
            scroll: GridScroll {
                above: self.view.lines_above,
                kept: self.view.lines_kept as f32,
            },
            takes_the_keys: showing.takes_the_keys,
            takes_the_pointer: showing.takes_the_pointer,
            follows_the_pointer: showing.follows_the_pointer,
            glides: showing.glides && !self.view.is_alternate,
            pointer: showing.pointer,
            said: showing.said,
            menu: showing.menu,
            beneath: showing.beneath,
            over: showing.over,
            aloud: showing.aloud,
        }
    }
}

impl Inking<'_> {
    fn row(&self, seen: &RowSeen) -> CellRow {
        let ground = ground_of(self.view);
        let cells = if seen.highlights.is_empty() {
            seen.row.written()
        } else {
            seen.row.cells()
        };

        let mut row = CellRow::default();
        let mut worn = (Cell::BLANK, self.ink(&Cell::BLANK));
        let mut joined_until = 0;

        for (column, cell) in (0_u16..).zip(cells) {
            if !worn.0.wears_the_same_as(cell) {
                worn = (*cell, self.ink(cell));
            }

            let (ink, is_pointed) = self.highlighted(worn.1, column, &seen.highlights);

            if ink.behind != ground {
                lay_ground(&mut row.grounds, column, ink.behind);
            }

            let more = seen.row.more(column);
            let line = line_on(cell.attributes, is_pointed, || {
                more.map_or(ink.letter, |more| {
                    self.view.colours.resolved(more.underline, ink.letter)
                })
            });

            if let Some(line) = line {
                lay_line(&mut row.lines, column, line);
            }

            let joined = more.map_or("", |more| more.joined.as_str());

            if cell.letter == ' ' && joined.is_empty()
                || cell.letter == PLACEHOLDER
                || matches!(cell.span, Span::SecondHalf | Span::LeftForTheNextRow)
                || cell.attributes.has(Attributes::HIDDEN)
                || column < joined_until
            {
                continue;
            }

            let run = self
                .dress
                .lettered
                .joins
                .then(|| self.run_from(column, ink, seen))
                .flatten();
            let width = match (&run, cell.span) {
                (Some(run), _) => run.len() as u16,
                (None, Span::Two) => 2,
                (None, _) => 1,
            };

            joined_until = column + width;
            row.letters.push(CellLetter {
                columns: column..joined_until,
                text: match run {
                    Some(run) => CellText::Run(run.into()),
                    None if joined.is_empty() => CellText::Letter(cell.letter),
                    None => CellText::Joined(format!("{}{joined}", cell.letter).into()),
                },
                colour: ink.letter,
                behind: ink.behind,
                is_bold: cell.attributes.has(Attributes::BOLD),
                is_slanted: cell.attributes.has(Attributes::ITALIC),
                has_room_beside: !cell.letter.is_ascii() && is_blank(seen, joined_until),
            });
        }

        row
    }

    fn run_from(&self, first: u16, ink: Ink, seen: &RowSeen) -> Option<String> {
        const MAY_JOIN: &[u8] = b"!#$%&*+-./:;<=>?@\\^_|~()[]{}";

        let cells = seen.row.cells().get(usize::from(first)..)?;
        let manner = |cell: &Cell| {
            (
                cell.attributes.has(Attributes::BOLD),
                cell.attributes.has(Attributes::ITALIC),
            )
        };

        let asked = manner(cells.first()?);

        let run: String = (first..)
            .zip(cells)
            .take_while(|(column, cell)| {
                u8::try_from(cell.letter).is_ok_and(|letter| MAY_JOIN.contains(&letter))
                    && seen
                        .row
                        .more(*column)
                        .is_none_or(|more| more.joined.is_empty())
                    && !cell.attributes.has(Attributes::HIDDEN)
                    && manner(cell) == asked
                    && self
                        .highlighted(self.ink(cell), *column, &seen.highlights)
                        .0
                        == ink
            })
            .map(|(_, cell)| cell.letter)
            .collect();

        (run.len() > 1).then_some(run)
    }

    fn ink(&self, cell: &Cell) -> Ink {
        let colours = &self.view.colours;
        let foreground = colours.resolved(cell.foreground, colours.foreground);
        let background = colours.resolved(cell.background, colours.background);

        let (letter, behind) = if cell.attributes.has(Attributes::INVERSE) == self.view.is_inverse {
            (foreground, background)
        } else {
            (background, foreground)
        };

        Ink {
            letter: if cell.attributes.has(Attributes::DIM) {
                mixed(letter, behind, 0.5)
            } else {
                letter
            },
            behind,
        }
    }

    fn highlighted(&self, ink: Ink, column: u16, highlights: &[Highlight]) -> (Ink, bool) {
        const FOUND_SHARE: f32 = 0.26;

        let colours = &self.view.colours;
        let wear = &self.dress.wear;
        let mut ink = ink;
        let mut is_pointed = false;

        for highlight in highlights {
            if !highlight.columns.contains(&column) {
                continue;
            }

            match highlight.reason {
                Reason::Selected => {
                    let behind = colours.selection_background;
                    let readable = Some(ink.letter)
                        .filter(|letter| contrast(*letter, behind) >= LEAST_CONTRAST);

                    ink = Ink {
                        letter: colours
                            .selection_foreground
                            .or(readable)
                            .unwrap_or(colours.foreground),
                        behind,
                    };
                }

                Reason::Found => {
                    ink.behind = mixed(colours.background, wear.accent, FOUND_SHARE);
                }

                Reason::FoundHere => {
                    ink = Ink {
                        letter: wear.on_accent,
                        behind: wear.accent,
                    };
                }

                Reason::Pointed => is_pointed = true,
            }
        }

        (ink, is_pointed)
    }

    fn cursor(&self, has_the_keys: bool) -> Option<CellCursor> {
        let seen = self.view.cursor?;
        let colours = &self.view.colours;

        let row = &self.view.rows.get(usize::from(seen.at.row))?.row;
        let below = row
            .cells()
            .get(usize::from(seen.at.column))
            .map_or_else(|| ground_of(self.view), |cell| self.ink(cell).behind);

        let colour = if contrast(colours.cursor, below) < LEAST_CONTRAST {
            colours.foreground
        } else {
            colours.cursor
        };
        let letter = if contrast(below, colour) < LEAST_CONTRAST {
            colours.background
        } else {
            below
        };

        Some(CellCursor {
            row: seen.at.row,
            columns: seen.at.column..seen.at.column + 1 + u16::from(seen.is_wide),
            shape: match seen.shape {
                _ if !has_the_keys => CellCursorShape::Hollow,
                CursorShape::Block => CellCursorShape::Block,
                CursorShape::Beam => CellCursorShape::Beam,
                CursorShape::Underline => CellCursorShape::Underline,
            },
            colour,
            letter,
        })
    }
}

fn ground_of(view: &View) -> Rgb {
    if view.is_inverse {
        view.colours.foreground
    } else {
        view.colours.background
    }
}

fn is_blank(seen: &RowSeen, column: u16) -> bool {
    seen.row
        .cells()
        .get(usize::from(column))
        .is_some_and(|cell| cell.letter == ' ' && !cell.has_more)
}

fn lay_ground(grounds: &mut Vec<CellGround>, column: u16, colour: Rgb) {
    match grounds.last_mut() {
        Some(last) if last.colour == colour && last.columns.end == column => {
            last.columns.end += 1;
        }

        _ => grounds.push(CellGround {
            columns: column..column + 1,
            colour,
        }),
    }
}

fn line_on(
    attributes: Attributes,
    is_pointed: bool,
    colour: impl FnOnce() -> Rgb,
) -> Option<CellLine> {
    let underlined = match attributes.underline() {
        Underline::None if is_pointed => Underlined::Once,
        Underline::None => Underlined::Not,
        Underline::Single => Underlined::Once,
        Underline::Double => Underlined::Twice,
        Underline::Curly => Underlined::Wavy,
        Underline::Dotted => Underlined::Dotted,
        Underline::Dashed => Underlined::Dashed,
    };
    let is_struck = attributes.has(Attributes::STRUCK);
    let is_overlined = attributes.has(Attributes::OVERLINED);

    (underlined != Underlined::Not || is_struck || is_overlined).then(|| CellLine {
        columns: 0..0,
        colour: colour(),
        underlined,
        is_struck,
        is_overlined,
    })
}

fn lay_line(lines: &mut Vec<CellLine>, column: u16, line: CellLine) {
    let goes_on = lines.last().is_some_and(|last| {
        last.columns.end == column
            && *last
                == CellLine {
                    columns: last.columns.clone(),
                    ..line.clone()
                }
    });

    match lines.last_mut().filter(|_| goes_on) {
        Some(last) => last.columns.end += 1,

        None => lines.push(CellLine {
            columns: column..column + 1,
            ..line
        }),
    }
}

fn pictured(shown: &Shown, known: &mut HashMap<u64, Picture>) -> Option<CellPicture> {
    let size = shown.picture.size();
    let (width, height) = (size.width as f32, size.height as f32);

    let picture = match known.get(&shown.serial) {
        Some(picture) => picture.clone(),

        None => {
            let picture = Picture::from(Pixels {
                size: Size {
                    width: i32::try_from(size.width).ok()?,
                    height: i32::try_from(size.height).ok()?,
                },
                bytes: as_they_are_drawn(shown.picture.rgba()),
            });

            known.insert(shown.serial, picture.clone());
            picture
        }
    };
    let (source, on) = (shown.source, shown.on);

    Some(CellPicture {
        picture,
        seen: Seen::WHOLE.cut(
            [source.x / width, (source.x + source.width) / width],
            [source.y / height, (source.y + source.height) / height],
        ),
        at: Rect::new(on.x, on.y, on.width, on.height),
        is_below_the_letters: shown.depth < 0,
    })
}

fn as_they_are_drawn(rgba: &[u8]) -> Vec<u8> {
    let (pixels, _) = rgba.as_chunks::<{ Pixels::BYTES_OF_ONE }>();

    pixels
        .iter()
        .flat_map(|[red, green, blue, opacity]| {
            let weighed = |part: &u8| {
                let whole = u16::from(*part) * u16::from(*opacity);

                ((whole + 127) / 255) as u8
            };

            [weighed(blue), weighed(green), weighed(red), *opacity]
        })
        .collect()
}

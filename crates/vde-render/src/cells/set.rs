use std::{cell::RefCell, collections::HashMap, mem, ops::Range, rc::Rc, sync::Arc};

use vde_color::Matrix;
use vde_core::{Picture, Point, Rgb, Seen};
use vde_text::{Family, Fonts, Line, Voice};
use vde_vk::{Letter, Paint, Quad, Stroke, Text, Worn};
use vde_widgets::{Lettered, Letters as Metrics, Rect, Tint};

use super::{
    CellCursor, CellCursorShape, CellLetter, CellPicture, CellRow, CellText, PlacedCells,
    Underlined,
    signs::{Drawn, SignRoom, is_drawn},
};
use crate::{
    canvas::sides_of,
    letters::{Mark, MarkId, Marks, Sheet, pixels_of},
    pictures::Sent,
    sketched::{Drawing, Ink, Step, Stretch},
};

const MANNERS: usize = 4;
const ASCII: usize = 128;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    pub area: vde_core::Rect,
    pub seen: Seen,
    pub is_coloured: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Piece {
    Text(Rc<Text>),
    Coloured {
        area: [f32; 4],
        seen: Seen,
        alpha: f32,
    },
}

type Covered = Option<(Range<u16>, Ink)>;

#[derive(Debug, Default)]
struct Found {
    sheet: u64,
    covered: Covered,
    pieces: Rc<[Piece]>,
}

#[derive(Clone, Copy, Debug)]
struct Placed {
    mark: MarkId,
    at: Point,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SetInk {
    pub mark: MarkId,
    pub at: Point,
    pub column: u16,
    pub ink: Ink,
}

#[derive(Debug, Default)]
pub(crate) struct SetRow {
    pub inks: Vec<SetInk>,
    grounds: Vec<(Rect, [f32; 4])>,
    lines: Vec<(Rect, [f32; 4])>,
    found: RefCell<Found>,
    is_of_cells: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct RowAt {
    pub row: Rc<SetRow>,
    pub at: Point,
    pub worn: Worn,
    pub under_the_cursor: Covered,
    pub stretch: Stretch,
}

#[derive(Clone, Debug, PartialEq)]
struct Look {
    lettered: Lettered,
    scale: f32,
    into_light: Matrix,
}

#[derive(Clone, Debug)]
struct Cut {
    voices: [Voice; MANNERS],
    joined: [Voice; MANNERS],
    width: f32,
    height: f32,
    baseline: f32,
    underline: f32,
    strike: f32,
    room: SignRoom,
}

struct Press<'p> {
    fonts: &'p mut Fonts,
    marks: &'p mut Marks,
}

pub(crate) struct KeptCells {
    place: Picture,
    look: Look,
    cut: Cut,
    rows: HashMap<*const CellRow, (Arc<CellRow>, Rc<SetRow>)>,
    letters: HashMap<(char, usize, u16, bool), Rc<[Placed]>>,
    of_one_cell: Vec<Option<Rc<[Placed]>>>,
}

impl SetRow {
    pub fn of(inks: Vec<SetInk>) -> Self {
        Self {
            inks,
            ..Self::default()
        }
    }

    pub fn is_found_in(&self, sheet: u64) -> bool {
        self.inks.is_empty() || self.found.borrow().sheet == sheet
    }

    pub fn pieces_in(&self, sheet: &Sheet, covered: &Covered) -> Rc<[Piece]> {
        let mut found = self.found.borrow_mut();

        if found.sheet != sheet.era || found.covered != *covered {
            *found = Found {
                sheet: sheet.era,
                covered: covered.clone(),
                pieces: self.found_in(sheet, covered),
            };
        }

        Rc::clone(&found.pieces)
    }

    fn found_in(&self, sheet: &Sheet, covered: &Covered) -> Rc<[Piece]> {
        let mut pieces = Vec::new();
        let mut letters = Vec::with_capacity(self.inks.len());
        let text_of = |letters: &mut Vec<Letter>| {
            let letters = mem::take(letters);

            (!letters.is_empty()).then(|| {
                Piece::Text(Rc::new(if self.is_of_cells {
                    Text::with_room_to_change(letters)
                } else {
                    Text::from(letters)
                }))
            })
        };

        for ink in &self.inks {
            let Some(spot) = sheet.spot_of(ink.mark) else {
                continue;
            };
            let worn = ink.worn_under(covered);
            let area = sides_of(&vde_core::Rect {
                origin: ink.from(spot.area.origin),
                size: spot.area.size,
            });

            if spot.is_coloured {
                pieces.extend(text_of(&mut letters));
                pieces.push(Piece::Coloured {
                    area,
                    seen: spot.seen,
                    alpha: worn.colour[3],
                });
            } else {
                letters.push(Letter::of(area, spot.seen, worn.colour, worn.behind));
            }
        }

        pieces.extend(text_of(&mut letters));
        pieces.into()
    }
}

impl SetInk {
    pub fn worn_under(&self, covered: &Covered) -> Ink {
        covered
            .as_ref()
            .filter(|(columns, _)| columns.contains(&self.column))
            .map_or(self.ink, |(_, ink)| *ink)
    }

    pub const fn from(&self, Point { x, y }: Point) -> Point {
        Point {
            x: self.at.x.saturating_add(x),
            y: self.at.y.saturating_add(y),
        }
    }
}

impl CellLetter {
    fn manner(&self) -> usize {
        usize::from(self.is_bold) + 2 * usize::from(self.is_slanted)
    }

    fn place_among_those_of_one_cell(&self) -> Option<usize> {
        let is_of_one_cell =
            self.columns.end.saturating_sub(self.columns.start) == 1 && !self.has_room_beside;

        match self.text {
            CellText::Letter(plain) if is_of_one_cell && plain.is_ascii() => {
                Some(self.manner() * ASCII + plain as usize)
            }

            _ => None,
        }
    }
}

impl Cut {
    fn of(lettered: &Lettered, scale: f32, fonts: &mut Fonts) -> Self {
        const JOINS: ([u8; 4], u16) = (*b"calt", 1);

        let family = |name: &Arc<str>| {
            if name.is_empty() {
                Family::Fixed
            } else {
                Family::Named(Arc::clone(name))
            }
        };
        let plain = Voice {
            family: family(&lettered.family),
            pixels: pixels_of(lettered.points, scale),
            weight: lettered.weight,
            is_slanted: false,
            features: Arc::clone(&lettered.features),
        };

        let bold = Voice {
            family: family(lettered.bold.as_ref().unwrap_or(&lettered.family)),
            weight: lettered.bold_weight,
            ..plain.clone()
        };

        let metrics = fonts.metrics(&plain);
        let wider = (lettered.letter_spacing * scale).round();
        let taller = (lettered.line_spacing * scale).round();

        let width = (metrics.width + wider).max(1.0);
        let height = (metrics.height + taller).max(1.0);
        let above = (taller / 2.0).floor();
        let baseline = metrics.baseline + above;

        let voices = [
            plain.clone(),
            bold.clone(),
            plain.slanted_if(true),
            bold.slanted_if(true),
        ];
        let joined = voices.clone().map(|voice| Voice {
            features: voice.features.iter().copied().chain([JOINS]).collect(),
            ..voice
        });

        Self {
            voices,
            joined,
            width,
            height,
            baseline,
            underline: metrics.underline + above,
            strike: metrics.strike + above,
            room: SignRoom {
                width: width as u32,
                height: height as u32,
                baseline: baseline.max(0.0) as u32,
                capital: metrics.capital as u32,
                thin: metrics.thin as u32,
            },
        }
    }

    fn thin(&self) -> f32 {
        self.room.thin as f32
    }

    fn across(&self, columns: &Range<u16>) -> (f32, f32) {
        let count = columns.end.saturating_sub(columns.start);

        (
            f32::from(columns.start) * self.width,
            f32::from(count) * self.width,
        )
    }

    fn whole(&self, columns: &Range<u16>) -> Rect {
        let (x, width) = self.across(columns);

        Rect::new(x, 0.0, width, self.height)
    }
}

pub(crate) fn letters_of(lettered: &Lettered, scale: f32, fonts: &mut Fonts) -> Metrics {
    let cut = Cut::of(lettered, scale, fonts);

    Metrics {
        width: cut.width,
        height: cut.height,
        baseline: cut.baseline,
        capital: cut.room.capital as f32,
    }
}

impl KeptCells {
    pub fn is_used(&self) -> bool {
        self.place.is_used_elsewhere()
    }

    fn of(place: &Picture, look: Look, fonts: &mut Fonts) -> Self {
        Self {
            place: place.clone(),
            cut: Cut::of(&look.lettered, look.scale, fonts),
            look,
            rows: HashMap::new(),
            letters: HashMap::new(),
            of_one_cell: vec![None; MANNERS * ASCII],
        }
    }

    fn placed(&mut self, letter: &CellLetter, press: &mut Press<'_>) -> Rc<[Placed]> {
        let place = letter.place_among_those_of_one_cell();

        if let Some(Some(known)) = place.map(|place| &self.of_one_cell[place]) {
            return Rc::clone(known);
        }

        let set = self.looked_up(letter, press);

        if let Some(place) = place {
            self.of_one_cell[place] = Some(Rc::clone(&set));
        }

        set
    }

    fn looked_up(&mut self, letter: &CellLetter, press: &mut Press<'_>) -> Rc<[Placed]> {
        const MOST_KEPT: usize = 8192;

        let manner = letter.manner();
        let count = letter.columns.end.saturating_sub(letter.columns.start);

        match &letter.text {
            CellText::Letter(plain) => {
                let asked = (*plain, manner, count, letter.has_room_beside);

                if let Some(known) = self.letters.get(&asked) {
                    return Rc::clone(known);
                }

                if self.letters.len() >= MOST_KEPT {
                    self.letters.clear();
                }

                let set: Rc<[Placed]> = if count == 1 && is_drawn(*plain) {
                    Rc::new([Placed {
                        mark: press
                            .marks
                            .id_of(Mark::Drawn(Drawn::Sign(*plain), self.cut.room)),
                        at: Point::default(),
                    }])
                } else {
                    let form = (count == 1 && may_be_an_emoji(*plain)).then_some('\u{fe0e}');
                    let text: String = [Some(*plain), form].into_iter().flatten().collect();

                    self.set(&text, manner, letter, press)
                };

                self.letters.insert(asked, Rc::clone(&set));
                set
            }

            CellText::Joined(text) => self.set(text, manner, letter, press),
            CellText::Run(text) => self.set_a_run(text, manner, press),
        }
    }

    fn set(
        &self,
        text: &str,
        manner: usize,
        letter: &CellLetter,
        press: &mut Press<'_>,
    ) -> Rc<[Placed]> {
        const A_LITTLE_OVER: f32 = 1.04;

        let voice = &self.cut.voices[manner];
        let (_, room) = self.cut.across(&letter.columns);
        let mut line = press.fonts.line(text, voice);

        if text.is_ascii() {
            return press.placed_in(&line, 0.0, self.cut.baseline);
        }

        let most = if letter.has_room_beside && text.chars().next().is_some_and(is_a_symbol) {
            room + self.cut.width
        } else {
            room
        };

        if line.width > most * A_LITTLE_OVER {
            let smaller = Voice {
                pixels: voice.pixels * most / line.width,
                ..voice.clone()
            };

            line = press.fonts.line(text, &smaller);
        }

        let spare = room - line.width;
        let aside = if spare >= 1.5 {
            (spare / 2.0).floor()
        } else {
            0.0
        };

        press.placed_in(&line, aside, self.cut.baseline)
    }

    fn set_a_run(&self, text: &str, manner: usize, press: &mut Press<'_>) -> Rc<[Placed]> {
        let line = press.fonts.line(text, &self.cut.joined[manner]);
        let natural = line.width / text.len().max(1) as f32;
        let wider = self.cut.width - natural;

        line.glyphs_from(0.0, self.cut.baseline)
            .map(|glyph| Placed {
                mark: press.marks.id_of(Mark::Glyph(glyph.id)),
                at: Point {
                    x: glyph.at.x + (wider * glyph.from as f32).round() as i32,
                    y: glyph.at.y,
                },
            })
            .collect()
    }

    fn set_row(&mut self, row: &Arc<CellRow>, drawing: &mut Drawing<'_, '_>) -> Rc<SetRow> {
        let asked = Arc::as_ptr(row);

        if let Some((_, known)) = self.rows.get(&asked) {
            return Rc::clone(known);
        }

        let grounds = row
            .grounds
            .iter()
            .map(|ground| {
                let colour = drawing.light(Tint::solid(ground.colour));

                (self.cut.whole(&ground.columns), colour)
            })
            .collect();
        let mut inks = Vec::with_capacity(row.letters.len());
        let mut press = Press {
            fonts: &mut *drawing.fonts,
            marks: &mut *drawing.marks,
        };
        let mut last: Option<((Rgb, Rgb), Ink)> = None;

        for letter in &row.letters {
            let colours = (letter.colour, letter.behind);
            let ink = match last {
                Some((known, ink)) if known == colours => ink,
                _ => Ink::of(
                    drawing.into_light,
                    Tint::solid(letter.colour),
                    letter.behind,
                ),
            };
            let x = self.cut.across(&letter.columns).0 as i32;

            last = Some((colours, ink));
            inks.extend(self.placed(letter, &mut press).iter().map(|placed| SetInk {
                mark: placed.mark,
                at: Point {
                    x: x + placed.at.x,
                    y: placed.at.y,
                },
                column: letter.columns.start,
                ink,
            }));
        }

        let mut lines = Vec::new();

        for line in &row.lines {
            self.set_a_line(line, drawing, (&mut inks, &mut lines));
        }

        let set = Rc::new(SetRow {
            inks,
            grounds,
            lines,
            found: RefCell::default(),
            is_of_cells: true,
        });

        self.rows.insert(asked, (Arc::clone(row), Rc::clone(&set)));
        set
    }

    fn set_a_line(
        &self,
        line: &super::CellLine,
        drawing: &mut Drawing<'_, '_>,
        (inks, lines): (&mut Vec<SetInk>, &mut Vec<(Rect, [f32; 4])>),
    ) {
        let (x, width) = self.cut.across(&line.columns);
        let thin = self.cut.thin();
        let ink = drawing.ink(Tint::solid(line.colour), line.colour);

        let mut lay = |y: f32| lines.push((Rect::new(x, y, width, thin), ink.colour));

        if line.is_struck {
            lay(self.cut.strike);
        }

        if line.is_overlined {
            lay(0.0);
        }

        let drawn = match line.underlined {
            Underlined::Not => return,

            Underlined::Once => {
                lay(self.cut.underline);
                return;
            }

            Underlined::Twice => {
                let lower = (self.cut.underline + thin).min(self.cut.height - thin);

                lay(lower);
                lay(lower - 2.0 * thin);
                return;
            }

            Underlined::Wavy => Drawn::Wavy,
            Underlined::Dotted => Drawn::Dotted,
            Underlined::Dashed => Drawn::Dashed,
        };
        let y = if drawn == Drawn::Wavy {
            let middle = self.cut.underline - 1.5 * thin;

            middle.min(self.cut.height - 4.0 * thin)
        } else {
            self.cut.underline
        };

        let mark = drawing.marks.id_of(Mark::Drawn(drawn, self.cut.room));

        inks.extend(line.columns.clone().map(|column| SetInk {
            mark,
            at: Point {
                x: (f32::from(column) * self.cut.width) as i32,
                y: y as i32,
            },
            column,
            ink,
        }));
    }

    fn forget_what_is_gone(&mut self, rows: &[Arc<CellRow>]) {
        const SPARE: usize = 2;

        if self.rows.len() > rows.len() * SPARE {
            let shown: Vec<*const CellRow> = rows.iter().map(Arc::as_ptr).collect();

            self.rows.retain(|row, _| shown.contains(row));
        }
    }
}

impl<'a> Drawing<'_, 'a> {
    pub fn draw_cells(&mut self, placed: &'a PlacedCells, rect: Rect, opacity: f32, scale: f32) {
        let cells = &*placed.cells;
        let picture = placed.place.picture();
        let look = Look {
            lettered: cells.lettered.clone(),
            scale,
            into_light: *self.into_light,
        };
        let kept = self.cells;
        let mut kept = kept.borrow_mut();

        kept.retain(|_, kept| kept.is_used());

        if kept
            .get(&picture.number())
            .is_none_or(|kept| kept.look != look)
        {
            kept.insert(picture.number(), KeptCells::of(picture, look, self.fonts));
        }

        let Some(kept) = kept.get_mut(&picture.number()) else {
            return;
        };
        let (x, y) = (rect.x.round(), rect.y.round() - cells.shift.round());
        let rows: Vec<Rc<SetRow>> = cells
            .rows
            .iter()
            .map(|row| kept.set_row(row, self))
            .collect();

        kept.forget_what_is_gone(&cells.rows);

        let cut = kept.cut.clone();
        let tops = || (0..rows.len()).map(|row| y + row as f32 * cut.height);

        for (row, top) in rows.iter().zip(tops()) {
            self.lay(&row.grounds, (x, top), opacity);
        }

        self.draw_pictures_in_cells(&cells.pictures, true, (x, y), opacity);

        for (place, (row, top)) in rows.iter().zip(tops()).enumerate() {
            let cursor = cells
                .cursor
                .as_ref()
                .filter(|cursor| usize::from(cursor.row) == place);
            let covers = cursor.filter(|cursor| cursor.shape == CellCursorShape::Block);

            if let Some(cursor) = covers {
                self.draw_the_cursor(cursor, &cut, (x, top), opacity);
            }

            if !row.inks.is_empty() {
                self.steps.push(Step::Row(RowAt {
                    row: Rc::clone(row),
                    at: Point {
                        x: x as i32,
                        y: top as i32,
                    },
                    worn: Worn::AsWritten { opacity },
                    under_the_cursor: covers.map(|cursor| {
                        let ink = self.ink(Tint::solid(cursor.letter), cursor.colour);

                        (cursor.columns.clone(), ink)
                    }),
                    stretch: Stretch::NONE,
                }));
            }

            self.lay(&row.lines, (x, top), opacity);

            if let Some(cursor) = cursor.filter(|_| covers.is_none()) {
                self.draw_the_cursor(cursor, &cut, (x, top), opacity);
            }
        }

        self.draw_pictures_in_cells(&cells.pictures, false, (x, y), opacity);
    }

    fn lay(&mut self, all: &[(Rect, [f32; 4])], (x, y): (f32, f32), opacity: f32) {
        self.steps.extend(all.iter().map(|(rect, colour)| {
            let [red, green, blue, alpha] = *colour;

            Step::Stroke(Stroke::Quad(Quad {
                area: [x + rect.x, y + rect.y, rect.width, rect.height],
                colour: [red, green, blue, alpha * opacity],
                corner: 0.0,
                paint: Paint::Flat,
            }))
        }));
    }

    fn draw_the_cursor(
        &mut self,
        cursor: &CellCursor,
        cut: &Cut,
        (x, y): (f32, f32),
        opacity: f32,
    ) {
        const WIDE: f32 = 2.0;

        let whole = cut.whole(&cursor.columns).moved(x, y);
        let tint = Tint::solid(cursor.colour).faded(opacity);
        let thick = (WIDE * cut.thin()).min(whole.width);

        match cursor.shape {
            CellCursorShape::Block => self.quad(whole, tint, 0.0, Paint::Flat),

            CellCursorShape::Hollow => {
                self.quad(whole, tint, 0.0, Paint::Edge { width: cut.thin() });
            }

            CellCursorShape::Beam => {
                let beam = Rect {
                    width: thick,
                    ..whole
                };

                self.quad(beam, tint, 0.0, Paint::Flat);
            }

            CellCursorShape::Underline => {
                let below = Rect {
                    y: whole.bottom() - thick,
                    height: thick,
                    ..whole
                };

                self.quad(below, tint, 0.0, Paint::Flat);
            }
        }
    }

    fn draw_pictures_in_cells(
        &mut self,
        pictures: &[CellPicture],
        are_below: bool,
        (x, y): (f32, f32),
        opacity: f32,
    ) {
        for shown in pictures
            .iter()
            .filter(|shown| shown.is_below_the_letters == are_below)
        {
            let rect = shown.at.moved(x, y);

            if let Some(picture) = self.pictures.get(&Sent::whole(&shown.picture)) {
                self.steps.push(Step::Stroke(Stroke::Picture {
                    area: [rect.x, rect.y, rect.width, rect.height],
                    seen: shown.seen,
                    opacity,
                    stored: vde_vk::Stored::AS_USUAL,
                    colours: None,
                    texture: &picture.texture,
                    content: None,
                }));
            }
        }
    }
}

impl Press<'_> {
    fn placed_in(&mut self, line: &Line, x: f32, baseline: f32) -> Rc<[Placed]> {
        line.glyphs_from(x, baseline)
            .map(|glyph| Placed {
                mark: self.marks.id_of(Mark::Glyph(glyph.id)),
                at: glyph.at,
            })
            .collect()
    }
}

const fn is_a_symbol(letter: char) -> bool {
    matches!(
        letter,
        '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{10fffd}' | '\u{2190}'..='\u{2bff}'
    )
}

const fn may_be_an_emoji(letter: char) -> bool {
    matches!(letter, '\u{2190}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')
}

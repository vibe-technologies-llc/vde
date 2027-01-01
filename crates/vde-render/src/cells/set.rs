use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use vde_color::Matrix;
use vde_core::{Picture, Point, Rgb, Seen};
use vde_text::{Family, Fonts, Line, Voice};
use vde_vk::{Letter, Letters, Paint, Quad, Stroke};
use vde_widgets::{Lettered, Letters as Metrics, Rect, Tint};

use super::{
    CellCursor, CellCursorShape, CellLetter, CellPicture, CellRow, CellText, PlacedCells,
    Underlined,
    signs::{Drawn, SignRoom, is_drawn},
};
use crate::{
    letters::{Mark, Sheet, pixels_of},
    pictures::Sent,
    sketched::{Drawing, Ink, Step, Stretch},
};

const MANNERS: usize = 4;
const PLAIN: usize = 128;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    pub area: vde_core::Rect,
    pub seen: Seen,
    pub is_coloured: bool,
}

#[derive(Clone, Copy, Debug)]
struct Placed {
    mark: u32,
    at: Point,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SetInk {
    pub mark: u32,
    pub at: Point,
    pub column: u16,
    pub ink: Ink,
}

#[derive(Clone, Copy, Debug, Default)]
enum Sought {
    #[default]
    NotYet,
    Found(Option<Spot>),
}

#[derive(Debug, Default)]
struct Sightings {
    sheet: u64,
    of_each: Vec<Sought>,
}

#[derive(Debug, Default)]
pub(crate) struct Marks {
    numbers: RefCell<HashMap<Mark, u32>>,
    all: RefCell<Vec<Mark>>,
    seen: RefCell<Sightings>,
}

#[derive(Debug)]
pub(crate) struct SetRow {
    pub inks: Vec<SetInk>,
    grounds: Vec<(Rect, [f32; 4])>,
    lines: Vec<(Rect, [f32; 4])>,
    marks: Rc<Marks>,
    found_in: Cell<Option<u64>>,
    pressed: RefCell<Option<Rc<Pressed>>>,
}

#[derive(Debug)]
pub(crate) enum Piece {
    Letters(Letters),
    Coloured {
        area: [f32; 4],
        seen: Seen,
        opacity: f32,
    },
}

#[derive(Debug)]
pub(crate) struct Pressed {
    sheet: u64,
    lies: Lies,
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Lies {
    pub at: Point,
    pub opacity: f32,
    pub under_the_cursor: Option<(Range<u16>, Ink)>,
    pub stretch: Stretch,
}

#[derive(Clone, Debug)]
pub(crate) struct RowAt {
    pub row: Rc<SetRow>,
    pub lies: Lies,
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

pub(crate) struct KeptCells {
    place: Picture,
    look: Look,
    cut: Cut,
    rows: HashMap<*const CellRow, (Arc<CellRow>, Rc<SetRow>)>,
    plain: Vec<Option<Rc<[Placed]>>>,
    letters: HashMap<(char, usize, u16, bool), Rc<[Placed]>>,
    marks: Rc<Marks>,
}

impl Marks {
    fn number_of(&self, mark: Mark) -> u32 {
        *self.numbers.borrow_mut().entry(mark).or_insert_with(|| {
            let mut all = self.all.borrow_mut();

            all.push(mark);
            all.len() as u32 - 1
        })
    }

    fn placed(&self, mark: Mark, at: Point) -> Placed {
        Placed {
            mark: self.number_of(mark),
            at,
        }
    }

    fn placed_in(&self, line: &Line, x: f32, baseline: f32) -> Rc<[Placed]> {
        line.glyphs_from(x, baseline)
            .map(|glyph| self.placed(Mark::Glyph(glyph.id), glyph.at))
            .collect()
    }
}

impl Sightings {
    fn is_known_in(&self, sheet: u64, mark: u32) -> bool {
        self.sheet == sheet && matches!(self.of_each.get(mark as usize), Some(Sought::Found(_)))
    }

    fn turn_to(&mut self, sheet: u64, marks: usize) {
        if self.sheet != sheet {
            self.sheet = sheet;
            self.of_each.clear();
        }

        self.of_each.resize(marks, Sought::NotYet);
    }
}

impl SetRow {
    pub fn marks(&self, known_in: Option<u64>, into: &mut Vec<Mark>) {
        if known_in.is_some() && self.found_in.get() == known_in {
            return;
        }

        let all = self.marks.all.borrow();
        let seen = self.marks.seen.borrow();

        into.extend(
            self.inks
                .iter()
                .filter(|ink| known_in.is_none_or(|sheet| !seen.is_known_in(sheet, ink.mark)))
                .map(|ink| all[ink.mark as usize]),
        );
    }

    fn each_spot_in(&self, sheet: &Sheet, mut told: impl FnMut(&SetInk, &Spot)) {
        let all = self.marks.all.borrow();
        let mut seen = self.marks.seen.borrow_mut();

        seen.turn_to(sheet.era, all.len());
        self.found_in.set(Some(sheet.era));

        for ink in &self.inks {
            let place = ink.mark as usize;
            let spot = match seen.of_each[place] {
                Sought::Found(spot) => spot,

                Sought::NotYet => {
                    let spot = sheet.spot_of(all[place]);

                    seen.of_each[place] = Sought::Found(spot);
                    spot
                }
            };

            if let Some(spot) = &spot {
                told(ink, spot);
            }
        }
    }
}

impl RowAt {
    pub fn pressed(&self, sheet: &Sheet) -> Rc<Pressed> {
        let mut pressed = self.row.pressed.borrow_mut();

        match &*pressed {
            Some(known) if known.sheet == sheet.era && known.lies == self.lies => Rc::clone(known),
            _ => Rc::clone(pressed.insert(Rc::new(self.pressed_anew(sheet)))),
        }
    }

    fn pressed_anew(&self, sheet: &Sheet) -> Pressed {
        let Lies {
            at,
            opacity,
            under_the_cursor,
            stretch,
        } = &self.lies;
        let mut pieces = Vec::new();
        let mut letters = Vec::with_capacity(self.row.inks.len());

        self.row.each_spot_in(sheet, |ink, spot| {
            let worn = under_the_cursor
                .as_ref()
                .filter(|(columns, _)| columns.contains(&ink.column))
                .map_or(ink.ink, |(_, ink)| *ink);

            let [red, green, blue, alpha] = worn.colour;
            let area = stretch.applied_to([
                (at.x + ink.at.x + spot.area.origin.x) as f32,
                (at.y + ink.at.y + spot.area.origin.y) as f32,
                spot.area.size.width as f32,
                spot.area.size.height as f32,
            ]);

            if spot.is_coloured {
                pieces.extend(gathered(&mut letters));
                pieces.push(Piece::Coloured {
                    area,
                    seen: spot.seen,
                    opacity: alpha * opacity,
                });
            } else {
                letters.push(Letter {
                    area,
                    seen: spot.seen,
                    colour: [red, green, blue, alpha * opacity],
                    behind: worn.behind,
                });
            }
        });
        pieces.extend(gathered(&mut letters));

        Pressed {
            sheet: sheet.era,
            lies: self.lies.clone(),
            pieces,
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
            plain: vec![None; PLAIN * MANNERS],
            letters: HashMap::new(),
            marks: Rc::default(),
        }
    }

    fn set_plainly(&mut self, letter: &CellLetter, fonts: &mut Fonts) -> Rc<[Placed]> {
        let manner = manner_of(letter);
        let place = match letter.text {
            CellText::Letter(plain) if plain.is_ascii() && letter.columns.len() == 1 => {
                plain as usize + PLAIN * manner
            }

            _ => return self.placed(letter, fonts),
        };

        if let Some(known) = &self.plain[place] {
            return Rc::clone(known);
        }

        let set = self.placed(letter, fonts);

        self.plain[place] = Some(Rc::clone(&set));
        set
    }

    fn placed(&mut self, letter: &CellLetter, fonts: &mut Fonts) -> Rc<[Placed]> {
        const MOST_KEPT: usize = 8192;

        let manner = manner_of(letter);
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
                    let sign = Mark::Drawn(Drawn::Sign(*plain), self.cut.room);

                    Rc::new([self.marks.placed(sign, Point::default())])
                } else {
                    let form = (count == 1 && may_be_an_emoji(*plain)).then_some('\u{fe0e}');
                    let text: String = [Some(*plain), form].into_iter().flatten().collect();

                    self.set(&text, manner, letter, fonts)
                };

                self.letters.insert(asked, Rc::clone(&set));
                set
            }

            CellText::Joined(text) => self.set(text, manner, letter, fonts),
            CellText::Run(text) => self.set_a_run(text, manner, fonts),
        }
    }

    fn set(
        &self,
        text: &str,
        manner: usize,
        letter: &CellLetter,
        fonts: &mut Fonts,
    ) -> Rc<[Placed]> {
        const A_LITTLE_OVER: f32 = 1.04;

        let voice = &self.cut.voices[manner];
        let (_, room) = self.cut.across(&letter.columns);
        let mut line = fonts.line(text, voice);

        if text.is_ascii() {
            return self.marks.placed_in(&line, 0.0, self.cut.baseline);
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

            line = fonts.line(text, &smaller);
        }

        let spare = room - line.width;
        let aside = if spare >= 1.5 {
            (spare / 2.0).floor()
        } else {
            0.0
        };

        self.marks.placed_in(&line, aside, self.cut.baseline)
    }

    fn set_a_run(&self, text: &str, manner: usize, fonts: &mut Fonts) -> Rc<[Placed]> {
        let line = fonts.line(text, &self.cut.joined[manner]);
        let natural = line.width / text.len().max(1) as f32;
        let wider = self.cut.width - natural;

        line.glyphs_from(0.0, self.cut.baseline)
            .map(|glyph| {
                let at = Point {
                    x: glyph.at.x + (wider * glyph.from as f32).round() as i32,
                    y: glyph.at.y,
                };

                self.marks.placed(Mark::Glyph(glyph.id), at)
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
        let mut last: Option<((Rgb, Rgb), Ink)> = None;

        for letter in &row.letters {
            let colours = (letter.colour, letter.behind);
            let ink = match last {
                Some((known, ink)) if known == colours => ink,
                _ => drawing.ink(Tint::solid(letter.colour), letter.behind),
            };
            let x = self.cut.across(&letter.columns).0 as i32;

            last = Some((colours, ink));
            inks.extend(
                self.set_plainly(letter, drawing.fonts)
                    .iter()
                    .map(|placed| SetInk {
                        mark: placed.mark,
                        at: Point {
                            x: x + placed.at.x,
                            y: placed.at.y,
                        },
                        column: letter.columns.start,
                        ink,
                    }),
            );
        }

        let mut lines = Vec::new();

        for line in &row.lines {
            self.set_a_line(line, drawing, (&mut inks, &mut lines));
        }

        let set = Rc::new(SetRow {
            inks,
            grounds,
            lines,
            marks: Rc::clone(&self.marks),
            found_in: Cell::new(None),
            pressed: RefCell::default(),
        });

        self.rows.insert(asked, (Arc::clone(row), Rc::clone(&set)));
        set
    }

    fn set_a_line(
        &self,
        line: &super::CellLine,
        drawing: &Drawing<'_, '_>,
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

        let mark = self.marks.number_of(Mark::Drawn(drawn, self.cut.room));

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
                    lies: Lies {
                        at: Point {
                            x: x as i32,
                            y: top as i32,
                        },
                        opacity,
                        under_the_cursor: covers.map(|cursor| {
                            let ink = self.ink(Tint::solid(cursor.letter), cursor.colour);

                            (cursor.columns.clone(), ink)
                        }),
                        stretch: Stretch::NONE,
                    },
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

fn gathered(letters: &mut Vec<Letter>) -> Option<Piece> {
    (!letters.is_empty()).then(|| Piece::Letters(letters.drain(..).collect()))
}

fn manner_of(letter: &CellLetter) -> usize {
    usize::from(letter.is_bold) + 2 * usize::from(letter.is_slanted)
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

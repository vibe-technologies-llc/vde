use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    fmt,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use parking_lot::Mutex;
use vde_core::{Columns, LetterSpan, Point, Rect, Seen, Size, Turned};
use vde_text::{Family, Fonts, GlyphId, Shape, Voice, Writing};
use vde_vk::{Pipelines, Texture};
use vde_widgets::{
    HUGE_BY_LARGE, Icon, Lettered, Letters as Metrics, Measure, POINTS_OF_A_CELL, RowFont, Ruler,
    Size as Written,
};

use crate::{
    cells::{
        KeptCells, letters_of,
        set::Spot as Found,
        signs::{Drawn, SignRoom, drawn, height_of_a_line, line_below},
    },
    error::Result,
};

const BYTES_OF_A_PIXEL: usize = 4;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Mark {
    Glyph(GlyphId),
    Icon(Icon, u32),
    IconTurnedRound(Icon, u32),
    Drawn(Drawn, SignRoom),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spot {
    within: Rect,
    offset: Point,
    is_coloured: bool,
}

pub(crate) struct Letter {
    pub area: Rect,
    pub seen: Seen,
    pub is_coloured: bool,
}

pub(crate) struct Sheet {
    pub era: u64,
    side: i32,
    texture: Rc<Texture>,
    pixels: Vec<u8>,
    spots: HashMap<Mark, Option<Spot>>,
    next: Point,
    row: i32,
    has_changed: bool,
}

pub struct Letters {
    fonts: OnceCell<Arc<Mutex<Fonts>>>,
    sheet: RefCell<Option<Sheet>>,
    pub(crate) cells: RefCell<HashMap<usize, KeptCells>>,
    pipelines: Rc<Pipelines>,
}

struct Ruling {
    fonts: Arc<Mutex<Fonts>>,
    scale: f32,
}

impl Sheet {
    const FIRST_SIDE: i32 = 512;
    const LONGEST_SIDE: i32 = 4096;

    fn new(pipelines: &Rc<Pipelines>, side: i32) -> Result<Self> {
        let size = Size {
            width: side,
            height: side,
        };

        static ERAS: AtomicU64 = AtomicU64::new(1);

        Ok(Self {
            era: ERAS.fetch_add(1, Ordering::Relaxed),
            side,
            texture: Rc::new(Texture::new(pipelines, size, true)?),
            pixels: vec![0; side as usize * side as usize * BYTES_OF_A_PIXEL],
            spots: HashMap::new(),
            next: Point::default(),
            row: 0,
            has_changed: false,
        })
    }

    pub const fn texture(&self) -> &Rc<Texture> {
        &self.texture
    }

    fn put(&mut self, mark: Mark, shape: Option<Shape>) -> bool {
        const GAP: i32 = 1;

        let Some(shape) = shape else {
            self.spots.insert(mark, None);
            return true;
        };
        let Size { width, height } = shape.area.size;

        if self.next.x + width > self.side {
            self.next = Point {
                x: 0,
                y: self.next.y + self.row,
            };
            self.row = 0;
        }

        if width > self.side || self.next.y + height > self.side {
            return false;
        }

        let within = Rect {
            origin: self.next,
            size: shape.area.size,
        };
        let row = width as usize * BYTES_OF_A_PIXEL;

        for (y, line) in (within.origin.y..).zip(shape.pixels.chunks_exact(row)) {
            let start = (y * self.side + within.origin.x) as usize * BYTES_OF_A_PIXEL;

            self.pixels[start..start + row].copy_from_slice(line);
        }

        self.next.x += width + GAP;
        self.row = self.row.max(height + GAP);
        self.has_changed = true;
        self.spots.insert(
            mark,
            Some(Spot {
                within,
                offset: shape.area.origin,
                is_coloured: shape.is_coloured,
            }),
        );
        true
    }

    fn send(&mut self) -> Result<()> {
        if self.has_changed {
            self.texture
                .fill(self.side as u32 * BYTES_OF_A_PIXEL as u32, |bytes| {
                    bytes.copy_from_slice(&self.pixels);
                    Ok(())
                })?;
            self.has_changed = false;
        }

        Ok(())
    }

    pub fn spot_of(&self, mark: Mark) -> Option<Found> {
        self.letter(mark, Point::default()).map(|letter| Found {
            area: letter.area,
            seen: letter.seen,
            is_coloured: letter.is_coloured,
        })
    }

    pub fn letter(&self, mark: Mark, at: Point) -> Option<Letter> {
        let spot = self.spots.get(&mark).copied().flatten()?;
        let part = [
            spot.within.origin.x,
            spot.within.origin.y,
            spot.within.size.width,
            spot.within.size.height,
        ]
        .map(|length| f64::from(length) / f64::from(self.side));

        Some(Letter {
            area: Rect {
                origin: Point {
                    x: at.x.saturating_add(spot.offset.x),
                    y: at.y.saturating_add(spot.offset.y),
                },
                size: spot.within.size,
            },
            seen: Seen::part(Turned::default(), part),
            is_coloured: spot.is_coloured,
        })
    }
}

impl Ruling {
    fn spans_as(&self, voice: &Voice, text: &str, columns: Columns) -> Arc<[LetterSpan]> {
        let line = self.fonts.lock().line_in_columns(text, voice, columns);

        line.letter_spans(text)
    }
}

impl fmt::Debug for Ruling {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Ruling")
            .field("scale", &self.scale)
            .finish_non_exhaustive()
    }
}

impl Ruler for Ruling {
    fn width_of(&self, text: &str, size: Written, is_bold: bool) -> f32 {
        let voice = voice_of(size, is_bold, self.scale);

        self.fonts.lock().line(text, &voice).width
    }

    fn letter_spans(&self, text: &str, size: Written, is_bold: bool) -> Option<Arc<[LetterSpan]>> {
        let voice = voice_of(size, is_bold, self.scale);
        let line = self.fonts.lock().line(text, &voice);

        Some(line.letter_spans(text))
    }

    fn spans_in_columns(
        &self,
        text: &str,
        font: RowFont,
        columns: Columns,
    ) -> Option<Arc<[LetterSpan]>> {
        Some(self.spans_as(&voice_of_a_row(font, self.scale), text, columns))
    }

    fn bold_spans_in_columns(
        &self,
        text: &str,
        font: RowFont,
        columns: Columns,
    ) -> Option<Arc<[LetterSpan]>> {
        let voice = voice_of_a_row(font, self.scale).bold_if(true);

        Some(self.spans_as(&voice, text, columns))
    }

    fn cells_at(&self, share: f32) -> Option<Metrics> {
        let pixels = pixels_of(POINTS_OF_A_CELL * share, self.scale);
        let metrics = self.fonts.lock().metrics(&Voice::of(Family::Fixed, pixels));

        Some(Metrics {
            width: metrics.width,
            height: metrics.height,
            baseline: metrics.baseline,
            capital: metrics.capital,
        })
    }

    fn cells_of(&self, lettered: &Lettered) -> Option<Metrics> {
        Some(letters_of(lettered, self.scale, &mut self.fonts.lock()))
    }
}

impl Letters {
    pub(crate) fn new(pipelines: Rc<Pipelines>) -> Self {
        Self {
            fonts: OnceCell::new(),
            sheet: RefCell::new(None),
            cells: RefCell::default(),
            pipelines,
        }
    }

    pub(crate) fn of(fonts: Arc<Mutex<Fonts>>, pipelines: Rc<Pipelines>) -> Self {
        Self {
            fonts: OnceCell::from(fonts),
            ..Self::new(pipelines)
        }
    }

    pub fn fonts(&self) -> &Arc<Mutex<Fonts>> {
        self.fonts.get_or_init(Arc::default)
    }

    pub fn write_with(&self, writing: &Writing) -> bool {
        let is_anew = self.fonts().lock().write_with(writing);

        if is_anew {
            self.cells.borrow_mut().clear();
        }

        is_anew
    }

    pub fn measure(&self, scale: f32) -> Measure {
        let mut fonts = self.fonts().lock();

        let mut letters = |size| {
            let metrics = fonts.metrics(&voice_of(size, false, scale));

            Metrics {
                width: metrics.width,
                height: metrics.height,
                baseline: metrics.baseline,
                capital: metrics.capital,
            }
        };

        Measure {
            scale,
            small: letters(Written::Small),
            plain: letters(Written::Plain),
            large: letters(Written::Large),
            fixed: letters(Written::Fixed),
            code: letters(Written::Code),
            ruler: Some(Arc::new(Ruling {
                fonts: Arc::clone(self.fonts()),
                scale,
            })),
        }
    }

    pub(crate) fn era_of_the_sheet(&self) -> Option<u64> {
        self.sheet.borrow().as_ref().map(|sheet| sheet.era)
    }

    pub(crate) fn sheet_with<R>(
        &self,
        mut marks: Vec<Mark>,
        all: impl Fn() -> Vec<Mark>,
        done: impl FnOnce(&Sheet) -> R,
    ) -> Result<R> {
        let mut fonts = self.fonts().lock();
        let mut kept = self.sheet.borrow_mut();

        let mut sheet = match kept.take() {
            Some(sheet) => sheet,
            None => Sheet::new(&self.pipelines, Sheet::FIRST_SIDE)?,
        };
        let mut is_fresh = false;

        loop {
            let is_full = marks.iter().any(|mark| {
                !sheet.spots.contains_key(mark) && !sheet.put(*mark, shape_of(*mark, &mut fonts))
            });
            let is_at_its_most = is_fresh && sheet.side == Sheet::LONGEST_SIDE;

            if !is_full || is_at_its_most {
                break;
            }

            sheet = Sheet::new(&self.pipelines, (sheet.side * 2).min(Sheet::LONGEST_SIDE))?;
            is_fresh = true;
            marks = all();
        }

        sheet.send()?;

        let result = done(&sheet);

        *kept = Some(sheet);
        Ok(result)
    }
}

pub(crate) fn pixels_of(points: f32, scale: f32) -> f32 {
    const OF_A_POINT: f32 = 4.0 / 3.0;

    points * OF_A_POINT * scale
}

pub(crate) fn voice_of(size: Written, is_bold: bool, scale: f32) -> Voice {
    const LARGE: f32 = 20.0;

    let pixels = match size {
        Written::Small | Written::Code => 12.0,
        Written::Plain | Written::Fixed => 13.0,
        Written::Large => LARGE,
        Written::Huge => LARGE * HUGE_BY_LARGE,
    };
    let family = if size.is_fixed() {
        Family::Fixed
    } else {
        Family::Interface
    };

    Voice::of(family, pixels * scale).bold_if(is_bold)
}

pub(crate) fn voice_of_a_row(font: RowFont, scale: f32) -> Voice {
    match font {
        RowFont::Cells(share) => {
            Voice::of(Family::Fixed, pixels_of(POINTS_OF_A_CELL * share, scale))
        }

        RowFont::Interface => voice_of(Written::Plain, false, scale),
    }
}

fn shape_of(mark: Mark, fonts: &mut Fonts) -> Option<Shape> {
    match mark {
        Mark::Glyph(glyph) => fonts.shape(glyph),

        Mark::Drawn(sign, room) => {
            let (covered, height) = match sign {
                Drawn::Sign(letter) => (drawn(letter, room)?, room.height),
                _ => (line_below(sign, room), height_of_a_line(room.thin)),
            };

            Some(Shape {
                area: Rect::new(0, 0, room.width.cast_signed(), height.cast_signed()),
                is_coloured: false,
                pixels: covered
                    .into_iter()
                    .flat_map(|covered| [covered; BYTES_OF_A_PIXEL])
                    .collect(),
            })
        }

        Mark::Icon(icon, side) => shape_of_an_icon(side, icon.drawn(side)),
        Mark::IconTurnedRound(icon, side) => shape_of_an_icon(side, turned_round(icon, side)),
    }
}

fn turned_round(icon: Icon, side: u32) -> Vec<u8> {
    let mut covered = icon.drawn(side);

    for row in covered.chunks_exact_mut((side as usize).max(1)) {
        row.reverse();
    }

    covered
}

fn shape_of_an_icon(side: u32, covered: Vec<u8>) -> Option<Shape> {
    let length = i32::try_from(side).ok()?;

    (length > 0).then(|| Shape {
        area: Rect::new(0, 0, length, length),
        is_coloured: false,
        pixels: covered
            .into_iter()
            .flat_map(|covered| [covered; BYTES_OF_A_PIXEL])
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use vde_widgets::Icon;

    use super::turned_round;

    #[test]
    fn a_sign_that_is_turned_round_is_the_same_seen_in_a_mirror() {
        const SIDE: usize = 16;

        let (plain, turned) = (
            Icon::Send.drawn(SIDE as u32),
            turned_round(Icon::Send, SIDE as u32),
        );

        assert_ne!(plain, turned);
        assert!(
            (0..SIDE * SIDE).all(|at| plain[at] == turned[at / SIDE * SIDE + SIDE - 1 - at % SIDE])
        );
        assert!(turned_round(Icon::Send, 0).is_empty());
    }
}

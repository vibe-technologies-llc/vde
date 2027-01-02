use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    fmt,
    ops::Range,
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
    CLOCK_BY_LARGE, DISPLAY_BY_LARGE, EMOJI_BY_LARGE, HEADING_BY_PLAIN, HUGE_BY_LARGE, Icon,
    Lettered, Letters as Metrics, Measure, OF_A_PICTURE, OF_A_SMALL_PICTURE, POINTS_OF_A_CELL,
    RowFont, Ruler, Size as Written, TITLE_BY_PLAIN, WELCOME_BY_LARGE, Wrapping,
};

use crate::{
    cells::{
        KeptCells, letters_of,
        set::Spot,
        signs::{Drawn, SignRoom, drawn, height_of_a_line, line_below},
    },
    error::Result,
    lines::KeptLines,
    widths::Widths,
};

const BYTES_OF_A_PIXEL: usize = 4;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Mark {
    Glyph(GlyphId),
    Icon(Icon, u32),
    IconTurnedRound(Icon, u32),
    Drawn(Drawn, SignRoom),
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct MarkId(u32);

#[derive(Debug, Default)]
pub(crate) struct Marks {
    known: HashMap<Mark, MarkId>,
    all: Vec<Mark>,
}

pub(crate) struct Sheet {
    pub era: u64,
    side: i32,
    texture: Rc<Texture>,
    pixels: Vec<u8>,
    spots: Vec<Option<Option<Spot>>>,
    next: Point,
    row: i32,
    unsent: Range<i32>,
    was_sent: bool,
}

pub struct Letters {
    fonts: OnceCell<Arc<Mutex<Fonts>>>,
    sheet: RefCell<Option<Sheet>>,
    pub(crate) cells: RefCell<HashMap<usize, KeptCells>>,
    pub(crate) lines: RefCell<KeptLines>,
    pub(crate) marks: RefCell<Marks>,
    rulings: RefCell<HashMap<u32, Arc<Ruling>>>,
    pipelines: Rc<Pipelines>,
}

struct Ruling {
    fonts: Arc<Mutex<Fonts>>,
    written_anew: Arc<AtomicU64>,
    scale: f32,
    widths: Mutex<Widths>,
}

impl MarkId {
    const fn place(self) -> usize {
        self.0 as usize
    }
}

impl Marks {
    pub fn id_of(&mut self, mark: Mark) -> MarkId {
        *self.known.entry(mark).or_insert_with(|| {
            let id = MarkId(self.all.len() as u32);

            self.all.push(mark);
            id
        })
    }

    fn of(&self, id: MarkId) -> Mark {
        self.all[id.place()]
    }
}

impl Sheet {
    const FIRST_SIDE: i32 = 512;
    const LONGEST_SIDE: i32 = 4096;

    fn new(pipelines: &Rc<Pipelines>, side: i32) -> Result<Self> {
        let size = Size {
            width: side,
            height: side,
        };

        Ok(Self {
            era: next_era(),
            side,
            texture: Rc::new(Texture::new(pipelines, size, true)?),
            pixels: vec![0; side as usize * side as usize * BYTES_OF_A_PIXEL],
            spots: Vec::new(),
            next: Point::default(),
            row: 0,
            unsent: 0..0,
            was_sent: false,
        })
    }

    fn is_begun_anew(&mut self) {
        self.era = next_era();
        self.pixels.fill(0);
        self.spots.clear();
        self.next = Point::default();
        self.row = 0;
        self.unsent = 0..0;
        self.was_sent = false;
        self.texture.is_for_something_else();
    }

    pub const fn texture(&self) -> &Rc<Texture> {
        &self.texture
    }

    fn has(&self, mark: MarkId) -> bool {
        matches!(self.spots.get(mark.place()), Some(Some(_)))
    }

    fn knows(&mut self, mark: MarkId, spot: Option<Spot>) {
        let place = mark.place();

        if self.spots.len() <= place {
            self.spots.resize(place + 1, None);
        }

        self.spots[place] = Some(spot);
    }

    fn put(&mut self, mark: MarkId, shape: Option<Shape>) -> bool {
        const GAP: i32 = 1;

        let Some(shape) = shape else {
            self.knows(mark, None);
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
        self.unsent = if self.unsent.is_empty() {
            within.origin.y..within.bottom()
        } else {
            self.unsent.start.min(within.origin.y)..self.unsent.end.max(within.bottom())
        };

        let part = [
            within.origin.x,
            within.origin.y,
            within.size.width,
            within.size.height,
        ]
        .map(|length| f64::from(length) / f64::from(self.side));

        self.knows(
            mark,
            Some(Spot {
                area: shape.area,
                seen: Seen::part(Turned::default(), part),
                is_coloured: shape.is_coloured,
            }),
        );
        true
    }

    fn send(&mut self) -> Result<()> {
        if self.unsent.is_empty() {
            return Ok(());
        }

        let rows = if self.was_sent {
            self.unsent.start as u32..self.unsent.end as u32
        } else {
            0..self.side as u32
        };
        let stride = self.side as usize * BYTES_OF_A_PIXEL;
        let pixels = &self.pixels;

        self.texture.fill_rows(stride as u32, rows, |rows, into| {
            let from = rows.start as usize * stride;

            into.copy_from_slice(&pixels[from..from + into.len()]);
            Ok(())
        })?;

        self.unsent = 0..0;
        self.was_sent = true;
        Ok(())
    }

    pub fn spot_of(&self, mark: MarkId) -> Option<&Spot> {
        self.spots.get(mark.place())?.as_ref()?.as_ref()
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
        let known = self
            .widths
            .lock()
            .written_with(self.written_anew.load(Ordering::Acquire))
            .width_of(text, size, is_bold);

        known.unwrap_or_else(|| {
            let mut fonts = self.fonts.lock();

            let width = fonts.line(text, &voice_of(size, is_bold, self.scale)).width;

            self.widths
                .lock()
                .written_with(fonts.times_written_anew())
                .keep_the_width(text, size, is_bold, width);
            width
        })
    }

    fn lines_of(&self, wrapping: Wrapping<'_>, wrapped: &dyn Fn() -> Vec<String>) -> Arc<[String]> {
        let written_anew = self.written_anew.load(Ordering::Acquire);
        let known = self
            .widths
            .lock()
            .written_with(written_anew)
            .lines_of(&wrapping);

        known.unwrap_or_else(|| {
            let lines: Arc<[String]> = wrapped().into();

            if self.written_anew.load(Ordering::Acquire) == written_anew {
                self.widths
                    .lock()
                    .written_with(written_anew)
                    .keep_the_lines(&wrapping, Arc::clone(&lines));
            }

            lines
        })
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
            lines: RefCell::default(),
            marks: RefCell::default(),
            rulings: RefCell::default(),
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
        let ruler = self.ruling_at(scale);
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
            ruler: Some(ruler),
        }
    }

    fn ruling_at(&self, scale: f32) -> Arc<Ruling> {
        const MOST_SCALES: usize = 8;

        let written_anew = self.fonts().lock().watched();
        let mut rulings = self.rulings.borrow_mut();

        if rulings.len() >= MOST_SCALES && !rulings.contains_key(&scale.to_bits()) {
            rulings.clear();
        }

        let ruling = rulings.entry(scale.to_bits()).or_insert_with(|| {
            Arc::new(Ruling {
                written_anew,
                fonts: Arc::clone(self.fonts()),
                scale,
                widths: Mutex::default(),
            })
        });

        Arc::clone(ruling)
    }

    pub(crate) fn forget_what_is_old(&self) {
        const MOST_MARKS: usize = 64 * 1024;

        let times = self.fonts().lock().times_written_anew();

        if self.marks.borrow().all.len() > MOST_MARKS {
            self.cells.borrow_mut().clear();
            self.lines.take();
            self.marks.take();
            self.sheet.take();
        }

        self.lines.borrow_mut().are_written_as(times);
    }

    pub(crate) fn era_of_the_sheet(&self) -> Option<u64> {
        self.sheet.borrow().as_ref().map(|sheet| sheet.era)
    }

    pub(crate) fn sheet_with<R>(
        &self,
        mut marks: Vec<MarkId>,
        all: impl Fn() -> Vec<MarkId>,
        done: impl FnOnce(&Sheet) -> R,
    ) -> Result<R> {
        let mut fonts = self.fonts().lock();
        let mut kept = self.sheet.borrow_mut();
        let known = self.marks.borrow();

        let mut sheet = match kept.take() {
            Some(sheet) => sheet,
            None => Sheet::new(&self.pipelines, Sheet::FIRST_SIDE)?,
        };
        let mut is_fresh = false;
        let mut is_begun_anew = false;

        loop {
            let is_full = marks.iter().any(|mark| {
                !sheet.has(*mark) && !sheet.put(*mark, shape_of(known.of(*mark), &mut fonts))
            });
            let is_at_its_most = is_fresh && sheet.side == Sheet::LONGEST_SIDE;

            if !is_full || is_at_its_most {
                break;
            }

            match Sheet::new(&self.pipelines, (sheet.side * 2).min(Sheet::LONGEST_SIDE)) {
                Ok(larger) => sheet = larger,

                Err(error) if error.is_for_want_of_memory() && !is_begun_anew => {
                    sheet.is_begun_anew();
                    is_begun_anew = true;
                }

                Err(error) => {
                    *kept = Some(sheet);
                    return Err(error);
                }
            }

            is_fresh = true;
            marks = all();
        }

        let sent = sheet.send();
        let result = sent.map(|()| done(&sheet));

        *kept = Some(sheet);
        result
    }
}

fn next_era() -> u64 {
    static ERAS: AtomicU64 = AtomicU64::new(1);

    ERAS.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn pixels_of(points: f32, scale: f32) -> f32 {
    const OF_A_POINT: f32 = 4.0 / 3.0;

    points * OF_A_POINT * scale
}

pub(crate) fn voice_of(size: Written, is_bold: bool, scale: f32) -> Voice {
    const LARGE: f32 = 20.0;
    const PLAIN: f32 = 13.0;
    const OF_HUGE_DIGITS: u16 = 500;

    let pixels = match size {
        Written::OfASmallPicture => PLAIN * OF_A_SMALL_PICTURE,
        Written::OfAPicture => PLAIN * OF_A_PICTURE,
        Written::Small | Written::Code => 12.0,
        Written::Plain | Written::Fixed => PLAIN,
        Written::Heading => PLAIN * HEADING_BY_PLAIN,
        Written::Title => PLAIN * TITLE_BY_PLAIN,
        Written::Large => LARGE,
        Written::Welcome => LARGE * WELCOME_BY_LARGE,
        Written::Emoji => LARGE * EMOJI_BY_LARGE,
        Written::Huge => LARGE * HUGE_BY_LARGE,
        Written::Display => LARGE * DISPLAY_BY_LARGE,
        Written::Clock => LARGE * CLOCK_BY_LARGE,
    };
    let family = if size.is_fixed() {
        Family::Fixed
    } else {
        Family::Interface
    };

    let voice = Voice::of(family, pixels * scale).bold_if(is_bold);

    if size == Written::Huge && !is_bold {
        Voice {
            weight: OF_HUGE_DIGITS,
            ..voice
        }
    } else {
        voice
    }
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
    use std::cell::Cell;

    use super::*;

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

    #[test]
    fn what_was_measured_is_known_again_until_the_person_chooses_other_letters() {
        let fonts = Arc::new(Mutex::new(Fonts::default()));
        let ruling = Ruling {
            written_anew: fonts.lock().watched(),
            fonts: Arc::clone(&fonts),
            scale: 1.0,
            widths: Mutex::default(),
        };

        let wraps = Cell::new(0);
        let wrapping = Wrapping {
            text: "one line",
            size: Written::Plain,
            is_bold: false,
            across: 100.0,
            most: 9,
        };

        let looked_at = || {
            ruling.lines_of(wrapping, &|| {
                wraps.set(wraps.get() + 1);
                vec![wrapping.text.to_owned()]
            });
            ruling.width_of(wrapping.text, Written::Plain, false)
        };

        let first = looked_at();

        assert_eq!(looked_at(), first);
        assert_eq!(wraps.get(), 1);

        fonts.lock().write_with(&Writing {
            share: 2.0,
            ..Writing::default()
        });

        let larger = looked_at();

        assert!(larger > 1.5 * first, "{larger} {first}");
        assert_eq!(wraps.get(), 2);
    }
}

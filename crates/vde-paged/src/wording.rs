use hayro::{
    hayro_interpret::{
        BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
        InterpreterCache, InterpreterSettings, SoftMask, TransformExt,
        font::{Glyph, GlyphRun},
        hayro_cmap::BfString,
        interpret_page,
    },
    hayro_syntax::page::Page,
    kurbo::{Affine, BezPath, Point, Rect, Vec2},
};

use crate::said::{Letter, Spot, Words};

const MOST_LETTERS: usize = 400_000;

#[derive(Clone, Copy, Debug)]
struct Ended {
    began_at: Point,
    at: Point,
    along: Vec2,
    size: f64,
    letter: char,
}

#[derive(Debug, Default)]
struct Listener {
    letters: Vec<Letter>,
    pictures: Vec<Spot>,
    last: Option<Ended>,
    run: Option<(Point, usize)>,
}

impl Words {
    pub fn text(&self, from: usize, to: usize) -> String {
        let to = to.min(self.letters.len());

        self.letters
            .get(from.min(to)..to)
            .unwrap_or_default()
            .iter()
            .map(|letter| letter.letter)
            .collect()
    }

    pub fn place_at(&self, (x, y): (f32, f32)) -> Option<usize> {
        const LINES_COUNT_MORE: f32 = 4.0;

        let away = |spot: &Spot| {
            let across = (spot.left - x).max(x - spot.right).max(0.0);
            let down = (spot.top - y).max(y - spot.bottom).max(0.0);

            across + LINES_COUNT_MORE * down
        };
        let (at, nearest) = self
            .letters
            .iter()
            .enumerate()
            .filter(|(_, letter)| letter.letter != '\n')
            .min_by(|(_, one), (_, other)| away(&one.spot).total_cmp(&away(&other.spot)))?;

        let is_past = x > (nearest.spot.left + nearest.spot.right) / 2.0;

        Some(at + usize::from(is_past))
    }

    pub fn is_over_text(&self, at: (f32, f32)) -> bool {
        self.letters.iter().any(|letter| letter.spot.holds(at))
    }

    pub fn word_around(&self, at: (f32, f32)) -> Option<(usize, usize)> {
        let found = self
            .letters
            .iter()
            .position(|letter| letter.spot.holds(at))?;
        let is_of_a_word =
            |letter: &Letter| letter.letter.is_alphanumeric() || letter.letter == '_';

        if !is_of_a_word(&self.letters[found]) {
            return Some((found, found + 1));
        }

        Some(self.reach_around(found, is_of_a_word))
    }

    pub fn line_around(&self, at: (f32, f32)) -> Option<(usize, usize)> {
        let place = self.place_at(at)?.min(self.letters.len().checked_sub(1)?);
        let found = if self.letters[place].letter == '\n' {
            place.checked_sub(1)?
        } else {
            place
        };

        Some(self.reach_around(found, |letter| letter.letter != '\n'))
    }

    fn reach_around(&self, found: usize, belongs: impl Fn(&Letter) -> bool) -> (usize, usize) {
        let from = self.letters[..found]
            .iter()
            .rposition(|letter| !belongs(letter))
            .map_or(0, |before| before + 1);
        let to = self.letters[found..]
            .iter()
            .position(|letter| !belongs(letter))
            .map_or(self.letters.len(), |after| found + after);

        (from, to)
    }

    pub fn bands(&self, from: usize, to: usize) -> Vec<Spot> {
        let to = to.min(self.letters.len());
        let mut bands: Vec<Spot> = Vec::new();

        for letter in self.letters.get(from.min(to)..to).unwrap_or_default() {
            if letter.letter == '\n' {
                continue;
            }

            let spot = letter.spot;
            let goes_on = bands.last_mut().filter(|band| {
                let shared = band.bottom.min(spot.bottom) - band.top.max(spot.top);
                let apart = (spot.left - band.right).max(band.left - spot.right);

                shared > 0.5 * band.height().min(spot.height())
                    && apart < band.height().max(spot.height())
            });

            match goes_on {
                Some(band) => *band = band.with(&spot),
                None => bands.push(spot),
            }
        }

        bands
    }
}

impl Listener {
    fn says(&mut self, letter: char, spot: Spot) {
        if self.letters.len() < MOST_LETTERS {
            self.letters.push(Letter { letter, spot });
        }
    }

    fn hears(&mut self, text: &str, placed: Affine, advance: f64) {
        const BELOW_THE_LINE: f64 = -220.0;
        const ABOVE_THE_LINE: f64 = 800.0;

        let began_at = placed * Point::ZERO;
        let at = placed * Point::new(advance, 0.0);
        let size = (placed * Point::new(0.0, 1000.0) - began_at).hypot();

        let along = at - began_at;

        if !(size.is_finite() && along.x.is_finite() && along.y.is_finite()) || size <= 0.0 {
            return;
        }

        let along = if along.hypot() > 0.0 {
            along / along.hypot()
        } else {
            Vec2::new(1.0, 0.0)
        };
        let first = text.chars().next().unwrap_or(' ');

        if self.parts_from_the_last(first, began_at, along, size) {
            return;
        }

        let letters: Vec<char> = text.chars().collect();
        let share = advance / letters.len().max(1) as f64;

        for (place, letter) in letters.into_iter().enumerate() {
            let from = share * place as f64;
            let spot = placed.transform_rect_bbox(Rect::new(
                from,
                BELOW_THE_LINE,
                from + share,
                ABOVE_THE_LINE,
            ));
            let letter = if letter.is_whitespace() { ' ' } else { letter };

            self.says(letter, spot_of(spot));
        }

        self.last = Some(Ended {
            began_at,
            at,
            along,
            size,
            letter: first,
        });
    }

    fn parts_from_the_last(&mut self, next: char, began_at: Point, along: Vec2, size: f64) -> bool {
        const DRAWN_TWICE: f64 = 0.12;
        const ANOTHER_LINE: f64 = 0.55;
        const BACK_AGAIN: f64 = -1.0;
        const ANOTHER_WORD: f64 = 0.17;
        const TURNED: f64 = 0.9;

        let Some(last) = self.last else {
            return false;
        };
        let larger = size.max(last.size);

        if last.letter == next && (began_at - last.began_at).hypot() < DRAWN_TWICE * larger {
            return true;
        }

        let away = began_at - last.at;
        let (ahead, aside) = (away.dot(last.along), away.cross(last.along).abs());

        let is_another_line = aside > ANOTHER_LINE * larger
            || ahead < BACK_AGAIN * larger
            || along.dot(last.along) < TURNED;
        let ends_open = self
            .letters
            .last()
            .is_some_and(|letter| !letter.letter.is_whitespace());
        let Some(before) = self.letters.last().map(|letter| letter.spot) else {
            return false;
        };

        if is_another_line {
            self.says(
                '\n',
                Spot {
                    left: before.right,
                    ..before
                },
            );
        } else if ahead > ANOTHER_WORD * size && ends_open && !next.is_whitespace() {
            let between = Rect::from_points(last.at, began_at);

            self.says(
                ' ',
                Spot {
                    left: (between.x0 as f32).min(before.right),
                    right: between.x1 as f32,
                    ..before
                },
            );
        }

        false
    }
}

impl Device<'_> for Listener {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'_>, _: &DrawMode) {}

    fn draw_rect(&mut self, _: &Rect, _: DrawProps<'_>, _: &DrawMode) {}

    fn push_clip_path(&mut self, _: &ClipPath) {}

    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'_>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, '_>, props: DrawProps<'_>, _: &DrawMode) {
        const USUAL_ADVANCE: f64 = 500.0;

        let Some(first) = run.glyphs().first() else {
            return;
        };
        let begins = props.transform * first.transform() * Point::ZERO;
        let this = (begins, run.glyphs().len());

        if self.run.replace(this) == Some(this) {
            return;
        }

        for glyph in run.glyphs() {
            let text = match glyph.as_unicode() {
                Some(BfString::Char(letter)) => String::from(letter),
                Some(BfString::String(text)) => text,
                None => continue,
            };
            let advance = match &**glyph {
                Glyph::Outline(outline) => outline.advance_width(),
                Glyph::Type3(drawn) => drawn.advance_width(),
            };
            let text: String = text
                .chars()
                .filter(|letter| !letter.is_control() || letter.is_whitespace())
                .collect();

            if !text.is_empty() {
                self.hears(
                    &text,
                    props.transform * glyph.transform(),
                    advance.map_or(USUAL_ADVANCE, f64::from),
                );
            }
        }
    }

    fn draw_image(&mut self, image: Image<'_, '_>, props: ImageDrawProps<'_>) {
        if let Image::Raster(raster) = &image {
            let whole = Rect::new(0.0, 0.0, raster.width().into(), raster.height().into());

            self.pictures
                .push(spot_of(props.transform.transform_rect_bbox(whole)));
        }
    }

    fn pop_clip(&mut self) {}

    fn pop_transparency_group(&mut self) {}
}

fn spot_of(rect: Rect) -> Spot {
    Spot {
        left: rect.x0 as f32,
        top: rect.y0 as f32,
        right: rect.x1 as f32,
        bottom: rect.y1 as f32,
    }
}

fn heard_of<'a>(page: &'a Page<'a>, cache: &InterpreterCache<'a>) -> Listener {
    let (width, height) = page.render_dimensions();

    let mut context = Context::new(
        page.initial_transform(true).to_kurbo(),
        Rect::new(0.0, 0.0, width.into(), height.into()),
        cache,
        page.xref(),
        InterpreterSettings::default(),
    );
    let mut listener = Listener::default();

    interpret_page(page, &mut context, &mut listener);
    listener
}

pub(crate) fn letters_of<'a>(page: &'a Page<'a>, cache: &InterpreterCache<'a>) -> Vec<Letter> {
    heard_of(page, cache).letters
}

pub(crate) fn pictures_of<'a>(page: &'a Page<'a>, cache: &InterpreterCache<'a>) -> Vec<Spot> {
    heard_of(page, cache).pictures
}

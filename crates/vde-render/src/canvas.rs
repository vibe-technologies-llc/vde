use std::{
    any::Any,
    array,
    cell::RefCell,
    collections::HashMap,
    os::fd::OwnedFd,
    rc::Rc,
    sync::{Arc, LazyLock},
};

use vde_color::{
    Alpha, Described, Display, Filter, Matrix, Primaries, Range, RollOff, Signal, Stored, Transfer,
};
use vde_core::{DmaBuf, Point, Rect, Rgba, Seen};
use vde_vk::{
    Colours, Correction, Curve, Cut, Glass, LightKept, Onto, Paint, Painter, Pane, Paper,
    Pipelines, Place, Stroke, Texture, Worn,
};
use vde_widgets::Shape;

use crate::{
    cells::{KeptCells, Piece, RowAt},
    error::{Error, Result},
    letters::{Letters, MarkId, Sheet},
    picture::Picture,
    pictures::{Pictures, Sent},
    scene::{Framed, Image, Item, Quad, Round, Scene},
    sketched::{Drawing, Step},
};

pub struct Canvas {
    painter: Painter,
    correction: Correction,
    room: f64,
    kept: Kept,
    borrowed: Vec<Rc<dyn Any>>,
    letters: Rc<Letters>,
    pictures: Rc<Pictures>,
    shown: HashMap<Sent, Picture>,
}

impl Canvas {
    pub(crate) fn new(
        pipelines: &Rc<Pipelines>,
        letters: &Rc<Letters>,
        pictures: &Rc<Pictures>,
        onto: Onto,
        modifiers: &[u64],
        display: &Display,
    ) -> Result<Self> {
        Self::with_painter(
            Painter::new(pipelines, onto, modifiers)?,
            letters,
            pictures,
            display,
        )
    }

    pub(crate) fn to_read(
        pipelines: &Rc<Pipelines>,
        letters: &Rc<Letters>,
        pictures: &Rc<Pictures>,
        onto: Onto,
        display: &Display,
    ) -> Result<Self> {
        Self::with_painter(
            Painter::to_read(pipelines, onto)?,
            letters,
            pictures,
            display,
        )
    }

    pub(crate) fn onto_papers(
        pipelines: &Rc<Pipelines>,
        letters: &Rc<Letters>,
        pictures: &Rc<Pictures>,
        onto: Onto,
        display: &Display,
    ) -> Result<Self> {
        Self::with_painter(
            Painter::onto_papers(pipelines, onto)?,
            letters,
            pictures,
            display,
        )
    }

    fn with_painter(
        painter: Painter,
        letters: &Rc<Letters>,
        pictures: &Rc<Pictures>,
        display: &Display,
    ) -> Result<Self> {
        let kept = Kept::for_a(display).ok_or(Error::NoCorrection)?;

        Ok(Self {
            painter,
            correction: correction_for(display, Filter::default(), &kept)?,
            room: display.room(),
            kept,
            borrowed: Vec::new(),
            letters: Rc::clone(letters),
            pictures: Rc::clone(pictures),
            shown: HashMap::new(),
        })
    }

    pub const fn owned_images(&self) -> usize {
        self.painter.owned_images()
    }

    pub fn corrects_for(&mut self, display: &Display, filter: Filter) -> Result<()> {
        let kept = Kept::for_a(display).ok_or(Error::NoCorrection)?;

        self.correction = Correction {
            glass: self.correction.glass,
            ..correction_for(display, filter, &kept)?
        };
        self.kept = kept;
        self.room = display.room();
        Ok(())
    }

    pub const fn is_seen_through(&mut self, glass: Option<Glass>) {
        self.correction.glass = glass;
    }

    pub fn gives_back_what_was_lent(&mut self) {
        self.borrowed.clear();
    }

    pub fn exported(&self, place: impl Into<Place>) -> Result<DmaBuf> {
        Ok(self.painter.exported(place)?)
    }

    pub fn gets_a_third(&mut self) -> Result<()> {
        Ok(self.painter.gets_a_third()?)
    }

    pub fn lets_go_of_the_third(&mut self) -> Result<()> {
        Ok(self.painter.lets_go_of_the_third()?)
    }

    pub fn draw(&mut self, scene: &Scene, onto: impl Into<Place>) -> Result<Option<OwnedFd>> {
        let onto = onto.into();

        self.draw_with(scene, |painter, strokes, correction, cut| {
            painter.paint(strokes, correction, cut, onto)
        })
    }

    pub fn draw_to_read(&mut self, scene: &Scene) -> Result<Option<OwnedFd>> {
        self.draw_with(scene, |painter, strokes, correction, cut| {
            painter.paint_to_read(strokes, correction, cut)
        })
    }

    pub fn changed(&self) -> &[Rect] {
        self.painter.changed()
    }

    pub fn draw_onto(&mut self, scene: &Scene, paper: &Rc<Paper>) -> Result<Option<OwnedFd>> {
        self.draw_with(scene, |painter, strokes, correction, cut| {
            painter.paint_onto(strokes, correction, cut, paper)
        })
    }

    pub fn read(&mut self) -> Result<Option<&[u8]>> {
        Ok(self.painter.read()?)
    }

    pub fn stays_as_it_was(&mut self, scene: &Scene) -> Result<bool> {
        let (stays, pictures) = self.stroked(scene, Painter::stays_as_it_was)?;

        self.shown = pictures;
        Ok(stays)
    }

    fn draw_with(
        &mut self,
        scene: &Scene,
        paint: impl Fn(
            &mut Painter,
            &[Stroke<'_>],
            &Correction,
            &Cut,
        ) -> vde_vk::Result<Option<OwnedFd>>,
    ) -> Result<Option<OwnedFd>> {
        let (painted, pictures) = self.stroked(scene, paint)?;
        let done = painted?;

        self.shown = pictures;
        self.borrowed = scene
            .items()
            .iter()
            .filter_map(|item| match item {
                Item::Image(image) => image.picture.lent.clone(),
                _ => None,
            })
            .collect();

        Ok(done)
    }

    fn stroked<R>(
        &mut self,
        scene: &Scene,
        does: impl Fn(&mut Painter, &[Stroke<'_>], &Correction, &Cut) -> R,
    ) -> Result<(R, HashMap<Sent, Picture>)> {
        let pictures = self.pictures.of(scene)?;
        let colours: Vec<Option<Colours>> = scene
            .items()
            .iter()
            .map(|item| match item {
                Item::Image(image) => self.colours_of(&image.colours),
                _ => None,
            })
            .collect();
        let coloured = self.coloured_pictures_of(scene);

        let letters = Rc::clone(&self.letters);
        let steps = self.steps_of(scene, &pictures, (&colours, &coloured), &letters.cells);
        let writes = steps.iter().any(|step| matches!(step, Step::Row(_)));
        let cut = scene.framed.map_or_else(Cut::default, |framed| {
            let Framed { window, corner, .. } = framed;

            Cut {
                window: [window.x, window.y, window.width, window.height],
                corner,
                is_see_through: true,
            }
        });

        let done = if writes {
            letters.sheet_with(
                marks_in(&steps, letters.era_of_the_sheet()),
                || marks_in(&steps, None),
                |sheet| {
                    let pieces = pieces_of(&steps, sheet);

                    does(
                        &mut self.painter,
                        &with_ink(&steps, &pieces, sheet),
                        &self.correction,
                        &cut,
                    )
                },
            )?
        } else {
            let strokes: Vec<Stroke<'_>> = steps
                .iter()
                .filter_map(|step| match step {
                    Step::Stroke(stroke) => Some(*stroke),
                    Step::Row(_) => None,
                })
                .collect();

            does(&mut self.painter, &strokes, &self.correction, &cut)
        };

        drop(steps);
        Ok((done, pictures))
    }

    pub fn pixels(&mut self) -> Result<Option<Vec<u8>>> {
        Ok(self.painter.pixels()?)
    }

    fn steps_of<'a>(
        &self,
        scene: &'a Scene,
        pictures: &'a HashMap<Sent, Picture>,
        (colours, coloured): (&'a [Option<Colours>], &'a HashMap<usize, Colours>),
        cells: &'a RefCell<HashMap<usize, KeptCells>>,
    ) -> Vec<Step<'a>> {
        self.letters.forget_what_is_old();

        let mut round = None;
        let mut steps: Vec<Step<'_>> = scene
            .framed
            .and_then(|framed| shadow_of(framed.window, framed.corner, framed.shadow))
            .map(Step::Stroke)
            .into_iter()
            .collect();

        for (item, item_colours) in scene.items().iter().zip(colours) {
            match item {
                Item::Quad(quad) => steps.push(Step::Stroke(Stroke::Quad(self.lit(quad)))),

                Item::Image(image) => {
                    steps.push(Step::Stroke(picture_of(image, item_colours.as_ref())));
                }

                Item::Blurred(blurred) => steps.push(Step::Stroke(Stroke::Blurred(Pane {
                    area: sides_of(&blurred.area),
                    around: sides_of(&blurred.around),
                    shape: blurred.shape,
                    spread: blurred.spread,
                    grain: blurred.grain,
                    opacity: blurred.opacity,
                }))),

                Item::Sketched(sketched) => Drawing {
                    steps: &mut steps,
                    fonts: &mut self.letters.fonts().lock(),
                    into_light: &self.kept.from_plain,
                    pictures,
                    coloured,
                    cells,
                    lines: &self.letters.lines,
                    marks: &mut self.letters.marks.borrow_mut(),
                    placed: scene.placed_cells(),
                    is_cut_round: round.is_some(),
                }
                .draw(sketched),

                Item::Round(now) => {
                    round = *now;
                    steps.push(Step::Stroke(Stroke::Round(now.map(round_of))));
                }

                Item::Within(area) => steps.push(Step::Stroke(Stroke::Within(
                    area.map(|Rect { origin, size }| [origin.x, origin.y, size.width, size.height]),
                ))),

                Item::Shadow(reach) => {
                    let shadow = round
                        .and_then(|round: Round| shadow_of(round.window, round.corner, *reach));

                    steps.extend(shadow.map(Step::Stroke));
                }
            }
        }

        steps
    }

    fn coloured_pictures_of(&self, scene: &Scene) -> HashMap<usize, Colours> {
        scene
            .items()
            .iter()
            .filter_map(|item| match item {
                Item::Sketched(sketched) => Some(&sketched.shapes),
                _ => None,
            })
            .flatten()
            .filter_map(|shape| match shape {
                Shape::Picture { picture, .. } => {
                    let colours = self.colours_of(&picture.described()?)?;

                    Some((picture.number(), colours))
                }

                _ => None,
            })
            .collect()
    }

    fn colours_of(&self, described: &Described) -> Option<Colours> {
        if *described == Described::SRGB {
            return None;
        }

        let rolls_off = RollOff::between(described.most_light(), self.room);

        Some(Colours {
            rows: narrowed(&(self.kept.from_working * described.into_light()?)),
            signal: match described.signal {
                Signal::Srgb => vde_vk::Signal::Srgb,
                Signal::Gamma(gamma) => vde_vk::Signal::Gamma(gamma as f32),
                Signal::Linear => vde_vk::Signal::Linear,
                Signal::Pq => vde_vk::Signal::Pq,
                Signal::Hlg => vde_vk::Signal::Hlg,

                Signal::Parametric(curves) => {
                    vde_vk::Signal::Parametric(curves.map(|curve| vde_vk::Parametric {
                        gamma: curve.gamma,
                        scale: curve.scale,
                        offset: curve.offset,
                        slope: curve.slope,
                        from: curve.from,
                        above: curve.above,
                        below: curve.below,
                    }))
                }

                Signal::Table(tables) => vde_vk::Signal::Table(tables),
            },
            rolls_off: rolls_off.map(|RollOff { from, to }| [from as f32, to as f32]),
        })
    }

    fn lit(&self, quad: &Quad) -> vde_vk::Quad {
        let Quad {
            area,
            colour,
            corner,
        } = quad;
        let [red, green, blue] = light_of(&self.kept.from_plain, *colour);

        vde_vk::Quad {
            area: sides_of(area),
            colour: [red, green, blue, f32::from(colour.alpha) / 255.0],
            corner: f32::from(*corner),
            paint: Paint::Flat,
        }
    }
}

struct Kept {
    light: LightKept,
    from_plain: Matrix,
    from_working: Matrix,
    into_working: Matrix,
}

impl Kept {
    fn for_a(display: &Display) -> Option<Self> {
        let (light, corners) = if display.primaries.are_near(&Primaries::BT709) {
            (LightKept::InThePlainCorners, Primaries::BT709)
        } else {
            (LightKept::InTheWorkingSpace, Primaries::WORKING)
        };

        Some(Self {
            light,
            from_plain: Primaries::BT709.conversion_to(&corners)?,
            from_working: Primaries::WORKING.conversion_to(&corners)?,
            into_working: corners.conversion_to(&Primaries::WORKING)?,
        })
    }
}

fn correction_for(display: &Display, filter: Filter, kept: &Kept) -> Result<Correction> {
    let correction = display
        .correction_filtered(filter)
        .ok_or(Error::NoCorrection)?;

    Ok(Correction {
        light: kept.light,
        rows: narrowed(&(correction * kept.into_working)),
        curve: match &display.transfer {
            Transfer::Srgb => Curve::Srgb,
            Transfer::Gamma(gamma) => Curve::Gamma(*gamma as f32),
            Transfer::Pq { white_nits } => Curve::Pq {
                white_nits: *white_nits as f32,
            },
            Transfer::Linear => Curve::Linear,
            Transfer::Table(encoding) => Curve::Table(Arc::new(*encoding.signals())),
        },
        glass: None,
    })
}

pub(crate) fn narrowed(matrix: &Matrix) -> [[f32; 3]; 3] {
    matrix.0.map(|row| row.map(|value| value as f32))
}

fn marks_in(steps: &[Step<'_>], known_in: Option<u64>) -> Vec<MarkId> {
    steps
        .iter()
        .filter_map(|step| match step {
            Step::Row(RowAt { row, .. }) => known_in
                .is_none_or(|sheet| !row.is_found_in(sheet))
                .then_some(row),

            Step::Stroke(_) => None,
        })
        .flat_map(|row| row.inks.iter().map(|ink| ink.mark))
        .collect()
}

fn pieces_of(steps: &[Step<'_>], sheet: &Sheet) -> Vec<Rc<[Piece]>> {
    steps
        .iter()
        .filter_map(|step| match step {
            Step::Row(placed) => Some(placed.row.pieces_in(sheet, &placed.under_the_cursor)),
            Step::Stroke(_) => None,
        })
        .collect()
}

fn with_ink<'a>(
    steps: &'a [Step<'_>],
    pieces: &'a [Rc<[Piece]>],
    sheet: &'a Sheet,
) -> Vec<Stroke<'a>> {
    let mut strokes = Vec::with_capacity(steps.len());
    let mut pieces = pieces.iter();
    let mut within = None;

    for step in steps {
        match step {
            Step::Stroke(stroke) => {
                if let Stroke::Within(now) = stroke {
                    within = now.map(|[x, y, width, height]| Rect::new(x, y, width, height));
                }

                strokes.push(*stroke);
            }

            Step::Row(placed) => {
                let pieces = pieces.next().map_or(&[][..], |pieces| pieces);

                if placed.stretch.is_none() {
                    strokes_of_a_row(placed, pieces, (within, sheet), &mut strokes);
                } else {
                    strokes_of_a_stretched_row(placed, sheet, &mut strokes);
                }
            }
        }
    }

    strokes
}

fn strokes_of_a_row<'a>(
    placed: &RowAt,
    pieces: &'a [Piece],
    (within, sheet): (Option<Rect>, &'a Sheet),
    strokes: &mut Vec<Stroke<'a>>,
) {
    let at = [placed.at.x, placed.at.y];

    for piece in pieces {
        match piece {
            Piece::Text(text) => {
                if within.is_none_or(|within| within.meets(&text.reaches_from(at))) {
                    strokes.push(Stroke::Text {
                        text,
                        at,
                        worn: placed.worn,
                        sheet: sheet.texture(),
                    });
                }
            }

            Piece::Coloured { area, seen, alpha } => {
                let [x, y, width, height] = *area;

                let area = [x + at[0] as f32, y + at[1] as f32, width, height];

                strokes.push(coloured_letter((area, *seen), *alpha, placed.worn, sheet));
            }
        }
    }
}

fn strokes_of_a_stretched_row<'a>(placed: &RowAt, sheet: &'a Sheet, strokes: &mut Vec<Stroke<'a>>) {
    for ink in &placed.row.inks {
        let Some(spot) = sheet.spot_of(ink.mark) else {
            continue;
        };
        let origin = ink.from(spot.area.origin);

        let area = placed.stretch.applied_to(sides_of(&Rect {
            origin: Point {
                x: origin.x.saturating_add(placed.at.x),
                y: origin.y.saturating_add(placed.at.y),
            },
            size: spot.area.size,
        }));
        let written = ink.worn_under(&placed.under_the_cursor);

        strokes.push(if spot.is_coloured {
            coloured_letter((area, spot.seen), written.colour[3], placed.worn, sheet)
        } else {
            let (colour, behind) = match placed.worn {
                Worn::AsWritten { opacity } => {
                    let [red, green, blue, alpha] = written.colour;

                    ([red, green, blue, alpha * opacity], written.behind)
                }

                Worn::Anew { colour, behind } => (colour, behind),
            };

            Stroke::Letter {
                area,
                seen: spot.seen,
                colour,
                behind,
                sheet: sheet.texture(),
            }
        });
    }
}

fn coloured_letter(
    (area, seen): ([f32; 4], Seen),
    alpha: f32,
    worn: Worn,
    sheet: &Sheet,
) -> Stroke<'_> {
    Stroke::Picture {
        area,
        seen,
        opacity: match worn {
            Worn::AsWritten { opacity } => alpha * opacity,
            Worn::Anew { colour, .. } => colour[3],
        },
        stored: vde_vk::Stored::AS_USUAL,
        colours: None,
        texture: sheet.texture(),
        content: None,
    }
}

fn picture_of<'a>(image: &'a Image, colours: Option<&'a Colours>) -> Stroke<'a> {
    let texture = &image.picture.texture;
    let area = sides_of(&image.area);
    let content = image.picture.content.as_deref();

    if texture.is_in_yuv() {
        Stroke::Yuv {
            area,
            seen: image.seen,
            opacity: image.opacity,
            written: yuv_in(texture, image.stored),
            colours,
            texture,
            content,
        }
    } else {
        Stroke::Picture {
            area,
            seen: image.seen,
            opacity: image.opacity,
            stored: stored_in(texture, image.stored),
            colours,
            texture,
            content,
        }
    }
}

pub(crate) fn yuv_in(texture: &Texture, stored: Stored) -> vde_vk::Yuv {
    let usual = Stored::usual_for_yuv(texture.height().cast_signed());
    let (written, range) = match stored.yuv {
        Some(written) => (written, stored.range),
        None => (usual.yuv.unwrap_or_default(), usual.range),
    };

    let into_rgb = written.into_rgb(range, texture.bits_of_a_code().unwrap_or(8));

    vde_vk::Yuv {
        rows: narrowed(&into_rgb.matrix),
        lifted: into_rgb.lifted.map(|value| value as f32),
        colour_moved: written.chroma.moved_in_its_plane().map(|side| side as f32),
    }
}

pub(crate) fn stored_in(texture: &Texture, Stored { alpha, range, yuv }: Stored) -> vde_vk::Stored {
    let range = if yuv.is_some() { Range::Full } else { range };
    let (black, stretch) = texture
        .bits_of_a_code()
        .map_or((0.0, 1.0), |bits| range.black_and_stretch(bits));

    vde_vk::Stored {
        alpha: match alpha {
            Alpha::Electrical => vde_vk::Alpha::Electrical,
            Alpha::Optical => vde_vk::Alpha::Optical,
            Alpha::Straight => vde_vk::Alpha::Straight,
        },
        black: black as f32,
        stretch: stretch as f32,
    }
}

const fn round_of(round: Round) -> vde_vk::Round {
    let vde_widgets::Rect {
        x,
        y,
        width,
        height,
    } = round.window;

    vde_vk::Round {
        window: [x, y, width, height],
        corner: round.corner,
        opacity: round.opacity,
    }
}

pub(crate) fn shadow_of(
    window: vde_widgets::Rect,
    corner: f32,
    shadow: f32,
) -> Option<Stroke<'static>> {
    const DARKNESS: f32 = 0.26;
    const FALLS_BY: f32 = 0.2;

    let around = window.inset(-shadow).moved(0.0, shadow * FALLS_BY);

    (shadow > 0.0).then_some(Stroke::Quad(vde_vk::Quad {
        area: [around.x, around.y, around.width, around.height],
        colour: [0.0, 0.0, 0.0, DARKNESS],
        corner: 0.0,
        paint: Paint::Shade {
            reach: shadow,
            corner,
            is_of_the_window: true,
        },
    }))
}

pub(crate) const fn sides_of(area: &Rect) -> [f32; 4] {
    let Rect { origin, size } = area;

    [
        origin.x as f32,
        origin.y as f32,
        size.width as f32,
        size.height as f32,
    ]
}

pub(crate) fn plain_light_of(colour: Rgba) -> [f64; 3] {
    static LIGHT: LazyLock<[f64; 256]> =
        LazyLock::new(|| array::from_fn(|value| Transfer::REFERENCE.decoded(value as f64 / 255.0)));

    [colour.red, colour.green, colour.blue].map(|value| LIGHT[usize::from(value)])
}

pub(crate) fn light_of(into_light: &Matrix, colour: Rgba) -> [f32; 3] {
    into_light
        .applied_to(plain_light_of(colour))
        .map(|value| value as f32)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rustix::fs::{SeekFrom, seek};
    use vde_color::{Described, Display, Stored};
    use vde_core::{DmaBuf, Layout, Rect, Rgb, Rgba, Seen, Size};
    use vde_vk::{Half, Onto};
    use vde_widgets::{Shape, Size as Written, Tint};

    use crate::{Error, Image, Quad, Renderer, Scene, Sketched};

    const SIZE: Size = Size {
        width: 16,
        height: 16,
    };
    const COLOURS: [Rgba; 6] = [
        Rgba::opaque(0x16, 0x18, 0x1d),
        Rgba::opaque(0x7a, 0xa2, 0xf7),
        Rgba::opaque(0xff, 0x00, 0x00),
        Rgba::opaque(0x00, 0xff, 0x00),
        Rgba::opaque(0x01, 0x02, 0x03),
        Rgba::opaque(0xff, 0xff, 0xff),
    ];

    fn drawn_by(renderer: &Renderer, size: Size, shapes: Vec<Shape>, scale: f32) -> Vec<u8> {
        let mut canvas = renderer
            .canvas_to_read(Onto::plain(size), &Display::SRGB)
            .unwrap();
        let mut scene = Scene::default();

        scene.sketched(Sketched {
            shapes,
            from: (0.0, 0.0),
            scale,
            stretched: (1.0, 1.0),
        });
        canvas.draw_to_read(&scene).unwrap();
        canvas.read().unwrap().unwrap().to_vec()
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn what_is_drawn_onto_the_paper_of_another_is_the_same_that_is_read_back() {
        let renderer = Renderer::open(None).unwrap();
        let modifiers = renderer.modifiers(SIZE).unwrap();

        let theirs = renderer.canvas(SIZE, &modifiers, &Display::SRGB).unwrap();
        let memory = theirs.exported(Half::First).unwrap();
        let paper = renderer.paper(&memory).unwrap();
        let mut on_paper = renderer
            .canvas_for_papers(Onto::plain(SIZE), &Display::SRGB)
            .unwrap();
        let mut reader = renderer
            .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
            .unwrap();
        let mut scene = Scene::default();
        let colour = COLOURS[1];

        assert_eq!(theirs.owned_images(), 2);
        assert_eq!(reader.owned_images(), 1);
        assert_eq!(on_paper.owned_images(), 0);

        scene.quad(Quad {
            area: Rect::new(0, 0, SIZE.width, SIZE.height),
            colour,
            corner: 0,
        });
        on_paper.draw_onto(&scene, &paper).unwrap();
        drop(on_paper);

        reader.draw_to_read(&scene).unwrap();

        let direct = reader.read().unwrap().unwrap().to_vec();
        let seen = renderer.imported(&memory).unwrap();
        let mut again = Scene::default();

        assert!(
            direct
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..3] == [colour.blue, colour.green, colour.red])
        );

        again.image(Image {
            area: Rect::new(0, 0, SIZE.width, SIZE.height),
            seen: Seen::WHOLE,
            picture: seen,
            opacity: 1.0,
            colours: Described::SRGB,
            stored: Stored::default(),
            is_opaque: false,
        });
        reader.draw_to_read(&again).unwrap();

        for (found, wanted) in reader.read().unwrap().unwrap().iter().zip(&direct) {
            assert!(found.abs_diff(*wanted) <= 1, "{found} is not {wanted}");
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_renderer_opened_anew_draws_what_the_former_one_drew_with_the_same_letters() {
        let words = || {
            vec![Shape::Text {
                x: 0.0,
                y: 0.0,
                text: "H".into(),
                size: Written::Plain,
                tint: Tint::solid(Rgb::new(255, 255, 255)),
                behind: Rgb::new(0, 0, 0),
                is_bold: false,
            }]
        };
        let former = Renderer::open(None).unwrap();

        let drawn = drawn_by(&former, SIZE, words(), 1.0);
        let renderer = former.opened_anew(None).unwrap();

        assert!(Arc::ptr_eq(
            renderer.letters().fonts(),
            former.letters().fonts()
        ));

        drop(former);

        assert_eq!(drawn_by(&renderer, SIZE, words(), 1.0), drawn);
    }

    fn shown_picture(shade: u8) -> Shape {
        const SIDE: i32 = 16;

        let pixels = vde_core::Pixels {
            size: Size {
                width: SIDE,
                height: SIDE,
            },
            bytes: vde_core::Bytes::from([shade, shade, shade, 255].repeat((SIDE * SIDE) as usize)),
        };

        Shape::Picture {
            rect: vde_widgets::Rect::new(0.0, 0.0, 16.0, 16.0),
            picture: vde_core::Picture::of_bytes(pixels),
            opacity: 1.0,
        }
    }

    fn in_one_scene(shapes: Vec<Shape>) -> Scene {
        let mut scene = Scene::default();

        scene.sketched(Sketched {
            shapes,
            from: (0.0, 0.0),
            scale: 1.0,
            stretched: (1.0, 1.0),
        });
        scene
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn a_frame_that_got_no_memory_leaves_the_last_one_and_is_drawn_whole_once_there_is_some() {
        let renderer = Renderer::open_to_draw().unwrap();
        let mut canvas = renderer
            .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
            .unwrap();

        let mut drawn = |shade| {
            let done = canvas.draw_to_read(&in_one_scene(vec![shown_picture(shade)]));

            done.map(|_| canvas.read().unwrap().unwrap().to_vec())
        };

        let before = drawn(40).unwrap();

        renderer.has_no_memory_left(true);

        assert!(drawn(200).is_err_and(|error| error.is_for_want_of_memory()));
        assert!(
            renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .is_err_and(|error| error.is_for_want_of_memory())
        );

        renderer.lets_go_of_what_it_can_spare();
        renderer.has_no_memory_left(false);

        let after = drawn(200).unwrap();

        assert_ne!(before[..3], after[..3]);
        assert_eq!(after[..3], [200, 200, 200]);
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn letters_that_fill_their_sheet_are_written_anew_on_it_where_no_memory_is_left_for_a_larger() {
        const KINDS: u32 = 900;

        let renderer = Renderer::open_to_draw().unwrap();
        let (width, height) = (400, 60);

        let onto = Onto::plain(Size { width, height });
        let words = |from: u32| {
            let text: String = (from..from + 30)
                .map(|at| char::from_u32(0x4e00 + at).unwrap())
                .collect();

            in_one_scene(vec![Shape::Text {
                x: 0.0,
                y: 0.0,
                text: text.into(),
                size: Written::Large,
                tint: Tint::solid(Rgb::new(255, 255, 255)),
                behind: Rgb::new(0, 0, 0),
                is_bold: false,
            }])
        };
        let mut canvas = renderer.canvas_to_read(onto, &Display::SRGB).unwrap();

        canvas.draw_to_read(&words(0)).unwrap();
        canvas.read().unwrap();
        renderer.has_no_memory_left(true);

        for from in (30..KINDS).step_by(30) {
            canvas.draw_to_read(&words(from)).unwrap();
        }

        let crowded = canvas.read().unwrap().unwrap().to_vec();

        renderer.has_no_memory_left(false);

        let fresh = Renderer::open_to_draw().unwrap();
        let mut wanted = fresh.canvas_to_read(onto, &Display::SRGB).unwrap();

        wanted.draw_to_read(&words(KINDS - 30)).unwrap();

        assert_eq!(crowded, wanted.read().unwrap().unwrap());
    }

    fn drawn_by_a_program(renderer: &Renderer, modifier: u64) -> DmaBuf {
        let mut canvas = renderer.canvas(SIZE, &[modifier], &Display::SRGB).unwrap();
        let mut scene = Scene::default();

        for (at, colour) in (0..).zip(COLOURS) {
            scene.quad(Quad {
                area: Rect::new(at * 2, at, 2, SIZE.height),
                colour,
                corner: 0,
            });
        }

        canvas.draw(&scene, Half::First).unwrap();
        canvas.pixels().unwrap();
        canvas.exported(Half::First).unwrap()
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_picture_drawn_by_a_program_is_shown_from_where_it_is_in_every_layout() {
        let renderer = Renderer::open(None).unwrap();
        let modifiers = renderer.modifiers(SIZE).unwrap();
        let known = renderer.layouts();

        let mut canvas = renderer.canvas(SIZE, &modifiers, &Display::SRGB).unwrap();

        for modifier in modifiers {
            let drawn = drawn_by_a_program(&renderer, modifier);
            let is_known = known.iter().any(|layout| {
                (layout.format, layout.modifier, layout.planes as usize)
                    == (drawn.format, modifier, drawn.planes.len())
            });

            assert!(is_known, "{modifier:#x}");

            let picture = renderer.imported(&drawn).unwrap();
            let mut scene = Scene::default();

            for y in [0, 1] {
                scene.image(Image {
                    area: Rect::new(0, y, SIZE.width, SIZE.height),
                    seen: Seen::WHOLE,
                    picture: picture.clone(),
                    opacity: 1.0,
                    colours: Described::SRGB,
                    stored: Stored::default(),
                    is_opaque: false,
                });
            }

            for half in [Half::First, Half::Second] {
                canvas.draw(&scene, half).unwrap();
            }

            let pixels = canvas.pixels().unwrap().unwrap();

            for (at, colour) in COLOURS.into_iter().enumerate() {
                let found = (12 * 16 + at * 2) * 4;

                assert_eq!(
                    pixels[found..found + 3],
                    [colour.blue, colour.green, colour.red],
                    "{modifier:#x}"
                );
            }

            assert!(matches!(
                picture.fill(SIZE.width as u32 * 4, |_| Ok(())),
                Err(Error::Vulkan(vde_vk::Error::NotOurs))
            ));
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_picture_that_does_not_fit_its_memory_or_is_not_known_is_refused() {
        let renderer = Renderer::open(None).unwrap();
        let drawn = drawn_by_a_program(&renderer, DmaBuf::LINEAR);
        let unknown = DmaBuf {
            format: 0,
            memory: drawn.memory.try_clone().unwrap(),
            memory_of_colour: None,
            planes: drawn.planes.clone(),
            ..drawn
        };
        let vast = DmaBuf {
            size: Size {
                width: 64,
                height: 4096,
            },
            ..drawn
        };

        assert!(matches!(
            renderer.imported(&unknown),
            Err(Error::Vulkan(vde_vk::Error::Format { format: 0 }))
        ));
        assert!(matches!(
            renderer.imported(&vast),
            Err(Error::Vulkan(vde_vk::Error::TooShort { .. }))
        ));
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_picture_whose_tiles_go_past_the_end_of_its_file_is_refused_in_every_layout() {
        let renderer = Renderer::open(None).unwrap();
        let taken: Vec<_> = renderer
            .layouts()
            .into_iter()
            .filter(|layout| layout.format == DmaBuf::XRGB8888 && layout.planes == 1)
            .collect();
        let length_of = |drawn: &DmaBuf| seek(&drawn.memory, SeekFrom::End(0)).unwrap();

        let small = drawn_by_a_program(&renderer, DmaBuf::LINEAR);
        let mut refused = 0;

        for Layout { modifier, .. } in taken {
            let Ok(own) = renderer.canvas(SIZE, &[modifier], &Display::SRGB) else {
                continue;
            };
            let own = own.exported(Half::First).unwrap();
            let claimed = DmaBuf {
                memory: small.memory.try_clone().unwrap(),
                memory_of_colour: None,
                planes: own.planes.clone(),
                ..own
            };

            assert!(renderer.imported(&own).is_ok(), "{modifier:#x}");

            if length_of(&own) > length_of(&small) {
                refused += 1;

                assert!(
                    matches!(
                        renderer.imported(&claimed),
                        Err(Error::Vulkan(vde_vk::Error::TooShort { .. }))
                    ),
                    "{modifier:#x}"
                );
            }
        }

        eprintln!("{refused} layouts need more than the file of a small picture has");
    }

    mod drawn {
        mod celled;
        mod fading;
        mod hidden;
        mod kept;
        mod magnified;
        mod measured;
        mod regional;
        mod shrunk;
        mod warm;
        mod yuv;

        use std::{any::Any, rc::Rc, sync::Arc};

        use vde_color::{
            Alpha, Chromaticity, Described, Display, Filter, Measured, Nits, Primaries, Range,
            RollOff, Signal, Stored, Transfer,
        };
        use vde_core::{Columns, Rect, Rgb, Rgba, Seen, Size};
        use vde_vk::{Depth, Onto};
        use vde_widgets::{
            Gaps, Icon, Lettered, RowFont, SetLine, Shape, Size as Written, Tint, Word,
        };

        use super::{COLOURS, SIZE, drawn_by};
        use crate::{Image, Quad, Renderer, Scene, Sketched};

        fn shown(display: &Display, colour: Rgba) -> [u8; 3] {
            shown_filtered(display, colour, Filter::default())
        }

        fn shown_filtered(display: &Display, colour: Rgba, filter: Filter) -> [u8; 3] {
            let renderer = Renderer::open_to_draw().unwrap();

            let mut canvas = renderer.canvas_to_read(Onto::plain(SIZE), display).unwrap();
            let mut scene = Scene::default();

            canvas.corrects_for(display, filter).unwrap();
            scene.quad(Quad {
                area: Rect::new(0, 0, SIZE.width, SIZE.height),
                colour,
                corner: 0,
            });
            canvas.draw_to_read(&scene).unwrap();

            let pixels = canvas.read().unwrap().unwrap();

            [pixels[2], pixels[1], pixels[0]]
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_colour_goes_to_an_srgb_display_and_comes_out_as_it_was() {
            for colour in COLOURS {
                assert_eq!(
                    shown(&Display::SRGB, colour),
                    [colour.red, colour.green, colour.blue]
                );
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_warmed_screen_shows_white_as_warm_as_asked_and_black_as_black() {
            const KELVIN: f64 = 3400.0;

            let hdr = Display::hdr(Primaries::DISPLAY_P3, 203.0, 0.0, 600.0);

            for display in [Display::SRGB, hdr] {
                let gains = display
                    .correction_filtered(Filter::warmed(KELVIN))
                    .unwrap()
                    .applied_to([1.0; 3]);
                let wanted =
                    gains.map(|gain| (display.transfer.encoded(gain) * 255.0).round() as i32);

                let white = shown_filtered(
                    &display,
                    Rgba::opaque(255, 255, 255),
                    Filter::warmed(KELVIN),
                );
                let black = shown_filtered(&display, Rgba::opaque(0, 0, 0), Filter::warmed(KELVIN));

                for (found, wanted) in white.into_iter().zip(wanted) {
                    assert!((i32::from(found) - wanted).abs() <= 1, "{white:?}");
                }

                assert_eq!(black, [0; 3], "{display:?}");
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn greys_warmed_by_drawing_are_those_a_table_of_the_screen_makes() {
            const KELVIN: f64 = 3400.0;

            let table = Display::SRGB.warm_table(KELVIN, 256).unwrap();

            for grey in [0, 1, 32, 128, 200, 255] {
                let colour = Rgba::opaque(grey, grey, grey);

                let drawn = shown_filtered(&Display::SRGB, colour, Filter::warmed(KELVIN));

                for (channel, found) in drawn.into_iter().enumerate() {
                    let looked_up = i32::from(table[usize::from(grey)][channel] >> 8);

                    assert!(
                        (i32::from(found) - looked_up).abs() <= 1,
                        "{grey} {drawn:?}"
                    );
                }
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_picture_taken_beside_a_warmed_screen_keeps_its_true_colours() {
            let renderer = Renderer::open_to_draw().unwrap();

            let mut screen = renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .unwrap();
            let mut taken = renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .unwrap();
            let mut scene = Scene::default();

            screen
                .corrects_for(&Display::SRGB, Filter::warmed(3400.0))
                .unwrap();
            scene.quad(Quad {
                area: Rect::new(0, 0, SIZE.width, SIZE.height),
                colour: Rgba::opaque(255, 255, 255),
                corner: 0,
            });
            screen.draw_to_read(&scene).unwrap();
            taken.draw_to_read(&scene).unwrap();

            assert!(screen.read().unwrap().unwrap()[0] < 200);
            assert_eq!(taken.read().unwrap().unwrap()[..3], [255; 3]);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_picture_in_srgb_comes_out_as_it_was() {
            let renderer = Renderer::open_to_draw().unwrap();

            let mut canvas = renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .unwrap();
            let picture = renderer.picture(SIZE, false).unwrap();
            let mut scene = Scene::default();

            let shown: Vec<u8> = (0..=u8::MAX)
                .flat_map(|value| [value, value.wrapping_mul(7), u8::MAX - value, u8::MAX])
                .collect();

            picture
                .fill(SIZE.width as u32 * 4, |bytes| {
                    bytes.copy_from_slice(&shown);
                    Ok(())
                })
                .unwrap();
            scene.image(Image {
                area: Rect::new(0, 0, SIZE.width, SIZE.height),
                seen: Seen::WHOLE,
                picture,
                opacity: 1.0,
                colours: Described::SRGB,
                stored: Stored::default(),
                is_opaque: false,
            });
            canvas.draw_to_read(&scene).unwrap();

            for (found, wanted) in canvas.read().unwrap().unwrap().iter().zip(&shown) {
                assert!(found.abs_diff(*wanted) <= 1, "{found} is not {wanted}");
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn only_the_rows_that_changed_are_read_and_the_others_stay() {
            const STRIDE: u32 = SIZE.width as u32 * 4;

            let renderer = Renderer::open_to_draw().unwrap();

            let mut canvas = renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .unwrap();
            let picture = renderer.picture(SIZE, false).unwrap();
            let mut scene = Scene::default();
            let last = SIZE.height as u32 - 1;

            picture
                .fill(STRIDE, |bytes| {
                    bytes.fill(40);
                    Ok(())
                })
                .unwrap();
            picture
                .fill_rows(STRIDE, last..u32::MAX, |rows, bytes| {
                    assert_eq!((rows, bytes.len()), (last..last + 1, STRIDE as usize));

                    bytes.fill(200);
                    Ok(())
                })
                .unwrap();
            scene.image(Image {
                area: Rect::new(0, 0, SIZE.width, SIZE.height),
                seen: Seen::WHOLE,
                picture,
                opacity: 1.0,
                colours: Described::SRGB,
                stored: Stored::default(),
                is_opaque: false,
            });
            canvas.draw_to_read(&scene).unwrap();

            let shown = canvas.read().unwrap().unwrap();
            let (above, below) = shown.split_at(last as usize * STRIDE as usize);

            assert!(
                above
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel[0].abs_diff(40) <= 1)
            );
            assert!(
                below
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel[0].abs_diff(200) <= 1)
            );
        }

        fn drawn_on(size: Size, shapes: Vec<Shape>, scale: f32) -> Vec<u8> {
            drawn_by(&Renderer::open_to_draw().unwrap(), size, shapes, scale)
        }

        fn written(ink: Rgb, behind: Rgb, scale: f32) -> Vec<u8> {
            const PAPER: Size = Size {
                width: 64,
                height: 64,
            };

            let ground = Shape::Fill {
                rect: vde_widgets::Rect::new(0.0, 0.0, 64.0, 64.0),
                tint: Tint::solid(behind),
                radius: 0.0,
            };
            let letter = Shape::Text {
                x: 4.0,
                y: 4.0,
                text: "H".into(),
                size: Written::Large,
                tint: Tint::solid(ink),
                behind,
                is_bold: false,
            };

            drawn_on(PAPER, vec![ground, letter], scale)
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn words_are_drawn_in_their_ink_and_as_heavy_on_dark_as_on_bright() {
            const WHITE: Rgb = Rgb::new(255, 255, 255);
            const BLACK: Rgb = Rgb::new(0, 0, 0);

            let ink_in = |pixels: Vec<u8>, ground: u8| -> u32 {
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|pixel| u32::from(pixel[0].abs_diff(ground)))
                    .sum()
            };
            let on_dark = ink_in(written(WHITE, BLACK, 1.0), 0);
            let on_bright = ink_in(written(BLACK, WHITE, 1.0), 255);
            let twice = ink_in(written(WHITE, BLACK, 2.0), 0);

            assert!(on_dark > 30 * 255, "{on_dark}");
            assert!(on_dark.abs_diff(on_bright) < on_dark / 50);
            assert!((3 * on_dark..5 * on_dark).contains(&twice));

            let red = written(Rgb::new(255, 0, 0), BLACK, 1.0);

            assert!(red.as_chunks::<4>().0.iter().any(|pixel| pixel[2] > 250));
            assert!(red.as_chunks::<4>().0.iter().all(|pixel| pixel[1] < 3));
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn more_letters_than_a_sheet_has_room_for_get_a_larger_one() {
            let renderer = Renderer::open_to_draw().unwrap();
            let mut canvas = renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .unwrap();

            for start in ['!', 'A', 'a'] {
                let mut scene = Scene::default();

                scene.sketched(Sketched {
                    shapes: vec![Shape::Text {
                        x: 0.0,
                        y: 0.0,
                        text: (start..).take(32).collect::<String>().into(),
                        size: Written::Large,
                        tint: Tint::solid(Rgb::new(255, 255, 255)),
                        behind: Rgb::new(0, 0, 0),
                        is_bold: true,
                    }],
                    from: (0.0, 0.0),
                    scale: 8.0,
                    stretched: (1.0, 1.0),
                });
                canvas.draw_to_read(&scene).unwrap();
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn every_shape_there_is_leaves_a_trace_and_keeps_to_its_clip() {
            const PAPER: Size = Size {
                width: 160,
                height: 80,
            };

            let white = Tint::solid(Rgb::new(255, 255, 255));
            let behind = Rgb::new(0, 0, 0);
            let rect = vde_widgets::Rect::new(20.0, 20.0, 100.0, 40.0);
            let family: Arc<str> = "No such family".into();
            let word = Word {
                row: 0,
                column: 1,
                text: "word".to_owned(),
                colour: Rgb::new(255, 255, 255),
                is_bold: true,
            };

            let shapes = [
                Shape::Picture {
                    rect,
                    picture: vde_core::Pixels {
                        size: Size {
                            width: 2,
                            height: 2,
                        },
                        bytes: vec![255; 16],
                    }
                    .into(),
                    opacity: 1.0,
                },
                Shape::Fill {
                    rect,
                    tint: white,
                    radius: 4.0,
                },
                Shape::Light {
                    rect,
                    tint: white,
                    radius: 0.0,
                    middle: 50.0,
                    reach: 20.0,
                    gaps: Some(Gaps {
                        shown: 3.0,
                        step: 5.0,
                    }),
                },
                Shape::Border {
                    rect,
                    tint: white,
                    radius: 4.0,
                    width: 1.0,
                },
                Shape::Wedge {
                    rect: vde_widgets::Rect::new(20.0, 0.0, 80.0, 80.0),
                    inner: 14.0,
                    outer: 36.0,
                    start: 0.0,
                    sweep: std::f32::consts::TAU,
                    edge: 0.0,
                    dash: 0.0,
                    tint: white,
                },
                Shape::Shadow {
                    rect,
                    reach: 8.0,
                    tint: white,
                },
                Shape::Icon {
                    rect,
                    icon: Icon::Folder,
                    tint: white,
                    behind,
                },
                Shape::Named {
                    rect,
                    family: Arc::clone(&family),
                    tint: white,
                    behind,
                },
                Shape::Line {
                    rect,
                    line: SetLine {
                        text: Arc::from("a line set as a whole"),
                        font: RowFont::Cells(1.0),
                        columns: Columns {
                            width: 8.0,
                            tab: 4,
                            are_kept: true,
                            is_leftward: false,
                        },
                        colour: white.colour,
                        inks: Vec::new(),
                        is_bold: false,
                    },
                    behind,
                    opacity: 1.0,
                },
                Shape::Specimen {
                    rect,
                    words: vec![word],
                    lettered: Lettered {
                        family,
                        points: 10.0,
                        weight: 400,
                        bold_weight: 700,
                        bold: None,
                        features: Arc::default(),
                        letter_spacing: 1.0,
                        line_spacing: 0.0,
                        joins: false,
                    },
                    behind,
                    opacity: 1.0,
                },
            ];

            for shape in shapes {
                let clip = Shape::ClipTo(Some(vde_widgets::Rect::new(0.0, 0.0, 70.0, 80.0)));
                let pixels = drawn_on(PAPER, vec![clip, shape.clone()], 1.0);
                let lit: Vec<usize> = pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, pixel)| pixel[0] > 60)
                    .map(|(place, _)| place % PAPER.width as usize)
                    .collect();

                assert!(lit.len() > 10, "{shape:?}");
                assert!(lit.iter().all(|column| *column < 70), "{shape:?}");
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn what_was_lent_is_given_back_once_another_frame_is_drawn_without_it() {
            let renderer = Renderer::open_to_draw().unwrap();

            let mut canvas = renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .unwrap();
            let lender = Rc::new(());
            let mut scene = Scene::default();

            scene.image(Image {
                area: Rect::new(0, 0, 4, 4),
                seen: Seen::WHOLE,
                picture: renderer
                    .picture(SIZE, true)
                    .unwrap()
                    .lent_by(Rc::clone(&lender) as Rc<dyn Any>),
                opacity: 1.0,
                colours: Described::SRGB,
                stored: Stored::default(),
                is_opaque: false,
            });
            canvas.draw_to_read(&scene).unwrap();
            drop(scene);

            assert_eq!(Rc::strong_count(&lender), 2);

            canvas.draw_to_read(&Scene::default()).unwrap();

            assert_eq!(Rc::strong_count(&lender), 1);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn of_frames_in_a_row_only_the_last_holds_what_it_was_lent() {
            let renderer = Renderer::open_to_draw().unwrap();
            let picture = renderer.picture(SIZE, true).unwrap();
            let lenders = [(); 5].map(|()| Rc::new(()));

            let mut canvas = renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .unwrap();

            for (at, lender) in lenders.iter().enumerate() {
                let mut scene = Scene::default();

                scene.image(Image {
                    area: Rect::new(0, 0, 4, 4),
                    seen: Seen::WHOLE,
                    picture: picture.lent_by(Rc::clone(lender) as Rc<dyn Any>),
                    opacity: 1.0,
                    colours: Described::SRGB,
                    stored: Stored::default(),
                    is_opaque: false,
                });
                canvas.draw_to_read(&scene).unwrap();
                drop(scene);

                let held: Vec<usize> = lenders
                    .iter()
                    .enumerate()
                    .filter(|(_, lender)| Rc::strong_count(lender) > 1)
                    .map(|(held, _)| held)
                    .collect();

                assert_eq!(held, [at]);
            }
        }

        #[test]
        #[ignore = "needs lavapipe"]
        fn screens_without_a_table_give_the_pixels_they_gave_before() {
            for ((name, display), [eight, ten]) in golden_displays().into_iter().zip(GIVEN_BEFORE) {
                assert_eq!(golden_pixels(&display, Depth::Eight), eight, "{name}");
                assert_eq!(golden_pixels(&display, Depth::Ten), ten, "{name}");
            }
        }

        const GIVEN_BEFORE: [[[u32; 12]; 2]; 4] = [
            [
                [
                    4279638045, 4279638045, 4286227191, 4286227191, 4294901760, 4294901760,
                    4278255360, 4278255360, 4278256131, 4278256131, 4294967295, 4294967295,
                ],
                [
                    3314648181, 3313598581, 3735694303, 3734645727, 4293918720, 4293918720,
                    3222273024, 3222273024, 3225427980, 3225427980, 4294967295, 4294967295,
                ],
            ],
            [
                [
                    4279638045, 4279638045, 4286424561, 4286359025, 4293994020, 4293994020,
                    4285004106, 4285004107, 4278256131, 4278256131, 4294967295, 4294967295,
                ],
                [
                    3314648179, 3314648179, 3745144776, 3745144776, 4234307730, 4234307730,
                    3655310635, 3656360235, 3226476556, 3226476556, 4294967295, 4294967295,
                ],
            ],
            [
                [
                    4279967267, 4279967267, 4286884850, 4286884850, 4294061355, 4294061355,
                    4285528402, 4285594195, 4278321924, 4278321924, 4294967295, 4294967295,
                ],
                [
                    3335641226, 3335641226, 3777676236, 3777676236, 4239577260, 4239577260,
                    3689915723, 3689916748, 3228577809, 3228577809, 4294967295, 4294967295,
                ],
            ],
            [
                [
                    4280756269, 4280756269, 4285823633, 4285823632, 4287124280, 4287124280,
                    4286026328, 4286091865, 4278387718, 4278387718, 4287927444, 4287927444,
                ],
                [
                    3383917749, 3383917749, 3709314627, 3709314627, 3793041633, 3793041633,
                    3724092771, 3724092772, 3232775191, 3232775191, 3844688466, 3844688466,
                ],
            ],
        ];

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_dark_grey_is_drawn_as_the_same_light_on_every_screen() {
            const WHITE_NITS: f64 = 203.0;

            let renderer = Renderer::open_to_draw().unwrap();
            let onto = Onto {
                depth: Depth::Ten,
                ..Onto::plain(SIZE)
            };
            let screens = [
                Display::SRGB,
                Display::srgb(Primaries::DISPLAY_P3),
                Display::hdr(Primaries::DISPLAY_P3, WHITE_NITS, 0.0, 600.0),
            ];

            for grey in [5, 20, 128] {
                let light = (f64::from(grey) / 255.0).powf(2.2);
                let mut scene = Scene::default();

                scene.quad(Quad {
                    area: Rect::new(0, 0, SIZE.width, SIZE.height),
                    colour: Rgba::opaque(grey, grey, grey),
                    corner: 0,
                });

                for screen in &screens {
                    let shown_as = if screen.is_hdr() {
                        Transfer::Pq {
                            white_nits: WHITE_NITS,
                        }
                        .encoded(light)
                    } else {
                        light.powf(1.0 / 2.2)
                    };
                    let wanted = (shown_as * 1023.0).round() as u32;

                    let mut canvas = renderer.canvas_to_read(onto, screen).unwrap();

                    canvas.draw_to_read(&scene).unwrap();

                    let found =
                        unpack_ten(canvas.read().unwrap().unwrap(), SIZE.width as usize, 4, 4);

                    assert!(
                        found.into_iter().all(|found| found.abs_diff(wanted) <= 1),
                        "{grey} on {screen:?}: {found:?} is not {wanted}"
                    );
                }
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_dark_channel_beside_a_bright_one_comes_out_of_a_plain_screen_as_it_was() {
            for colour in [
                Rgba::opaque(255, 1, 0),
                Rgba::opaque(200, 2, 90),
                Rgba::opaque(0, 255, 3),
                Rgba::opaque(4, 0, 255),
                Rgba::opaque(0, 255, 255),
            ] {
                assert_eq!(
                    shown(&Display::SRGB, colour),
                    [colour.red, colour.green, colour.blue]
                );
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_canvas_that_goes_to_other_corners_and_back_draws_all_of_its_light_anew() {
            let renderer = Renderer::open_to_draw().unwrap();
            let colour = COLOURS[1];
            let mut canvas = renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .unwrap();
            let mut scene = Scene::default();

            scene.quad(Quad {
                area: Rect::new(0, 0, SIZE.width, SIZE.height),
                colour,
                corner: 0,
            });

            for display in [
                Display::SRGB,
                Display::srgb(Primaries::DISPLAY_P3),
                Display::SRGB,
            ] {
                canvas.corrects_for(&display, Filter::default()).unwrap();
                canvas.draw_to_read(&scene).unwrap();

                let pixels = canvas.read().unwrap().unwrap();

                assert_eq!(
                    [pixels[2], pixels[1], pixels[0]],
                    shown(&display, colour),
                    "{display:?}"
                );
            }
        }

        fn golden_displays() -> [(&'static str, Display); 4] {
            let panel = Primaries {
                red: Chromaticity { x: 0.664, y: 0.329 },
                green: Chromaticity { x: 0.279, y: 0.672 },
                blue: Chromaticity { x: 0.152, y: 0.044 },
                white: Chromaticity { x: 0.313, y: 0.329 },
            };
            let gamma = Display {
                transfer: Transfer::Gamma(2.4),
                ..Display::srgb(panel)
            };

            [
                ("srgb", Display::SRGB),
                ("panel", Display::srgb(panel)),
                ("gamma", gamma),
                ("pq", Display::pq(Primaries::BT2020, 203.0, 1000.0)),
            ]
        }

        fn golden_pixels(display: &Display, depth: Depth) -> Vec<u32> {
            let renderer = Renderer::open_to_draw().unwrap();
            let onto = Onto {
                depth,
                ..Onto::plain(SIZE)
            };

            let mut canvas = renderer.canvas_to_read(onto, display).unwrap();
            let mut scene = Scene::default();

            for (row, colour) in COLOURS.into_iter().enumerate() {
                scene.quad(Quad {
                    area: Rect::new(0, row as i32 * 2, SIZE.width, 2),
                    colour,
                    corner: 0,
                });
            }

            canvas.draw_to_read(&scene).unwrap();

            let pixels = canvas.read().unwrap().unwrap();

            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .step_by(SIZE.width as usize + 1)
                .take(COLOURS.len() * 2)
                .map(|bytes| u32::from_le_bytes(*bytes))
                .collect()
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn the_shader_corrects_as_vde_color_does() {
            let panel = Primaries {
                red: Chromaticity { x: 0.664, y: 0.329 },
                green: Chromaticity { x: 0.279, y: 0.672 },
                blue: Chromaticity { x: 0.152, y: 0.044 },
                white: Chromaticity { x: 0.313, y: 0.329 },
            };
            let curves = [
                Transfer::Srgb,
                Transfer::Gamma(2.2),
                Transfer::Pq { white_nits: 203.0 },
            ];

            for transfer in curves {
                let display = Display {
                    primaries: panel,
                    transfer: transfer.clone(),
                    ..Display::SRGB
                };
                let conversion = Primaries::BT709.conversion_to(&panel).unwrap();

                for colour in COLOURS {
                    let light =
                        conversion
                            .applied_to([colour.red, colour.green, colour.blue].map(|value| {
                                Transfer::REFERENCE.decoded(f64::from(value) / 255.0)
                            }));
                    let wanted = light.map(|light| (transfer.encoded(light) * 255.0).round() as u8);

                    for (found, wanted) in shown(&display, colour).into_iter().zip(wanted) {
                        assert!(
                            found.abs_diff(wanted) <= 1,
                            "{transfer:?} {colour:?}: {found} is not {wanted}"
                        );
                    }
                }
            }
        }

        fn measured_profile(gammas: [f64; 3], calibration: Option<[f64; 3]>) -> Vec<u8> {
            const COLORANTS: [[f64; 3]; 3] = [
                [0.515_12, 0.241_20, -0.001_05],
                [0.291_98, 0.692_25, 0.041_89],
                [0.157_10, 0.066_57, 0.784_07],
            ];
            const WHITE: [f64; 3] = [0.950_46, 1.0, 1.089_06];

            let numbers = |values: &[f64]| -> Vec<u8> {
                values
                    .iter()
                    .flat_map(|value| ((value * 65_536.0).round() as i32).to_be_bytes())
                    .collect()
            };
            let xyz = |values: [f64; 3]| [&b"XYZ \0\0\0\0"[..], &numbers(&values)].concat();
            let gamma = |gamma: f64| [&b"para\0\0\0\0\0\0\0\0"[..], &numbers(&[gamma])].concat();
            let [red, green, blue] = COLORANTS;

            let mut tags = vec![
                (*b"rXYZ", xyz(red)),
                (*b"gXYZ", xyz(green)),
                (*b"bXYZ", xyz(blue)),
                (*b"wtpt", xyz(WHITE)),
                (*b"rTRC", gamma(gammas[0])),
                (*b"gTRC", gamma(gammas[1])),
                (*b"bTRC", gamma(gammas[2])),
            ];

            if let Some(most) = calibration {
                let formula: Vec<f64> =
                    most.into_iter().flat_map(|most| [1.1, 0.0, most]).collect();

                tags.push((
                    *b"vcgt",
                    [&b"vcgt\0\0\0\0\0\0\0\x01"[..], &numbers(&formula)].concat(),
                ));
            }

            let mut header = vec![0; 128];

            header[8] = 4;
            header[12..24].copy_from_slice(b"mntrRGB XYZ ");
            header[36..40].copy_from_slice(b"acsp");

            let mut table = (tags.len() as u32).to_be_bytes().to_vec();
            let mut data = Vec::new();
            let data_at = 128 + 4 + tags.len() * 12;

            for (name, value) in &tags {
                table.extend(name);
                table.extend(((data_at + data.len()) as u32).to_be_bytes());
                table.extend((value.len() as u32).to_be_bytes());
                data.extend(value);
            }

            [header, table, data].concat()
        }

        fn every_kind_of_colour() -> Vec<Rgba> {
            (0..=u8::MAX)
                .map(|at| match at {
                    0..128 => Rgba::opaque(at * 2, at * 2, at * 2),
                    128..160 => Rgba::opaque(at - 128, at - 128, at - 128),
                    160..192 => Rgba::opaque((at - 160) * 8, 0x40, 0xc0),
                    192..224 => Rgba::opaque(0x20, (at - 192) * 8, 0x80),
                    224.. => Rgba::opaque(0xe0, 0x90, (at - 224) * 8),
                })
                .collect()
        }

        fn assert_drawn_as_vde_color_says(display: &Display) {
            let renderer = Renderer::open_to_draw().unwrap();
            let colours = every_kind_of_colour();
            let mut scene = Scene::default();

            for (at, colour) in colours.iter().enumerate() {
                let at = at as i32;

                scene.quad(Quad {
                    area: Rect::new(at % SIZE.width, at / SIZE.width, 1, 1),
                    colour: *colour,
                    corner: 0,
                });
            }

            let onto_working = Primaries::BT709.conversion_to(&Primaries::WORKING).unwrap();
            let correction = display.correction().unwrap();

            for (depth, most) in [(Depth::Eight, 255), (Depth::Ten, 1023)] {
                let onto = Onto {
                    depth,
                    ..Onto::plain(SIZE)
                };
                let mut canvas = renderer.canvas_to_read(onto, display).unwrap();

                canvas.draw_to_read(&scene).unwrap();

                let pixels = canvas.read().unwrap().unwrap();

                for (at, colour) in colours.iter().enumerate() {
                    let (x, y) = (at % SIZE.width as usize, at / SIZE.width as usize);

                    let found = match depth {
                        Depth::Ten => unpack_ten(pixels, SIZE.width as usize, x, y),
                        _ => unpack_eight(pixels, SIZE.width as usize, x, y).map(u32::from),
                    };
                    let working =
                        onto_working
                            .applied_to([colour.red, colour.green, colour.blue].map(|value| {
                                Transfer::REFERENCE.decoded(f64::from(value) / 255.0)
                            }));
                    let light = correction.applied_to(working);

                    for channel in 0..3 {
                        let signal = display.transfer.encoded_in(channel, light[channel]);
                        let wanted = (signal * f64::from(most)).round() as u32;

                        assert!(
                            found[channel].abs_diff(wanted) <= 1,
                            "{depth:?} {colour:?} {channel}: {found:?} is not {wanted}"
                        );
                    }
                }
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn the_shader_encodes_each_channel_of_a_measured_screen_by_its_own_curve() {
            const GAMMAS: [f64; 3] = [1.8, 2.2, 2.6];

            let measured = Measured::from_bytes(&measured_profile(GAMMAS, None)).unwrap();

            assert!(matches!(measured.display.transfer, Transfer::Table(_)));

            assert_drawn_as_vde_color_says(&measured.display);
            assert_drawn_as_vde_color_says(&measured.display.clone().whitened(5000));
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_calibration_the_card_cannot_hold_is_drawn_by_the_last_pass() {
            let bytes = measured_profile([2.2; 3], Some([1.0, 0.9, 0.7]));
            let measured = Measured::from_bytes(&bytes).unwrap();
            let calibrated = measured
                .display
                .calibrated(measured.calibration.as_ref().unwrap());

            assert_ne!(calibrated, measured.display);

            assert_drawn_as_vde_color_says(&calibrated);
        }

        fn shown_stored(described: Described, stored: Stored, texels: &[[u8; 4]]) -> Vec<[u8; 3]> {
            let renderer = Renderer::open_to_draw().unwrap();
            let mut canvas = renderer
                .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                .unwrap();
            let size = Size {
                width: texels.len() as i32,
                height: 1,
            };

            let picture = renderer.picture(size, true).unwrap();
            let mut scene = Scene::default();

            picture
                .fill(size.width as u32 * 4, |bytes| {
                    for (pixel, [red, green, blue, alpha]) in
                        bytes.as_chunks_mut::<4>().0.iter_mut().zip(texels)
                    {
                        *pixel = [*blue, *green, *red, *alpha];
                    }

                    Ok(())
                })
                .unwrap();
            scene.image(Image {
                area: Rect::new(0, 0, SIZE.width, SIZE.height),
                seen: Seen::WHOLE,
                picture,
                opacity: 1.0,
                colours: described,
                stored,
                is_opaque: false,
            });
            canvas.draw_to_read(&scene).unwrap();

            let pixels = canvas.read().unwrap().unwrap();

            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .take(SIZE.width as usize)
                .map(|[blue, green, red, _]| [*red, *green, *blue])
                .collect()
        }

        fn is_close(found: [u8; 3], wanted: [u8; 3]) -> bool {
            found
                .into_iter()
                .zip(wanted)
                .all(|(found, wanted)| found.abs_diff(wanted) <= 2)
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn the_shader_shows_the_same_colour_however_its_clearness_was_written() {
            const COLOUR: [u8; 3] = [0xc0, 0x80, 0x40];
            const COVERS: u8 = 0x80;

            let gamma = Described {
                signal: Signal::Gamma(2.2),
                ..Described::SRGB
            };
            let covers = f64::from(COVERS) / 255.0;
            let written = |share: fn(f64, f64) -> f64| {
                let [red, green, blue] = COLOUR
                    .map(|value| (share(f64::from(value) / 255.0, covers) * 255.0).round() as u8);

                [[red, green, blue, COVERS]]
            };

            for (described, optical) in [
                (
                    Described::SRGB,
                    (|value, covers| {
                        Transfer::REFERENCE.encoded(Transfer::REFERENCE.decoded(value) * covers)
                    }) as fn(f64, f64) -> f64,
                ),
                (gamma, |value, covers: f64| value * covers.powf(1.0 / 2.2)),
            ] {
                let found = |alpha, texels: [[u8; 4]; 1]| {
                    let stored = Stored {
                        alpha,
                        ..Stored::AS_USUAL
                    };

                    shown_stored(described, stored, &texels)[8]
                };
                let electrical = found(Alpha::Electrical, written(|value, covers| value * covers));
                let straight = found(Alpha::Straight, written(|value, _| value));
                let optical = found(Alpha::Optical, written(optical));
                let taken_wrongly = found(Alpha::Straight, written(|value, covers| value * covers));

                assert!(
                    is_close(straight, electrical),
                    "{straight:?} {electrical:?}"
                );
                assert!(is_close(optical, electrical), "{optical:?} {electrical:?}");
                assert!(!is_close(taken_wrongly, electrical), "{taken_wrongly:?}");
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn straight_colours_that_are_stretched_take_nothing_from_what_is_clear() {
            let straight = Stored {
                alpha: Alpha::Straight,
                ..Stored::AS_USUAL
            };
            let texels = [[255, 0, 0, 255], [0, 255, 0, 0]];

            let found = shown_stored(Described::SRGB, straight, &texels);

            assert_eq!(found[0], [255, 0, 0]);
            assert_eq!(found[15], [0, 0, 0]);
            assert!(
                found
                    .iter()
                    .all(|[_, green, blue]| *green == 0 && *blue == 0)
            );
            assert!((1..255).contains(&found[8][0]), "{:?}", found[8]);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_limited_range_is_shown_from_its_black_to_its_white() {
            let limited = Stored {
                range: Range::Limited,
                ..Stored::AS_USUAL
            };

            for (written, wanted) in [(0, 0), (16, 0), (126, 128), (235, 255), (255, 255)] {
                let texels = [[written, written, written, 255]];

                let found = shown_stored(Described::SRGB, limited, &texels)[8];

                assert!(
                    is_close(found, [wanted; 3]),
                    "{written}: {found:?} is not {wanted}"
                );
            }
        }

        fn shown_as_described(display: &Display, described: Described, value: Rgba) -> [f64; 3] {
            let renderer = Renderer::open_to_draw().unwrap();
            let onto = if display.is_hdr() {
                Onto {
                    depth: Depth::Ten,
                    ..Onto::plain(SIZE)
                }
            } else {
                Onto::plain(SIZE)
            };

            let mut canvas = renderer.canvas_to_read(onto, display).unwrap();
            let picture = renderer.picture(SIZE, false).unwrap();
            let mut scene = Scene::default();

            picture
                .fill(SIZE.width as u32 * 4, |bytes| {
                    for pixel in bytes.as_chunks_mut::<4>().0 {
                        *pixel = [value.blue, value.green, value.red, u8::MAX];
                    }

                    Ok(())
                })
                .unwrap();
            scene.image(Image {
                area: Rect::new(0, 0, SIZE.width, SIZE.height),
                seen: Seen::WHOLE,
                picture,
                opacity: 1.0,
                colours: described,
                stored: Stored::default(),
                is_opaque: false,
            });
            canvas.draw_to_read(&scene).unwrap();

            let pixels = canvas.read().unwrap().unwrap();
            let first = *pixels.first_chunk::<4>().unwrap();
            let word = u32::from_le_bytes(first);

            if display.is_hdr() {
                [20, 10, 0].map(|at| f64::from(word >> at & 0x3ff) / 1023.0)
            } else {
                [16, 8, 0].map(|at| f64::from(word >> at & 0xff) / 255.0)
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn the_shader_reads_every_way_to_write_colours_as_vde_color_does() {
            let written = |primaries, signal: Signal| Described {
                primaries,
                signal,
                nits: signal.usual_nits(),
                brightest: None,
                target: None,
            };
            let parametric_channels = Signal::Parametric([
                vde_color::Parametric {
                    gamma: 2.4,
                    scale: 0.94,
                    offset: 0.05,
                    slope: 0.1,
                    from: 0.08,
                    above: 0.02,
                    below: 0.01,
                },
                vde_color::Parametric {
                    gamma: 2.2,
                    scale: 1.05,
                    offset: -0.05,
                    slope: 0.0,
                    from: 0.05 / 1.05,
                    above: 0.0,
                    below: 0.0,
                },
                vde_color::Parametric {
                    gamma: 2.2,
                    scale: 0.95,
                    offset: 0.03,
                    slope: 0.0,
                    from: -0.03 / 0.95,
                    above: 0.02,
                    below: 0.02,
                },
            ]);
            let sampled_table = Signal::Table([
                std::array::from_fn(|step| {
                    let x = step as f64 / (vde_color::TABLE_POINTS - 1) as f64;

                    ((3.0 * x * x - 2.0 * x * x * x) * f64::from(u16::MAX)).round() as u16
                }),
                std::array::from_fn(|step| {
                    let x = step as f64 / (vde_color::TABLE_POINTS - 1) as f64;
                    let y = x.powf(2.2) * (1.0 - 0.2 * x) + 0.2 * x;

                    (y * f64::from(u16::MAX)).round() as u16
                }),
                std::array::from_fn(|step| {
                    let x = step as f64 / (vde_color::TABLE_POINTS - 1) as f64;

                    (x.powf(2.6) * f64::from(u16::MAX)).round() as u16
                }),
            ]);

            let ways = [
                Described {
                    brightest: Some(60.0),
                    ..Described::SRGB
                },
                written(Primaries::DISPLAY_P3, Signal::Gamma(2.2)),
                written(Primaries::BT2020, Signal::Pq),
                written(Primaries::BT2020, Signal::Hlg),
                Described {
                    nits: Nits {
                        white: 40.0,
                        ..Signal::Linear.usual_nits()
                    },
                    ..written(Primaries::BT709, Signal::Linear)
                },
                written(Primaries::DISPLAY_P3, parametric_channels),
                written(Primaries::ADOBE_RGB, sampled_table),
            ];
            let values = [
                Rgba::opaque(0xc0, 0x80, 0x40),
                Rgba::opaque(0x20, 0x90, 0xff),
                Rgba::opaque(0xff, 0xff, 0xff),
            ];

            for display in [
                Display::SRGB,
                Display::hdr(Primaries::DISPLAY_P3, 203.0, 0.0, 600.0),
            ] {
                for (described, value) in ways
                    .iter()
                    .flat_map(|way| values.map(|value| (*way, value)))
                {
                    let signal =
                        [value.red, value.green, value.blue].map(|value| f64::from(value) / 255.0);
                    let light = described
                        .into_light()
                        .unwrap()
                        .applied_to(described.signal.decoded(signal));
                    let brightest = light.into_iter().fold(0.0, f64::max);
                    let rolled = RollOff::between(described.most_light(), display.room())
                        .map_or(1.0, |rolls_off| rolls_off.rolled(brightest) / brightest);
                    let wanted = display
                        .correction()
                        .unwrap()
                        .applied_to(light.map(|light| light * rolled))
                        .map(|light| display.transfer.encoded(light));
                    let found = shown_as_described(&display, described, value);

                    for (found, wanted) in found.into_iter().zip(wanted) {
                        assert!(
                            (found - wanted).abs() < 6e-3,
                            "{described:?} {value:?}: {found} is not {wanted}"
                        );
                    }
                }
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn the_shader_draws_parametric_and_sampled_curves_as_vde_color_does() {
            let parametric = Signal::Parametric([
                vde_color::Parametric {
                    gamma: 2.4,
                    scale: 0.94,
                    offset: 0.05,
                    slope: 0.1,
                    from: 0.08,
                    above: 0.02,
                    below: 0.01,
                },
                vde_color::Parametric {
                    gamma: 2.2,
                    scale: 1.05,
                    offset: -0.05,
                    slope: 0.0,
                    from: 0.05 / 1.05,
                    above: 0.0,
                    below: 0.0,
                },
                vde_color::Parametric {
                    gamma: 2.2,
                    scale: 0.95,
                    offset: 0.03,
                    slope: 0.0,
                    from: -0.03 / 0.95,
                    above: 0.02,
                    below: 0.02,
                },
            ]);
            let table = Signal::Table([
                std::array::from_fn(|step| {
                    let x = step as f64 / (vde_color::TABLE_POINTS - 1) as f64;

                    ((3.0 * x * x - 2.0 * x * x * x) * f64::from(u16::MAX)).round() as u16
                }),
                std::array::from_fn(|step| {
                    let x = step as f64 / (vde_color::TABLE_POINTS - 1) as f64;
                    let y = x.powf(2.2) * (1.0 - 0.2 * x) + 0.2 * x;

                    (y * f64::from(u16::MAX)).round() as u16
                }),
                std::array::from_fn(|step| {
                    let x = step as f64 / (vde_color::TABLE_POINTS - 1) as f64;

                    ((0.02 + 0.98 * x.powf(2.2)) * f64::from(u16::MAX)).round() as u16
                }),
            ]);

            let ways = [
                Described {
                    primaries: Primaries::DISPLAY_P3,
                    signal: parametric,
                    nits: Signal::Srgb.usual_nits(),
                    brightest: None,
                    target: None,
                },
                Described {
                    primaries: Primaries::BT709,
                    signal: table,
                    nits: Signal::Srgb.usual_nits(),
                    brightest: None,
                    target: None,
                },
            ];
            let values = [
                Rgba::opaque(0x00, 0x00, 0x00),
                Rgba::opaque(0x08, 0x10, 0x20),
                Rgba::opaque(0x40, 0x80, 0xc0),
                Rgba::opaque(0xd0, 0x60, 0x90),
                Rgba::opaque(0xff, 0xff, 0xff),
            ];

            for described in ways {
                for value in values {
                    let signal =
                        [value.red, value.green, value.blue].map(|value| f64::from(value) / 255.0);
                    let light = described
                        .into_light()
                        .unwrap()
                        .applied_to(described.signal.decoded(signal));
                    let wanted = Display::SRGB
                        .correction()
                        .unwrap()
                        .applied_to(light)
                        .map(|light| Display::SRGB.transfer.encoded(light));
                    let found = shown_as_described(&Display::SRGB, described, value);

                    for (found, wanted) in found.into_iter().zip(wanted) {
                        assert!(
                            (found - wanted).abs() < 6e-3,
                            "{described:?} {value:?}: {found} is not {wanted}"
                        );
                    }
                }
            }
        }

        fn f16_to_f32(bits: u16) -> f32 {
            let sign = u32::from(bits >> 15) << 31;
            let exponent = u32::from((bits >> 10) & 0x1f);
            let fraction = u32::from(bits & 0x3ff);

            match exponent {
                0 if fraction == 0 => f32::from_bits(sign),

                0 => {
                    let magnitude = fraction as f32 * 2.0_f32.powi(-24);

                    if sign != 0 { -magnitude } else { magnitude }
                }

                31 => f32::from_bits(sign | (0xff << 23) | (fraction << 13)),
                _ => f32::from_bits(sign | ((exponent + 112) << 23) | (fraction << 13)),
            }
        }

        fn f32_to_f16(value: f32) -> u16 {
            let bits = value.to_bits();
            let sign = ((bits >> 16) & 0x8000) as u16;
            let exponent = ((bits >> 23) & 0xff) as i32 - 127;
            let fraction = bits & 0x7f_ffff;

            if exponent > 15 {
                return sign | 0x7c00;
            }

            if exponent < -14 {
                if exponent < -24 {
                    return sign;
                }

                let full = fraction | 0x80_0000;
                let shift = (-14 - exponent) as u32;

                return sign | ((full >> (13 + shift)) as u16);
            }

            let rounded = fraction + 0x1000;

            if rounded & 0x80_0000 != 0 {
                sign | (((exponent + 16) as u16) << 10)
            } else {
                sign | (((exponent + 15) as u16) << 10) | ((rounded >> 13) as u16)
            }
        }

        fn pack_ten(signal: [f64; 3]) -> [u8; 4] {
            let [red, green, blue] =
                signal.map(|value| (value.clamp(0.0, 1.0) * 1023.0).round() as u32);

            let word = (3 << 30) | (red << 20) | (green << 10) | blue;

            word.to_le_bytes()
        }

        fn pack_half(values: [f64; 3]) -> [u8; 8] {
            let [red, green, blue, alpha] = [values[0], values[1], values[2], 1.0]
                .map(|value| f32_to_f16(value as f32).to_le_bytes());

            [
                red[0], red[1], green[0], green[1], blue[0], blue[1], alpha[0], alpha[1],
            ]
        }

        fn unpack_eight(bytes: &[u8], width: usize, x: usize, y: usize) -> [u8; 3] {
            let at = (y * width + x) * 4;

            [bytes[at + 2], bytes[at + 1], bytes[at]]
        }

        fn unpack_ten(bytes: &[u8], width: usize, x: usize, y: usize) -> [u32; 3] {
            let at = (y * width + x) * 4;
            let word = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);

            [20, 10, 0].map(|shift| (word >> shift) & 0x3ff)
        }

        fn unpack_half(bytes: &[u8], width: usize, x: usize, y: usize) -> [f64; 3] {
            let at = (y * width + x) * 8;

            [0, 2, 4].map(|offset| {
                f64::from(f16_to_f32(u16::from_le_bytes([
                    bytes[at + offset],
                    bytes[at + offset + 1],
                ])))
            })
        }

        fn expected_working_of(
            display: &Display,
            described: Option<&Described>,
            working: [f64; 3],
        ) -> [f64; 3] {
            let rolled = described.map_or(working, |described| {
                let brightest = working.into_iter().fold(0.0, f64::max);

                if brightest <= 0.0 {
                    return working;
                }

                let scale = RollOff::between(described.most_light(), display.room())
                    .map_or(1.0, |rolls_off| rolls_off.rolled(brightest) / brightest);

                working.map(|channel| channel * scale)
            });

            display
                .correction()
                .unwrap()
                .applied_to(rolled)
                .map(|light| display.transfer.encoded(light))
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_scene_with_srgb_bt2020_and_pq_patches_is_drawn_right_in_each_format() {
            const PATCH: i32 = 8;
            const COUNT: i32 = 11;
            const BOARD: Size = Size {
                width: PATCH * COUNT,
                height: 8,
            };
            const PQ_NITS: [f64; 4] = [100.0, 203.0, 1000.0, 4000.0];

            let renderer = Renderer::open_to_draw().unwrap();
            let mut scene = Scene::default();
            let to_working = Primaries::BT709.conversion_to(&Primaries::WORKING).unwrap();

            let srgb_patches = [
                Rgba::opaque(255, 255, 255),
                Rgba::opaque(64, 64, 64),
                Rgba::opaque(128, 128, 128),
                Rgba::opaque(192, 192, 192),
            ];
            let mut expected: Vec<(Option<Described>, [f64; 3])> = Vec::new();

            for (slot, colour) in srgb_patches.into_iter().enumerate() {
                scene.quad(Quad {
                    area: Rect::new(slot as i32 * PATCH, 0, PATCH, BOARD.height),
                    colour,
                    corner: 0,
                });

                let linear = [colour.red, colour.green, colour.blue]
                    .map(|value| Transfer::REFERENCE.decoded(f64::from(value) / 255.0));

                expected.push((None, to_working.applied_to(linear)));
            }

            let bt2020_described = Described {
                primaries: Primaries::BT2020,
                signal: Signal::Linear,
                nits: Signal::Linear.usual_nits(),
                brightest: Some(80.0),
                target: None,
            };

            for (offset, primary) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
                .into_iter()
                .enumerate()
            {
                let slot = 4 + offset as i32;
                let picture = renderer
                    .picture_in(
                        Size {
                            width: 1,
                            height: 1,
                        },
                        Depth::Half,
                        false,
                    )
                    .unwrap();

                picture
                    .fill(8, |bytes| {
                        bytes.copy_from_slice(&pack_half(primary));
                        Ok(())
                    })
                    .unwrap();
                scene.image(Image {
                    area: Rect::new(slot * PATCH, 0, PATCH, BOARD.height),
                    seen: Seen::WHOLE,
                    picture,
                    opacity: 1.0,
                    colours: bt2020_described,
                    stored: Stored::default(),
                    is_opaque: false,
                });
                expected.push((Some(bt2020_described), primary));
            }

            let pq_described = Described {
                primaries: Primaries::BT2020,
                signal: Signal::Pq,
                nits: Signal::Pq.usual_nits(),
                brightest: Some(4000.0),
                target: None,
            };

            for (offset, nits) in PQ_NITS.into_iter().enumerate() {
                let slot = 7 + offset as i32;
                let encoded = Transfer::Pq { white_nits: 203.0 }.encoded(nits / 203.0);
                let picture = renderer
                    .picture_in(
                        Size {
                            width: 1,
                            height: 1,
                        },
                        Depth::Ten,
                        false,
                    )
                    .unwrap();

                picture
                    .fill(4, |bytes| {
                        bytes.copy_from_slice(&pack_ten([encoded; 3]));
                        Ok(())
                    })
                    .unwrap();
                scene.image(Image {
                    area: Rect::new(slot * PATCH, 0, PATCH, BOARD.height),
                    seen: Seen::WHOLE,
                    picture,
                    opacity: 1.0,
                    colours: pq_described,
                    stored: Stored::default(),
                    is_opaque: false,
                });
                expected.push((Some(pq_described), [nits / 203.0; 3]));
            }

            let pq_display = Display::pq(Primaries::BT2020, 203.0, 10_000.0);
            let mut pq_canvas = renderer
                .canvas_to_read(
                    Onto {
                        depth: Depth::Ten,
                        ..Onto::plain(BOARD)
                    },
                    &pq_display,
                )
                .unwrap();

            pq_canvas.draw_to_read(&scene).unwrap();

            let pq_bytes = pq_canvas.read().unwrap().unwrap();

            for (slot, (described, working)) in expected.iter().enumerate() {
                let found =
                    unpack_ten(pq_bytes, BOARD.width as usize, slot * PATCH as usize + 4, 4);
                let wanted = expected_working_of(&pq_display, described.as_ref(), *working)
                    .map(|value| (value.clamp(0.0, 1.0) * 1023.0).round() as u32);

                for (found, wanted) in found.into_iter().zip(wanted) {
                    assert!(
                        found.abs_diff(wanted) <= 2,
                        "PQ slot {slot}: {found} is not {wanted}"
                    );
                }
            }

            let white_pq_at_203 =
                (Transfer::Pq { white_nits: 203.0 }.encoded(1.0) * 1023.0).round() as u32;

            assert!(
                unpack_ten(pq_bytes, BOARD.width as usize, 4, 4)[0].abs_diff(white_pq_at_203) <= 1
            );

            let dim_pq = Display::pq(Primaries::BT2020, 100.0, 10_000.0);
            let mut dim_canvas = renderer
                .canvas_to_read(
                    Onto {
                        depth: Depth::Ten,
                        ..Onto::plain(BOARD)
                    },
                    &dim_pq,
                )
                .unwrap();

            dim_canvas.draw_to_read(&scene).unwrap();

            let dim_bytes = dim_canvas.read().unwrap().unwrap();
            let white_pq_at_100 =
                (Transfer::Pq { white_nits: 100.0 }.encoded(1.0) * 1023.0).round() as u32;

            assert!(
                unpack_ten(dim_bytes, BOARD.width as usize, 4, 4)[0].abs_diff(white_pq_at_100) <= 1
            );

            let p3_display = Display::srgb(Primaries::DISPLAY_P3);
            let mut p3_canvas = renderer
                .canvas_to_read(
                    Onto {
                        depth: Depth::Ten,
                        ..Onto::plain(BOARD)
                    },
                    &p3_display,
                )
                .unwrap();

            p3_canvas.draw_to_read(&scene).unwrap();

            let p3_bytes = p3_canvas.read().unwrap().unwrap();

            for (slot, (described, working)) in expected.iter().enumerate() {
                let found =
                    unpack_ten(p3_bytes, BOARD.width as usize, slot * PATCH as usize + 4, 4);
                let wanted = expected_working_of(&p3_display, described.as_ref(), *working)
                    .map(|value| (value.clamp(0.0, 1.0) * 1023.0).round() as u32);

                for (found, wanted) in found.into_iter().zip(wanted) {
                    assert!(
                        found.abs_diff(wanted) <= 2,
                        "P3 slot {slot}: {found} is not {wanted}"
                    );
                }
            }

            assert_eq!(unpack_ten(p3_bytes, BOARD.width as usize, 4, 4), [1023; 3]);

            let linear_display = Display::linear(Primaries::BT2020);
            let mut linear_canvas = renderer
                .canvas_to_read(
                    Onto {
                        depth: Depth::Half,
                        ..Onto::plain(BOARD)
                    },
                    &linear_display,
                )
                .unwrap();

            linear_canvas.draw_to_read(&scene).unwrap();

            let linear_bytes = linear_canvas.read().unwrap().unwrap();

            for (slot, (described, working)) in expected.iter().enumerate() {
                let found = unpack_half(
                    linear_bytes,
                    BOARD.width as usize,
                    slot * PATCH as usize + 4,
                    4,
                );
                let wanted = expected_working_of(&linear_display, described.as_ref(), *working);

                for (found, wanted) in found.into_iter().zip(wanted) {
                    let allowed = (wanted.abs() * 0.015).max(0.01);

                    assert!(
                        (found - wanted).abs() <= allowed,
                        "linear slot {slot}: {found} is not {wanted}"
                    );
                }

                let first_at = (4 * BOARD.width as usize + slot * PATCH as usize + 2) * 8;
                let first = &linear_bytes[first_at..first_at + 8];

                for x in 2..6 {
                    let at = (4 * BOARD.width as usize + slot * PATCH as usize + x) * 8;

                    assert_eq!(&linear_bytes[at..at + 8], first);
                }
            }

            assert!(unpack_half(linear_bytes, BOARD.width as usize, 4, 4)[0] > 0.99);
            assert!(
                unpack_half(
                    linear_bytes,
                    BOARD.width as usize,
                    10 * PATCH as usize + 4,
                    4
                )[0] > 19.0
            );

            let mut srgb_canvas = renderer
                .canvas_to_read(Onto::plain(BOARD), &Display::SRGB)
                .unwrap();

            srgb_canvas.draw_to_read(&scene).unwrap();

            let srgb_bytes = srgb_canvas.read().unwrap().unwrap();

            for (slot, (described, working)) in expected.iter().enumerate() {
                let found = unpack_eight(
                    srgb_bytes,
                    BOARD.width as usize,
                    slot * PATCH as usize + 4,
                    4,
                );
                let wanted = expected_working_of(&Display::SRGB, described.as_ref(), *working)
                    .map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8);

                for (found, wanted) in found.into_iter().zip(wanted) {
                    assert!(
                        found.abs_diff(wanted) <= 2,
                        "sRGB slot {slot}: {found} is not {wanted}"
                    );
                }
            }

            assert_eq!(
                unpack_eight(srgb_bytes, BOARD.width as usize, 4, 4),
                [255; 3]
            );

            let pq_seen: Vec<u8> = (7..11)
                .map(|slot| {
                    unpack_eight(
                        srgb_bytes,
                        BOARD.width as usize,
                        slot * PATCH as usize + 4,
                        4,
                    )[0]
                })
                .collect();

            assert!(
                pq_seen.windows(2).all(|pair| pair[0] < pair[1]),
                "{pq_seen:?}"
            );
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn hdr_is_rolled_off_for_srgb_up_to_the_light_it_reaches_and_linear_white_stays_white() {
            const BOARD: Size = Size {
                width: 32,
                height: 8,
            };

            let renderer = Renderer::open_to_draw().unwrap();
            let mut canvas = renderer
                .canvas_to_read(Onto::plain(BOARD), &Display::SRGB)
                .unwrap();

            let mut read_patches = |described: Described, depth: Depth, rows: &[Vec<u8>]| {
                let mut scene = Scene::default();
                let stride = depth.bytes_of_a_pixel() as u32;

                for (slot, pixel) in rows.iter().enumerate() {
                    let picture = renderer
                        .picture_in(
                            Size {
                                width: 1,
                                height: 1,
                            },
                            depth,
                            false,
                        )
                        .unwrap();

                    picture
                        .fill(stride, |bytes| {
                            bytes.copy_from_slice(pixel);
                            Ok(())
                        })
                        .unwrap();
                    scene.image(Image {
                        area: Rect::new(slot as i32 * 8, 0, 8, BOARD.height),
                        seen: Seen::WHOLE,
                        picture,
                        opacity: 1.0,
                        colours: described,
                        stored: Stored::default(),
                        is_opaque: false,
                    });
                }

                canvas.draw_to_read(&scene).unwrap();

                let bytes = canvas.read().unwrap().unwrap();

                (0..rows.len())
                    .map(|slot| unpack_eight(bytes, BOARD.width as usize, slot * 8 + 4, 4)[0])
                    .collect::<Vec<u8>>()
            };

            let pq = Described {
                primaries: Primaries::BT2020,
                signal: Signal::Pq,
                nits: Signal::Pq.usual_nits(),
                brightest: None,
                target: None,
            };
            let pq_pixels: Vec<Vec<u8>> = [100.0, 203.0, 500.0, 1000.0]
                .map(|nits| {
                    let encoded = Transfer::Pq { white_nits: 203.0 }.encoded(nits / 203.0);

                    pack_ten([encoded; 3]).to_vec()
                })
                .into_iter()
                .collect();

            let pq_seen = read_patches(pq, Depth::Ten, &pq_pixels);

            assert!(
                pq_seen.windows(2).all(|pair| pair[0] < pair[1]),
                "PQ clipped: {pq_seen:?}"
            );

            let hlg = Described {
                primaries: Primaries::BT2020,
                signal: Signal::Hlg,
                nits: Signal::Hlg.usual_nits(),
                brightest: None,
                target: None,
            };
            let hlg_pixels: Vec<Vec<u8>> = [0.5, 0.75, 0.9, 1.0]
                .map(|signal| pack_ten([signal; 3]).to_vec())
                .into_iter()
                .collect();

            let hlg_seen = read_patches(hlg, Depth::Ten, &hlg_pixels);

            assert!(
                hlg_seen.windows(2).all(|pair| pair[0] < pair[1]),
                "HLG clipped: {hlg_seen:?}"
            );

            let scrgb = Described {
                primaries: Primaries::BT709,
                signal: Signal::Linear,
                nits: Nits {
                    white: 203.0,
                    ..Signal::Linear.usual_nits()
                },
                brightest: Some(1000.0),
                target: None,
            };
            let scrgb_pixels: Vec<Vec<u8>> =
                [100.0 / 80.0, 203.0 / 80.0, 500.0 / 80.0, 1000.0 / 80.0]
                    .map(|signal| pack_half([signal; 3]).to_vec())
                    .into_iter()
                    .collect();

            let scrgb_seen = read_patches(scrgb, Depth::Half, &scrgb_pixels);

            assert!(
                scrgb_seen.windows(2).all(|pair| pair[0] < pair[1]),
                "scRGB clipped: {scrgb_seen:?}"
            );

            let ext_linear = Described {
                primaries: Primaries::BT709,
                signal: Signal::Linear,
                nits: Signal::Linear.usual_nits(),
                brightest: None,
                target: None,
            };
            let linear_pixels: Vec<Vec<u8>> = [0.25, 0.5, 1.0]
                .map(|signal| pack_half([signal; 3]).to_vec())
                .into_iter()
                .collect();

            let linear_seen = read_patches(ext_linear, Depth::Half, &linear_pixels);

            assert!(linear_seen[0] < linear_seen[1]);
            assert_eq!(linear_seen[2], 255);
        }
    }
}

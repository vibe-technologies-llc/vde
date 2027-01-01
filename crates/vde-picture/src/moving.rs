mod of_gif;
mod of_png;
mod of_webp;

use std::{io::Cursor, path::Path, sync::Arc, time::Duration};

use vde_core::{Lit, Pixels, Size, Written};

pub(crate) use crate::moving::of_webp::{is_an_animated_webp, size_in_the_stream};
use crate::{
    error::{Error, Result},
    lit,
    moving::{of_gif::GifReel, of_png::PngReel, of_webp::WebPReel},
    read::{Extent, Keeps, Kind, MOST_BYTES, opened, whole},
    shot::shot_in,
    turn::Turn,
};

#[derive(Debug)]
pub struct Frame {
    pub pixels: Pixels,
    pub lasts: Duration,
}

pub struct Moving {
    bytes: Arc<[u8]>,
    reel: Reel,
    canvas: Canvas,
    written: Written,
    turn: Turn,
    plays: Option<u32>,
    played: u32,
    shown_in_this_play: u32,
    is_cut_here: bool,
    is_over: bool,
}

struct Cell {
    area: Area,
    pixels: Pixels,
    then: Then,
    is_laid_over: bool,
    lasts: Duration,
    is_cut: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Area {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Stays,
    IsCleared,
    IsRestored,
}

enum Undo {
    Nothing,
    Clear(Area),
    Restore(Area, Vec<u8>),
}

struct Canvas {
    pixels: Pixels,
    bytes_of_one: usize,
    undo: Undo,
}

enum Reel {
    Gif(Box<GifReel>),
    Png(Box<PngReel>),
    WebP(Box<WebPReel>),
}

struct Opened {
    reel: Reel,
    size: Size,
    plays: Option<u32>,
}

impl Moving {
    pub fn open(path: &Path) -> Result<Option<Self>> {
        Self::open_keeping(path, Keeps::NothingOfItsOwn)
    }

    pub(crate) fn open_keeping(path: &Path, keeps: Keeps) -> Result<Option<Self>> {
        let (file, size) = opened(path)?;

        let bytes = whole(file, path, size, MOST_BYTES)?;

        Kind::of(&bytes).ok_or(Error::Unknown)?;

        if !moves(&bytes) {
            return Ok(None);
        }

        Self::of(bytes.into(), keeps).map(Some)
    }

    pub(crate) fn of(bytes: Arc<[u8]>, keeps: Keeps) -> Result<Self> {
        let turn = shot_in(&mut Cursor::new(&bytes)).turn;
        let written = keeps
            .has_depth()
            .then(|| of_png::light_of_all_frames(&bytes))
            .flatten()
            .map_or_else(Written::default, Written::InHalfFloats);
        let Opened { reel, size, plays } = Reel::open(&bytes, &written)?;

        Ok(Self {
            bytes,
            reel,
            canvas: Canvas::new(Extent::of(size, &written)),
            written,
            turn,
            plays,
            played: 0,
            shown_in_this_play: 0,
            is_cut_here: false,
            is_over: false,
        })
    }

    pub fn size(&self) -> Size {
        self.turn.size_of(self.canvas.pixels.size)
    }

    pub(crate) const fn written(&self) -> Written {
        self.written
    }

    #[expect(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<Frame>> {
        while !self.is_over {
            let cell = if self.is_cut_here {
                Ok(None)
            } else {
                self.reel.cell()
            };

            match cell {
                Ok(Some(cell)) => {
                    self.shown_in_this_play = self.shown_in_this_play.saturating_add(1);
                    self.is_cut_here = cell.is_cut;
                    self.canvas.lay(&cell);

                    return Ok(Some(Frame {
                        pixels: self
                            .turn
                            .applied_to(self.canvas.pixels.clone(), &self.written),
                        lasts: cell.lasts,
                    }));
                }

                ended => {
                    self.played = self.played.saturating_add(1);

                    let is_played_out = self.plays.is_some_and(|plays| self.played >= plays);

                    if self.shown_in_this_play < 2 || is_played_out {
                        self.is_over = true;

                        if self.shown_in_this_play == 0 && self.played == 1 {
                            return Err(ended.err().unwrap_or(Error::NoFrame));
                        }
                    } else {
                        self.begin_again()?;
                    }
                }
            }
        }

        Ok(None)
    }

    fn begin_again(&mut self) -> Result<()> {
        let opened = Reel::open(&self.bytes, &self.written).inspect_err(|_| self.is_over = true)?;

        self.reel = opened.reel;
        self.canvas = Canvas::new(Extent::of(opened.size, &self.written));
        self.shown_in_this_play = 0;
        self.is_cut_here = false;
        Ok(())
    }
}

impl Area {
    fn within(left: usize, top: usize, width: usize, height: usize, canvas: Size) -> Self {
        let (wide, tall) = (canvas.width as usize, canvas.height as usize);

        let (left, top) = (left.min(wide), top.min(tall));

        Self {
            left,
            top,
            width: width.min(wide - left),
            height: height.min(tall - top),
        }
    }

    fn size(self) -> Size {
        Size {
            width: self.width as i32,
            height: self.height as i32,
        }
    }

    fn rows(
        self,
        wide: usize,
        bytes_of_one: usize,
    ) -> impl Iterator<Item = std::ops::Range<usize>> {
        (self.top..self.top + self.height).map(move |row| {
            let start = (row * wide + self.left) * bytes_of_one;

            start..start + self.width * bytes_of_one
        })
    }
}

impl Canvas {
    fn new(extent: Extent) -> Self {
        Self {
            pixels: Pixels {
                size: extent.size,
                bytes: vec![0; extent.length()],
            },
            bytes_of_one: extent.bytes_of_one,
            undo: Undo::Nothing,
        }
    }

    fn lay(&mut self, cell: &Cell) {
        let (wide, each) = (self.pixels.size.width as usize, self.bytes_of_one);
        let bytes = &mut self.pixels.bytes;

        match std::mem::replace(&mut self.undo, Undo::Nothing) {
            Undo::Nothing => {}

            Undo::Clear(area) => {
                for row in area.rows(wide, each) {
                    bytes[row].fill(0);
                }
            }

            Undo::Restore(area, held) => {
                for (row, held) in area
                    .rows(wide, each)
                    .zip(held.chunks(area.width.max(1) * each))
                {
                    bytes[row].copy_from_slice(held);
                }
            }
        }

        self.undo = match cell.then {
            Then::Stays => Undo::Nothing,
            Then::IsCleared => Undo::Clear(cell.area),

            Then::IsRestored => Undo::Restore(
                cell.area,
                cell.area
                    .rows(wide, each)
                    .flat_map(|row| bytes[row].iter().copied())
                    .collect(),
            ),
        };

        let laid = cell.pixels.bytes.chunks(cell.area.width.max(1) * each);

        for (row, from) in cell.area.rows(wide, each).zip(laid) {
            if !cell.is_laid_over {
                bytes[row].copy_from_slice(from);
            } else if each == Lit::BYTES_OF_ONE {
                lit::lay_over(&mut bytes[row], from);
            } else {
                lay_over(&mut bytes[row], from);
            }
        }
    }
}

impl Reel {
    fn open(bytes: &Arc<[u8]>, written: &Written) -> Result<Opened> {
        match Kind::of(bytes) {
            Some(Kind::Gif) => GifReel::open(bytes),
            Some(Kind::Png) => PngReel::open(bytes, written),
            Some(Kind::WebP) => WebPReel::open(bytes),
            _ => Err(Error::Unknown),
        }
    }

    fn cell(&mut self) -> Result<Option<Cell>> {
        match self {
            Self::Gif(reel) => reel.cell(),
            Self::Png(reel) => reel.cell(),
            Self::WebP(reel) => reel.cell(),
        }
    }
}

pub(crate) fn moves(bytes: &[u8]) -> bool {
    match Kind::of(bytes) {
        Some(Kind::Gif) => of_gif::moves(bytes),
        Some(Kind::Png) => of_png::moves(bytes),
        Some(Kind::WebP) => of_webp::moves(bytes),
        _ => false,
    }
}

pub(crate) fn first_frame(bytes: &[u8]) -> Result<Pixels> {
    let mut opened = Reel::open(&Arc::from(bytes), &Written::default())?;

    let cell = opened.reel.cell()?.ok_or(Error::NoFrame)?;

    let mut canvas = Canvas::new(Extent::usual(opened.size));

    canvas.lay(&cell);
    Ok(canvas.pixels)
}

fn lasting(milliseconds: u64) -> Duration {
    const SHORTEST: u64 = 20;
    const INSTEAD: u64 = 100;

    Duration::from_millis(if milliseconds < SHORTEST {
        INSTEAD
    } else {
        milliseconds
    })
}

fn lay_over(under: &mut [u8], over: &[u8]) {
    for (under, over) in under
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(over.as_chunks::<4>().0)
    {
        match over[3] {
            0 => {}
            u8::MAX => *under = *over,

            alpha => {
                let seen_through = u16::from(u8::MAX - alpha);

                for (under, over) in under.iter_mut().zip(over) {
                    let kept = (u16::from(*under) * seen_through + 127) / 255;

                    *under = over.saturating_add(kept as u8);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc, time::Duration};

    use gif::{DisposalMethod, Repeat};
    use png::{BlendOp, DisposeOp};
    use vde_core::Size;

    use super::{Moving, moves};
    use crate::{
        Error, decoded, look,
        made::{
            BLUE, CLEAR, GREEN, GifFrame, RED, WebPFrame, animation_frame, blank_lossy_chunk,
            extended_header, gif_of, moving_webp, png_header, png_of, scratch, seen, small_png,
            webp_of, zlib,
        },
        read,
        read::Keeps,
    };

    const R: u8 = 0;
    const G: u8 = 1;
    const B: u8 = 2;
    const SEE: u8 = 3;
    const HALF_RED: [u8; 4] = [255, 0, 0, 128];
    const SOLID_GREEN: [u8; 4] = [0, 255, 0, 255];
    const SOLID_BLUE: [u8; 4] = [0, 0, 255, 255];

    fn frame(at: (u16, u16), size: (u16, u16), indices: &[u8]) -> GifFrame<'_> {
        GifFrame {
            at,
            size,
            indices,
            delay: 5,
            dispose: DisposalMethod::Keep,
            is_interlaced: false,
        }
    }

    fn opened(bytes: &[u8]) -> Moving {
        Moving::of(Arc::from(bytes), Keeps::NothingOfItsOwn).unwrap()
    }

    fn shown(moving: &mut Moving, count: usize) -> Vec<(Vec<[u8; 4]>, u64)> {
        (0..count)
            .map_while(|_| {
                let frame = moving.next().unwrap()?;

                Some((seen(&frame.pixels), frame.lasts.as_millis() as u64))
            })
            .collect()
    }

    fn pictures(moving: &mut Moving, count: usize) -> Vec<Vec<[u8; 4]>> {
        shown(moving, count)
            .into_iter()
            .map(|(pixels, _)| pixels)
            .collect()
    }

    fn disposing(dispose: DisposalMethod) -> Vec<u8> {
        gif_of(
            (3, 1),
            Repeat::Finite(0),
            &[
                frame((0, 0), (3, 1), &[R, R, R]),
                GifFrame {
                    dispose,
                    ..frame((1, 0), (2, 1), &[G, SEE])
                },
                frame((2, 0), (1, 1), &[B]),
            ],
        )
    }

    #[test]
    fn what_a_frame_of_a_gif_leaves_behind_is_kept_cleared_or_put_back() {
        let third = |dispose| pictures(&mut opened(&disposing(dispose)), 3);

        for dispose in [
            DisposalMethod::Keep,
            DisposalMethod::Background,
            DisposalMethod::Previous,
        ] {
            let frames = third(dispose);

            assert_eq!(frames[0], [RED, RED, RED]);
            assert_eq!(frames[1], [RED, GREEN, RED]);
        }

        assert_eq!(third(DisposalMethod::Keep)[2], [RED, GREEN, BLUE]);
        assert_eq!(third(DisposalMethod::Any)[2], [RED, GREEN, BLUE]);
        assert_eq!(third(DisposalMethod::Background)[2], [RED, CLEAR, BLUE]);
        assert_eq!(third(DisposalMethod::Previous)[2], [RED, RED, BLUE]);
    }

    #[test]
    fn the_rows_of_an_interlaced_frame_are_put_in_their_order() {
        let order = [0, 8, 4, 2, 6, 1, 3, 5, 7, 9];
        let colour_of = |row: usize| [R, G, B][row % 3];

        let indices: Vec<u8> = order.iter().map(|row| colour_of(*row)).collect();
        let bytes = gif_of(
            (1, 10),
            Repeat::Infinite,
            &[GifFrame {
                is_interlaced: true,
                ..frame((0, 0), (1, 10), &indices)
            }],
        );

        let pixels = decoded(&bytes, 0).unwrap();

        let wanted: Vec<_> = (0..10).map(|row| [RED, GREEN, BLUE][row % 3]).collect();

        assert_eq!(seen(&pixels), wanted);
    }

    #[test]
    fn a_frame_that_reaches_beyond_the_picture_is_cut_and_the_first_one_widens_it() {
        let beyond = gif_of(
            (2, 2),
            Repeat::Finite(0),
            &[
                frame((0, 0), (2, 2), &[R, R, R, R]),
                frame((1, 1), (3, 3), &[G, B, B, B, B, B, B, B, B]),
                frame((7, 7), (1, 1), &[B]),
            ],
        );
        let widening = gif_of((1, 1), Repeat::Finite(0), &[frame((1, 0), (1, 1), &[G])]);
        let nowhere = gif_of((0, 0), Repeat::Finite(0), &[frame((0, 0), (2, 1), &[G, B])]);

        let frames = pictures(&mut opened(&beyond), 3);

        assert_eq!(frames[1], [RED, RED, RED, GREEN]);
        assert_eq!(frames[2], frames[1]);
        assert_eq!(seen(&decoded(&widening, 0).unwrap()), [CLEAR, GREEN]);
        assert_eq!(seen(&decoded(&nowhere, 0).unwrap()), [GREEN, BLUE]);
    }

    #[test]
    fn a_gif_is_played_as_often_as_it_says_and_short_times_count_as_a_tenth_of_a_second() {
        let timed = |repeat, delays: [u16; 2]| {
            let [first, second] = delays.map(|delay| GifFrame {
                delay,
                ..frame((0, 0), (1, 1), &[R])
            });

            gif_of((1, 1), repeat, &[first, second])
        };
        let times = |bytes: &[u8]| -> Vec<u64> {
            shown(&mut opened(bytes), 9)
                .into_iter()
                .map(|(_, lasts)| lasts)
                .collect()
        };

        assert_eq!(times(&timed(Repeat::Finite(0), [0, 1])), [100, 100]);
        assert_eq!(times(&timed(Repeat::Finite(1), [2, 7])), [20, 70, 20, 70]);
        assert_eq!(times(&timed(Repeat::Infinite, [3, 3])), [30; 9]);

        let mut once = opened(&timed(Repeat::Finite(0), [2, 2]));

        shown(&mut once, 2);

        assert!(once.next().unwrap().is_none());
        assert!(once.next().unwrap().is_none());
    }

    #[test]
    fn each_play_begins_on_a_clear_picture() {
        let bytes = gif_of(
            (2, 1),
            Repeat::Infinite,
            &[frame((0, 0), (1, 1), &[R]), frame((1, 0), (1, 1), &[G])],
        );

        let frames = pictures(&mut opened(&bytes), 4);

        assert_eq!(
            frames,
            [[RED, CLEAR], [RED, GREEN], [RED, CLEAR], [RED, GREEN]]
        );
    }

    #[test]
    fn a_still_gif_is_a_picture_like_any_other() {
        let bytes = gif_of(
            (2, 1),
            Repeat::Finite(0),
            &[frame((0, 0), (2, 1), &[G, SEE])],
        );
        let folder = scratch("still-gif");
        let path = folder.join("a.gif");

        fs::write(&path, &bytes).unwrap();

        let looked = look(&path, 9).unwrap();

        assert!(!looked.is_moving);
        assert!(Moving::open(&path).unwrap().is_none());
        assert_eq!(seen(&looked.pixels), [GREEN, CLEAR]);
        assert_eq!(read(&path, 9).unwrap(), looked.pixels);
        assert_eq!(decoded(&bytes, 9).unwrap(), looked.pixels);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_moving_picture_is_told_by_look_and_opened_from_its_file() {
        let folder = scratch("moving-gif");
        let path = folder.join("a.gif");

        fs::write(&path, disposing(DisposalMethod::Keep)).unwrap();

        let looked = look(&path, 9).unwrap();
        let mut moving = Moving::open(&path).unwrap().unwrap();

        assert!(looked.is_moving);
        assert_eq!(seen(&looked.pixels), [RED, RED, RED]);
        assert_eq!(
            moving.size(),
            Size {
                width: 3,
                height: 1
            }
        );
        assert_eq!(moving.next().unwrap().unwrap().pixels, looked.pixels);
        assert_eq!(
            moving.next().unwrap().unwrap().lasts,
            Duration::from_millis(50)
        );

        fs::write(&path, b"text").unwrap();

        assert!(matches!(Moving::open(&path), Err(Error::Unknown)));

        fs::write(&path, small_png(&[], [1, 2, 3])).unwrap();

        assert!(Moving::open(&path).unwrap().is_none());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_moving_picture_can_be_handed_to_another_thread() {
        fn is_sendable<T: Send>() {}

        is_sendable::<Moving>();
    }

    struct Step<'a> {
        at: (u32, u32),
        size: (u32, u32),
        rgba: &'a [[u8; 4]],
        blend: BlendOp,
        dispose: DisposeOp,
    }

    fn apng(plays: u32, unshown: Option<[u8; 4]>, steps: &[Step]) -> Vec<u8> {
        let mut bytes = Vec::new();

        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);

        encoder.set_color(png::ColorType::Rgba);
        encoder.set_animated(steps.len() as u32, plays).unwrap();
        encoder.set_sep_def_img(unshown.is_some()).unwrap();

        let mut writer = encoder.write_header().unwrap();

        if let Some(unshown) = unshown {
            writer.write_image_data(&unshown.repeat(2)).unwrap();
        }

        for step in steps {
            writer.set_frame_delay(3, 100).unwrap();
            writer.set_blend_op(step.blend).unwrap();
            writer.set_dispose_op(step.dispose).unwrap();
            writer.set_frame_position(0, 0).unwrap();
            writer
                .set_frame_dimension(step.size.0, step.size.1)
                .unwrap();
            writer.set_frame_position(step.at.0, step.at.1).unwrap();
            writer.write_image_data(step.rgba.as_flattened()).unwrap();
        }

        writer.finish().unwrap();
        bytes
    }

    fn whole(rgba: &[[u8; 4]]) -> Step<'_> {
        Step {
            at: (0, 0),
            size: (2, 1),
            rgba,
            blend: BlendOp::Source,
            dispose: DisposeOp::None,
        }
    }

    fn right<'a>(rgba: &'a [[u8; 4]], blend: BlendOp, dispose: DisposeOp) -> Step<'a> {
        Step {
            at: (1, 0),
            size: (1, 1),
            rgba,
            blend,
            dispose,
        }
    }

    #[test]
    fn the_frames_of_an_apng_are_laid_over_or_in_place_and_disposed_of() {
        let third = |dispose, blend| {
            let bytes = apng(
                1,
                None,
                &[
                    whole(&[SOLID_BLUE, SOLID_BLUE]),
                    right(&[SOLID_GREEN], BlendOp::Source, dispose),
                    Step {
                        at: (0, 0),
                        ..right(&[HALF_RED], blend, DisposeOp::None)
                    },
                ],
            );

            pictures(&mut opened(&bytes), 4)
        };

        let kept = third(DisposeOp::None, BlendOp::Over);
        let cleared = third(DisposeOp::Background, BlendOp::Source);
        let put_back = third(DisposeOp::Previous, BlendOp::Over);

        assert_eq!(kept.len(), 3);
        assert_eq!(kept[0], [BLUE, BLUE]);
        assert_eq!(kept[1], [BLUE, GREEN]);
        assert_eq!(kept[2], [[127, 0, 128, 255], GREEN]);
        assert_eq!(cleared[2], [[0, 0, 128, 128], CLEAR]);
        assert_eq!(put_back[2], [[127, 0, 128, 255], BLUE]);
    }

    #[test]
    fn an_apng_is_played_as_often_as_it_says_without_a_default_picture_that_is_none_of_it() {
        let steps = [
            whole(&[SOLID_GREEN, SOLID_GREEN]),
            whole(&[SOLID_BLUE, SOLID_BLUE]),
        ];
        let bytes = apng(2, Some([255, 0, 0, 255]), &steps);

        let frames = shown(&mut opened(&bytes), 9);

        let green = (vec![GREEN, GREEN], 30);
        let blue = (vec![BLUE, BLUE], 30);

        assert_eq!(
            frames,
            [green.clone(), blue.clone(), green.clone(), blue.clone()]
        );
        assert_eq!(seen(&decoded(&bytes, 0).unwrap()), [RED, RED]);
        assert_eq!(pictures(&mut opened(&apng(0, None, &steps)), 7).len(), 7);
        assert!(!moves(&apng(1, None, &steps[..1])));
    }

    #[test]
    fn an_interlaced_frame_smaller_than_the_picture_is_read_at_its_place() {
        let rgb = |x: u8, y: u8| [10 * x + 1, 10 * y + 1, 7];
        let (width, height) = (3_u8, 3_u8);
        let passes: [(u8, u8, u8, u8); 7] = [
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ];

        let interlaced = |width: u8, height: u8| -> Vec<u8> {
            passes
                .iter()
                .flat_map(|&(left, top, across, down)| {
                    (top..height).step_by(usize::from(down)).flat_map(move |y| {
                        let row: Vec<u8> = (left..width)
                            .step_by(usize::from(across))
                            .flat_map(|x| rgb(x, y))
                            .collect();
                        let filter = (!row.is_empty()).then_some(0);

                        filter.into_iter().chain(row)
                    })
                })
                .collect()
        };
        let control = |sequence: u32, size: (u32, u32), at: (u32, u32)| {
            let numbers = [sequence, size.0, size.1, at.0, at.1];
            let body = [
                numbers.map(u32::to_be_bytes).concat(),
                vec![0, 1, 0, 10, 0, 0],
            ]
            .concat();

            (*b"fcTL", body)
        };
        let mut header = png_header(4, 4, 8, 2);

        header.1[12] = 1;

        let second = [
            2_u32.to_be_bytes().to_vec(),
            zlib(&interlaced(width, height)),
        ]
        .concat();
        let bytes = png_of(&[
            header,
            (
                *b"acTL",
                [2_u32.to_be_bytes(), 1_u32.to_be_bytes()].concat(),
            ),
            control(0, (4, 4), (0, 0)),
            (*b"IDAT", zlib(&interlaced(4, 4))),
            control(1, (width.into(), height.into()), (1, 1)),
            (*b"fdAT", second),
            (*b"IEND", Vec::new()),
        ]);

        let frames = pictures(&mut opened(&bytes), 2);

        let pixel = |x, y| {
            let [red, green, blue] = rgb(x, y);

            [blue, green, red, 255]
        };
        let first: Vec<_> = (0..4)
            .flat_map(|y| (0..4).map(move |x| pixel(x, y)))
            .collect();
        let mut second = first.clone();

        for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
            second[usize::from(y + 1) * 4 + usize::from(x + 1)] = pixel(x, y);
        }

        assert_eq!(frames, [first, second]);
    }

    fn part(at: (u32, u32), rgba: &[[u8; 4]], flags: u8) -> WebPFrame {
        WebPFrame {
            at,
            size: (rgba.len() as u32, 1),
            rgba: rgba.concat(),
            lasts: 40,
            flags,
        }
    }

    #[test]
    fn the_frames_of_a_moving_webp_are_laid_over_or_in_place_and_disposed_of() {
        const OVER: u8 = 0x00;
        const IN_PLACE: u8 = 0x02;
        const CLEARED_AFTER: u8 = 0x01;

        let red = [255, 0, 0, 255];
        let half = [255, 0, 0, 128];
        let third = |flags, second_flags| {
            let bytes = moving_webp(
                (3, 1),
                1,
                &[],
                &[
                    part((0, 0), &[SOLID_BLUE; 3], IN_PLACE),
                    part((2, 0), &[SOLID_GREEN], second_flags),
                    part((0, 0), &[half], flags),
                ],
            );

            pictures(&mut opened(&bytes), 9)
        };

        let over = third(OVER, IN_PLACE);
        let in_place = third(IN_PLACE, IN_PLACE | CLEARED_AFTER);

        assert_eq!(over.len(), 3);
        assert_eq!(over[0], [BLUE, BLUE, BLUE]);
        assert_eq!(over[1], [BLUE, BLUE, GREEN]);
        assert_eq!(over[2], [[127, 0, 128, 255], BLUE, GREEN]);
        assert_eq!(in_place[2], [[0, 0, 128, 128], BLUE, CLEAR]);

        let whole_after_a_small_one_was_cleared = moving_webp(
            (3, 1),
            0,
            &[],
            &[
                part((0, 0), &[red; 3], IN_PLACE),
                part((2, 0), &[SOLID_GREEN], CLEARED_AFTER),
                part((0, 0), &[[0; 4]; 3], OVER),
            ],
        );
        let frames = shown(&mut opened(&whole_after_a_small_one_was_cleared), 5);

        assert_eq!(frames[2].0, [RED, RED, CLEAR]);
        assert_eq!(frames[3].0, [RED, RED, RED]);
        assert_eq!(frames[4], (vec![RED, RED, GREEN], 40));
    }

    #[test]
    fn a_still_look_at_a_webp_of_one_frame_lays_it_where_it_belongs() {
        let bytes = moving_webp((3, 1), 0, &[], &[part((2, 0), &[SOLID_GREEN], 0)]);

        let pixels = decoded(&bytes, 0).unwrap();

        assert!(!moves(&bytes));
        assert_eq!(seen(&pixels), [CLEAR, CLEAR, GREEN]);
    }

    #[test]
    fn a_lossy_frame_with_alpha_of_a_moving_webp_is_read_if_its_sizes_agree() {
        let lossy = |inner: u16, alpha: u8| {
            let mut alpha_chunk = Vec::new();

            crate::parts::append_to_a_riff(
                &mut alpha_chunk,
                *b"ALPH",
                &[&[0][..], &[alpha; 4]].concat(),
            );

            let data = [alpha_chunk, blank_lossy_chunk(inner, inner)].concat();

            webp_of(&[
                extended_header(0x12, 2, 2),
                (*b"ANIM", vec![0; 6]),
                animation_frame((0, 0), (2, 2), 40, 0x02, &data),
                animation_frame((0, 0), (2, 2), 40, 0x02, &data),
            ])
        };

        let sound = pictures(&mut opened(&lossy(2, 0)), 2);

        assert_eq!(sound, [[CLEAR; 4], [CLEAR; 4]]);

        for wrong in [1, 4, 16_383] {
            assert!(
                matches!(
                    opened(&lossy(wrong, 0)).next(),
                    Err(Error::WebPFrame { number: 1 })
                ),
                "{wrong}"
            );
        }
    }

    fn one_of_each() -> [Vec<u8>; 3] {
        let gif = gif_of(
            (4, 4),
            Repeat::Infinite,
            &[
                frame((0, 0), (4, 4), &[R; 16]),
                GifFrame {
                    dispose: DisposalMethod::Previous,
                    is_interlaced: true,
                    ..frame((1, 1), (3, 3), &[G; 9])
                },
            ],
        );
        let apng = apng(
            0,
            None,
            &[
                whole(&[SOLID_GREEN, SOLID_GREEN]),
                right(&[HALF_RED], BlendOp::Over, DisposeOp::Previous),
            ],
        );
        let webp = moving_webp(
            (3, 1),
            0,
            &[],
            &[
                part((0, 0), &[SOLID_BLUE; 3], 0x02),
                part((2, 0), &[SOLID_GREEN], 0x01),
            ],
        );

        [gif, apng, webp]
    }

    fn played(bytes: &[u8]) {
        let _ = decoded(bytes, 8);

        if !moves(bytes) {
            return;
        }

        let Ok(mut moving) = Moving::of(Arc::from(bytes), Keeps::NothingOfItsOwn) else {
            return;
        };

        for _ in 0..6 {
            let Ok(Some(frame)) = moving.next() else {
                return;
            };

            assert_eq!(frame.pixels.size, moving.size());
        }
    }

    #[test]
    fn a_moving_picture_cut_off_anywhere_shows_what_came_before_and_no_fault() {
        for whole in one_of_each() {
            assert!(moves(&whole));

            for length in 0..whole.len() {
                played(&whole[..length]);
            }
        }
    }

    #[test]
    fn a_moving_picture_with_any_byte_spoilt_is_played_without_a_fault() {
        for whole in one_of_each() {
            for place in 0..whole.len() {
                for spoilt in [0x00, 0x01, 0x7f, 0x80, 0xff] {
                    let mut bytes = whole.clone();

                    bytes[place] = spoilt;
                    played(&bytes);
                }
            }
        }
    }

    #[test]
    fn what_came_before_the_break_is_played_over_and_over() {
        let whole = gif_of(
            (2, 1),
            Repeat::Infinite,
            &[
                frame((0, 0), (2, 1), &[R, R]),
                frame((0, 0), (2, 1), &[G, G]),
                frame((0, 0), (2, 1), &[B, B]),
            ],
        );
        let third = whole.iter().rposition(|byte| *byte == 0x2c).unwrap();

        let frames = pictures(&mut opened(&whole[..third + 4]), 5);

        assert_eq!(
            frames,
            [
                [RED, RED],
                [GREEN, GREEN],
                [RED, RED],
                [GREEN, GREEN],
                [RED, RED]
            ]
        );

        let second = whole[..third]
            .iter()
            .rposition(|byte| *byte == 0x2c)
            .unwrap();
        let mut one_left = opened(&whole[..second + 10]);

        assert!(shown(&mut one_left, 9).len() <= 2);
    }

    #[test]
    fn a_picture_that_claims_to_be_vast_is_refused_before_room_is_made_for_it() {
        let vast_screen = gif_of(
            (u16::MAX, u16::MAX),
            Repeat::Infinite,
            &[frame((0, 0), (1, 1), &[R]), frame((0, 0), (1, 1), &[G])],
        );
        let vast_frame = gif_of((1, 1), Repeat::Infinite, &[frame((0, 0), (1, 1), &[R])]);
        let mut vast_frame = vast_frame;

        let begins = vast_frame.iter().rposition(|byte| *byte == 0x2c).unwrap();

        vast_frame[begins + 5..begins + 9].copy_from_slice(&[0xff; 4]);

        let mut too_wide = gif_of((1, 1), Repeat::Infinite, &[frame((0, 0), (1, 1), &[R])]);

        let begins = too_wide.iter().rposition(|byte| *byte == 0x2c).unwrap();

        too_wide[begins + 5..begins + 9].copy_from_slice(&[0x40, 0x9c, 1, 0]);

        let vast_webp = webp_of(&[
            extended_header(0x02, 1 << 24, 1 << 24),
            (*b"ANIM", vec![0; 6]),
        ]);

        for bytes in [vast_screen, vast_frame, too_wide, vast_webp] {
            assert!(
                matches!(decoded(&bytes, 8), Err(Error::TooLarge { .. })),
                "{:?}",
                decoded(&bytes, 8)
            );
        }
    }
}

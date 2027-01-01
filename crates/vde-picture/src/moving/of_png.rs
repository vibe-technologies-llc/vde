use std::{io::Cursor, ops::ControlFlow, sync::Arc};

use png::{BitDepth, BlendOp, DisposeOp, FrameControl, Info, Limits, Reader, Transformations};
use vde_color::Signal;
use vde_core::{Lit, Pixels, Size, Written};

use crate::{
    colour::Correction,
    deep::{Finer, Samples, is_finer_than_eight_bits},
    error::{Error, Result},
    lit::Lamp,
    moving::{Area, Cell, Opened, Reel, Then, lasting},
    parts,
    read::{
        Extent, Letters, MOST_BYTES, MOST_IN_LIGHT, correction_of_a_png, count_of, pixels_of, sized,
    },
};

const MOST_MOVING_IN_LIGHT: usize = MOST_IN_LIGHT / 2;

pub(super) struct PngReel {
    reader: Reader<Cursor<Arc<[u8]>>>,
    size: Size,
    correction: Option<Correction>,
    samples: Samples,
    lamp: Option<Lamp>,
    raw: Vec<u8>,
    frames_left: u32,
    is_at_a_frame: bool,
}

struct Drawn {
    size: Size,
    area: Area,
    control: FrameControl,
    letters: Letters,
    length: usize,
}

impl PngReel {
    pub(super) fn open(bytes: &Arc<[u8]>, written: &Written) -> Result<Opened> {
        let reel = Self::begun(bytes, matches!(written, Written::InHalfFloats(_)))?;

        let animation = reel.reader.info().animation_control.ok_or(Error::NoFrame)?;

        Ok(Opened {
            size: reel.size,
            plays: (animation.num_plays > 0).then_some(animation.num_plays),
            reel: Reel::Png(Box::new(reel)),
        })
    }

    fn begun(bytes: &Arc<[u8]>, keeps_its_depth: bool) -> Result<Self> {
        let limits = Limits {
            bytes: MOST_BYTES as usize,
        };
        let mut decoder = png::Decoder::new_with_limits(Cursor::new(Arc::clone(bytes)), limits);

        let has_sixteen_bits =
            decoder.read_header_info().map_err(failed)?.bit_depth == BitDepth::Sixteen;
        let samples = if has_sixteen_bits && keeps_its_depth {
            Samples::OfSixteenBits
        } else {
            Samples::OfEightBits
        };

        decoder.set_transformations(match samples {
            Samples::OfSixteenBits => Transformations::EXPAND,
            Samples::OfEightBits => Transformations::EXPAND | Transformations::STRIP_16,
        });

        let reader = decoder.read_info().map_err(failed)?;
        let info = reader.info();

        let size = sized(info.width as usize, info.height as usize)?;
        let animation = info.animation_control.ok_or(Error::NoFrame)?;
        let is_at_a_frame = info.frame_control.is_some();
        let correction = correction_of_a_png(info);
        let raw = vec![
            0;
            reader
                .output_buffer_size()
                .ok_or(Error::TooLarge { size })?
        ];
        let letters = Letters::of(reader.output_color_type().0);

        let lamp = Finer::said_by(letters, samples, correction.as_ref())
            .filter(|_| keeps_its_depth)
            .map(|finer| Lamp::of(&finer));

        Ok(Self {
            reader,
            size,
            correction,
            samples,
            lamp,
            raw,
            frames_left: animation.num_frames,
            is_at_a_frame,
        })
    }

    fn drawn(&mut self) -> Result<Option<Drawn>> {
        if self.frames_left == 0 {
            return Ok(None);
        }

        self.frames_left -= 1;

        if !std::mem::take(&mut self.is_at_a_frame) {
            self.reader.next_frame_info().map_err(failed)?;
        }

        let drawn = self.reader.next_frame(&mut self.raw).map_err(failed)?;
        let info = self.reader.info();
        let control = info.frame_control.ok_or(Error::NoFrame)?;

        let size = sized(drawn.width as usize, drawn.height as usize)?;
        let (width, height) = (drawn.width as usize, drawn.height as usize);

        let area = Area::within(
            control.x_offset as usize,
            control.y_offset as usize,
            width,
            height,
            self.size,
        );

        if area.size() != size {
            return Err(Error::TooLarge { size });
        }

        let stride = if info.interlaced {
            self.reader
                .output_line_size(info.width)
                .ok_or(Error::TooLarge { size })?
        } else {
            drawn.line_size
        };
        let line = drawn.line_size;

        for row in 1..height {
            let from = row * stride;

            self.raw.copy_within(from..from + line, row * line);
        }

        Ok(Some(Drawn {
            size,
            area,
            control,
            letters: Letters::of(drawn.color_type),
            length: line * height,
        }))
    }

    pub(super) fn cell(&mut self) -> Result<Option<Cell>> {
        let Some(Drawn {
            size,
            area,
            control,
            letters,
            length,
        }) = self.drawn()?
        else {
            return Ok(None);
        };
        let raw = &self.raw[..length];

        let denominator = match control.delay_den {
            0 => 100,
            denominator => u64::from(denominator),
        };

        Ok(Some(Cell {
            area,
            pixels: match &self.lamp {
                Some(lamp) => lit_by(lamp, size, raw),
                None => pixels_of(size, raw, letters, self.correction.as_ref()),
            },
            then: match control.dispose_op {
                DisposeOp::None => Then::Stays,
                DisposeOp::Background => Then::IsCleared,
                DisposeOp::Previous => Then::IsRestored,
            },
            is_laid_over: control.blend_op == BlendOp::Over,
            lasts: lasting(u64::from(control.delay_num) * 1000 / denominator),
            is_cut: false,
        }))
    }
}

pub(super) fn light_of_all_frames(bytes: &Arc<[u8]>) -> Option<Lit> {
    let mut reel = PngReel::begun(bytes, true).ok()?;

    let lamp = reel.lamp.take()?;

    if count_of(reel.size) > MOST_MOVING_IN_LIGHT {
        return None;
    }

    let signal = lamp.written().signal;
    let most_light = if signal.is_hdr() {
        most_light_told_in(reel.reader.info(), signal)
            .unwrap_or_else(|| most_light_by(&lamp, &mut reel))
    } else if reel.samples == Samples::OfSixteenBits && holds_more_than_eight_bits(&mut reel) {
        1.0
    } else {
        return None;
    };

    Some(Lit {
        primaries: lamp.written().primaries,
        most_light,
    })
}

fn most_light_told_in(info: &Info, signal: Signal) -> Option<f64> {
    const PARTS_OF_A_NIT: f64 = 10_000.0;

    let by_the_brightest_pixel = info
        .content_light_level
        .map(|told| told.max_content_light_level);
    let by_the_screen_it_was_made_on = info
        .mastering_display_color_volume
        .map(|told| told.max_luminance);

    let told = [by_the_brightest_pixel, by_the_screen_it_was_made_on]
        .into_iter()
        .flatten()
        .find(|told| *told > 0)?;
    let nits = signal.usual_nits();

    Some((f64::from(told) / PARTS_OF_A_NIT).clamp(nits.white, nits.most) / nits.white)
}

fn most_light_by(lamp: &Lamp, reel: &mut PngReel) -> f64 {
    let mut most_light = 1.0_f64;

    let is_gone_through = goes_through(reel, |raw| {
        most_light = most_light.max(lamp.most_light_in(raw));
        ControlFlow::Continue(())
    });

    if is_gone_through {
        most_light
    } else {
        most_light.max(lamp.written().described().most_light())
    }
}

fn holds_more_than_eight_bits(reel: &mut PngReel) -> bool {
    let mut is_finer = false;

    goes_through(reel, |raw| {
        is_finer = is_finer_than_eight_bits(raw);

        if is_finer {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });

    is_finer
}

fn goes_through(reel: &mut PngReel, mut heeds: impl FnMut(&[u8]) -> ControlFlow<()>) -> bool {
    const MOST_GONE_THROUGH: usize = 256 << 20;

    let mut gone_through = 0;

    while let Ok(Some(Drawn { length, .. })) = reel.drawn() {
        if gone_through >= MOST_GONE_THROUGH || heeds(&reel.raw[..length]).is_break() {
            return false;
        }

        gone_through += length;
    }

    true
}

fn lit_by(lamp: &Lamp, size: Size, raw: &[u8]) -> Pixels {
    let mut bytes = vec![0; Extent::in_half_floats(size).length()];

    lamp.lay(&mut bytes, raw);

    Pixels { size, bytes }
}

pub(super) fn moves(bytes: &[u8]) -> bool {
    let is_animated = parts::of_a_png(bytes)
        .take_while(|part| &part.kind != b"IDAT")
        .any(|part| &part.kind == b"acTL");

    is_animated
        && parts::of_a_png(bytes)
            .filter(|part| &part.kind == b"fcTL")
            .nth(1)
            .is_some()
}

fn failed(source: png::DecodingError) -> Error {
    Error::Png {
        source: Box::new(source),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use vde_color::{Colours, Primaries, Signal};
    use vde_core::{Lit, Written};

    use super::light_of_all_frames;
    use crate::{
        made::{DeepFrame, moving_png, png_header, png_of},
        moving::Moving,
        read::Keeps,
    };

    const STAYS: u8 = 0;
    const IS_CLEARED: u8 = 1;
    const IS_RESTORED: u8 = 2;
    const FULL: u16 = u16::MAX;
    const IN_PQ: [u8; 4] = [9, 16, 0, 1];
    const IN_HLG: [u8; 4] = [9, 18, 0, 1];

    type Chunk = ([u8; 4], Vec<u8>);

    fn in_signal(points: [u8; 4]) -> Chunk {
        (*b"cICP", points.to_vec())
    }

    fn grey(signal: f64, alpha: u16) -> [u16; 4] {
        let sample = (signal * f64::from(FULL)).round() as u16;

        [sample, sample, sample, alpha]
    }

    fn whole(rgba: Vec<[u16; 4]>) -> DeepFrame {
        DeepFrame {
            at: (0, 0),
            size: (rgba.len() as u32, 1),
            rgba,
            then: STAYS,
            is_laid_over: false,
        }
    }

    fn laid_at(left: u32, pixel: [u16; 4], then: u8, is_laid_over: bool) -> DeepFrame {
        DeepFrame {
            at: (left, 0),
            then,
            is_laid_over,
            ..whole(vec![pixel])
        }
    }

    fn opened(bytes: &[u8]) -> Moving {
        Moving::of(Arc::from(bytes), Keeps::ColoursAndDepth).unwrap()
    }

    fn lit(moving: &Moving) -> Lit {
        match moving.written() {
            Written::InHalfFloats(lit) => lit,
            written => panic!("{written:?} is not in half floats"),
        }
    }

    fn light_in(moving: &mut Moving) -> Vec<[f32; 4]> {
        let frame = moving.next().unwrap().unwrap();

        frame
            .pixels
            .bytes
            .as_chunks()
            .0
            .iter()
            .map(|pixel| Lit::light_of(*pixel))
            .collect()
    }

    #[test]
    fn frames_in_pq_and_hlg_are_laid_over_cleared_and_put_back_in_light_past_white_too() {
        const HALF: u16 = 0x8000;
        const A_QUARTER: u16 = 0x4000;
        const HARDLY: f64 = 2e-3;

        let share = |alpha: u16| f64::from(alpha) / f64::from(FULL);

        for (points, signal) in [(IN_PQ, Signal::Pq), (IN_HLG, Signal::Hlg)] {
            let nits = signal.usual_nits();
            let light_of = |written: f64| {
                let [red, ..] = signal.decoded([written; 3]);

                red * nits.most / nits.white
            };

            let (dim, bright, brighter, last) = (0.45, 0.72, 0.8, 0.6);

            let bytes = moving_png(
                (3, 1),
                16,
                &[in_signal(points)],
                &[
                    whole(vec![grey(dim, FULL), grey(bright, FULL), [0; 4]]),
                    laid_at(1, grey(brighter, HALF), IS_RESTORED, true),
                    laid_at(0, grey(brighter, A_QUARTER), IS_CLEARED, true),
                    laid_at(2, grey(last, HALF), STAYS, false),
                ],
            );
            let over = |above: f64, alpha: u16, below: f64| {
                light_of(above) * share(alpha) + light_of(below) * (1.0 - share(alpha))
            };
            let wanted = [
                [(light_of(dim), 1.0), (light_of(bright), 1.0), (0.0, 0.0)],
                [
                    (light_of(dim), 1.0),
                    (over(brighter, HALF, bright), 1.0),
                    (0.0, 0.0),
                ],
                [
                    (over(brighter, A_QUARTER, dim), 1.0),
                    (light_of(bright), 1.0),
                    (0.0, 0.0),
                ],
                [
                    (0.0, 0.0),
                    (light_of(bright), 1.0),
                    (light_of(last) * share(HALF), share(HALF)),
                ],
            ];
            let mut moving = opened(&bytes);

            for round in 0..2 {
                for (number, wanted) in wanted.iter().enumerate() {
                    let found = light_in(&mut moving);

                    for (pixel, (light, alpha)) in found.iter().zip(wanted) {
                        for channel in &pixel[..3] {
                            assert!(
                                (f64::from(*channel) - light).abs() <= light * HARDLY,
                                "{signal:?} {round} {number}: {found:?} is not {wanted:?}"
                            );
                        }

                        assert!((f64::from(pixel[3]) - alpha).abs() <= HARDLY);
                    }
                }
            }

            if signal == Signal::Pq {
                assert!(light_of(bright) > 2.0, "{}", light_of(bright));
            }

            assert_eq!(lit(&moving).primaries, Primaries::BT2020);
        }
    }

    #[test]
    fn the_light_of_the_brightest_frame_is_known_before_the_first_and_stays() {
        let pq = Colours {
            primaries: Primaries::BT2020,
            signal: Signal::Pq,
        };
        let light = |signal: f64| Signal::Pq.decoded([signal; 3])[0] * 10_000.0 / 203.0;
        let frames = [0.3, 0.5, 0.85].map(|signal| whole(vec![grey(signal, FULL); 4]));

        for depth in [8, 16] {
            let bytes = moving_png((4, 1), depth, &[in_signal(IN_PQ)], &frames);
            let mut moving = opened(&bytes);

            let before = lit(&moving).most_light;

            assert!((before / light(0.85) - 1.0).abs() < 0.03, "{before}");
            assert!(before > pq.described().most_light());

            for _ in 0..7 {
                light_in(&mut moving);

                assert_eq!(lit(&moving).most_light, before);
            }
        }
    }

    #[test]
    fn what_the_file_says_of_its_light_is_taken_before_what_is_measured() {
        let of_a_nit = |nits: u32| (nits * 10_000).to_be_bytes();
        let by_its_brightest = |nits| (*b"cLLI", [of_a_nit(nits), of_a_nit(100)].concat());
        let by_its_screen = |nits| {
            (
                *b"mDCV",
                [&[0x3a; 16][..], &of_a_nit(nits), &of_a_nit(0)].concat(),
            )
        };
        let frames = [0.3, 0.5].map(|signal| whole(vec![grey(signal, FULL); 4]));
        let most_light = |said: &[Chunk]| {
            let extra = [&[in_signal(IN_PQ)], said].concat();

            lit(&opened(&moving_png((4, 1), 16, &extra, &frames))).most_light
        };

        let is_near = |found: f64, nits: f64| (found - nits / 203.0).abs() < 1e-9;

        assert!(is_near(most_light(&[by_its_brightest(600)]), 600.0));
        assert!(is_near(most_light(&[by_its_screen(4000)]), 4000.0));
        assert!(is_near(
            most_light(&[by_its_screen(4000), by_its_brightest(600)]),
            600.0
        ));
        assert!(is_near(
            most_light(&[by_its_screen(4000), by_its_brightest(0)]),
            4000.0
        ));
        assert!(is_near(most_light(&[by_its_brightest(400_000)]), 10_000.0));
        assert_eq!(most_light(&[by_its_brightest(0)]), most_light(&[]));
        assert_eq!(most_light(&[by_its_brightest(1)]), 1.0);
    }

    #[test]
    fn frames_of_sixteen_bits_are_deep_only_where_one_of_them_holds_more_than_eight_would() {
        let plain = whole(vec![[0x1212, 0x3434, 0x5656, FULL]; 2]);
        let finer = whole(vec![[0x1213, 0x3434, 0x5656, FULL]; 2]);

        let deep = opened(&moving_png(
            (2, 1),
            16,
            &[],
            &[plain.clone(), finer.clone()],
        ));
        let mut usual = opened(&moving_png((2, 1), 16, &[], &[plain.clone(), plain]));
        let of_eight = opened(&moving_png((2, 1), 8, &[], &[finer.clone(), finer]));

        assert_eq!(
            deep.written(),
            Written::InHalfFloats(Lit {
                primaries: Primaries::BT709,
                most_light: 1.0
            })
        );
        assert_eq!(usual.written(), Written::default());
        assert_eq!(of_eight.written(), Written::default());
        assert_eq!(
            usual.next().unwrap().unwrap().pixels.bytes,
            [0x56, 0x34, 0x12, 0xff].repeat(2)
        );
    }

    #[test]
    fn a_moving_picture_too_large_for_half_floats_is_shown_in_eight_bits() {
        let moving = |height| {
            let animation = [2_u32.to_be_bytes(), 0_u32.to_be_bytes()].concat();

            Arc::from(png_of(&[
                png_header(8192, height, 8, 6),
                in_signal(IN_PQ),
                (*b"acTL", animation),
                (*b"IDAT", Vec::new()),
                (*b"IEND", Vec::new()),
            ]))
        };

        assert!(light_of_all_frames(&moving(4096)).is_some());
        assert_eq!(light_of_all_frames(&moving(4097)), None);
    }
}

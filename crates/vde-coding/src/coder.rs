use std::{mem, thread, time::Duration};

use vde_core::Size;

use crate::{
    error::{Error, Result},
    headers::{Head, NUMBERS, Sequence},
    macroblock::{Band, Shared, Want, Writing},
    moving::{Vector, shifts},
    planes::{Canvas, HALF, MACROBLOCK, Nv12},
    rate::{Rate, level},
    slice::{bands, codes},
};

#[derive(Debug)]
pub struct Coder {
    head: Vec<u8>,
    wide: usize,
    high: usize,
    threads: usize,
    before_luma: Vec<u8>,
    before_chroma: Vec<u8>,
    shown: Canvas,
    next: Canvas,
    quality: [Vec<u8>; 2],
    motion: [Vec<Vector>; 2],
    wanted: Vec<Want>,
    writing: Vec<Writing>,
    coded: Vec<u8>,
    rate: Rate,
    since_key: Option<u32>,
    keys: u32,
    sharpens_from: usize,
}

impl Coder {
    pub fn new(size: Size, a_second: u32, threads: usize) -> Result<Self> {
        const LARGEST_SIDE: i32 = 8192;

        let fits = |side: i32| (2..=LARGEST_SIDE).contains(&side) && side % 2 == 0;

        if !fits(size.width) || !fits(size.height) {
            return Err(Error::NoSuchSize {
                width: size.width,
                height: size.height,
            });
        }

        let [width, height] = [size.width, size.height].map(|side| side as usize);

        let [wide, high] = [width, height].map(|side| side.div_ceil(MACROBLOCK));

        let [across, down] = [wide * MACROBLOCK, high * MACROBLOCK];
        let macroblocks = wide * high;

        let sequence = Sequence {
            width: width as u32,
            height: height as u32,
            level: level(wide, high, a_second),
        };

        Ok(Self {
            head: sequence.written(),
            wide,
            high,
            threads: threads.max(1),
            before_luma: vec![0; across * down],
            before_chroma: vec![0; across * down / 2],
            shown: Canvas::blank(across, down),
            next: Canvas::blank(across, down),
            quality: [vec![0; macroblocks], vec![0; macroblocks]],
            motion: [
                vec![Vector::STILL; macroblocks],
                vec![Vector::STILL; macroblocks],
            ],
            wanted: vec![Want::Changed; macroblocks],
            writing: Vec::new(),
            coded: Vec::new(),
            rate: Rate::of(macroblocks),
            since_key: None,
            keys: 0,
            sharpens_from: 0,
        })
    }

    pub fn threads_for(processor: usize) -> usize {
        const MOST: usize = 6;

        processor.saturating_sub(1).clamp(1, MOST)
    }

    pub fn head(&self) -> &[u8] {
        &self.head
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub fn reconstructed(&self) -> &Canvas {
        &self.shown
    }

    pub fn code(&mut self, now: Nv12<'_>, since_the_last: Duration, is_key: bool) -> Result<&[u8]> {
        const PICTURES_BETWEEN_KEYS: u32 = 300;

        for (plane, wanted) in [
            (now.luma, self.before_luma.len()),
            (now.chroma, self.before_chroma.len()),
        ] {
            if plane.len() != wanted {
                return Err(Error::OtherLength {
                    wanted,
                    found: plane.len(),
                });
            }
        }

        let since_key = self
            .since_key
            .filter(|since| !is_key && *since < PICTURES_BETWEEN_KEYS);
        let is_key = since_key.is_none();
        let number = since_key.map_or(0, |since| since % NUMBERS);
        let quantiser = self.rate.quantiser(is_key);

        let changed = if is_key {
            Vec::new()
        } else {
            self.wants(now, quantiser)
        };
        let shifts = self.shifted(now, &changed);
        let ranges = bands(&self.weights(is_key), self.slices(is_key));
        let [quality, next_quality] = &mut self.quality;
        let [motion, next_motion] = &mut self.motion;

        let shared = Shared {
            wide: self.wide,
            now,
            before: Nv12 {
                luma: &self.before_luma,
                chroma: &self.before_chroma,
            },
            shown: &self.shown,
            quality,
            motion,
            wanted: &self.wanted,
            shifts: &shifts,
            quantiser,
            is_key,
        };

        if self.writing.len() < ranges.len() {
            self.writing.resize_with(ranges.len(), Writing::default);
        }

        let (mut y, mut u, mut v) = (
            self.next.y.as_mut_slice(),
            self.next.u.as_mut_slice(),
            self.next.v.as_mut_slice(),
        );
        let (mut quality, mut motion) = (next_quality.as_mut_slice(), next_motion.as_mut_slice());
        let mut parts = Vec::with_capacity(ranges.len());
        let across = self.wide * MACROBLOCK;

        for (range, writing) in ranges.iter().zip(&mut self.writing) {
            let rows = range.len();
            let blocks = rows * self.wide;

            let band = Band {
                first: range.start,
                y: split_off(&mut y, rows * MACROBLOCK * across),
                u: split_off(&mut u, rows * HALF * across / 2),
                v: split_off(&mut v, rows * HALF * across / 2),
                quality: split_off(&mut quality, blocks),
                motion: split_off(&mut motion, blocks),
            };
            let head = Head {
                first: (range.start * self.wide) as u32,
                number,
                key: is_key.then_some(self.keys % 2),
                quantiser,
            };

            parts.push((band, writing, head));
        }

        thread::scope(|scope| {
            let mut parts = parts.into_iter();

            let first = parts.next();

            for (band, writing, head) in parts {
                scope.spawn(move || codes(shared, band, writing, head));
            }

            if let Some((band, writing, head)) = first {
                codes(shared, band, writing, head);
            }
        });

        self.coded.clear();

        for writing in &self.writing[..ranges.len()] {
            self.coded.extend(&writing.unit);
        }

        mem::swap(&mut self.shown, &mut self.next);
        self.quality.swap(0, 1);
        self.motion.swap(0, 1);
        self.before_luma.copy_from_slice(now.luma);
        self.before_chroma.copy_from_slice(now.chroma);
        self.rate.took(self.coded.len(), since_the_last);
        self.keys = self.keys.wrapping_add(u32::from(is_key));
        self.since_key = Some(since_key.map_or(1, |since| since + 1));
        Ok(&self.coded)
    }

    fn wants(&mut self, now: Nv12<'_>, quantiser: u8) -> Vec<bool> {
        const SHARP_ENOUGH: u8 = 2;
        const SHARPENED_SHARE: usize = 16;

        let across = self.wide * MACROBLOCK;
        let mut changed = vec![false; self.wanted.len()];
        let [of_light, of_colour] = [MACROBLOCK * across, HALF * across];

        for (row, (((luma, was_luma), chroma), was_chroma)) in now
            .luma
            .chunks_exact(of_light)
            .zip(self.before_luma.chunks_exact(of_light))
            .zip(now.chroma.chunks_exact(of_colour))
            .zip(self.before_chroma.chunks_exact(of_colour))
            .enumerate()
        {
            if luma == was_luma && chroma == was_chroma {
                continue;
            }

            for (column, changed) in changed[row * self.wide..][..self.wide]
                .iter_mut()
                .enumerate()
            {
                let differs = |one: &[u8], other: &[u8]| {
                    one.chunks_exact(across)
                        .zip(other.chunks_exact(across))
                        .any(|(one, other)| {
                            one[column * MACROBLOCK..][..MACROBLOCK]
                                != other[column * MACROBLOCK..][..MACROBLOCK]
                        })
                };

                *changed = differs(luma, was_luma) || differs(chroma, was_chroma);
            }
        }

        for (wanted, changed) in self.wanted.iter_mut().zip(&changed) {
            *wanted = if *changed {
                Want::Changed
            } else {
                Want::Nothing
            };
        }

        let count = self.wanted.len();
        let mut left = count.div_ceil(SHARPENED_SHARE);

        for at in (self.sharpens_from..count).chain(0..self.sharpens_from) {
            if left == 0 {
                self.sharpens_from = at;
                break;
            }

            if self.wanted[at] == Want::Nothing && self.quality[0][at] > quantiser + SHARP_ENOUGH {
                self.wanted[at] = Want::Sharper;
                left -= 1;
            }
        }

        changed
    }

    fn shifted(&self, now: Nv12<'_>, changed: &[bool]) -> Vec<Vector> {
        const WORTH_LOOKING_FOR: usize = 32;

        if changed.iter().filter(|changed| **changed).count() < WORTH_LOOKING_FOR {
            return Vec::new();
        }

        let before = Nv12 {
            luma: &self.before_luma,
            chroma: &self.before_chroma,
        };

        shifts(now, before, self.wide * MACROBLOCK, changed)
    }

    fn weights(&self, is_key: bool) -> Vec<usize> {
        const OF_A_CODED_ONE: usize = 12;

        self.wanted
            .chunks_exact(self.wide)
            .map(|row| {
                let coded = row.iter().filter(|wanted| **wanted != Want::Nothing);

                if is_key {
                    1
                } else {
                    self.wide + OF_A_CODED_ONE * coded.count()
                }
            })
            .collect()
    }

    fn slices(&self, is_key: bool) -> usize {
        const OF_A_SLICE: usize = 192;

        let coded = if is_key {
            self.wanted.len()
        } else {
            self.wanted
                .iter()
                .filter(|wanted| **wanted != Want::Nothing)
                .count()
        };

        (coded / OF_A_SLICE).clamp(1, self.threads.min(self.high))
    }
}

fn split_off<'a, T>(left: &mut &'a mut [T], length: usize) -> &'a mut [T] {
    let (taken, rest) = mem::take(left).split_at_mut(length);

    *left = rest;
    taken
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_core::Size;

    use super::Coder;
    use crate::{
        planes::Nv12,
        stand_in::{self, Picture, Scene},
    };

    const SIZE: Size = Size {
        width: 320,
        height: 192,
    };

    fn held(coder: &Coder) -> usize {
        coder.coded.capacity()
            + coder
                .writing
                .iter()
                .map(|writing| {
                    writing.unit.capacity() + writing.bits.capacity() + writing.told.capacity()
                })
                .sum::<usize>()
    }

    fn takes(coder: &mut Coder, picture: &Picture) {
        let picture = Nv12 {
            luma: &picture.luma,
            chroma: &picture.chroma,
        };

        coder
            .code(picture, Duration::from_millis(33), false)
            .unwrap();
    }

    #[test]
    fn what_is_held_does_not_grow_with_the_length_of_the_film() {
        let mut coder = Coder::new(SIZE, 30, 4).unwrap();
        let noise = |seed: u32| {
            let bytes = |length: u32| {
                (0..length)
                    .map(|at| (at.wrapping_add(seed).wrapping_mul(0x9e37_79b9) >> 24) as u8)
                    .collect()
            };

            Picture {
                luma: bytes(320 * 192),
                chroma: bytes(320 * 96),
            }
        };
        let goes_on = |coder: &mut Coder, pictures: u32| {
            for at in 0..pictures {
                let scene = Scene::ALL[at as usize / 7 % Scene::ALL.len()];

                takes(coder, &stand_in::desktop(SIZE, scene, at));
                takes(coder, &noise(at));
            }
        };

        goes_on(&mut coder, 40);

        let at_first = held(&coder);

        goes_on(&mut coder, 320);

        assert!(
            held(&coder) <= at_first,
            "{} after {at_first}",
            held(&coder)
        );
    }
}

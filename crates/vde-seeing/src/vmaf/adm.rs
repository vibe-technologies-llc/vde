use std::f64::consts::PI;

use crate::{
    picture::{PlaneView, Size},
    vmaf::sample::{Luma, Sample, reflect, row},
};

const LOW: [i32; 4] = [15826, 27411, 7345, -4240];
const HIGH: [i32; 4] = [-4240, -7345, 27411, -15826];
const LOW_TAPS_SUM: i32 = 46342;
const NOISE_WEIGHT: f64 = 0.03125;
const BORDER: f64 = 0.1;
const LANES: usize = 16;
const FINEST_WEIGHTS: [u32; 3] = [36453, 36453, 49417];

#[derive(Clone, Copy)]
pub(crate) struct Adm {
    pub(crate) score: f64,
    pub(crate) scales: [f64; 4],
}

#[derive(Default)]
struct Bands {
    low: Vec<i32>,
    horizontal: Vec<i32>,
    vertical: Vec<i32>,
    diagonal: Vec<i32>,
}

impl Bands {
    fn resize(&mut self, len: usize) {
        for band in [
            &mut self.low,
            &mut self.horizontal,
            &mut self.vertical,
            &mut self.diagonal,
        ] {
            band.resize(len, 0);
        }
    }

    fn details(&self) -> [&[i32]; 3] {
        [&self.horizontal, &self.vertical, &self.diagonal]
    }
}

#[derive(Default)]
struct Masking {
    restored: [Vec<i32>; 3],
    surround: Vec<i32>,
    centre: Vec<i32>,
    column: Vec<i32>,
}

#[derive(Default)]
struct Halves {
    low: Vec<i32>,
    high: Vec<i32>,
}

#[derive(Default)]
pub(crate) struct AdmScratch {
    original: Bands,
    coded: Bands,
    above_original: Vec<i32>,
    above_coded: Vec<i32>,
    halves: Halves,
    masking: Masking,
}

#[derive(Clone, Copy)]
struct Rounding {
    add_low: i64,
    add_high: i64,
    shift: u32,
}

impl Rounding {
    fn new(add: i64, shift: u32) -> Self {
        Self {
            add_low: add,
            add_high: add,
            shift,
        }
    }
}

#[derive(Clone, Copy)]
struct Band {
    width: usize,
    height: usize,
}

#[derive(Clone, Copy)]
struct Region {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
}

impl Region {
    fn inside(band: Band, extra: f64, beyond: usize) -> Self {
        let inset = |side: usize| (side as f64 * BORDER - 0.5 - extra) as isize;
        let end = |side: usize| ((side as isize - inset(side)) as usize + beyond).min(side);

        Self {
            left: inset(band.width).max(0) as usize,
            right: end(band.width),
            top: inset(band.height).max(0) as usize,
            bottom: end(band.height),
        }
    }

    fn measured(band: Band) -> Self {
        Self::inside(band, 0.0, 0)
    }

    fn prepared(band: Band) -> Self {
        Self::inside(band, 1.0, 2)
    }

    fn area(self) -> usize {
        (self.bottom - self.top) * (self.right - self.left)
    }
}

fn weights(scale: usize) -> [f32; 3] {
    const AMPLITUDES: [[f32; 2]; 4] = [
        [0.67234, 0.72709],
        [0.41317, 0.49428],
        [0.22727, 0.28688],
        [0.11792, 0.15214],
    ];
    const ORIENTATION_GAINS: [f32; 2] = [1.0, 0.534];

    let resolution = (3.0_f64 * 1080.0 * PI / 180.0) as f32;
    let weight = |orientation: usize| {
        let frequency = 0.401_f32;
        let distance = (2.0_f64.powi(scale as i32 + 1)
            * f64::from(frequency)
            * f64::from(ORIENTATION_GAINS[orientation])
            / f64::from(resolution))
        .log10() as f32;
        let step =
            (2.0 * f64::from(0.495_f32) * 10.0_f64.powf(f64::from(0.466_f32 * distance * distance))
                / f64::from(AMPLITUDES[scale][orientation])) as f32;

        1.0 / step
    };

    [weight(0), weight(0), weight(1)]
}

fn wavelet<T: Copy>(
    halves: &mut Halves,
    out: &mut Bands,
    above: Band,
    source: PlaneView<'_, T>,
    value: impl Fn(T) -> i32,
    vertical: Rounding,
    horizontal: Rounding,
) {
    let width = above.width;
    let out_width = width.div_ceil(2);
    let out_height = above.height.div_ceil(2);

    halves.low.resize(width + 3, 0);
    halves.high.resize(width + 3, 0);
    out.resize(out_width * out_height);

    for y in 0..out_height {
        let rows = std::array::from_fn::<_, 4, _>(|tap| {
            let index = (2 * y + tap) as isize - 1;
            let height = above.height as isize;

            let index = if index >= height {
                2 * height - index - 1
            } else {
                index.abs()
            };

            &row(source, index as usize, width)[..width]
        });
        let low = &mut halves.low[1..=width];
        let high = &mut halves.high[1..=width];

        for (x, (low, high)) in low.iter_mut().zip(high).enumerate() {
            let column = [
                value(rows[0][x]),
                value(rows[1][x]),
                value(rows[2][x]),
                value(rows[3][x]),
            ];
            let sum = |taps: [i32; 4]| {
                (0..4)
                    .map(|tap| i64::from(taps[tap]) * i64::from(column[tap]))
                    .sum::<i64>()
            };

            *low = ((sum(LOW) + vertical.add_low) >> vertical.shift) as i32;
            *high = ((sum(HIGH) + vertical.add_high) >> vertical.shift) as i32;
        }

        for line in [&mut halves.low, &mut halves.high] {
            line[0] = line[2];
            line[width + 1] = line[width];
            line[width + 2] = line[width - 1];
        }

        for (half, first, second) in [
            (&halves.low, &mut out.low, &mut out.vertical),
            (&halves.high, &mut out.horizontal, &mut out.diagonal),
        ] {
            let first = &mut first[y * out_width..][..out_width];
            let second = &mut second[y * out_width..][..out_width];

            for (x, (first, second)) in first.iter_mut().zip(second).enumerate() {
                let window = &half[2 * x..2 * x + 4];
                let sum = |taps: [i32; 4]| {
                    (0..4)
                        .map(|tap| i64::from(taps[tap]) * i64::from(window[tap]))
                        .sum::<i64>()
                };

                *first = ((sum(LOW) + horizontal.add_low) >> horizontal.shift) as i32;
                *second = ((sum(HIGH) + horizontal.add_high) >> horizontal.shift) as i32;
            }
        }
    }
}

fn restore<const N: usize>(
    original: &[i32; N],
    coded: &[i32; N],
    aligned: &[bool; N],
    gain_limit: f64,
) -> [i32; N] {
    std::array::from_fn(|i| {
        let (original, coded) = (original[i], coded[i]);
        let magnitude = original.unsigned_abs();
        let shift = (17 - magnitude.leading_zeros() as i32).max(0) as u32;

        let reduced = (magnitude + ((1 << shift) >> 1)) >> shift;
        let quotient = (f64::from(1_i32 << 30) / f64::from(reduced.max(1) as i32)) as i32;
        let signed = i64::from(if original < 0 { -quotient } else { quotient });
        let ratio = (signed * i64::from(coded) + (1_i64 << (14 + shift))) >> (15 + shift);
        let kept = if original == 0 {
            32768
        } else {
            ratio.clamp(0, 32768)
        };
        let restored = ((kept * i64::from(original) + 16384) >> 15) as i32;
        let amplified = f64::from(restored) * gain_limit;

        if !aligned[i] || kept == 0 || original == 0 {
            restored
        } else if original > 0 {
            amplified.min(f64::from(coded)) as i32
        } else {
            amplified.max(f64::from(coded)) as i32
        }
    })
}

fn aligned<const N: usize>(original: [&[i32; N]; 2], coded: [&[i32; N]; 2]) -> [bool; N] {
    let degree = 1.0 * PI / 180.0;
    let cosine_squared = f64::from((degree.cos() * degree.cos()) as f32);
    let dot = |a: i32, b: i32, c: i32, d: i32| {
        let sum = i64::from(a) * i64::from(b) + i64::from(c) * i64::from(d);

        f64::from(sum as f32) / 4096.0
    };

    std::array::from_fn(|i| {
        let (a, b) = (original[0][i], original[1][i]);
        let (c, d) = (coded[0][i], coded[1][i]);

        let between = dot(a, c, b, d);

        between >= 0.0 && between * between >= cosine_squared * dot(a, a, b, b) * dot(c, c, d, d)
    })
}

#[derive(Clone, Copy)]
struct Weighting {
    scale: usize,
    weights: [u32; 3],
}

impl Weighting {
    fn new(scale: usize) -> Self {
        let weights = if scale == 0 {
            FINEST_WEIGHTS
        } else {
            weights(scale).map(|weight| (f64::from(weight) * 4_294_967_296.0) as u32)
        };

        Self { scale, weights }
    }

    fn narrows(self, value: i32) -> i32 {
        if self.scale == 0 {
            i32::from(value as i16)
        } else {
            value
        }
    }

    fn mask<const N: usize>(
        self,
        orientation: usize,
        added: &[i32; N],
        surround: &mut [i32; N],
        centre: &mut [i32; N],
    ) {
        let weight = self.weights[orientation];

        if self.scale == 0 {
            let (add, shift) = [(16384, 15), (16384, 15), (65535, 17)][orientation];

            for i in 0..N {
                let product = (weight as i32).wrapping_mul(added[i]);
                let weighted = i32::from((product.wrapping_add(add) >> shift) as i16);
                let magnitude = weighted.wrapping_abs();
                let around = 4369_i32.wrapping_mul(magnitude).wrapping_add(2048) >> 12;
                let middle = 8738_i32.wrapping_mul(magnitude).wrapping_add(2048) >> 12;

                surround[i] += i32::from(around as i16);
                centre[i] += i32::from(middle as i16);
            }
        } else {
            let rounding = i64::from(i32::MIN);

            for i in 0..N {
                let product = i64::from(weight) * i64::from(added[i]);
                let weighted = ((product + (1 << 27)) >> 28) as i32;
                let magnitude = i64::from(weighted.wrapping_abs());

                surround[i] += ((143_165_577 * magnitude + rounding) >> 32) as i32;
                centre[i] += ((286_331_153 * magnitude + rounding) >> 32) as i32;
            }
        }
    }
}

struct Decoupling<'a> {
    original: [&'a [i32]; 3],
    coded: [&'a [i32]; 3],
    weighting: Weighting,
    gain_limit: f64,
}

impl Decoupling<'_> {
    fn block<const N: usize>(&self, out: &mut Masking, at: usize) {
        let block = |band: &'_ [i32]| -> [i32; N] {
            *band[at..].first_chunk().expect("band holds the block")
        };
        let original = self.original.map(block);
        let coded = self.coded.map(block);

        let aligned = aligned([&original[0], &original[1]], [&coded[0], &coded[1]]);
        let mut surround = [0; N];
        let mut centre = [0; N];

        for orientation in 0..3 {
            let mut restored = restore(
                &original[orientation],
                &coded[orientation],
                &aligned,
                self.gain_limit,
            );
            let mut added = [0; N];

            for i in 0..N {
                restored[i] = self.weighting.narrows(restored[i]);
                added[i] = self
                    .weighting
                    .narrows(coded[orientation][i].wrapping_sub(restored[i]));
            }

            self.weighting
                .mask(orientation, &added, &mut surround, &mut centre);
            out.restored[orientation][at..at + N].copy_from_slice(&restored);
        }

        out.surround[at..at + N].copy_from_slice(&surround);
        out.centre[at..at + N].copy_from_slice(&centre);
    }
}

fn decouple(
    scratch: &mut Masking,
    original: &Bands,
    coded: &Bands,
    band: Band,
    weighting: Weighting,
    gain_limit: f64,
) {
    let len = band.width * band.height;
    let region = Region::prepared(band);

    for restored in &mut scratch.restored {
        restored.resize(len, 0);
    }

    scratch.surround.resize(len, 0);
    scratch.centre.resize(len, 0);

    let decoupling = Decoupling {
        original: original.details(),
        coded: coded.details(),
        weighting,
        gain_limit,
    };

    for y in region.top..region.bottom {
        let mut at = y * band.width + region.left;
        let end = y * band.width + region.right;

        while at + LANES <= end {
            decoupling.block::<LANES>(scratch, at);
            at += LANES;
        }

        while at < end {
            decoupling.block::<1>(scratch, at);
            at += 1;
        }
    }
}

fn cube_root(value: f32) -> f32 {
    value.powf(1.0 / 3.0)
}

fn pooled(sums: [f32; 3], region: Region) -> f32 {
    let floor = cube_root((region.area() as f64 * NOISE_WEIGHT) as f32);
    let [horizontal, vertical, diagonal] = sums.map(|sum| cube_root(sum) + floor);

    horizontal + vertical + diagonal
}

fn bits_to_hold(value: usize) -> u32 {
    value.next_power_of_two().trailing_zeros()
}

fn rounding_shift(value: i64, shift: u32) -> i64 {
    (value + ((1_i64 << shift) >> 1)) >> shift
}

fn reference_strength(original: &Bands, band: Band, scale: usize) -> f32 {
    let region = Region::measured(band);
    let columns = region.right - region.left;
    let rows = region.bottom - region.top;

    let (square_shift, cube_shift, row_shift) = if scale == 0 {
        let row_shift = (region.area() as f64).log2() - 20.0;

        (0, 0, row_shift.ceil().max(0.0) as u32)
    } else {
        (
            [31, 30, 31][scale - 1],
            bits_to_hold(columns),
            bits_to_hold(rows),
        )
    };
    let mut sums = [0_u64; 3];

    for (sum, detail) in sums.iter_mut().zip(original.details()) {
        for y in region.top..region.bottom {
            let values = &detail[y * band.width..][region.left..region.right];
            let inner: u64 = if scale == 0 {
                values
                    .iter()
                    .map(|&value| {
                        let value = u64::from(value.unsigned_abs());

                        value * value * value
                    })
                    .sum()
            } else {
                let half = (1_u64 << cube_shift) >> 1;

                values
                    .iter()
                    .map(|&value| {
                        let value = u64::from(value.unsigned_abs());
                        let square = (value * value + (1 << square_shift)) >> square_shift;

                        (square * value + half) >> cube_shift
                    })
                    .sum()
            };

            *sum += (inner + ((1_u64 << row_shift) >> 1)) >> row_shift;
        }
    }

    let exponent = if scale == 0 {
        18 - row_shift as i32
    } else {
        [32, 27, 23][scale - 1] - row_shift as i32 - cube_shift as i32
    };
    let unit = 2.0_f64.powi(exponent);
    let weights = weights(scale);

    let scaled = std::array::from_fn(|orientation| {
        (sums[orientation] as f64 / unit * f64::from(weights[orientation]).powf(3.0)) as f32
    });

    pooled(scaled, region)
}

fn restored_strength(scratch: &mut Masking, band: Band, weighting: Weighting) -> f32 {
    let region = Region::measured(band);
    let around = Region::prepared(band);
    let scale = weighting.scale;
    let width = band.width;

    let row_shift = bits_to_hold(band.height);
    let (square_shifts, cube_shifts) = if scale == 0 {
        let cube = bits_to_hold(width).saturating_sub(4);

        (
            [29, 29, 30],
            [cube, cube, bits_to_hold(width).saturating_sub(3)],
        )
    } else {
        ([30; 3], [bits_to_hold(width); 3])
    };
    let mut sums = [0_i64; 3];

    scratch.column.resize(width + 2, 0);

    for y in region.top..region.bottom {
        let above = reflect(y as isize - 1, band.height) * width;
        let below = (y + 1).min(band.height - 1) * width;
        let here = y * width;

        for x in around.left..around.right {
            scratch.column[x + 1] = scratch.surround[above + x]
                + scratch.surround[here + x]
                + scratch.surround[below + x];
        }

        if around.left == 0 {
            scratch.column[0] = scratch.column[2];
        }

        if around.right == width {
            scratch.column[width + 1] = scratch.column[width];
        }

        let columns = region.left..region.right;
        let column = &scratch.column[region.left..region.right + 2];
        let surround = &scratch.surround[here..][columns.clone()];
        let centre = &scratch.centre[here..][columns.clone()];

        for orientation in 0..3 {
            let weight = weighting.weights[orientation];
            let square_shift = square_shifts[orientation];
            let cube_shift = cube_shifts[orientation];
            let square_round = 1_i64 << (square_shift - 1);
            let cube_round = (1_i64 << cube_shift) >> 1;
            let masked_shift = [10, 10, 12][orientation];
            let restored = &scratch.restored[orientation][here..][columns.clone()];
            let mut inner = 0_i64;

            let sides = column[..restored.len()]
                .iter()
                .zip(&column[1..=restored.len()])
                .zip(&column[2..restored.len() + 2]);

            for (((&value, &surround), &centre), ((&before, &here), &after)) in
                restored.iter().zip(surround).zip(centre).zip(sides)
            {
                let threshold = before
                    .wrapping_add(here)
                    .wrapping_add(after)
                    .wrapping_sub(surround)
                    .wrapping_add(centre);
                let (weighted, threshold) = if scale == 0 {
                    (
                        (weight as i32).wrapping_mul(value),
                        threshold.wrapping_shl(masked_shift),
                    )
                } else {
                    let product = i64::from(weight) * i64::from(value);

                    (((product + (1 << 27)) >> 28) as i32, threshold)
                };

                let left = i64::from(weighted.wrapping_abs().wrapping_sub(threshold).max(0));
                let square = i64::from(((left * left + square_round) >> square_shift) as i32);

                inner += (square * left + cube_round) >> cube_shift;
            }

            sums[orientation] += rounding_shift(inner, row_shift);
        }
    }

    let exponents = if scale == 0 {
        [52, 52, 57]
    } else {
        [[45, 39, 36][scale - 1]; 3]
    };
    let scaled = std::array::from_fn(|orientation| {
        let exponent = exponents[orientation] - cube_shifts[orientation] as i32 - row_shift as i32;

        (sums[orientation] as f64 / 2.0_f64.powi(exponent)) as f32
    });

    pooled(scaled, region)
}

pub(crate) fn measure(
    scratch: &mut AdmScratch,
    size: Size,
    bits: u8,
    gain_limit: f64,
    original: Luma<'_>,
    coded: Luma<'_>,
) -> Adm {
    let mut above = Band {
        width: size.width,
        height: size.height,
    };
    let mut scales = [0.0; 4];
    let mut kept = 0.0;
    let mut whole = 0.0;

    for scale in 0..4 {
        if scale == 0 {
            let finest = |halves: &mut Halves, out: &mut Bands, luma: Luma<'_>| match luma {
                Luma::Bytes(view) => first_wavelet(halves, out, above, bits, view),
                Luma::Words(view) => first_wavelet(halves, out, above, bits, view),
            };

            finest(&mut scratch.halves, &mut scratch.original, original);
            finest(&mut scratch.halves, &mut scratch.coded, coded);
        } else {
            let (add, shift) = [(0, 0), (32768, 16), (32768, 16)][scale - 1];

            let vertical = Rounding::new(add, shift);
            let (add, shift) = [(16384, 15), (32768, 16), (16384, 15)][scale - 1];

            let horizontal = Rounding::new(add, shift);

            for (bands, previous) in [
                (&mut scratch.original, &mut scratch.above_original),
                (&mut scratch.coded, &mut scratch.above_coded),
            ] {
                std::mem::swap(&mut bands.low, previous);
                wavelet(
                    &mut scratch.halves,
                    bands,
                    above,
                    PlaneView::new(previous.as_slice(), above.width),
                    |value| value,
                    vertical,
                    horizontal,
                );
            }
        }

        let band = Band {
            width: above.width.div_ceil(2),
            height: above.height.div_ceil(2),
        };
        let weighting = Weighting::new(scale);

        decouple(
            &mut scratch.masking,
            &scratch.original,
            &scratch.coded,
            band,
            weighting,
            gain_limit,
        );

        let strength = reference_strength(&scratch.original, band, scale);
        let restored = restored_strength(&mut scratch.masking, band, weighting);

        scales[scale] = f64::from(restored) / f64::from(strength);
        kept += f64::from(restored);
        whole += f64::from(strength);
        above = band;
    }

    let limit = 1e-10 * size.pixels() as f64 / (1920.0 * 1080.0);
    let kept = if kept < limit { 0.0 } else { kept };
    let whole = if whole < limit { 0.0 } else { whole };

    let score = if whole == 0.0 { 1.0 } else { kept / whole };

    Adm { score, scales }
}

fn first_wavelet<T: Sample>(
    halves: &mut Halves,
    out: &mut Bands,
    above: Band,
    bits: u8,
    source: PlaneView<'_, T>,
) {
    let max = (1_u32 << bits) - 1;
    let half = 1_i64 << (bits - 1);

    wavelet(
        halves,
        out,
        above,
        source,
        |sample| sample.value(max) as i32,
        Rounding {
            add_low: half - i64::from(LOW_TAPS_SUM) * half,
            add_high: half,
            shift: u32::from(bits),
        },
        Rounding::new(32768, 16),
    );

    for band in [
        &mut out.low,
        &mut out.horizontal,
        &mut out.vertical,
        &mut out.diagonal,
    ] {
        for value in band {
            *value = i32::from(*value as i16);
        }
    }
}

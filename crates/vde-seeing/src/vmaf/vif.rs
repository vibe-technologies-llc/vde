use std::sync::LazyLock;

use crate::{
    picture::{PlaneView, Size},
    vmaf::sample::{Luma, Sample, reflect, row},
};

const TAPS: [&[u32]; 4] = [
    &[
        489, 935, 1640, 2640, 3896, 5274, 6547, 7455, 7784, 7455, 6547, 5274, 3896, 2640, 1640,
        935, 489,
    ],
    &[1244, 3663, 7925, 12590, 14692, 12590, 7925, 3663, 1244],
    &[3571, 16004, 26386, 16004, 3571],
    &[10904, 43728, 10904],
];
const PADDING: usize = 8;
const LONGEST: usize = 17;
const LANES: usize = 32;
const NOISE: i32 = 2 << 16;
const LOG_ONE: i32 = 2048 * 17;

static LOGARITHMS: LazyLock<Vec<u16>> = LazyLock::new(|| {
    (1_u32 << 15..1 << 16)
        .map(|value| ((value as f32).log2() * 2048.0).round() as u16)
        .collect()
});

#[derive(Default)]
struct Line {
    original: Vec<u32>,
    coded: Vec<u32>,
    original_square: Vec<u32>,
    coded_square: Vec<u32>,
    product: Vec<u32>,
}

impl Line {
    fn resize(&mut self, width: usize) {
        for values in [
            &mut self.original,
            &mut self.coded,
            &mut self.original_square,
            &mut self.coded_square,
            &mut self.product,
        ] {
            values.resize(width, 0);
        }
    }
}

#[derive(Default)]
struct Sums<S> {
    original: Vec<u32>,
    coded: Vec<u32>,
    original_square: Vec<S>,
    coded_square: Vec<S>,
    product: Vec<S>,
}

impl<S: Copy + Default> Sums<S> {
    fn resize(&mut self, width: usize) {
        for values in [&mut self.original, &mut self.coded] {
            values.resize(width, 0);
        }

        for values in [
            &mut self.original_square,
            &mut self.coded_square,
            &mut self.product,
        ] {
            values.resize(width, S::default());
        }
    }
}

#[derive(Default)]
struct Level {
    original: Vec<u16>,
    coded: Vec<u16>,
}

#[derive(Default)]
pub(crate) struct VifScratch {
    narrow: Sums<u32>,
    wide: Sums<u64>,
    vertical: Line,
    horizontal: Sums<u64>,
    moments: Moments,
    levels: [Level; 3],
}

trait Columns: Sample {
    fn columns(scratch: &mut VifScratch) -> (&mut Sums<Self::Square>, &mut Line);
}

impl Columns for u8 {
    fn columns(scratch: &mut VifScratch) -> (&mut Sums<u32>, &mut Line) {
        (&mut scratch.narrow, &mut scratch.vertical)
    }
}

impl Columns for u16 {
    fn columns(scratch: &mut VifScratch) -> (&mut Sums<u64>, &mut Line) {
        (&mut scratch.wide, &mut scratch.vertical)
    }
}

#[derive(Clone, Copy)]
struct Scale {
    index: usize,
    width: usize,
    height: usize,
    bits: u8,
    gain_limit: f64,
}

impl Scale {
    fn max(self) -> u32 {
        if self.index == 0 {
            (1 << self.bits) - 1
        } else {
            u32::from(u16::MAX)
        }
    }

    fn mean_shift(self) -> u32 {
        if self.index == 0 {
            u32::from(self.bits)
        } else {
            16
        }
    }

    fn square_shift(self) -> u32 {
        if self.index == 0 {
            u32::from(self.bits - 8) * 2
        } else {
            16
        }
    }
}

pub(crate) fn measure(
    scratch: &mut VifScratch,
    size: Size,
    bits: u8,
    gain_limit: f64,
    original: Luma<'_>,
    coded: Luma<'_>,
) -> [f64; 4] {
    let scale = Scale {
        index: 0,
        width: size.width,
        height: size.height,
        bits,
        gain_limit,
    };
    let mut scores = [0.0; 4];
    let mut levels = std::mem::take(&mut scratch.levels);

    match (original, coded) {
        (Luma::Bytes(original), Luma::Bytes(coded)) => {
            scores[0] = statistic(scratch, scale, original, coded);
            halve(scratch, scale, original, coded, &mut levels[0]);
        }

        (Luma::Words(original), Luma::Words(coded)) => {
            scores[0] = statistic(scratch, scale, original, coded);
            halve(scratch, scale, original, coded, &mut levels[0]);
        }

        _ => {}
    }

    let mut scale = scale;

    for index in 1..4 {
        scale.index = index;
        scale.width /= 2;
        scale.height /= 2;

        let (done, ahead) = levels.split_at_mut(index);
        let level = &done[index - 1];
        let original = PlaneView::new(level.original.as_slice(), scale.width);
        let coded = PlaneView::new(level.coded.as_slice(), scale.width);

        scores[index] = statistic(scratch, scale, original, coded);

        if let Some(next) = ahead.first_mut() {
            halve(scratch, scale, original, coded, next);
        }
    }

    scratch.levels = levels;

    scores
}

#[derive(Clone, Copy)]
struct Window<'a, T> {
    rows: [(&'a [T], &'a [T]); LONGEST],
    taps: &'a [u32],
    max: u32,
}

impl<T: Columns> Window<'_, T> {
    fn sum<const N: usize>(&self, sums: &mut Sums<T::Square>, start: usize) {
        let mut original_sum = [0_u32; N];
        let mut coded_sum = [0_u32; N];
        let mut original_square = [T::Square::default(); N];
        let mut coded_square = [T::Square::default(); N];
        let mut product = [T::Square::default(); N];

        for (&(original, coded), &tap) in self.rows.iter().zip(self.taps) {
            let original: &[T; N] = original[start..]
                .first_chunk()
                .expect("row holds the block");
            let coded: &[T; N] = coded[start..].first_chunk().expect("row holds the block");

            for x in 0..N {
                let a = original[x].value(self.max);
                let b = coded[x].value(self.max);
                let weighted_a = tap * a;
                let weighted_b = tap * b;

                original_sum[x] += weighted_a;
                coded_sum[x] += weighted_b;
                original_square[x] += T::Square::from(weighted_a) * T::Square::from(a);
                coded_square[x] += T::Square::from(weighted_b) * T::Square::from(b);
                product[x] += T::Square::from(weighted_a) * T::Square::from(b);
            }
        }

        sums.original[start..start + N].copy_from_slice(&original_sum);
        sums.coded[start..start + N].copy_from_slice(&coded_sum);
        sums.original_square[start..start + N].copy_from_slice(&original_square);
        sums.coded_square[start..start + N].copy_from_slice(&coded_square);
        sums.product[start..start + N].copy_from_slice(&product);
    }
}

fn filter_columns<T: Columns>(
    sums: &mut Sums<T::Square>,
    taps: &[u32],
    scale: Scale,
    original: PlaneView<'_, T>,
    coded: PlaneView<'_, T>,
    y: usize,
) {
    let width = scale.width;
    let radius = taps.len() / 2;
    let mut rows: [(&[T], &[T]); LONGEST] = [(&[], &[]); LONGEST];

    for (tap, pair) in rows.iter_mut().take(taps.len()).enumerate() {
        let at = reflect(y as isize + tap as isize - radius as isize, scale.height);

        *pair = (row(original, at, width), row(coded, at, width));
    }

    let window = Window {
        rows,
        taps,
        max: scale.max(),
    };

    sums.resize(width);

    let mut x = 0;

    while x + LANES <= width {
        window.sum::<LANES>(sums, x);
        x += LANES;
    }

    while x < width {
        window.sum::<1>(sums, x);
        x += 1;
    }
}

fn pad(values: &mut [u32], width: usize, radius: usize) {
    for offset in 1..=radius {
        values[PADDING - offset] = values[PADDING + offset];
        values[PADDING + width - 1 + offset] = values[PADDING + width - 1 - offset];
    }
}

fn shift_into<S: Copy + Into<u64>>(out: &mut [u32], sums: &[S], shift: u32) {
    let round = (1_u64 << shift) >> 1;

    for (out, &sum) in out[PADDING..].iter_mut().zip(sums) {
        *out = ((sum.into() + round) >> shift) as u32;
    }
}

fn convolve_small_block<const N: usize>(out: &mut [u32], line: &[u32], taps: &[u32], x: usize) {
    let radius = taps.len() / 2;
    let block = |at: usize| -> &[u32; N] {
        line[x + at..]
            .first_chunk()
            .expect("line is padded past the block")
    };

    let middle = block(radius);
    let mut sum: [u32; N] = std::array::from_fn(|i| taps[radius].wrapping_mul(middle[i]));

    for (index, &tap) in taps[..radius].iter().enumerate() {
        let left = block(index);
        let right = block(2 * radius - index);

        for ((sum, &a), &b) in sum.iter_mut().zip(left).zip(right) {
            *sum = sum.wrapping_add(tap.wrapping_mul(a.wrapping_add(b)));
        }
    }

    out[x..x + N].copy_from_slice(&sum);
}

fn convolve_large_block<const N: usize>(out: &mut [u64], line: &[u32], taps: &[u32], x: usize) {
    let radius = taps.len() / 2;
    let block = |at: usize| -> &[u32; N] {
        line[x + at..]
            .first_chunk()
            .expect("line is padded past the block")
    };

    let middle = block(radius);
    let mut sum: [u64; N] = std::array::from_fn(|i| u64::from(taps[radius]) * u64::from(middle[i]));

    for (index, &tap) in taps[..radius].iter().enumerate() {
        let left = block(index);
        let right = block(2 * radius - index);

        for ((sum, &a), &b) in sum.iter_mut().zip(left).zip(right) {
            *sum += u64::from(tap) * (u64::from(a) + u64::from(b));
        }
    }

    out[x..x + N].copy_from_slice(&sum);
}

fn convolve_small(out: &mut [u32], line: &[u32], taps: &[u32], width: usize) {
    let line = &line[PADDING - taps.len() / 2..];
    let mut x = 0;

    while x + LANES <= width {
        convolve_small_block::<LANES>(out, line, taps, x);
        x += LANES;
    }

    while x < width {
        convolve_small_block::<1>(out, line, taps, x);
        x += 1;
    }
}

fn convolve_large(out: &mut [u64], line: &[u32], taps: &[u32], width: usize) {
    let line = &line[PADDING - taps.len() / 2..];
    let mut x = 0;

    while x + LANES <= width {
        convolve_large_block::<LANES>(out, line, taps, x);
        x += LANES;
    }

    while x < width {
        convolve_large_block::<1>(out, line, taps, x);
        x += 1;
    }
}

fn filter_rows(vertical: &mut Line, horizontal: &mut Sums<u64>, taps: &[u32], width: usize) {
    let radius = taps.len() / 2;

    for values in [
        &mut vertical.original,
        &mut vertical.coded,
        &mut vertical.original_square,
        &mut vertical.coded_square,
        &mut vertical.product,
    ] {
        pad(values, width, radius);
    }

    horizontal.resize(width);

    convolve_small(&mut horizontal.original, &vertical.original, taps, width);
    convolve_small(&mut horizontal.coded, &vertical.coded, taps, width);
    convolve_large(
        &mut horizontal.original_square,
        &vertical.original_square,
        taps,
        width,
    );
    convolve_large(
        &mut horizontal.coded_square,
        &vertical.coded_square,
        taps,
        width,
    );
    convolve_large(&mut horizontal.product, &vertical.product, taps, width);
}

#[derive(Default)]
struct Moments {
    original_variance: Vec<i32>,
    signal: Vec<u64>,
    noise: Vec<u32>,
    coded_variance: Vec<i32>,
}

impl Moments {
    fn take(&mut self, horizontal: &Sums<u64>, gain_limit: f64, width: usize) {
        self.original_variance.resize(width, 0);
        self.coded_variance.resize(width, 0);
        self.signal.resize(width, 0);
        self.noise.resize(width, 0);

        let means = horizontal.original[..width]
            .iter()
            .zip(&horizontal.coded[..width]);
        let squares = horizontal.original_square[..width]
            .iter()
            .zip(&horizontal.coded_square[..width])
            .zip(&horizontal.product[..width]);
        let out = self.original_variance[..width]
            .iter_mut()
            .zip(&mut self.coded_variance[..width])
            .zip(&mut self.signal[..width])
            .zip(&mut self.noise[..width]);

        for (((original_mean, coded_mean), ((original_square, coded_square), product)), out) in
            means
                .map(|(&a, &b)| (u64::from(a), u64::from(b)))
                .zip(squares)
                .zip(out)
        {
            let (((original_out, coded_out), signal_out), noise_out) = out;

            let original_mean_square = ((original_mean * original_mean + (1 << 31)) >> 32) as u32;
            let coded_mean_square = ((coded_mean * coded_mean + (1 << 31)) >> 32) as u32;
            let mean_product = ((original_mean * coded_mean + (1 << 31)) >> 32) as u32;

            let original_square = ((original_square + (1 << 15)) >> 16) as u32;
            let coded_square = ((coded_square + (1 << 15)) >> 16) as u32;
            let product = ((product + (1 << 15)) >> 16) as u32;

            let original_variance = original_square.wrapping_sub(original_mean_square) as i32;
            let coded_variance = (coded_square.wrapping_sub(coded_mean_square) as i32).max(0);
            let covariance = product.wrapping_sub(mean_product) as i32;

            let gain = f64::from(covariance) / (f64::from(original_variance) + 65536.0 * 1.0e-10);
            let residual =
                ((f64::from(coded_variance) - gain * f64::from(covariance)) as i32).max(0);
            let gain = gain.min(gain_limit);

            let noise = residual.wrapping_add(NOISE) as u32;
            let kept = (gain * gain * f64::from(original_variance)) as i64 + i64::from(noise);
            let related = covariance > 0 && coded_variance > 0;

            *original_out = original_variance;
            *coded_out = coded_variance;
            *signal_out = if related {
                kept as u64
            } else {
                u64::from(noise)
            };
            *noise_out = noise;
        }
    }
}

#[derive(Default)]
struct Residuals {
    kept_log: i64,
    total_log: i64,
    flat_noise: i64,
    flat_count: i64,
}

fn logarithm(table: &[u16], value: u64) -> i32 {
    let shift = (48 - value.leading_zeros() as i32).max(0);

    i32::from(table[((value >> shift) as usize) - (1 << 15)]) + 2048 * shift
}

impl Residuals {
    fn add(&mut self, table: &[u16], moments: &Moments) {
        let moments = moments
            .original_variance
            .iter()
            .zip(&moments.coded_variance)
            .zip(&moments.signal)
            .zip(&moments.noise);

        for (((&original_variance, &coded_variance), &signal), &noise) in moments {
            if original_variance < NOISE {
                self.flat_noise += i64::from(coded_variance);
                self.flat_count += 1;

                continue;
            }

            self.total_log +=
                i64::from(logarithm(table, (NOISE + original_variance) as u64) - LOG_ONE);

            if signal != u64::from(noise) {
                self.kept_log +=
                    i64::from(logarithm(table, signal) - logarithm(table, u64::from(noise)));
            }
        }
    }

    fn ratio(&self) -> f64 {
        let kept = (self.kept_log as f64 / 2048.0
            + (self.flat_count as f64 - (self.flat_noise as f64 / 16384.0) / 65025.0))
            as f32;
        let total = (self.total_log as f64 / 2048.0 + self.flat_count as f64) as f32;

        f64::from(kept / total)
    }
}

fn statistic<T: Columns>(
    scratch: &mut VifScratch,
    scale: Scale,
    original: PlaneView<'_, T>,
    coded: PlaneView<'_, T>,
) -> f64 {
    let taps = TAPS[scale.index];
    let width = scale.width;
    let table = LOGARITHMS.as_slice();
    let mut residuals = Residuals::default();
    let mut horizontal = std::mem::take(&mut scratch.horizontal);

    for y in 0..scale.height {
        let (sums, vertical) = T::columns(scratch);

        filter_columns(sums, taps, scale, original, coded, y);
        vertical.resize(width + 2 * PADDING);
        shift_into(&mut vertical.original, &sums.original, scale.mean_shift());
        shift_into(&mut vertical.coded, &sums.coded, scale.mean_shift());
        shift_into(
            &mut vertical.original_square,
            &sums.original_square,
            scale.square_shift(),
        );
        shift_into(
            &mut vertical.coded_square,
            &sums.coded_square,
            scale.square_shift(),
        );
        shift_into(&mut vertical.product, &sums.product, scale.square_shift());

        filter_rows(vertical, &mut horizontal, taps, width);

        scratch.moments.take(&horizontal, scale.gain_limit, width);
        residuals.add(table, &scratch.moments);
    }

    scratch.horizontal = horizontal;

    residuals.ratio()
}

fn halve<T: Columns>(
    scratch: &mut VifScratch,
    scale: Scale,
    original: PlaneView<'_, T>,
    coded: PlaneView<'_, T>,
    out: &mut Level,
) {
    let taps = TAPS[scale.index + 1];
    let radius = taps.len() / 2;
    let width = scale.width;
    let half_width = width / 2;
    let half_height = scale.height / 2;
    let max = scale.max();
    let shift = scale.mean_shift();

    out.original.resize(half_width * half_height, 0);
    out.coded.resize(half_width * half_height, 0);

    let vertical = &mut scratch.vertical;

    vertical.resize(width + 2 * PADDING);

    for y in 0..half_height {
        for (source, line, target) in [
            (original, &mut vertical.original, &mut out.original),
            (coded, &mut vertical.coded, &mut out.coded),
        ] {
            let column = &mut line[PADDING..][..width];

            column.fill(1 << (shift - 1));

            for (tap_index, &tap) in taps.iter().enumerate() {
                let at = reflect(
                    (2 * y) as isize + tap_index as isize - radius as isize,
                    scale.height,
                );

                for (sum, &value) in column.iter_mut().zip(&row(source, at, width)[..width]) {
                    *sum += tap * value.value(max);
                }
            }

            for sum in column.iter_mut() {
                *sum >>= shift;
            }

            pad(line, width, radius);

            let target = &mut target[y * half_width..][..half_width];

            for (x, target) in target.iter_mut().enumerate() {
                let window = &line[PADDING + 2 * x - radius..][..taps.len()];
                let sum = window
                    .iter()
                    .zip(taps)
                    .fold(1 << 15, |sum: u32, (&value, &tap)| sum + tap * value);

                *target = (sum >> 16) as u16;
            }
        }
    }
}

use crate::{
    picture::{PlaneView, Size},
    vmaf::sample::{Luma, Sample, reflect, row},
};

const TAPS: [i32; 5] = [3571, 16004, 26386, 16004, 3571];
const RADIUS: usize = 2;

#[derive(Default)]
pub(crate) struct MotionScratch {
    column: Vec<i32>,
}

pub(crate) fn score(
    scratch: &mut MotionScratch,
    size: Size,
    bits: u8,
    before: Luma<'_>,
    current: Luma<'_>,
) -> f64 {
    let sad = match (before, current) {
        (Luma::Bytes(before), Luma::Bytes(current)) => {
            difference(scratch, size, bits, before, current)
        }

        (Luma::Words(before), Luma::Words(current)) => {
            difference(scratch, size, bits, before, current)
        }

        (Luma::Bytes(before), Luma::Words(current)) => {
            difference(scratch, size, bits, before, current)
        }

        (Luma::Words(before), Luma::Bytes(current)) => {
            difference(scratch, size, bits, before, current)
        }
    };

    (sad as f64 / 256.0 / size.pixels() as f64).min(10_000.0)
}

fn difference<B: Sample, C: Sample>(
    scratch: &mut MotionScratch,
    size: Size,
    bits: u8,
    before: PlaneView<'_, B>,
    current: PlaneView<'_, C>,
) -> u64 {
    let width = size.width;
    let max = (1_u32 << bits) - 1;
    let round = 1_i32 << (bits - 1);

    scratch.column.resize(width + 2 * RADIUS, 0);

    let mut total = 0_u64;

    for y in 0..size.height {
        let rows = std::array::from_fn::<_, 5, _>(|tap| {
            let at = reflect(y as isize + tap as isize - RADIUS as isize, size.height);

            (row(before, at, width), row(current, at, width))
        });
        let column = &mut scratch.column[RADIUS..RADIUS + width];

        column.fill(round);

        for (&(before, current), tap) in rows.iter().zip(TAPS) {
            for ((sum, &b), &c) in column.iter_mut().zip(before).zip(current) {
                *sum += tap * (b.value(max) as i32 - c.value(max) as i32);
            }
        }

        for sum in column.iter_mut() {
            *sum >>= bits;
        }

        for offset in 1..=RADIUS {
            scratch.column[RADIUS - offset] = scratch.column[RADIUS + offset];
            scratch.column[RADIUS + width - 1 + offset] =
                scratch.column[RADIUS + width - 1 - offset];
        }

        let column = &scratch.column[..width + 2 * RADIUS];
        let row_total: u64 = (0..width)
            .map(|x| {
                let window = &column[x..x + 5];
                let sum = i64::from(TAPS[0]) * i64::from(window[0] + window[4])
                    + i64::from(TAPS[1]) * i64::from(window[1] + window[3])
                    + i64::from(TAPS[2]) * i64::from(window[2]);

                ((sum + (1 << 15)) >> 16).unsigned_abs()
            })
            .sum();

        total += row_total;
    }

    total
}

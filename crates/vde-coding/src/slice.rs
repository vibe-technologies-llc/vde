use std::ops::Range;

use crate::{
    headers::{Head, slice_head},
    macroblock::{Band, Macroblocks, Shared, Writing},
};

pub fn codes(shared: Shared<'_>, mut band: Band<'_>, writing: &mut Writing, head: Head) {
    const PREDICTED_SLICE: u8 = 0x41;
    const KEY_SLICE: u8 = 0x65;

    writing.bits.clear();
    slice_head(&mut writing.bits, head);

    Macroblocks::new(shared, &mut band, writing).codes_all();

    let header = if head.key.is_some() {
        KEY_SLICE
    } else {
        PREDICTED_SLICE
    };

    writing.unit.clear();
    writing.bits.ends_into(header, &mut writing.unit);
}

pub fn bands(weights: &[usize], count: usize) -> Vec<Range<usize>> {
    let whole: usize = weights.iter().sum();
    let count = count.clamp(1, weights.len().max(1));
    let mut bands = Vec::with_capacity(count);
    let (mut from, mut taken, mut share) = (0, 0, 1);

    for (row, weight) in weights.iter().enumerate() {
        taken += weight;

        if taken * count >= whole * share || row + 1 == weights.len() {
            bands.push(from..row + 1);
            from = row + 1;
            share = (taken * count).checked_div(whole).unwrap_or(0) + 1;
        }
    }

    bands
}

#[cfg(test)]
mod tests {
    use super::bands;

    #[test]
    fn rows_are_shared_out_by_what_there_is_to_do_in_them() {
        assert_eq!(bands(&[1; 6], 3), [0..2, 2..4, 4..6]);
        assert_eq!(bands(&[1, 1, 9, 9, 1, 1], 2), [0..3, 3..6]);
        assert_eq!(bands(&[9, 1, 1, 1], 4), [0..1, 1..4]);
        assert_eq!(bands(&[1, 1], 8), [0..1, 1..2]);
    }
}

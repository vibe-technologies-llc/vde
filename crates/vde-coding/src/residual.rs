use crate::{
    bits::Bits,
    tables::{
        PAIR_ZEROS_CODE, PAIR_ZEROS_LENGTH, RUN_CODE, RUN_LENGTH, TOKEN_CODE, TOKEN_LENGTH,
        ZEROS_CODE, ZEROS_LENGTH,
    },
};

pub const LARGEST_LEVEL: i32 = 2000;

#[derive(Clone, Copy, Debug)]
pub enum Context {
    Beside(u8),
    Pair,
}

impl Context {
    const fn table(self) -> usize {
        match self {
            Self::Beside(0 | 1) => 0,
            Self::Beside(2 | 3) => 1,
            Self::Beside(4..=7) => 2,
            Self::Beside(_) => 3,
            Self::Pair => 4,
        }
    }
}

pub fn write_block(bits: &mut Bits, levels: &[i32], context: Context) -> u8 {
    let mut found = [0; 16];
    let mut places = [0; 16];
    let mut total = 0;

    for (place, &level) in levels.iter().enumerate() {
        if level != 0 {
            found[total] = level;
            places[total] = place;
            total += 1;
        }
    }

    let table = context.table();
    let ones = found[..total]
        .iter()
        .rev()
        .take(3)
        .take_while(|level| level.abs() == 1)
        .count();

    bits.put(
        TOKEN_CODE[table][ones][total].into(),
        TOKEN_LENGTH[table][ones][total].into(),
    );

    if total == 0 {
        return 0;
    }

    for level in found[..total].iter().rev().take(ones) {
        bits.flag(*level < 0);
    }

    write_levels(bits, &found[..total - ones], total, ones);

    let zeros = places[total - 1] + 1 - total;

    if total < levels.len() {
        let (code, length) = match context {
            Context::Pair => (
                PAIR_ZEROS_CODE[total - 1][zeros],
                PAIR_ZEROS_LENGTH[total - 1][zeros],
            ),
            Context::Beside(_) => (ZEROS_CODE[total - 1][zeros], ZEROS_LENGTH[total - 1][zeros]),
        };

        bits.put(code.into(), length.into());
    }

    let mut left = zeros;

    for at in (1..total).rev() {
        if left == 0 {
            break;
        }

        let run = places[at] - places[at - 1] - 1;
        let row = left.min(7) - 1;

        bits.put(RUN_CODE[row][run].into(), RUN_LENGTH[row][run].into());
        left -= run;
    }

    total as u8
}

fn write_levels(bits: &mut Bits, levels: &[i32], total: usize, ones: usize) {
    const LONGEST_PREFIX: u32 = 15;
    const ESCAPED_BITS: u32 = 12;

    let mut suffix = u32::from(total > 10 && ones < 3);

    for (at, &level) in levels.iter().rev().enumerate() {
        let mut code = level.unsigned_abs() * 2 - if level > 0 { 2 } else { 1 };

        if at == 0 && ones < 3 {
            code -= 2;
        }

        if suffix == 0 && code < 14 {
            bits.put(1, code + 1);
        } else if suffix == 0 && code < 30 {
            bits.put(1, 15);
            bits.put(code - 14, 4);
        } else if suffix > 0 && code >> suffix < LONGEST_PREFIX {
            bits.put(1, (code >> suffix) + 1);
            bits.put(code & ((1 << suffix) - 1), suffix);
        } else {
            let past = code - (LONGEST_PREFIX << suffix) - if suffix == 0 { 15 } else { 0 };

            bits.put(1, LONGEST_PREFIX + 1);
            bits.put(past, ESCAPED_BITS);
        }

        suffix = suffix.max(1);

        if level.unsigned_abs() > 3 << (suffix - 1) && suffix < 6 {
            suffix += 1;
        }
    }
}

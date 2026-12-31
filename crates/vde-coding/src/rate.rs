use std::time::Duration;

const BITS_A_MACROBLOCK: u64 = 3600;

#[derive(Clone, Copy, Debug)]
pub struct Rate {
    ceiling: u64,
    owed: u64,
    raised: u8,
}

impl Rate {
    pub const fn of(macroblocks: usize) -> Self {
        Self {
            ceiling: macroblocks as u64 * BITS_A_MACROBLOCK,
            owed: 0,
            raised: 0,
        }
    }

    pub const fn quantiser(&self, is_key: bool) -> u8 {
        const OF_A_KEY: u8 = 21;
        const OF_THE_REST: u8 = 22;

        self.raised + if is_key { OF_A_KEY } else { OF_THE_REST }
    }

    pub fn took(&mut self, bytes: usize, since_the_last: Duration) {
        const MOST_RAISED: u8 = 16;
        const LONGEST_OWED: u64 = 3;

        let paid = (u128::from(self.ceiling) * since_the_last.as_micros() / 1_000_000) as u64;

        self.owed = (self.owed + bytes as u64 * 8)
            .saturating_sub(paid)
            .min(self.ceiling * LONGEST_OWED);

        self.raised = if self.owed > self.ceiling {
            (self.raised + 2).min(MOST_RAISED)
        } else if self.owed > self.ceiling / 2 {
            (self.raised + 1).min(MOST_RAISED)
        } else if self.owed < self.ceiling / 4 {
            self.raised.saturating_sub(1)
        } else {
            self.raised
        };
    }
}

pub fn level(across: usize, down: usize, a_second: u32) -> u8 {
    const LEVELS: [(u8, usize, usize, u64); 7] = [
        (31, 3600, 108_000, 14_000_000),
        (32, 5120, 216_000, 20_000_000),
        (40, 8192, 245_760, 20_000_000),
        (42, 8704, 522_240, 50_000_000),
        (50, 22_080, 589_824, 135_000_000),
        (51, 36_864, 983_040, 240_000_000),
        (52, 36_864, 2_073_600, 240_000_000),
    ];
    const HIGHEST: u8 = 52;
    const AS_READ_AS_FORTY_TWO: u8 = 41;
    const MOST_A_SECOND_OF_FORTY_ONE: usize = 245_760;

    let of_a_picture = across * down;
    let of_a_second = of_a_picture * a_second as usize;
    let longest = across.max(down);
    let bits = of_a_picture as u64 * BITS_A_MACROBLOCK;

    let found = LEVELS
        .into_iter()
        .find(|&(_, most, most_a_second, most_bits)| {
            of_a_picture <= most
                && of_a_second <= most_a_second
                && longest * longest <= most * 8
                && bits <= most_bits
        })
        .map_or(HIGHEST, |(level, ..)| level);

    if found == 42 && of_a_second <= MOST_A_SECOND_OF_FORTY_ONE {
        AS_READ_AS_FORTY_TWO
    } else {
        found
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Rate, level};

    #[test]
    fn the_quantiser_rises_while_more_is_written_than_the_ceiling_and_falls_back() {
        let mut rate = Rate::of(8160);
        let beat = Duration::from_secs(1) / 60;

        let calm = rate.quantiser(false);

        for _ in 0..120 {
            rate.took(200_000, beat);
        }

        assert_eq!(rate.quantiser(false), calm + 16);

        for _ in 0..600 {
            rate.took(100, beat);
        }

        assert_eq!(rate.quantiser(false), calm);
    }

    #[test]
    fn the_level_grows_with_the_size_and_the_pace() {
        assert_eq!(level(80, 45, 30), 31);
        assert_eq!(level(86, 48, 30), 32);
        assert_eq!(level(100, 52, 30), 40);
        assert_eq!(level(100, 57, 30), 41);
        assert_eq!(level(120, 68, 30), 41);
        assert_eq!(level(120, 68, 60), 42);
        assert_eq!(level(240, 135, 30), 51);
    }
}

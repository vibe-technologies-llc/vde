use fastcdc::v2020::{FastCDC, Normalization};

use crate::bounds::MOST_IN_A_PIECE;

#[derive(Clone, Copy, Debug)]
pub struct Cuts {
    least: usize,
    usual: usize,
    most: usize,
}

impl Cuts {
    pub const OF_DATA: Self = Self {
        least: 128 << 10,
        usual: 512 << 10,
        most: MOST_IN_A_PIECE,
    };

    pub const OF_LISTINGS: Self = Self {
        least: 16 << 10,
        usual: 64 << 10,
        most: 256 << 10,
    };

    pub fn of(self, bytes: &[u8], seed: u64, is_the_end: bool) -> Vec<usize> {
        let mut lengths = Vec::new();
        let mut at = 0;

        if bytes.len() > self.least {
            let cutter = FastCDC::with_level_and_seed(
                bytes,
                self.least,
                self.usual,
                self.most,
                Normalization::Level1,
                seed,
            );

            while bytes.len() - at >= self.most || (is_the_end && at < bytes.len()) {
                let (_, end) = cutter.cut(at, bytes.len() - at);

                lengths.push(end - at);
                at = end;
            }
        }

        if is_the_end && at < bytes.len() {
            lengths.push(bytes.len() - at);
        }

        lengths
    }
}

#[cfg(test)]
mod tests {
    use super::Cuts;

    fn noise(length: usize) -> Vec<u8> {
        let mut state = 0x9e37_79b9_u64;

        (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect()
    }

    #[test]
    fn cuts_are_the_same_however_much_is_looked_at_together() {
        let bytes = noise(9_000_000);

        let whole = Cuts::OF_DATA.of(&bytes, 7, true);
        let mut in_parts = Vec::new();
        let mut at = 0;

        while at < bytes.len() {
            let end = (at + 3_000_000).min(bytes.len());
            let lengths = Cuts::OF_DATA.of(&bytes[at..end], 7, end == bytes.len());

            at += lengths.iter().sum::<usize>();
            in_parts.extend(lengths);
        }

        assert_eq!(whole.iter().sum::<usize>(), bytes.len());
        assert_eq!(whole, in_parts);
    }

    #[test]
    fn another_seed_cuts_elsewhere() {
        let bytes = noise(9_000_000);

        assert_ne!(
            Cuts::OF_DATA.of(&bytes, 7, true),
            Cuts::OF_DATA.of(&bytes, 8, true)
        );
    }
}

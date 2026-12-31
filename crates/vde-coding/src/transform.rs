use crate::{residual::LARGEST_LEVEL, tables::ZIGZAG};

const PLACES: usize = 16;

pub type Block = [i32; PLACES];

#[derive(Clone, Copy, Debug)]
pub struct Quantiser {
    multiplied: [i32; PLACES],
    scaled: [i32; PLACES],
    shift: u32,
    parameter: u8,
}

impl Quantiser {
    pub fn of(parameter: u8) -> Self {
        const MULTIPLIED: [[i32; 3]; 6] = [
            [13107, 5243, 8066],
            [11916, 4660, 7490],
            [10082, 4194, 6554],
            [9362, 3647, 5825],
            [8192, 3355, 5243],
            [7282, 2893, 4559],
        ];
        const SCALED: [[i32; 3]; 6] = [
            [10, 16, 13],
            [11, 18, 14],
            [13, 20, 16],
            [14, 23, 18],
            [16, 25, 20],
            [18, 29, 23],
        ];

        let of_six = usize::from(parameter % 6);
        let class = |place: usize| match (place / 4 % 2, place % 2) {
            (0, 0) => 0,
            (1, 1) => 1,
            _ => 2,
        };

        Self {
            multiplied: std::array::from_fn(|place| MULTIPLIED[of_six][class(place)]),
            scaled: std::array::from_fn(|place| SCALED[of_six][class(place)]),
            shift: u32::from(parameter / 6),
            parameter,
        }
    }

    pub const fn parameter(&self) -> u8 {
        self.parameter
    }

    pub const fn of_colour(&self) -> u8 {
        const BEYOND_THIRTY: [u8; 22] = [
            29, 30, 31, 32, 32, 33, 34, 34, 35, 35, 36, 36, 37, 37, 37, 38, 38, 38, 39, 39, 39, 39,
        ];

        if self.parameter < 30 {
            self.parameter
        } else {
            BEYOND_THIRTY[self.parameter as usize - 30]
        }
    }

    pub const fn leaves_nothing_below(&self) -> u32 {
        const MOST_OF_A_CORNER: i64 = 4;
        const CORNER_PLACE: usize = 5;

        let step = 1_i64 << (15 + self.shift);

        ((step - step / 6) / (self.multiplied[CORNER_PLACE] as i64 * MOST_OF_A_CORNER)) as u32
    }

    fn levels(&self, block: &mut Block, is_intra: bool) {
        let shift = 15 + self.shift;
        let rounds = (1 << shift) / if is_intra { 3 } else { 6 };

        for (value, multiplied) in block.iter_mut().zip(self.multiplied) {
            let level = ((value.abs() * multiplied + rounds) >> shift).min(LARGEST_LEVEL);

            *value = if *value < 0 { -level } else { level };
        }
    }

    pub fn quantises(&self, block: &mut Block, is_intra: bool) -> bool {
        self.levels(block, is_intra);
        block.iter().any(|level| *level != 0)
    }

    pub fn restores(&self, block: &mut Block) {
        for (value, scaled) in block.iter_mut().zip(self.scaled) {
            *value = (*value * scaled) << self.shift;
        }
    }

    pub fn quantises_the_means(&self, means: &mut Block, is_intra: bool) {
        hadamard(means);

        let shift = 16 + self.shift;
        let rounds = (1 << shift) / if is_intra { 3 } else { 6 };

        for value in means {
            let half = *value / 2;
            let level = ((i64::from(half.abs()) * i64::from(self.multiplied[0])
                + i64::from(rounds))
                >> shift) as i32;
            let level = level.min(LARGEST_LEVEL);

            *value = if half < 0 { -level } else { level };
        }
    }

    pub fn restores_the_means(&self, means: &mut Block) {
        hadamard(means);

        let scaled = self.scaled[0] * 16;

        for value in means {
            *value = if self.shift >= 6 {
                (*value * scaled) << (self.shift - 6)
            } else {
                (*value * scaled + (1 << (5 - self.shift))) >> (6 - self.shift)
            };
        }
    }

    pub fn quantises_the_pair(&self, means: &mut [i32; 4], is_intra: bool) {
        pair_of_pairs(means);

        let shift = 16 + self.shift;
        let rounds = (1 << shift) / if is_intra { 3 } else { 6 };

        for value in means {
            let level = ((value.abs() * self.multiplied[0] + rounds) >> shift).min(LARGEST_LEVEL);

            *value = if *value < 0 { -level } else { level };
        }
    }

    pub fn restores_the_pair(&self, means: &mut [i32; 4]) {
        pair_of_pairs(means);

        for value in means {
            *value = ((*value * self.scaled[0] * 16) << self.shift) >> 5;
        }
    }
}

#[inline]
fn across_and_down(block: &mut Block, one: impl Fn([i32; 4]) -> [i32; 4]) {
    for row in block.as_chunks_mut::<4>().0 {
        *row = one(*row);
    }

    for column in 0..4 {
        let turned = one([0, 4, 8, 12].map(|row| block[row + column]));

        for (row, value) in [0, 4, 8, 12].into_iter().zip(turned) {
            block[row + column] = value;
        }
    }
}

#[inline]
pub fn transforms(block: &mut Block) {
    across_and_down(block, |[a, b, c, d]| {
        let (outer, inner) = (a + d, b + c);
        let (far, near) = (a - d, b - c);

        [outer + inner, 2 * far + near, outer - inner, far - 2 * near]
    });
}

fn hadamard(block: &mut Block) {
    across_and_down(block, |[a, b, c, d]| {
        let (first, second) = (a + b, c + d);
        let (third, fourth) = (a - b, c - d);

        [
            first + second,
            first - second,
            third - fourth,
            third + fourth,
        ]
    });
}

const fn pair_of_pairs(block: &mut [i32; 4]) {
    let [a, b, c, d] = *block;

    *block = [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d];
}

#[inline]
pub fn restores_the_picture(block: &mut Block) {
    across_and_down(block, |[a, b, c, d]| {
        let (even, odd) = (a + c, a - c);
        let (low, high) = ((b >> 1) - d, b + (d >> 1));

        [even + high, odd + low, odd - low, even - high]
    });

    for value in block {
        *value = (*value + 32) >> 6;
    }
}

pub fn in_scan_order(block: &Block) -> Block {
    ZIGZAG.map(|place| block[place])
}

#[cfg(test)]
mod tests {
    use super::{Block, Quantiser, restores_the_picture, transforms};

    #[test]
    fn what_is_transformed_and_brought_back_is_near_what_it_was() {
        let was: Block = std::array::from_fn(|at| (at as i32 * 37) % 101 - 50);

        for parameter in [10, 23, 36] {
            let quantiser = Quantiser::of(parameter);
            let mut block = was;

            transforms(&mut block);
            quantiser.quantises(&mut block, true);
            quantiser.restores(&mut block);
            restores_the_picture(&mut block);

            let furthest = was
                .iter()
                .zip(block)
                .map(|(was, is)| (was - is).abs())
                .max();

            assert!(
                furthest.unwrap() <= 1 << (parameter / 6),
                "{parameter}: {furthest:?}"
            );
        }
    }

    #[test]
    fn what_is_below_the_bound_leaves_nothing() {
        for parameter in 0..52 {
            let quantiser = Quantiser::of(parameter);
            let below = quantiser.leaves_nothing_below().saturating_sub(1) as i32;

            for place in 0..16 {
                let mut block = [0; 16];

                block[place] = below;
                transforms(&mut block);

                assert!(
                    !quantiser.quantises(&mut block, false),
                    "{parameter} {place}"
                );
            }
        }
    }
}

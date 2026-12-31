use crate::planes::{HALF, MACROBLOCK};

pub const PLANE_16: u8 = 3;

#[derive(Clone, Copy, Debug)]
pub struct Edges<const N: usize> {
    pub top: Option<[u8; N]>,
    pub left: Option<[u8; N]>,
    pub corner: u8,
}

impl<const N: usize> Edges<N> {
    pub fn of(plane: &[u8], stride: usize, x: usize, y: usize, has: [bool; 2]) -> Self {
        let [has_top, has_left] = has;

        Self {
            top: has_top.then(|| std::array::from_fn(|along| plane[(y - 1) * stride + x + along])),
            left: has_left.then(|| std::array::from_fn(|down| plane[(y + down) * stride + x - 1])),
            corner: if has_top && has_left {
                plane[(y - 1) * stride + x - 1]
            } else {
                0
            },
        }
    }

    pub fn down(&self) -> Option<[[u8; N]; N]> {
        self.top.map(|top| [top; N])
    }

    pub fn across(&self) -> Option<[[u8; N]; N]> {
        self.left.map(|left| left.map(|value| [value; N]))
    }

    fn mean(&self) -> u8 {
        let sum = |side: [u8; N]| side.iter().map(|value| u32::from(*value)).sum::<u32>();
        let count = N as u32;

        let mean = match (self.top, self.left) {
            (Some(top), Some(left)) => (sum(top) + sum(left) + count) / (2 * count),
            (Some(side), None) | (None, Some(side)) => (sum(side) + count / 2) / count,
            (None, None) => 128,
        };

        mean as u8
    }

    pub fn flat(&self) -> [[u8; N]; N] {
        [[self.mean(); N]; N]
    }
}

impl Edges<MACROBLOCK> {
    pub fn sloped(&self) -> Option<[[u8; MACROBLOCK]; MACROBLOCK]> {
        self.slope(5, 6, 7)
    }
}

impl Edges<HALF> {
    pub fn sloped(&self) -> Option<[[u8; HALF]; HALF]> {
        self.slope(34, 6, 3)
    }

    pub fn flat_in_quarters(&self) -> [[u8; HALF]; HALF] {
        const QUARTER: usize = HALF / 2;

        let sum = |side: Option<[u8; HALF]>, from: usize| {
            side.map(|side| {
                side[from..from + QUARTER]
                    .iter()
                    .map(|value| u32::from(*value))
                    .sum::<u32>()
            })
        };
        let mut block = [[0; HALF]; HALF];

        for (down, along) in [(0, 0), (0, QUARTER), (QUARTER, 0), (QUARTER, QUARTER)] {
            let (top, left) = (sum(self.top, along), sum(self.left, down));
            let one = |sum: u32| (sum + 2) / 4;

            let mean = match (top, left) {
                (Some(top), Some(left)) if (down == 0) == (along == 0) => (top + left + 4) / 8,
                (Some(top), _) if down == 0 && along > 0 => one(top),
                (_, Some(left)) => one(left),
                (Some(top), None) => one(top),
                (None, None) => 128,
            };

            for row in &mut block[down..down + QUARTER] {
                row[along..along + QUARTER].fill(mean as u8);
            }
        }

        block
    }
}

impl<const N: usize> Edges<N> {
    fn slope(&self, weight: i32, shift: u32, middle: i32) -> Option<[[u8; N]; N]> {
        let (top, left) = (self.top?, self.left?);
        let half = N / 2;

        let steep = |side: [u8; N]| {
            (0..half)
                .map(|at| {
                    let before = (half - 1)
                        .checked_sub(at + 1)
                        .map_or(self.corner, |place| side[place]);

                    (at as i32 + 1) * (i32::from(side[half + at]) - i32::from(before))
                })
                .sum::<i32>()
        };
        let slope = |side| (weight * steep(side) + (1 << (shift - 1))) >> shift;
        let (across, down) = (slope(top), slope(left));
        let base = 16 * (i32::from(left[N - 1]) + i32::from(top[N - 1]));

        Some(std::array::from_fn(|y| {
            std::array::from_fn(|x| {
                let value = base + across * (x as i32 - middle) + down * (y as i32 - middle);

                ((value + 16) >> 5).clamp(0, 255) as u8
            })
        }))
    }
}

pub fn moved_colour(
    plane: &[u8],
    stride: usize,
    at: [usize; 2],
    by: [i32; 2],
) -> [[u8; HALF]; HALF] {
    let [x, y] = [0, 1].map(|along| (at[along] as i32 + (by[along] >> 1)) as usize);
    let [right, below] = by.map(|by| (by & 1) as usize);

    std::array::from_fn(|down| {
        let first = &plane[(y + down) * stride + x..];
        let second = &plane[(y + down + below) * stride + x..];

        std::array::from_fn(|along| {
            let sum = u16::from(first[along])
                + u16::from(first[along + right])
                + u16::from(second[along])
                + u16::from(second[along + right]);

            ((sum + 2) / 4) as u8
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{Edges, moved_colour};

    #[test]
    fn what_has_no_neighbour_is_grey_and_a_slope_goes_on() {
        let alone: Edges<16> = Edges {
            top: None,
            left: None,
            corner: 0,
        };
        let sloped: Edges<16> = Edges {
            top: Some(std::array::from_fn(|at| 20 + at as u8 * 4)),
            left: Some([20; 16]),
            corner: 16,
        };

        assert_eq!(alone.flat()[5], [128; 16]);
        assert!(alone.sloped().is_none() && alone.down().is_none());

        let slope = sloped.sloped().unwrap();

        assert!(slope[0][15] > slope[0][7] && slope[0][7] > slope[0][0]);
    }

    #[test]
    fn colour_moved_by_half_a_pixel_is_the_mean_of_both() {
        let plane: Vec<u8> = (0..400).map(|at| (at % 20) as u8 * 2).collect();

        assert_eq!(moved_colour(&plane, 20, [4, 4], [2, 0])[0][0], 10);
        assert_eq!(moved_colour(&plane, 20, [4, 4], [3, 0])[0][0], 11);
        assert_eq!(moved_colour(&plane, 20, [4, 4], [-3, 1])[0][0], 5);
    }
}

use std::{array, f32::consts::PI};

use crate::cutting::scans::Block;

const SIDE: usize = 8;
const NATURAL_PLACE: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

type Square = [[f32; SIDE]; SIDE];

pub(super) struct Remaking {
    waves: Square,
    steps: [f32; 64],
}

impl Remaking {
    pub(super) fn with(table: &[u8]) -> Option<Self> {
        let (&told, values) = table.split_first()?;

        let steps: Vec<f32> = if told >> 4 == 0 {
            values.iter().map(|step| f32::from(*step)).collect()
        } else {
            values
                .as_chunks()
                .0
                .iter()
                .map(|step| f32::from(u16::from_be_bytes(*step)))
                .collect()
        };
        let waves = array::from_fn(|frequency| {
            let height = if frequency == 0 {
                (1.0 / SIDE as f32).sqrt()
            } else {
                (2.0 / SIDE as f32).sqrt()
            };

            array::from_fn(|at| {
                height * ((2 * at + 1) as f32 * frequency as f32 * PI / (2 * SIDE) as f32).cos()
            })
        });

        Some(Self {
            waves,
            steps: steps
                .try_into()
                .ok()
                .filter(|steps: &[f32; 64]| steps.iter().all(|step| *step >= 1.0))?,
        })
    }

    pub(super) fn filled_from_what_stays(
        &self,
        block: &Block,
        (kept_across, kept_down): (usize, usize),
    ) -> Block {
        const MOST: f32 = 1023.0;
        const MIDDLE: f32 = 128.0;

        let mut waved = [[0.0; SIDE]; SIDE];

        for ((value, step), place) in block.iter().zip(self.steps).zip(NATURAL_PLACE) {
            waved[place / SIDE][place % SIDE] = f32::from(*value) * step;
        }

        let seen = turned_over(&self.waves, &waved);
        let filled: Square = array::from_fn(|row| {
            array::from_fn(|column| {
                let sample = seen[row.min(kept_down - 1)][column.min(kept_across - 1)];

                (sample + MIDDLE).round().clamp(0.0, 255.0) - MIDDLE
            })
        });
        let waved = waved_by(&self.waves, &filled);

        array::from_fn(|at| {
            let place = NATURAL_PLACE[at];

            (waved[place / SIDE][place % SIDE] / self.steps[at])
                .round()
                .clamp(-MOST, MOST) as i16
        })
    }
}

fn turned_over(waves: &Square, waved: &Square) -> Square {
    let by_rows: Square = array::from_fn(|frequency| {
        array::from_fn(|at| {
            (0..SIDE)
                .map(|across| waved[frequency][across] * waves[across][at])
                .sum()
        })
    });

    array::from_fn(|row| {
        array::from_fn(|column| {
            (0..SIDE)
                .map(|down| waves[down][row] * by_rows[down][column])
                .sum()
        })
    })
}

fn waved_by(waves: &Square, samples: &Square) -> Square {
    let by_rows: Square = array::from_fn(|row| {
        array::from_fn(|frequency| {
            (0..SIDE)
                .map(|column| samples[row][column] * waves[frequency][column])
                .sum()
        })
    });

    array::from_fn(|down| {
        array::from_fn(|across| {
            (0..SIDE)
                .map(|row| waves[down][row] * by_rows[row][across])
                .sum()
        })
    })
}

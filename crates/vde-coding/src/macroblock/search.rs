use super::{Macroblocks, Source, lambda_of};
use crate::{
    moving::{FURTHEST, Vector},
    planes::{HALF, MACROBLOCK},
};

impl Macroblocks<'_, '_, '_> {
    pub(super) fn allows(&self, by: Vector) -> bool {
        let [x, y] = self.corner();
        let height = self.shared.now.luma.len() / self.width();

        let [x, y] = [x as i32 + i32::from(by.x), y as i32 + i32::from(by.y)];

        x >= 0
            && y >= 0
            && x <= (self.width() - MACROBLOCK) as i32
            && y <= (height - MACROBLOCK) as i32
            && [by.x, by.y]
                .iter()
                .all(|far| i32::from(*far).abs() <= FURTHEST)
    }

    fn was_there_before(&self, source: &Source, by: Vector) -> bool {
        let [x, y] = self.corner();
        let width = self.width();
        let from_x = x.wrapping_add_signed(by.x.into());
        let from_y = y.wrapping_add_signed(by.y.into());

        let has_the_light = source.y.iter().enumerate().all(|(row, pixels)| {
            self.shared.before.luma[(from_y + row) * width + from_x..][..MACROBLOCK] == *pixels
        });

        if !has_the_light || by.x % 2 != 0 || by.y % 2 != 0 {
            return has_the_light;
        }

        (0..HALF).all(|row| {
            self.shared.before.chroma[(from_y / 2 + row) * width + from_x..][..MACROBLOCK]
                == self.shared.now.chroma[(y / 2 + row) * width + x..][..MACROBLOCK]
        })
    }

    fn apart_at(&self, source: &Source, by: Vector, at_most: u32) -> u32 {
        const ROWS_BETWEEN_LOOKS: usize = 4;

        let [x, y] = self.corner();
        let width = self.width();

        let from = [
            x.wrapping_add_signed(by.x.into()),
            y.wrapping_add_signed(by.y.into()),
        ];
        let rows = self.shared.shown.y[from[1] * width + from[0]..]
            .chunks(width)
            .take(MACROBLOCK);
        let mut apart = 0;

        for (at, (row, shown)) in source.y.iter().zip(rows).enumerate() {
            if at % ROWS_BETWEEN_LOOKS == 0 && apart > at_most {
                break;
            }

            apart += row
                .iter()
                .zip(&shown[..MACROBLOCK])
                .map(|(one, other)| u32::from(one.abs_diff(*other)))
                .sum::<u32>();
        }

        apart
    }

    pub(super) fn searched(&self, source: &Source, predicted: Vector) -> (Vector, bool) {
        const GOOD: u32 = 2 * 256;
        const FAIR: u32 = 5 * 256;
        const PLAINLY_WRONG: u32 = 10 * 256;
        const LINE: i16 = 24;
        const EVERY_PIXEL_UP_TO: i16 = 8;
        const MOST_MOVES: usize = 8;

        let at = self.at_in_picture();
        let beside = |column: isize, row: isize| {
            self.told_at(column, row)
                .and_then(|told| told.motion)
                .unwrap_or_default()
        };
        let (column, row) = (self.column as isize, self.row as isize);

        let first = [
            predicted,
            beside(column - 1, row),
            beside(column, row - 1),
            self.shared.motion[at],
            Vector::STILL,
        ];
        let candidates = first.iter().chain(self.shared.shifts).copied();

        if let Some(exact) = candidates
            .clone()
            .find(|by| self.allows(*by) && self.was_there_before(source, *by))
        {
            return (exact, true);
        }

        let lambda = lambda_of(self.shared.quantiser);
        let consider = |best: &mut (u32, Vector), by: Vector| {
            if by == best.1 || !self.allows(by) {
                return;
            }

            let bits = lambda * by.bits_from(predicted);

            if bits < best.0 {
                let found = bits + self.apart_at(source, by, best.0 - bits);

                if found < best.0 {
                    *best = (found, by);
                }
            }
        };
        let mut best = (u32::MAX, Vector::STILL);

        best.0 = self.apart_at(source, Vector::STILL, u32::MAX)
            + lambda * Vector::STILL.bits_from(predicted);

        for (place, by) in candidates.clone().enumerate() {
            if !candidates.clone().take(place).any(|earlier| earlier == by) {
                consider(&mut best, by);
            }
        }

        if best.0 > PLAINLY_WRONG {
            let near = 1..=EVERY_PIXEL_UP_TO;
            let far = (EVERY_PIXEL_UP_TO + 2..=LINE).step_by(2);

            for far in near.chain(far) {
                for (x, y) in [(0, -far), (0, far), (-far, 0), (far, 0)] {
                    consider(&mut best, Vector { x, y });
                }
            }
        }

        let steps: &[i16] = if best.0 > FAIR { &[4, 1] } else { &[1] };

        for &step in steps {
            for _ in 0..MOST_MOVES {
                let from = best.1;

                if best.0 <= GOOD {
                    break;
                }

                for (x, y) in [(0, -step), (0, step), (-step, 0), (step, 0)] {
                    consider(
                        &mut best,
                        Vector {
                            x: from.x + x,
                            y: from.y + y,
                        },
                    );
                }

                if best.1 == from {
                    break;
                }
            }
        }

        (best.1, false)
    }
}

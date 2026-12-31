use crate::planes::{MACROBLOCK, Nv12};

pub const FURTHEST: i32 = 500;
const STRIPE: usize = 4 * MACROBLOCK;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vector {
    pub x: i16,
    pub y: i16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Neighbour {
    Outside,
    Alone,
    Moved(Vector),
}

#[derive(Clone, Copy, Debug)]
pub struct Around {
    pub left: Neighbour,
    pub above: Neighbour,
    pub above_right: Neighbour,
    pub above_left: Neighbour,
}

impl Vector {
    pub const STILL: Self = Self { x: 0, y: 0 };

    pub fn bits_from(self, predicted: Self) -> u32 {
        let bits = |one: i16, other: i16| {
            let quarters = i32::from(one - other).unsigned_abs() * 4;

            2 * (u32::BITS - (2 * quarters + 1).leading_zeros()) - 1
        };

        bits(self.x, predicted.x) + bits(self.y, predicted.y)
    }
}

impl Neighbour {
    const fn moved(self) -> Vector {
        match self {
            Self::Moved(vector) => vector,
            Self::Outside | Self::Alone => Vector::STILL,
        }
    }
}

impl Around {
    pub fn predicted(&self) -> Vector {
        let corner = if self.above_right == Neighbour::Outside {
            self.above_left
        } else {
            self.above_right
        };

        if self.above == Neighbour::Outside && corner == Neighbour::Outside {
            return self.left.moved();
        }

        let all = [self.left, self.above, corner];
        let mut moved = all.iter().filter(|one| matches!(one, Neighbour::Moved(_)));

        if let (Some(only), None) = (moved.next(), moved.next()) {
            return only.moved();
        }

        let middle = |mut three: [i16; 3]| {
            three.sort_unstable();
            three[1]
        };

        Vector {
            x: middle(all.map(|one| one.moved().x)),
            y: middle(all.map(|one| one.moved().y)),
        }
    }

    pub fn skipped(&self) -> Vector {
        let holds_still =
            |one| matches!(one, Neighbour::Outside) || one == Neighbour::Moved(Vector::STILL);

        if holds_still(self.left) || holds_still(self.above) {
            Vector::STILL
        } else {
            self.predicted()
        }
    }
}

pub fn shifts(now: Nv12<'_>, before: Nv12<'_>, width: usize, changed: &[bool]) -> Vec<Vector> {
    const MOST_DOWN: usize = 3;
    const MOST_ACROSS: usize = 2;

    let height = now.luma.len() / width;

    let down = votes_down(now.luma, before.luma, width, height, changed);
    let across = votes_across(now.luma, before.luma, width, height, changed);

    most_voted(down, MOST_DOWN)
        .into_iter()
        .map(|by| Vector { x: 0, y: by })
        .chain(
            most_voted(across, MOST_ACROSS)
                .into_iter()
                .map(|by| Vector { x: by, y: 0 }),
        )
        .collect()
}

fn votes_down(
    now: &[u8],
    before: &[u8],
    width: usize,
    height: usize,
    changed: &[bool],
) -> Vec<u32> {
    let wide = width / MACROBLOCK;
    let mut votes = vec![0; 2 * height];
    let mut seen = Vec::with_capacity(height);

    for from in (0..width).step_by(STRIPE) {
        let length = STRIPE.min(width - from);
        let columns = from / MACROBLOCK..(from + length) / MACROBLOCK;
        let has_changed = |row: usize| changed[row * wide..][columns.clone()].contains(&true);

        if !(0..height / MACROBLOCK).any(has_changed) {
            continue;
        }

        let line = |plane: &'_ [u8], y: usize| hashed(&plane[y * width + from..][..length]);

        seen.clear();
        seen.extend((0..height).filter_map(|y| Some((line(before, y)?, y))));
        seen.sort_unstable();

        for y in (0..height).filter(|y| has_changed(y / MACROBLOCK)) {
            if now[y * width + from..][..length] == before[y * width + from..][..length] {
                continue;
            }

            let Some(hash) = line(now, y) else {
                continue;
            };

            vote(&mut votes, &seen, hash, y, height);
        }
    }

    votes
}

fn votes_across(
    now: &[u8],
    before: &[u8],
    width: usize,
    height: usize,
    changed: &[bool],
) -> Vec<u32> {
    let wide = width / MACROBLOCK;
    let mut votes = vec![0; 2 * width];
    let mut seen = Vec::with_capacity(width);

    for from in (0..height).step_by(STRIPE) {
        let length = STRIPE.min(height - from);
        let rows = from / MACROBLOCK * wide..(from + length) / MACROBLOCK * wide;

        if !changed[rows].contains(&true) {
            continue;
        }

        let lines = |plane: &[u8]| hashed_columns(&plane[from * width..][..length * width], width);
        let (now, before) = (lines(now), lines(before));

        seen.clear();
        seen.extend(
            before
                .iter()
                .enumerate()
                .filter_map(|(x, hash)| Some(((*hash)?, x))),
        );
        seen.sort_unstable();

        for (x, hash) in now.iter().enumerate() {
            if let Some(hash) = hash.filter(|hash| Some(*hash) != before[x]) {
                vote(&mut votes, &seen, hash, x, width);
            }
        }
    }

    votes
}

fn vote(votes: &mut [u32], seen: &[(u64, usize)], hash: u64, at: usize, side: usize) {
    const MOST_ALIKE: usize = 4;

    let first = seen.partition_point(|(other, _)| *other < hash);
    let alike = seen[first..]
        .iter()
        .take_while(|(other, _)| *other == hash)
        .take(MOST_ALIKE + 1);

    if alike.clone().count() > MOST_ALIKE {
        return;
    }

    for (_, was) in alike {
        votes[was + side - at] += 1;
    }
}

fn hashed(line: &[u8]) -> Option<u64> {
    const HASH_STEP: u64 = 0x9e37_79b9_7f4a_7c15;

    let first = line.first()?;

    if line.iter().all(|pixel| pixel == first) {
        return None;
    }

    Some(line.as_chunks::<8>().0.iter().fold(0, |hash, eight| {
        (hash ^ u64::from_le_bytes(*eight)).wrapping_mul(HASH_STEP)
    }))
}

fn hashed_columns(rows: &[u8], width: usize) -> Vec<Option<u64>> {
    let first = &rows[..width];
    let mut hashes = vec![0_u64; width];
    let mut differs = vec![0_u8; width];

    for row in rows.chunks_exact(width) {
        for ((hash, differs), (pixel, first)) in hashes
            .iter_mut()
            .zip(&mut differs)
            .zip(row.iter().zip(first))
        {
            *hash = (*hash << 5)
                .wrapping_add(*hash >> 7)
                .wrapping_add(*hash)
                .wrapping_add(u64::from(*pixel));
            *differs |= pixel ^ first;
        }
    }

    hashes
        .into_iter()
        .zip(differs)
        .map(|(hash, differs)| (differs != 0).then_some(hash))
        .collect()
}

fn most_voted(votes: Vec<u32>, most: usize) -> Vec<i16> {
    const ENOUGH: u32 = 8;

    let side = votes.len() / 2;
    let mut ranked: Vec<(u32, i32)> = votes
        .into_iter()
        .enumerate()
        .map(|(at, count)| (count, at as i32 - side as i32))
        .filter(|(count, by)| *count >= ENOUGH && *by != 0 && by.abs() <= FURTHEST)
        .collect();

    ranked.sort_unstable_by_key(|(count, _)| std::cmp::Reverse(*count));
    ranked.truncate(most);
    ranked.into_iter().map(|(_, by)| by as i16).collect()
}

#[cfg(test)]
mod tests {
    use super::{Around, Neighbour, Vector, shifts};
    use crate::{planes::Nv12, stand_in};

    #[test]
    fn a_skipped_block_holds_still_at_an_edge_and_else_goes_with_its_neighbours() {
        let down = Vector { x: 0, y: -3 };
        let mut around = Around {
            left: Neighbour::Moved(down),
            above: Neighbour::Moved(down),
            above_right: Neighbour::Alone,
            above_left: Neighbour::Outside,
        };

        assert_eq!(around.predicted(), down);
        assert_eq!(around.skipped(), down);

        around.above = Neighbour::Outside;

        assert_eq!(around.skipped(), Vector::STILL);
    }

    #[test]
    fn what_scrolled_is_found_however_far_it_went() {
        for (across, down) in [(0, 57), (0, -200), (40, 0)] {
            let [before, now] = [(0, 0), (across, down)]
                .map(|(across, down)| stand_in::page(320, 320, [across, down]));
            let changed = vec![true; 20 * 20];
            let seen = |picture: &stand_in::Picture| Nv12 {
                luma: &picture.luma.clone().leak()[..],
                chroma: &picture.chroma.clone().leak()[..],
            };

            let found = shifts(seen(&now), seen(&before), 320, &changed);

            assert!(
                found.contains(&Vector {
                    x: across as i16,
                    y: down as i16
                }),
                "{across} {down}: {found:?}"
            );
        }
    }
}

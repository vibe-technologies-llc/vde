use sha2::{Digest, Sha256};

use super::metainfo::BLOCK;

pub(crate) type Sum = [u8; 32];

pub(crate) const NO_BLOCK: Sum = [0; 32];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Levels {
    all: Vec<Vec<Sum>>,
    blanks: Vec<Sum>,
}

impl Levels {
    pub(crate) fn over(bottom: Vec<Sum>, blank: Sum, height: u32) -> Self {
        let mut all = vec![bottom];
        let mut blanks = vec![blank];

        for level in 0..height as usize {
            let blank = blanks[level];
            let above = all[level]
                .chunks(2)
                .map(|pair| joined(&pair[0], pair.get(1).unwrap_or(&blank)))
                .collect();

            all.push(above);
            blanks.push(joined(&blank, &blank));
        }

        Self { all, blanks }
    }

    pub(crate) fn at(&self, level: u32, place: u64) -> Sum {
        let level = level as usize;

        usize::try_from(place)
            .ok()
            .and_then(|place| self.all[level].get(place))
            .copied()
            .unwrap_or(self.blanks[level])
    }

    pub(crate) fn height(&self) -> u32 {
        self.all.len() as u32 - 1
    }

    pub(crate) fn top(&self) -> Sum {
        self.at(self.height(), 0)
    }

    pub(crate) fn bottom(&self) -> &[Sum] {
        &self.all[0]
    }
}

pub(crate) fn sum_of(block: &[u8]) -> Sum {
    Sha256::digest(block).into()
}

pub(crate) fn sums_of_blocks(bytes: &[u8]) -> Vec<Sum> {
    bytes.chunks(BLOCK as usize).map(sum_of).collect()
}

pub(crate) fn blank_at(level: u32) -> Sum {
    (0..level).fold(NO_BLOCK, |blank, _| joined(&blank, &blank))
}

pub(crate) const fn height_over(count: u64) -> u32 {
    count.next_power_of_two().trailing_zeros()
}

pub(crate) fn leads_to(root: &Sum, sums: &[Sum], place: u64, uncles: &[Sum]) -> bool {
    if !sums.len().is_power_of_two() {
        return false;
    }

    let height = height_over(sums.len() as u64);
    let top = Levels::over(sums.to_vec(), NO_BLOCK, height).top();

    let (reached, left) = uncles
        .iter()
        .fold((top, place >> height), |(sum, place), uncle| {
            let above = if place.is_multiple_of(2) {
                joined(&sum, uncle)
            } else {
                joined(uncle, &sum)
            };

            (above, place / 2)
        });

    left == 0 && reached == *root
}

fn joined(one: &Sum, other: &Sum) -> Sum {
    let mut both = Sha256::new();

    both.update(one);
    both.update(other);
    both.finalize().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain_root(mut sums: Vec<Sum>) -> Sum {
        sums.resize(sums.len().next_power_of_two(), NO_BLOCK);

        while sums.len() > 1 {
            sums = sums
                .chunks(2)
                .map(|pair| joined(&pair[0], &pair[1]))
                .collect();
        }

        sums[0]
    }

    #[test]
    fn a_tree_with_blanks_left_out_has_the_root_of_one_written_out_in_full() {
        for count in 1..20_u8 {
            let sums: Vec<Sum> = (1..=count).map(|number| sum_of(&[number])).collect();
            let levels = Levels::over(sums.clone(), NO_BLOCK, height_over(count.into()));

            assert_eq!(levels.top(), plain_root(sums), "{count}");
        }

        assert_eq!(blank_at(0), NO_BLOCK);
        assert_eq!(blank_at(3), plain_root(vec![NO_BLOCK; 8]));
    }

    #[test]
    fn sums_are_proven_by_their_uncles_and_by_no_others() {
        let sums: Vec<Sum> = (0..11).map(|number| sum_of(&[number])).collect();
        let levels = Levels::over(sums, NO_BLOCK, 4);
        let root = levels.top();

        let asked: Vec<Sum> = (8..12).map(|place| levels.at(0, place)).collect();
        let uncles = [levels.at(2, 3), levels.at(3, 0)];

        assert_eq!(asked[3], NO_BLOCK);
        assert!(leads_to(&root, &asked, 8, &uncles));
        assert!(!leads_to(&root, &asked, 4, &uncles));
        assert!(!leads_to(&root, &asked, 8, &uncles[..1]));
        assert!(!leads_to(&root, &asked[..3], 8, &uncles));
        assert!(!leads_to(&root, &asked, 24, &uncles));

        let mut wrong = asked;

        wrong[1][0] ^= 1;

        assert!(!leads_to(&root, &wrong, 8, &uncles));
    }
}

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

use parking_lot::Mutex;
use sha1::{Digest, Sha1};

use super::{
    bits::Bits,
    merkle::{Levels, NO_BLOCK, Sum, height_over, leads_to, sums_of_blocks},
    metainfo::{BLOCK, Metainfo, levels_of_layer},
    words::HashAsk,
};

pub(crate) const SUMS_AT_ONCE: u32 = 512;
const MOST_SUMS_ANSWERED: u32 = 8192;

pub(crate) type Chunk = (u32, u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Right,
    Wrong,
    Unproven,
    HalvesDiffer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lie;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Proof {
    pub(crate) right: Vec<u32>,
    pub(crate) a_root_was_not_reached: bool,
}

pub(crate) struct Sums {
    metainfo: Arc<Metainfo>,
    trees: Vec<Tree>,
    by_root: HashMap<Sum, u32>,
    of_files: Vec<Option<u32>>,
    known: Mutex<Known>,
}

struct Tree {
    root: Sum,
    size: u64,
    first_pieces: Vec<u32>,
}

#[derive(Default)]
struct Known {
    whole: HashMap<u32, Arc<Levels>>,
    parts: BTreeMap<Chunk, Vec<Sum>>,
    missing: BTreeSet<Chunk>,
    found: HashMap<u32, Sum>,
}

impl Sums {
    pub(crate) fn new(metainfo: Arc<Metainfo>) -> Self {
        let mut trees: Vec<Tree> = Vec::new();
        let mut by_root = HashMap::new();
        let mut of_files = Vec::with_capacity(metainfo.roots.len());
        let length = u64::from(metainfo.piece_length);

        for (place, root) in metainfo.roots.iter().enumerate() {
            let tree = root.map(|root| {
                let tree = *by_root.entry(root).or_insert_with(|| {
                    trees.push(Tree {
                        root,
                        size: metainfo.files[place].size,
                        first_pieces: Vec::new(),
                    });

                    trees.len() as u32 - 1
                });

                trees[tree as usize]
                    .first_pieces
                    .push((metainfo.starts[place] / length) as u32);
                tree
            });

            of_files.push(tree);
        }

        let mut known = Known::default();

        for (place, tree) in trees.iter().enumerate() {
            if tree.size <= length {
                continue;
            }

            let place = place as u32;

            match metainfo.layers.get(&tree.root) {
                Some(layer) => {
                    let levels =
                        levels_of_layer(layer.as_chunks().0.to_vec(), metainfo.level_of_pieces());

                    known.whole.insert(place, Arc::new(levels));
                }

                None => known.missing.extend(
                    (0..tree.pieces(length).div_ceil(SUMS_AT_ONCE)).map(|chunk| (place, chunk)),
                ),
            }
        }

        Self {
            metainfo,
            trees,
            by_root,
            of_files,
            known: Mutex::new(known),
        }
    }

    pub(crate) fn judge(&self, piece: u32, bytes: &[u8]) -> Verdict {
        let by_first = self.metainfo.has_first().then(|| {
            let padding = self.metainfo.piece_size_with_padding(piece) as usize - bytes.len();
            let mut sum = Sha1::new();

            sum.update(bytes);
            sum.update(vec![0; padding]);
            sum.finalize().as_slice() == self.metainfo.piece_hash(piece)
        });
        let by_second = self.tree_of(piece).and_then(|(place, in_tree)| {
            let found = self.sum_of_piece(&self.trees[place as usize], bytes);
            let mut known = self.known.lock();

            let expected = self.expected(&known, place, in_tree);

            if expected.is_none() && by_first != Some(false) {
                known.found.insert(piece, found);
            }

            expected.map(|expected| expected == found)
        });

        match (by_first, by_second) {
            (Some(first), Some(second)) if first != second => Verdict::HalvesDiffer,
            (Some(true), _) | (None, Some(true)) => Verdict::Right,
            (Some(false), _) | (None, Some(false)) => Verdict::Wrong,
            (None, None) => Verdict::Unproven,
        }
    }

    pub(crate) fn provable(&self) -> Option<Bits> {
        let known = self.known.lock();

        if self.metainfo.has_first() || known.missing.is_empty() {
            return None;
        }

        let mut provable = Bits::new(self.metainfo.piece_count());

        for piece in 0..self.metainfo.piece_count() {
            if let Some((place, in_tree)) = self.tree_of(piece)
                && self.expected(&known, place, in_tree).is_some()
            {
                provable.set(piece);
            }
        }

        Some(provable)
    }

    pub(crate) fn lacks_some(&self) -> bool {
        !self.known.lock().missing.is_empty()
    }

    pub(crate) fn lacking(&self, most: usize, is_fit: impl Fn(Chunk) -> bool) -> Vec<Chunk> {
        self.known
            .lock()
            .missing
            .iter()
            .copied()
            .filter(|chunk| is_fit(*chunk))
            .take(most)
            .collect()
    }

    pub(crate) fn pieces_of(&self, (place, chunk): Chunk) -> impl Iterator<Item = u32> {
        let tree = &self.trees[place as usize];
        let pieces = tree.pieces(self.metainfo.piece_length.into());
        let begin = chunk * SUMS_AT_ONCE;

        let end = (begin + SUMS_AT_ONCE).min(pieces);

        tree.first_pieces
            .iter()
            .flat_map(move |first| first + begin..first + end)
    }

    pub(crate) fn ask_for(&self, (place, chunk): Chunk) -> HashAsk {
        let tree = &self.trees[place as usize];
        let pieces = tree.pieces(self.metainfo.piece_length.into());
        let index = chunk * SUMS_AT_ONCE;

        HashAsk {
            root: tree.root,
            base: self.metainfo.level_of_pieces(),
            index,
            count: (pieces - index).next_power_of_two().clamp(2, SUMS_AT_ONCE),
            proofs: height_over(pieces.into()) - 1,
        }
    }

    pub(crate) fn learn(&self, chunk: Chunk, told: &[Sum]) -> Result<(), Lie> {
        let (place, _) = chunk;
        let ask = self.ask_for(chunk);
        let count = ask.count as usize;

        if told.len() != count + ask.uncles() as usize {
            return Err(Lie);
        }

        let (sums, uncles) = told.split_at(count);

        if !leads_to(&ask.root, sums, ask.index.into(), uncles) {
            return Err(Lie);
        }

        let tree = &self.trees[place as usize];
        let pieces = tree.pieces(self.metainfo.piece_length.into());
        let in_chunk = (pieces - ask.index).min(SUMS_AT_ONCE) as usize;
        let mut known = self.known.lock();

        if !known.missing.remove(&chunk) {
            return Ok(());
        }

        known.parts.insert(chunk, sums[..in_chunk].to_vec());

        if known
            .missing
            .range((place, 0)..=(place, u32::MAX))
            .next()
            .is_none()
        {
            let layer = (0..pieces.div_ceil(SUMS_AT_ONCE))
                .filter_map(|number| known.parts.remove(&(place, number)))
                .flatten()
                .collect();
            let levels = levels_of_layer(layer, self.metainfo.level_of_pieces());

            known.whole.insert(place, Arc::new(levels));
        }

        Ok(())
    }

    pub(crate) fn still_to_read(&self, have: &Bits) -> Vec<u32> {
        let length = self.metainfo.piece_length.into();
        let known = self.known.lock();
        let lacking: BTreeSet<u32> = known.missing.iter().map(|(place, _)| *place).collect();

        lacking
            .into_iter()
            .filter_map(|place| {
                let tree = &self.trees[place as usize];
                let pieces = tree.pieces(length);

                tree.first_pieces
                    .iter()
                    .map(|first| *first..first + pieces)
                    .find(|all| all.clone().all(|piece| have.has(piece)))
            })
            .flatten()
            .filter(|piece| !known.found.contains_key(piece))
            .collect()
    }

    pub(crate) fn fits_what_was_found(&self, piece: u32) -> Option<bool> {
        let (place, in_tree) = self.tree_of(piece)?;
        let mut known = self.known.lock();

        let expected = self.expected(&known, place, in_tree)?;

        known.found.remove(&piece).map(|found| found == expected)
    }

    pub(crate) fn prove_by_what_was_found(&self) -> Proof {
        let length = self.metainfo.piece_length.into();
        let mut known = self.known.lock();

        let lacking: BTreeSet<u32> = known.missing.iter().map(|(place, _)| *place).collect();
        let mut proof = Proof::default();

        for place in lacking {
            let tree = &self.trees[place as usize];
            let pieces = tree.pieces(length);

            let layers = tree.first_pieces.iter().filter_map(|first| {
                (0..pieces)
                    .map(|in_tree| {
                        self.expected(&known, place, in_tree)
                            .or_else(|| known.found.get(&(first + in_tree)).copied())
                    })
                    .collect::<Option<Vec<Sum>>>()
                    .map(|layer| levels_of_layer(layer, self.metainfo.level_of_pieces()))
            });
            let mut levels = None;

            for found in layers {
                if found.top() == tree.root {
                    levels = Some(found);
                } else {
                    proof.a_root_was_not_reached = true;
                }
            }

            if let Some(levels) = levels {
                known.missing.retain(|(lacking, _)| *lacking != place);
                known.parts.retain(|(part, _), _| *part != place);

                for (first, in_tree) in tree
                    .first_pieces
                    .iter()
                    .flat_map(|first| (0..pieces).map(move |in_tree| (first, in_tree)))
                {
                    let piece = first + in_tree;

                    if known.found.remove(&piece) == Some(levels.at(0, in_tree.into())) {
                        proof.right.push(piece);
                    }
                }

                known.whole.insert(place, Arc::new(levels));
            }
        }

        proof
    }

    pub(crate) fn metainfo_with_layers(&self) -> Option<Metainfo> {
        let known = self.known.lock();

        if !known.missing.is_empty() || known.whole.len() == self.metainfo.layers.len() {
            return None;
        }

        let layers = known
            .whole
            .iter()
            .map(|(place, levels)| {
                (
                    self.trees[*place as usize].root,
                    levels.bottom().as_flattened().to_vec(),
                )
            })
            .collect();

        Some(Metainfo {
            layers,
            ..Metainfo::clone(&self.metainfo)
        })
    }

    pub(crate) fn ask_for_blocks(&self, piece: u32) -> Option<HashAsk> {
        let (place, in_tree) = self.tree_of(piece)?;
        let tree = &self.trees[place as usize];
        let known = self.known.lock();

        self.expected(&known, place, in_tree)?;

        let is_split = tree.size > self.metainfo.piece_length.into();
        let height_of_piece = if is_split {
            self.metainfo.level_of_pieces()
        } else {
            height_over(tree.size.div_ceil(BLOCK.into()))
        };

        if height_of_piece == 0 {
            return None;
        }

        let count = 1_u32.checked_shl(height_of_piece)?;

        if count > MOST_SUMS_ANSWERED {
            return None;
        }

        let index = in_tree.checked_shl(height_of_piece)?;

        Some(HashAsk {
            root: tree.root,
            base: 0,
            index,
            count,
            proofs: 0,
        })
    }

    pub(crate) fn verify_blocks(&self, piece: u32, told: &[Sum]) -> Result<(), Lie> {
        let (place, in_tree) = self.tree_of(piece).ok_or(Lie)?;
        let tree = &self.trees[place as usize];

        let expected = self
            .expected(&self.known.lock(), place, in_tree)
            .ok_or(Lie)?;
        let is_split = tree.size > self.metainfo.piece_length.into();
        let height_of_piece = if is_split {
            self.metainfo.level_of_pieces()
        } else {
            height_over(tree.size.div_ceil(BLOCK.into()))
        };
        let count = 1_usize.checked_shl(height_of_piece).ok_or(Lie)?;

        if told.len() != count {
            return Err(Lie);
        }

        let top = Levels::over(told.to_vec(), NO_BLOCK, height_of_piece).top();

        if top == expected { Ok(()) } else { Err(Lie) }
    }

    pub(crate) fn answer(
        &self,
        ask: &HashAsk,
        has: impl Fn(u32) -> bool,
        sums_on_disk: impl Fn(u32) -> Option<Vec<Sum>>,
    ) -> Option<Vec<Sum>> {
        let place = *self.by_root.get(&ask.root)?;
        let tree = &self.trees[place as usize];
        let height = height_over(tree.size.div_ceil(BLOCK.into()));
        let above = height.checked_sub(ask.base)?;
        let fits = ask.count.is_power_of_two()
            && ask.count <= MOST_SUMS_ANSWERED
            && ask.index.is_multiple_of(ask.count)
            && u64::from(ask.index) + u64::from(ask.count) <= 1 << above
            && ask.proofs < above;

        if !fits {
            return None;
        }

        let index = u64::from(ask.index);
        let uncles = ask.count.trailing_zeros()..=ask.proofs;
        let is_split = tree.size > self.metainfo.piece_length.into();
        let layer = if is_split {
            Some(self.known.lock().whole.get(&place)?.clone())
        } else {
            None
        };

        if let Some(layer) = &layer
            && ask.base == self.metainfo.level_of_pieces()
        {
            return Some(
                (index..index + u64::from(ask.count))
                    .map(|at| layer.at(0, at))
                    .chain(uncles.map(|level| layer.at(level, (index >> level) ^ 1)))
                    .collect(),
            );
        }

        let height_of_piece = if is_split {
            self.metainfo.level_of_pieces()
        } else {
            height
        };
        let in_tree = index >> height_of_piece;

        if ask.base != 0
            || ask.count.trailing_zeros() > height_of_piece
            || in_tree >= tree.pieces(self.metainfo.piece_length.into()).into()
        {
            return None;
        }

        let piece = tree
            .first_pieces
            .iter()
            .map(|first| first + in_tree as u32)
            .find(|piece| has(*piece))?;
        let blocks = Levels::over(sums_on_disk(piece)?, NO_BLOCK, height_of_piece);
        let expected = layer
            .as_ref()
            .map_or(tree.root, |layer| layer.at(0, in_tree));
        let in_piece = index & ((1 << height_of_piece) - 1);

        (blocks.top() == expected).then(|| {
            (in_piece..in_piece + u64::from(ask.count))
                .map(|at| blocks.at(0, at))
                .chain(uncles.filter_map(|level| match &layer {
                    Some(layer) if level >= height_of_piece => {
                        let level = level - height_of_piece;

                        Some(layer.at(level, (in_tree >> level) ^ 1))
                    }

                    _ if level < height_of_piece => Some(blocks.at(level, (in_piece >> level) ^ 1)),

                    _ => None,
                }))
                .collect()
        })
    }

    fn tree_of(&self, piece: u32) -> Option<(u32, u32)> {
        let file = self.metainfo.file_at(self.metainfo.start_of(piece));
        let place = (*self.of_files.get(file)?)?;
        let first = self.metainfo.starts[file] / u64::from(self.metainfo.piece_length);

        Some((place, piece - first as u32))
    }

    fn sum_of_piece(&self, tree: &Tree, bytes: &[u8]) -> Sum {
        let height = if tree.size > self.metainfo.piece_length.into() {
            self.metainfo.level_of_pieces()
        } else {
            height_over(tree.size.div_ceil(BLOCK.into()))
        };

        Levels::over(sums_of_blocks(bytes), NO_BLOCK, height).top()
    }

    fn expected(&self, known: &Known, place: u32, in_tree: u32) -> Option<Sum> {
        let tree = &self.trees[place as usize];

        if tree.size <= self.metainfo.piece_length.into() {
            return Some(tree.root);
        }

        if let Some(levels) = known.whole.get(&place) {
            return Some(levels.at(0, in_tree.into()));
        }

        known
            .parts
            .get(&(place, in_tree / SUMS_AT_ONCE))
            .and_then(|sums| sums.get((in_tree % SUMS_AT_ONCE) as usize))
            .copied()
    }
}

impl Tree {
    const fn pieces(&self, length: u64) -> u32 {
        self.size.div_ceil(length) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torrent::metainfo::{Halves, Made, example_with_trees};

    fn content(length: usize) -> Vec<u8> {
        (0..length)
            .map(|place| (place / 7 + place / 16_384) as u8)
            .collect()
    }

    fn made(halves: Halves, sizes: &[usize], piece_length: u32) -> (Made, Arc<Metainfo>) {
        let files: Vec<(String, Vec<u8>)> = sizes
            .iter()
            .enumerate()
            .map(|(place, size)| (format!("{place}"), content(*size)))
            .collect();
        let files: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect();
        let made = example_with_trees(&files, piece_length, halves);
        let metainfo = Metainfo::read(&made.torrent).expect("a torrent");

        (made, Arc::new(metainfo))
    }

    fn without_layers(metainfo: &Metainfo) -> Arc<Metainfo> {
        Arc::new(Metainfo {
            layers: BTreeMap::new(),
            ..metainfo.clone()
        })
    }

    fn answer(sums: &Sums, made: &Made, ask: &HashAsk) -> Option<Vec<Sum>> {
        sums.answer(
            ask,
            |_| true,
            |piece| Some(sums_of_blocks(&made.pieces[piece as usize])),
        )
    }

    #[test]
    fn a_piece_is_right_only_by_every_sum_there_is() {
        for halves in [Halves::Second, Halves::Both] {
            let (made, metainfo) = made(halves, &[100_000, 5, 40_000], 32 * 1024);
            let sums = Sums::new(metainfo.clone());

            for (piece, bytes) in (0..).zip(&made.pieces) {
                let mut wrong = bytes.clone();

                wrong[0] ^= 1;

                assert_eq!(bytes.len(), metainfo.piece_size(piece) as usize);
                assert_eq!(sums.judge(piece, bytes), Verdict::Right);
                assert_eq!(sums.judge(piece, &wrong), Verdict::Wrong);
            }
        }
    }

    #[test]
    fn halves_that_disagree_about_a_piece_are_found_out() {
        let (made, metainfo) = made(Halves::Both, &[100_000], 32 * 1024);
        let mut spoiled = Metainfo::clone(&metainfo);

        spoiled.pieces[3] ^= 1;

        let sums = Sums::new(Arc::new(spoiled));

        assert_eq!(sums.judge(0, &made.pieces[0]), Verdict::HalvesDiffer);
        assert_eq!(sums.judge(1, &made.pieces[1]), Verdict::Right);
    }

    #[test]
    fn a_layer_is_learned_from_answers_and_then_told_to_others() {
        for pieces in [2, 3, 511, 512, 513, 1_300] {
            let (made, metainfo) = made(Halves::Second, &[pieces * 16 * 1024 - 9, 20], 16 * 1024);
            let knows = Sums::new(metainfo.clone());
            let learns = Sums::new(without_layers(&metainfo));
            let chunks = learns.lacking(usize::MAX, |_| true);

            assert_eq!(chunks.len(), pieces.div_ceil(512));
            assert_eq!(learns.judge(0, &made.pieces[0]), Verdict::Unproven);

            let provable = learns.provable().expect("some cannot be proven");

            assert_eq!(provable.ones(), 1);

            for chunk in chunks {
                let ask = learns.ask_for(chunk);
                let told = answer(&knows, &made, &ask).expect("an answer");

                assert_eq!(told.len() as u32, ask.count + ask.uncles());
                assert_eq!(learns.learn(chunk, &told), Ok(()));
            }

            assert_eq!(learns.judge(0, &made.pieces[0]), Verdict::Right);
            assert_eq!(learns.provable(), None);

            let learned = learns.metainfo_with_layers().expect("layers to keep");

            assert_eq!(learned, *metainfo);
        }
    }

    #[test]
    fn a_lie_about_sums_teaches_nothing() {
        let (made, metainfo) = made(Halves::Second, &[700 * 16 * 1024], 16 * 1024);
        let knows = Sums::new(metainfo.clone());
        let learns = Sums::new(without_layers(&metainfo));
        let ask = learns.ask_for((0, 1));

        let told = answer(&knows, &made, &ask).expect("an answer");

        for place in [0, 100, told.len() - 1] {
            let mut lie = told.clone();

            lie[place][5] ^= 1;

            assert_eq!(learns.learn((0, 1), &lie), Err(Lie));
        }

        assert_eq!(learns.learn((0, 1), &told[1..]), Err(Lie));
        assert_eq!(learns.learn((0, 0), &told), Err(Lie));
        assert_eq!(learns.provable().expect("nothing yet").ones(), 0);
        assert_eq!(learns.learn((0, 1), &told), Ok(()));
        assert_eq!(learns.provable().expect("a part").ones(), 700 - 512);
    }

    #[test]
    fn sums_of_blocks_are_told_with_a_proof_up_to_the_root() {
        for (size, piece_length) in [(300_000, 64 * 1024), (60_000, 64 * 1024)] {
            let (made, metainfo) = made(Halves::Second, &[size], piece_length);
            let sums = Sums::new(metainfo.clone());
            let root = metainfo.roots[0].expect("a root");
            let height = height_over((size as u64).div_ceil(BLOCK.into()));

            for index in (0..size as u32 / BLOCK).step_by(2) {
                let ask = HashAsk {
                    root,
                    base: 0,
                    index,
                    count: 2,
                    proofs: height - 1,
                };
                let told = answer(&sums, &made, &ask).expect("an answer");
                let (blocks, uncles) = told.split_at(2);

                assert!(leads_to(&root, blocks, index.into(), uncles), "{index}");
            }
        }
    }

    #[test]
    fn asks_beyond_a_tree_or_beyond_measure_are_not_answered() {
        let (made, metainfo) = made(Halves::Second, &[300_000, 9], 64 * 1024);
        let sums = Sums::new(metainfo.clone());
        let fine = HashAsk {
            root: metainfo.roots[0].expect("a root"),
            base: 2,
            index: 0,
            count: 2,
            proofs: 2,
        };

        assert!(answer(&sums, &made, &fine).is_some());

        for broken in [
            HashAsk {
                root: [3; 32],
                ..fine
            },
            HashAsk {
                root: metainfo.roots.last().copied().flatten().expect("a root"),
                base: 0,
                count: 1,
                proofs: 0,
                ..fine
            },
            HashAsk { base: 1, ..fine },
            HashAsk { base: 9, ..fine },
            HashAsk {
                base: u32::MAX,
                ..fine
            },
            HashAsk { index: 1, ..fine },
            HashAsk { index: 8, ..fine },
            HashAsk {
                index: u32::MAX - 1,
                ..fine
            },
            HashAsk { count: 0, ..fine },
            HashAsk { count: 3, ..fine },
            HashAsk {
                count: 1 << 31,
                ..fine
            },
            HashAsk { proofs: 3, ..fine },
            HashAsk {
                proofs: u32::MAX,
                ..fine
            },
            HashAsk {
                base: 0,
                count: 8,
                ..fine
            },
            HashAsk {
                base: 0,
                index: 24,
                ..fine
            },
        ] {
            assert_eq!(answer(&sums, &made, &broken), None, "{broken:?}");
        }

        assert_eq!(
            sums.answer(&HashAsk { base: 0, ..fine }, |_| false, |_| None),
            None
        );
    }

    #[test]
    fn a_whole_file_proves_its_own_layer() {
        let (made, metainfo) = made(Halves::Both, &[100_000, 100_000], 32 * 1024);
        let sums = Sums::new(without_layers(&metainfo));
        let mut have = Bits::new(metainfo.piece_count());

        for (piece, bytes) in (0..).zip(&made.pieces).take(3) {
            assert_eq!(sums.judge(piece, bytes), Verdict::Right);

            have.set(piece);
        }

        assert_eq!(sums.still_to_read(&have), []);

        have.set(3);

        assert_eq!(sums.still_to_read(&have), [3]);
        assert_eq!(sums.prove_by_what_was_found(), Proof::default());
        assert!(sums.lacks_some());

        sums.judge(3, &made.pieces[3]);

        assert_eq!(sums.prove_by_what_was_found().right, [0, 1, 2, 3]);
        assert!(!sums.lacks_some());
    }

    #[test]
    fn a_first_half_with_sums_of_other_bytes_does_not_reach_the_root() {
        let (_, metainfo) = made(Halves::Both, &[100_000], 32 * 1024);
        let (other, lying) = {
            let bytes = vec![9; 100_000];
            let other = example_with_trees(&[("0", &bytes)], 32 * 1024, Halves::Both);
            let described = Metainfo::read(&other.torrent).expect("a torrent");

            (
                other,
                Metainfo {
                    pieces: described.pieces,
                    layers: BTreeMap::new(),
                    ..Metainfo::clone(&metainfo)
                },
            )
        };
        let sums = Sums::new(Arc::new(lying));

        for (piece, bytes) in (0..).zip(&other.pieces) {
            assert_eq!(sums.judge(piece, bytes), Verdict::Right);
        }

        assert!(sums.prove_by_what_was_found().a_root_was_not_reached);
    }

    #[test]
    fn block_asks_and_verification_prove_each_block_against_the_piece() {
        let (made, metainfo) = made(Halves::Second, &[200_000], 64 * 1024);
        let sums = Sums::new(metainfo);
        let ask = sums.ask_for_blocks(0).expect("a block ask");

        let told = answer(&sums, &made, &ask).expect("an answer");

        assert_eq!(ask.base, 0);
        assert_eq!(ask.index, 0);
        assert_eq!(ask.count, 4);
        assert_eq!(ask.proofs, 0);
        assert_eq!(told.len(), 4);
        assert_eq!(sums.verify_blocks(0, &told), Ok(()));

        let mut wrong = told;

        wrong[2][0] ^= 1;

        assert_eq!(sums.verify_blocks(0, &wrong), Err(Lie));
    }
}

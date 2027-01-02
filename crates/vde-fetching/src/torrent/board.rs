use std::{collections::BTreeMap, net::SocketAddr, sync::Arc};

use super::{
    bits::Bits,
    metainfo::{BLOCK, Metainfo},
};
use crate::Priority;

const MOST_ASKED_TWICE: u8 = 3;

pub(crate) type Block = (u32, u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Giver {
    Peer(SocketAddr),
    WebSeed(usize),
}

pub(crate) struct Board {
    pub(crate) have: Bits,
    wanted: Vec<Priority>,
    seen: Vec<u32>,
    works: BTreeMap<u32, Work>,
    provable: Option<Bits>,
    metainfo: Arc<Metainfo>,
}

struct Work {
    blocks: Vec<BlockState>,
    givers: Vec<Option<Giver>>,
    from: Vec<Giver>,
    web: Web,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Web {
    Away,
    Began,
    Joined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BlockState {
    Free,
    Asked(u8),
    Got,
}

impl BlockState {
    fn ask_one_less(&mut self) {
        *self = match *self {
            Self::Asked(times) if times > 1 => Self::Asked(times - 1),
            Self::Asked(_) => Self::Free,
            other => other,
        };
    }
}

pub(crate) enum Put {
    Unwanted,
    Kept,
    PieceIsFull,
}

impl Board {
    pub(crate) fn new(metainfo: &Arc<Metainfo>, have: Bits, files: &[Priority]) -> Self {
        let mut board = Self {
            have,
            wanted: Vec::new(),
            seen: vec![0; metainfo.piece_count() as usize],
            works: BTreeMap::new(),
            provable: None,
            metainfo: metainfo.clone(),
        };

        board.choose(metainfo, files);
        board
    }

    pub(crate) fn choose(&mut self, metainfo: &Metainfo, files: &[Priority]) {
        let mut wanted = vec![Priority::Skip; metainfo.piece_count() as usize];

        for (place, file) in metainfo.files.iter().enumerate() {
            let at = metainfo.starts[place];
            let end = at + file.size;
            let priority = if file.is_padding {
                Priority::Skip
            } else {
                files.get(place).copied().unwrap_or_default()
            };

            if file.size > 0 {
                let first = at / u64::from(metainfo.piece_length);
                let last = (end - 1) / u64::from(metainfo.piece_length);

                for piece in &mut wanted[first as usize..=last as usize] {
                    *piece = (*piece).max(priority);
                }
            }
        }

        self.wanted = wanted;
    }

    pub(crate) fn block_length(&self, (piece, begin): Block) -> u32 {
        (self.metainfo.piece_size(piece) - begin).min(BLOCK)
    }

    pub(crate) fn sees(&mut self, bits: &Bits) {
        for (piece, seen) in self.seen.iter_mut().enumerate() {
            *seen += u32::from(bits.has(piece as u32));
        }
    }

    pub(crate) fn sees_one(&mut self, piece: u32) {
        if let Some(seen) = self.seen.get_mut(piece as usize) {
            *seen += 1;
        }
    }

    pub(crate) fn loses(&mut self, bits: &Bits) {
        for (piece, seen) in self.seen.iter_mut().enumerate() {
            *seen = seen.saturating_sub(u32::from(bits.has(piece as u32)));
        }
    }

    pub(crate) fn is_interesting(&self, bits: &Bits) -> bool {
        (0..self.wanted.len() as u32).any(|piece| self.wants(piece) && bits.has(piece))
    }

    pub(crate) fn wants(&self, piece: u32) -> bool {
        !self.have.has(piece)
            && self
                .wanted
                .get(piece as usize)
                .is_some_and(|priority| *priority != Priority::Skip)
    }

    pub(crate) fn asks_only_for(&mut self, provable: Option<Bits>) {
        self.provable = provable;
    }

    pub(crate) fn can_prove(&mut self, pieces: impl Iterator<Item = u32>) {
        if let Some(provable) = &mut self.provable {
            for piece in pieces {
                provable.set(piece);
            }
        }
    }

    fn can_begin(&self, piece: u32) -> bool {
        self.wants(piece)
            && !self.works.contains_key(&piece)
            && self
                .provable
                .as_ref()
                .is_none_or(|provable| provable.has(piece))
    }

    pub(crate) fn has_all_it_wants(&self) -> bool {
        (0..self.wanted.len() as u32).all(|piece| !self.wants(piece))
    }

    pub(crate) fn begun(&self) -> impl Iterator<Item = (u32, u64)> {
        self.works.iter().map(|(piece, work)| {
            let got = work
                .blocks
                .iter()
                .filter(|state| **state == BlockState::Got)
                .count() as u64
                * u64::from(BLOCK);

            (*piece, got.min(self.metainfo.piece_size(*piece).into()))
        })
    }

    pub(crate) fn pick(
        &mut self,
        has: &Bits,
        asked: &[Block],
        count: usize,
        chance: u32,
    ) -> Vec<Block> {
        const MOST_AGAIN: usize = 8;

        let mut picked = Vec::new();

        loop {
            self.pick_from_begun(has, &mut picked, count);

            if picked.len() >= count || !self.begin_another(has, chance) {
                break;
            }
        }

        if picked.is_empty() && asked.is_empty() {
            self.pick_again(has, &mut picked, count.min(MOST_AGAIN));
        }

        picked
    }

    pub(crate) fn give_back(&mut self, block: Block) {
        if let Some(state) = self.state(block) {
            state.ask_one_less();
        }
    }

    pub(crate) fn needs(&mut self, block: Block) -> bool {
        self.state(block)
            .is_some_and(|state| *state != BlockState::Got)
    }

    pub(crate) fn pick_piece(&mut self, chance: u32) -> Option<u32> {
        let count = self.wanted.len() as u32;

        if count == 0 {
            return None;
        }

        let unbegun = (0..count)
            .map(|place| (place + chance % count) % count)
            .filter(|piece| self.can_begin(*piece))
            .min_by_key(|piece| {
                (
                    std::cmp::Reverse(self.wanted[*piece as usize]),
                    self.seen[*piece as usize],
                )
            });

        if let Some(piece) = unbegun {
            let blocks = self.metainfo.piece_size(piece).div_ceil(BLOCK);

            self.works.insert(
                piece,
                Work {
                    blocks: vec![BlockState::Asked(1); blocks as usize],
                    givers: vec![None; blocks as usize],
                    from: Vec::new(),
                    web: Web::Began,
                },
            );

            return Some(piece);
        }

        let endgame = self
            .works
            .iter()
            .filter(|(piece, work)| {
                self.wants(**piece)
                    && work.web == Web::Away
                    && work.blocks.iter().any(|state| *state != BlockState::Got)
            })
            .map(|(piece, _)| *piece)
            .next()?;

        if let Some(work) = self.works.get_mut(&endgame) {
            work.web = Web::Joined;
        }

        Some(endgame)
    }

    pub(crate) fn release_web_piece(&mut self, piece: u32) {
        let Some(work) = self.works.get_mut(&piece) else {
            return;
        };

        if std::mem::replace(&mut work.web, Web::Away) == Web::Began {
            for state in &mut work.blocks {
                state.ask_one_less();
            }
        }

        if work.blocks.iter().all(|state| *state == BlockState::Free) {
            self.works.remove(&piece);
        }
    }

    pub(crate) fn put_piece(&mut self, piece: u32, from: Giver) -> bool {
        if !self.wants(piece) {
            return false;
        }

        let blocks = self.metainfo.piece_size(piece).div_ceil(BLOCK) as usize;
        let work = self.works.entry(piece).or_insert_with(|| Work {
            blocks: vec![BlockState::Got; blocks],
            givers: vec![Some(from); blocks],
            from: Vec::new(),
            web: Web::Away,
        });

        work.blocks.fill(BlockState::Got);
        work.givers.fill(Some(from));
        work.from.clear();
        work.from.push(from);
        work.web = Web::Away;

        true
    }

    pub(crate) fn put(&mut self, block: Block, from: Giver) -> Put {
        let Some(state) = self.state(block).filter(|state| **state != BlockState::Got) else {
            return Put::Unwanted;
        };

        *state = BlockState::Got;

        let Some(work) = self.works.get_mut(&block.0) else {
            return Put::Unwanted;
        };

        if let Some(giver) = work.givers.get_mut((block.1 / BLOCK) as usize) {
            *giver = Some(from);
        }

        if !work.from.contains(&from) {
            work.from.push(from);
        }

        if work.blocks.iter().all(|state| *state == BlockState::Got) {
            Put::PieceIsFull
        } else {
            Put::Kept
        }
    }

    pub(crate) fn retry_blocks(&mut self, piece: u32, wrong: &[usize]) -> Vec<Giver> {
        let Some(work) = self.works.get_mut(&piece) else {
            return Vec::new();
        };
        let mut blamed = Vec::new();

        for &place in wrong {
            if let Some(state) = work.blocks.get_mut(place) {
                *state = BlockState::Free;
            }

            if let Some(giver) = work.givers.get_mut(place).and_then(Option::take)
                && !blamed.contains(&giver)
            {
                blamed.push(giver);
            }
        }

        work.from.clear();

        for giver in work.givers.iter().flatten().copied() {
            if !work.from.contains(&giver) {
                work.from.push(giver);
            }
        }

        work.web = Web::Away;
        blamed
    }

    pub(crate) fn checked(&mut self, piece: u32, is_right: bool) -> Vec<Giver> {
        let from = self
            .works
            .remove(&piece)
            .map(|work| work.from)
            .unwrap_or_default();

        if is_right {
            self.have.set(piece);

            Vec::new()
        } else {
            from
        }
    }

    fn state(&mut self, (piece, begin): Block) -> Option<&mut BlockState> {
        if !begin.is_multiple_of(BLOCK) {
            return None;
        }

        self.works
            .get_mut(&piece)?
            .blocks
            .get_mut((begin / BLOCK) as usize)
    }

    fn pick_from_begun(&mut self, has: &Bits, picked: &mut Vec<Block>, count: usize) {
        for (piece, work) in self.works.iter_mut().filter(|(piece, _)| has.has(**piece)) {
            for (place, state) in work.blocks.iter_mut().enumerate() {
                if picked.len() >= count {
                    return;
                }

                if *state == BlockState::Free {
                    *state = BlockState::Asked(1);
                    picked.push((*piece, place as u32 * BLOCK));
                }
            }
        }
    }

    fn pick_again(&mut self, has: &Bits, picked: &mut Vec<Block>, count: usize) {
        for (piece, work) in self.works.iter_mut().filter(|(piece, _)| has.has(**piece)) {
            for (place, state) in work.blocks.iter_mut().enumerate() {
                if picked.len() >= count {
                    return;
                }

                if let BlockState::Asked(times) = *state
                    && times < MOST_ASKED_TWICE
                {
                    *state = BlockState::Asked(times + 1);
                    picked.push((*piece, place as u32 * BLOCK));
                }
            }
        }
    }

    fn begin_another(&mut self, has: &Bits, chance: u32) -> bool {
        let count = self.wanted.len() as u32;
        let next = (0..count)
            .map(|place| (place + chance % count) % count)
            .filter(|piece| has.has(*piece) && self.can_begin(*piece))
            .min_by_key(|piece| {
                (
                    std::cmp::Reverse(self.wanted[*piece as usize]),
                    self.seen[*piece as usize],
                )
            });
        let Some(piece) = next else {
            return false;
        };
        let blocks = self.metainfo.piece_size(piece).div_ceil(BLOCK);

        self.works.insert(
            piece,
            Work {
                blocks: vec![BlockState::Free; blocks as usize],
                givers: vec![None; blocks as usize],
                from: Vec::new(),
                web: Web::Away,
            },
        );

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torrent::metainfo::example;

    fn board(files: &[Priority]) -> (Board, Arc<Metainfo>) {
        let content = vec![7; 100_000];
        let (bytes, _) = example(&[(&["a"], &content), (&["b"], &content)], 32 * 1024);
        let metainfo = Arc::new(Metainfo::read(&bytes).expect("a torrent"));

        (
            Board::new(&metainfo, Bits::new(metainfo.piece_count()), files),
            metainfo,
        )
    }

    fn all_but(metainfo: &Metainfo, missing: Option<u32>) -> Bits {
        let mut bits = Bits::new(metainfo.piece_count());

        for piece in (0..metainfo.piece_count()).filter(|piece| Some(*piece) != missing) {
            bits.set(piece);
        }

        bits
    }

    fn peer(number: u16) -> Giver {
        Giver::Peer(SocketAddr::from(([127, 0, 0, 1], number)))
    }

    #[test]
    fn rare_pieces_are_begun_first_and_begun_ones_go_before_all_others() {
        let (mut board, metainfo) = board(&[]);
        let all = all_but(&metainfo, None);

        board.sees(&all);
        board.sees(&all_but(&metainfo, Some(4)));

        let picked = board.pick(&all, &[], 1, 0);

        assert_eq!(picked, [(4, 0)]);
        assert_eq!(board.pick(&all, &picked, 1, 3), [(4, BLOCK)]);
    }

    #[test]
    fn skipped_files_are_left_out_but_pieces_they_share_are_not() {
        let (board, _) = board(&[Priority::Skip, Priority::First]);

        assert!(!board.wants(0));
        assert!(board.wants(3));
        assert!(board.wants(6));
    }

    #[test]
    fn a_torrent_is_whole_once_every_block_came_from_somebody() {
        let (mut board, metainfo) = board(&[]);
        let has = all_but(&metainfo, None);

        while !board.has_all_it_wants() {
            for block in board.pick(&has, &[], 5, 1) {
                if matches!(board.put(block, peer(1)), Put::PieceIsFull) {
                    board.checked(block.0, true);
                }
            }
        }

        assert!(board.have.is_full());
    }

    #[test]
    fn the_last_blocks_are_asked_from_others_too_and_kept_once() {
        let (mut board, metainfo) = board(&[]);
        let has = all_but(&metainfo, None);

        let first = board.pick(&has, &[], 1000, 0);
        let second = board.pick(&has, &[], 1000, 0);

        assert_eq!(second.len(), 8);
        assert!(first.contains(&second[0]));
        assert!(!matches!(board.put(second[0], peer(1)), Put::Unwanted));
        assert!(matches!(board.put(second[0], peer(2)), Put::Unwanted));
    }

    #[test]
    fn a_broken_piece_is_asked_for_again_and_its_givers_are_named() {
        let (mut board, metainfo) = board(&[]);
        let has = all_but(&metainfo, None);

        for block in board.pick(&has, &[], 2, 0) {
            board.put(block, peer(9));
        }

        assert_eq!(board.checked(0, false), [peer(9)]);
        assert!(board.wants(0));
    }

    #[test]
    fn a_piece_a_web_seed_let_go_of_is_free_again_for_peers() {
        let (mut board, _) = board(&[]);
        let alone = board.pick_piece(0).expect("a piece");

        board.release_web_piece(alone);

        assert!(!board.works.contains_key(&alone));

        let shared = board.pick_piece(0).expect("a piece");

        *board.state((shared, 0)).expect("a block") = BlockState::Asked(2);
        board.release_web_piece(shared);

        assert_eq!(board.state((shared, 0)), Some(&mut BlockState::Asked(1)));
        assert_eq!(board.state((shared, BLOCK)), Some(&mut BlockState::Free));
    }

    #[test]
    fn a_piece_nobody_can_prove_yet_is_lacking_but_not_asked_for() {
        let (mut board, metainfo) = board(&[]);
        let has = all_but(&metainfo, None);

        board.asks_only_for(Some(Bits::new(metainfo.piece_count())));

        assert!(board.is_interesting(&has));
        assert!(!board.has_all_it_wants());
        assert_eq!(board.pick(&has, &[], 5, 0), []);
        assert_eq!(board.pick_piece(0), None);

        board.can_prove(2..3);

        assert_eq!(board.pick(&has, &[], 5, 0), [(2, 0), (2, BLOCK)]);
    }

    #[test]
    fn what_was_given_back_is_picked_again() {
        let (mut board, metainfo) = board(&[]);
        let has = all_but(&metainfo, None);

        let picked = board.pick(&has, &[], 3, 0);

        board.give_back(picked[1]);

        assert_eq!(board.pick(&has, &picked, 1, 0), [picked[1]]);
    }

    #[test]
    fn retrying_wrong_blocks_frees_only_them_and_blames_only_their_givers() {
        let content = vec![7; 64 * 1024];
        let (bytes, _) = example(&[(&["a"], &content)], 64 * 1024);
        let metainfo = Arc::new(Metainfo::read(&bytes).expect("a torrent"));
        let mut board = Board::new(&metainfo, Bits::new(metainfo.piece_count()), &[]);
        let has = all_but(&metainfo, None);

        let picked = board.pick(&has, &[], 4, 0);

        assert_eq!(picked.len(), 4);
        assert!(matches!(board.put(picked[0], peer(1)), Put::Kept));
        assert!(matches!(board.put(picked[1], peer(1)), Put::Kept));
        assert!(matches!(board.put(picked[2], peer(2)), Put::Kept));
        assert!(matches!(board.put(picked[3], peer(1)), Put::PieceIsFull));

        let blamed = board.retry_blocks(0, &[2]);

        assert_eq!(blamed, [peer(2)]);
        assert_eq!(board.pick(&has, &[], 4, 0), [picked[2]]);
        assert!(matches!(board.put(picked[2], peer(1)), Put::PieceIsFull));
        assert_eq!(board.checked(0, true), []);
        assert!(board.have.has(0));
    }
}

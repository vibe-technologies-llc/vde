pub const MOST_IN_A_PACK: usize = 16 << 20;
pub const LEAST_PACK: usize = 64 << 10;
pub const LEAST_OBJECT: usize = 1 << 10;

pub const FRAME_IS_FULL_AT: usize = 256 << 10;
pub const LARGE_PIECE: usize = 128 << 10;
pub const MOST_IN_A_PIECE: usize = 2 << 20;
pub const MOST_IN_A_FRAME: usize = FRAME_IS_FULL_AT + LARGE_PIECE;

pub const MOST_IN_AN_OBJECT: usize = 32 << 20;
pub const MOST_PIECES_IN_AN_INDEX: usize = 200_000;
pub const MOST_IN_A_LISTING: u64 = 512 << 20;
pub const MOST_LISTED_AT_ONCE: u64 = 1 << 30;
pub const DEEPEST: usize = 500;

pub const LONGEST_NAME: usize = 255;
pub const LONGEST_PATH: usize = 4096;
pub const MOST_ATTRIBUTES: usize = 4096;
pub const LONGEST_ATTRIBUTE: usize = 64 << 10;
pub const MOST_TAGS: usize = 64;

pub const MOST_KEY_SLOTS: usize = 64;

pub const fn rounded_up(length: usize, least: usize) -> usize {
    const STEPS_TO_TWICE_AS_MUCH: usize = 16;

    if length <= least {
        return least;
    }

    let step = (1 << length.ilog2()) / STEPS_TO_TWICE_AS_MUCH;

    length.next_multiple_of(step)
}

pub const fn is_a_size_of_a_pack(size: u64) -> bool {
    size >= LEAST_PACK as u64
        && size <= MOST_IN_A_PACK as u64
        && rounded_up(size as usize, LEAST_PACK) == size as usize
}

const _: () = assert!(rounded_up(MOST_IN_A_PACK, LEAST_PACK) == MOST_IN_A_PACK);
const _: () = assert!(MOST_IN_A_PIECE * 2 < MOST_IN_A_PACK);

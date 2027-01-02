use std::{ops::Range, rc::Rc, sync::Arc};

use vde_toolkit::{
    Drawn, Element,
    widgets::{Rect, Sketch, mixed},
};

use super::parts::{View, percent_of};
use crate::fetches::{Details, Download, Filling};

const TALL: f32 = 13.0;
const BETWEEN: f32 = 2.0;
const STEPS: u8 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Block {
    filled: u8,
    is_filled_now: bool,
    is_pointed: bool,
}

#[derive(Clone, Debug)]
struct Map {
    there: Arc<[Range<u64>]>,
    filling: Arc<[Filling]>,
    size: u64,
    pointed: Option<usize>,
}

impl Map {
    fn blocks(&self, count: usize) -> Vec<Block> {
        let mut blocks = vec![Block::default(); count];
        let mut held = vec![0_u64; count];
        let size = u128::from(self.size.max(1));
        let begins = |at: usize| (at as u128 * size / count as u128) as u64;

        let holds = |at: u64| {
            let block = ((u128::from(at) + 1) * count as u128 - 1) / size;

            (block as usize).min(count - 1)
        };

        for part in &*self.there {
            let end = part.end.min(self.size);
            let mut at = part.start;

            while at < end {
                let block = holds(at);
                let until = begins(block + 1).clamp(at + 1, end.max(at + 1));

                held[block] += until - at;
                at = until;
            }
        }

        for (at, block) in blocks.iter_mut().enumerate() {
            let holder = holds(begins(at));
            let whole = begins(holder + 1) - begins(holder);

            block.filled = if held[holder] >= whole {
                STEPS
            } else {
                (held[holder] * u64::from(STEPS) / whole) as u8
            };
        }

        for part in self.filling.iter().filter(|part| part.at < part.until) {
            let (first, last) = (holds(part.at), holds(part.until - 1));

            blocks[first].is_filled_now = true;

            if part.server.is_some() && part.server == self.pointed {
                for block in &mut blocks[first..=last] {
                    block.is_pointed = true;
                }
            }
        }

        blocks
    }
}

pub fn of(download: &Download, details: &Details, (rows, pointed): (usize, Option<usize>)) -> View {
    let map = Map {
        there: Arc::clone(&details.there),
        filling: Arc::clone(&details.filling),
        size: download.size.unwrap_or_default(),
        pointed,
    };
    let is_running = download.stand.is_running();
    let share = download.share().unwrap_or_default();

    Element::Drawn(Drawn {
        wide: None,
        tall: rows as f32 * (TALL + BETWEEN) - BETWEEN,
        draw: Rc::new(move |rect, on| draw(&map, rows, is_running, rect, on)),
    })
    .spoken(percent_of(share))
}

fn draw(map: &Map, rows: usize, is_running: bool, rect: Rect, on: &mut Sketch<'_>) {
    const WIDE: f32 = 13.0;
    const FEWEST: usize = 8;
    const ROUND: f32 = 3.0;
    const STRENGTH: f32 = 0.78;
    const POINTED: f32 = 0.3;

    let (between, tall) = (on.of(BETWEEN), on.of(TALL));
    let columns = ((rect.width + between) / (on.of(WIDE) + between)) as usize;
    let columns = columns.max(FEWEST);
    let radius = on.of(ROUND);

    let wear = *on.wear;
    let ink = if is_running { wear.accent } else { wear.faint };

    let full = mixed(wear.ground, ink, STRENGTH);
    let awaited = mixed(wear.raised, wear.accent, POINTED);

    let edge_of =
        |column: usize| (rect.x + column as f32 * (rect.width + between) / columns as f32).round();

    for (at, block) in map.blocks(columns * rows).into_iter().enumerate() {
        let (row, column) = (at / columns, at % columns);
        let left = edge_of(column);

        let place = Rect::new(
            left,
            (rect.y + row as f32 * (tall + between)).round(),
            edge_of(column + 1) - between - left,
            tall.round(),
        );

        let colour = match block {
            Block {
                is_filled_now: true,
                ..
            } if is_running => wear.text,
            Block { filled: STEPS, .. } => full,
            Block {
                is_pointed: true, ..
            } => awaited,
            Block { filled, .. } => mixed(wear.raised, full, f32::from(filled) / f32::from(STEPS)),
        };

        on.fill(place, colour, radius);
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, Map, STEPS};
    use crate::fetches::Filling;

    fn map(there: &[(u64, u64)], filling: &[(u64, u64, usize)], size: u64) -> Map {
        Map {
            there: there.iter().map(|(from, until)| *from..*until).collect(),
            filling: filling
                .iter()
                .map(|(at, until, server)| Filling {
                    at: *at,
                    until: *until,
                    server: Some(*server),
                })
                .collect(),
            size,
            pointed: None,
        }
    }

    fn filled(map: &Map, count: usize) -> Vec<u8> {
        map.blocks(count).iter().map(|block| block.filled).collect()
    }

    #[test]
    fn a_block_is_full_only_once_every_byte_of_it_is_there() {
        assert_eq!(filled(&map(&[(0, 100)], &[], 400), 4), [STEPS, 0, 0, 0]);
        assert_eq!(filled(&map(&[(0, 99)], &[], 400), 4), [3, 0, 0, 0]);
        assert_eq!(
            filled(&map(&[(50, 250), (399, 400)], &[], 400), 4),
            [2, STEPS, 2, 0]
        );
        assert_eq!(filled(&map(&[(0, 400)], &[], 400), 4), [STEPS; 4]);
    }

    #[test]
    fn sizes_that_do_not_divide_and_files_smaller_than_the_map_lose_nothing() {
        for size in [1, 3, 7, 391, 392, 393, 1_000_003] {
            let whole = map(&[(0, size)], &[], size);

            assert!(filled(&whole, 392).iter().all(|filled| *filled == STEPS));
            assert!(
                filled(&map(&[], &[], size), 392)
                    .iter()
                    .all(|filled| *filled == 0)
            );
        }

        let odd = map(&[(0, 333_334), (666_668, 1_000_003)], &[], 1_000_003);

        assert_eq!(filled(&odd, 3), [STEPS, 0, STEPS]);
    }

    #[test]
    fn the_block_each_connection_fills_is_known_and_all_that_waits_for_the_pointed_one() {
        let map = Map {
            pointed: Some(1),
            ..map(&[(0, 50), (200, 250)], &[(50, 200, 0), (250, 400, 1)], 400)
        };
        let blocks = map.blocks(8);

        assert_eq!(
            blocks
                .iter()
                .enumerate()
                .filter(|(_, block)| block.is_filled_now)
                .map(|(at, _)| at)
                .collect::<Vec<_>>(),
            [1, 5]
        );
        assert!(blocks[5..].iter().all(|block| block.is_pointed));
        assert!(!blocks[..5].iter().any(|block| block.is_pointed));
        assert_eq!(
            blocks[0],
            Block {
                filled: STEPS,
                ..Block::default()
            }
        );
    }
}

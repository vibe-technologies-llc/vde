use super::Effort;

const LEAST: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct Sequence {
    pub literals: u32,
    pub length: u32,
    pub offset: u32,
}

#[derive(Clone, Copy, Debug)]
struct Found {
    at: usize,
    length: usize,
    worth: i64,
}

pub struct Chains<'a> {
    pub recent: [u32; 3],
    frame: &'a [u8],
    effort: Effort,
    heads: Vec<u32>,
    links: Vec<u32>,
}

impl<'a> Chains<'a> {
    pub fn over(frame: &'a [u8], effort: Effort) -> Self {
        const SMALLEST: u32 = 10;

        let whole = frame.len().next_power_of_two().ilog2().max(SMALLEST);
        let heads = effort.heads.min(whole);
        let links = effort.links.min(whole);

        Self {
            recent: [1, 4, 8],
            frame,
            effort: Effort {
                heads,
                links,
                ..effort
            },
            heads: vec![0; 1 << heads],
            links: vec![0; if links == 0 { 0 } else { 1 << links }],
        }
    }

    pub const fn frame(&self) -> &'a [u8] {
        self.frame
    }

    pub fn sequences(&mut self, (begun, end): (usize, usize)) -> Vec<Sequence> {
        let mut all = Vec::new();
        let (mut said, mut at) = (begun, begun);

        while at < end {
            let found = self.found(at, said, end);

            self.notes(at);

            let Some(mut best) = found else {
                at += 1 + ((at - said) >> self.effort.hurries);
                continue;
            };

            for _ in 0..self.effort.looks_ahead {
                const A_LETTER_COSTS: i64 = 4;

                if best.length >= self.effort.enough || at + 1 >= end {
                    break;
                }

                let Some(better) = self
                    .found(at + 1, said, end)
                    .filter(|next| next.worth > best.worth + A_LETTER_COSTS)
                else {
                    break;
                };

                at += 1;
                self.notes(at);
                best = better;
            }

            let Found {
                at: mut before,
                mut length,
                ..
            } = best;
            let noted = at;

            while at > said && before > 0 && self.frame[at - 1] == self.frame[before - 1] {
                at -= 1;
                before -= 1;
                length += 1;
            }

            let literals = (at - said) as u32;

            all.push(Sequence {
                literals,
                length: length as u32,
                offset: self.named((at - before) as u32, literals),
            });

            let past = at + length;

            if self.links.is_empty() {
                self.notes(at + 2);
                self.notes(past.saturating_sub(2));
            } else {
                for inside in noted + 1..past {
                    self.notes(inside);
                }
            }

            at = past;
            said = past;
        }

        all
    }

    fn named(&mut self, offset: u32, literals: u32) -> u32 {
        const BEYOND_THE_RECENT: u32 = 3;

        let [first, second, third] = self.recent;

        let of_the_recent = if literals > 0 {
            [first, second, third]
        } else {
            [second, third, first.wrapping_sub(1)]
        };
        let name = of_the_recent.iter().position(|recent| *recent == offset);

        if literals > 0 && offset == first {
            return 1;
        }

        self.recent = if offset == second {
            [second, first, third]
        } else {
            [offset, first, second]
        };
        name.map_or(offset + BEYOND_THE_RECENT, |place| place as u32 + 1)
    }

    fn eight_at(&self, at: usize) -> u64 {
        self.frame
            .get(at..at + 8)
            .and_then(|eight| eight.try_into().ok())
            .map_or(0, u64::from_le_bytes)
    }

    fn head_of(&self, at: usize) -> usize {
        const MIXES: u64 = 0x9fb2_1c65_1e98_df25;
        const FIVE_BYTES: u32 = 24;

        ((self.eight_at(at) << FIVE_BYTES).wrapping_mul(MIXES) >> (64 - self.effort.heads)) as usize
    }

    fn notes(&mut self, at: usize) {
        if at + 8 > self.frame.len() {
            return;
        }

        let head = self.head_of(at);

        if !self.links.is_empty() {
            let mask = self.links.len() - 1;

            self.links[at & mask] = self.heads[head];
        }

        self.heads[head] = at as u32 + 1;
    }

    fn alike(&self, one: usize, other: usize, end: usize) -> usize {
        let mut length = 0;

        while other + length + 8 <= end {
            let differs = self.eight_at(one + length) ^ self.eight_at(other + length);

            if differs != 0 {
                return length + differs.trailing_zeros() as usize / 8;
            }

            length += 8;
        }

        while other + length < end && self.frame[one + length] == self.frame[other + length] {
            length += 1;
        }

        length
    }

    fn found(&self, at: usize, said: usize, end: usize) -> Option<Found> {
        const A_BYTE_SAVES: i64 = 5;
        const A_MATCH_COSTS: i64 = 9;
        const A_RECENT_ONE_COSTS: i64 = 8;

        if at + 8 > end {
            return None;
        }

        let mut best: Option<Found> = None;
        let recent = if at > said {
            &self.recent[..2]
        } else {
            &self.recent[1..]
        };

        for &offset in recent {
            let Some(before) = at.checked_sub(offset as usize) else {
                continue;
            };
            let length = self.alike(before, at, end);
            let worth = length as i64 * A_BYTE_SAVES - A_RECENT_ONE_COSTS;

            if length >= LEAST && best.is_none_or(|best| worth > best.worth) {
                best = Some(Found {
                    at: before,
                    length,
                    worth,
                });
            }
        }

        let mask = self.links.len().wrapping_sub(1);
        let mut next = self.heads[self.head_of(at)] as usize;

        for _ in 0..self.effort.tries {
            if best.is_some_and(|best| best.length >= self.effort.enough) {
                break;
            }

            let Some(before) = next.checked_sub(1).filter(|before| *before < at) else {
                break;
            };
            let longest = best.map_or(0, |best| best.length);

            if at + longest < end && self.frame[before + longest] == self.frame[at + longest] {
                let length = self.alike(before, at, end);
                let worth = length as i64 * A_BYTE_SAVES
                    - i64::from((at - before + 3).ilog2())
                    - A_MATCH_COSTS;

                if length >= LEAST && worth > 0 && best.is_none_or(|best| worth > best.worth) {
                    best = Some(Found {
                        at: before,
                        length,
                        worth,
                    });
                }
            }

            if self.links.is_empty() || at - before > mask {
                break;
            }

            let earlier = self.links[before & mask] as usize;

            if earlier >= next {
                break;
            }

            next = earlier;
        }

        best
    }
}

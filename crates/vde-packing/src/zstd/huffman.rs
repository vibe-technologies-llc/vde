use super::{bits::Bits, states::States};

const LONGEST: usize = 11;

#[derive(Clone, Copy, Debug, Default)]
struct Code {
    value: u32,
    length: u32,
}

#[derive(Clone, Copy)]
enum Coin {
    Of(u8),
    Both(usize, usize),
}

struct Purse {
    coins: Vec<(u64, Coin)>,
}

pub struct Huffman {
    codes: Vec<Code>,
    told: Vec<u8>,
}

impl Purse {
    fn lengths(counts: &[u32]) -> [u32; 256] {
        let mut purse = Self { coins: Vec::new() };
        let mut lengths = [0; 256];
        let mut all: Vec<(u32, u8)> = counts
            .iter()
            .zip(0..=u8::MAX)
            .filter(|(count, _)| **count > 0)
            .map(|(count, symbol)| (*count, symbol))
            .collect();

        all.sort_unstable();

        let singles: Vec<usize> = all
            .iter()
            .map(|(count, symbol)| purse.holds(u64::from(*count), Coin::Of(*symbol)))
            .collect();
        let mut row = singles.clone();

        for _ in 1..LONGEST {
            let pairs: Vec<usize> = row
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[one, other]| {
                    let worth = purse.coins[one].0 + purse.coins[other].0;

                    purse.holds(worth, Coin::Both(one, other))
                })
                .collect();

            row = purse.merged(&singles, &pairs);
        }

        for coin in row.into_iter().take(2 * singles.len() - 2) {
            purse.counts(coin, &mut lengths);
        }

        lengths
    }

    fn holds(&mut self, worth: u64, coin: Coin) -> usize {
        self.coins.push((worth, coin));
        self.coins.len() - 1
    }

    fn merged(&self, singles: &[usize], pairs: &[usize]) -> Vec<usize> {
        let mut row = Vec::with_capacity(singles.len() + pairs.len());
        let (mut singles, mut pairs) = (singles.iter().peekable(), pairs.iter().peekable());

        loop {
            let next = match (singles.peek(), pairs.peek()) {
                (Some(single), Some(pair)) if self.coins[**pair].0 < self.coins[**single].0 => {
                    pairs.next()
                }

                (Some(_), _) => singles.next(),
                _ => pairs.next(),
            };

            match next {
                Some(coin) => row.push(*coin),
                None => return row,
            }
        }
    }

    fn counts(&self, coin: usize, lengths: &mut [u32; 256]) {
        match self.coins[coin].1 {
            Coin::Of(symbol) => lengths[usize::from(symbol)] += 1,

            Coin::Both(one, other) => {
                self.counts(one, lengths);
                self.counts(other, lengths);
            }
        }
    }
}

impl Huffman {
    pub fn of(counts: &[u32; 256]) -> Option<Self> {
        let last = counts.iter().rposition(|count| *count > 0)?;

        if counts.iter().filter(|count| **count > 0).count() < 2 {
            return None;
        }

        let lengths = Purse::lengths(&counts[..=last]);
        let longest = lengths.iter().copied().max()?;

        let weights: Vec<u8> = lengths[..=last]
            .iter()
            .map(|&length| {
                if length == 0 {
                    0
                } else {
                    (longest + 1 - length) as u8
                }
            })
            .collect();

        let mut codes = vec![Code::default(); last + 1];
        let mut value = 0;

        for weight in 1..=longest as u8 {
            for (code, _) in codes
                .iter_mut()
                .zip(&weights)
                .filter(|(_, other)| **other == weight)
            {
                *code = Code {
                    value,
                    length: longest + 1 - u32::from(weight),
                };
                value += 1;
            }

            value >>= 1;
        }

        Some(Self {
            codes,
            told: told(&weights[..last])?,
        })
    }

    pub fn coded(&self, literals: &[u8], is_in_four: bool) -> Vec<u8> {
        let mut made = self.told.clone();

        if !is_in_four {
            made.extend(self.stream(literals));
            return made;
        }

        let streams: Vec<Vec<u8>> = literals
            .chunks(literals.len().div_ceil(4))
            .map(|part| self.stream(part))
            .collect();

        for stream in &streams[..3] {
            made.extend((stream.len() as u16).to_le_bytes());
        }

        made.extend(streams.iter().flatten());
        made
    }

    fn stream(&self, literals: &[u8]) -> Vec<u8> {
        let mut bits = Bits::default();

        for literal in literals.iter().rev() {
            let Code { value, length } = self.codes[usize::from(*literal)];

            bits.put(value, length);
        }

        bits.closed()
    }
}

fn told(weights: &[u8]) -> Option<Vec<u8>> {
    const MOST_ONE_BY_ONE: usize = 128;
    const BEFORE_ONE_BY_ONE: usize = 127;

    let one_by_one = (weights.len() <= MOST_ONE_BY_ONE).then(|| {
        let mut made = vec![(BEFORE_ONE_BY_ONE + weights.len()) as u8];

        made.extend(
            weights
                .chunks(2)
                .map(|two| two[0] << 4 | two.get(1).copied().unwrap_or_default()),
        );
        made
    });
    let squeezed = squeezed(weights);

    match (one_by_one, squeezed) {
        (Some(one), Some(other)) if one.len() <= other.len() => Some(one),
        (one, None) => one,
        (_, other) => other,
    }
}

fn squeezed(weights: &[u8]) -> Option<Vec<u8>> {
    const MOST_LOG: u32 = 6;
    const MOST: usize = 127;

    let mut counts = [0; LONGEST + 2];

    for weight in weights {
        counts[usize::from(*weight)] += 1;
    }

    if weights.len() < 4 {
        return None;
    }

    let states = States::of_counts(&counts, MOST_LOG)?;
    let mut bits = Bits::default();
    let mut turns = [0, 0];

    for (place, weight) in weights.iter().enumerate().rev() {
        let turn = &mut turns[place % 2];

        if place + 2 >= weights.len() {
            *turn = states.begins_with(*weight);
        } else {
            states.goes_on(turn, *weight, &mut bits);
        }
    }

    states.ends(turns[1], &mut bits);
    states.ends(turns[0], &mut bits);

    let mut made = states.told();

    made.extend(bits.closed());
    (made.len() <= MOST).then(|| {
        made.insert(0, made.len() as u8);
        made
    })
}

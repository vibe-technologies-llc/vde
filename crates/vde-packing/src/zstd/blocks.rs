use super::{
    bits::Bits,
    chains::{Chains, Sequence},
    huffman::Huffman,
    states::States,
};

const LITERAL_LENGTHS: Lengths = Lengths {
    least: 0,
    alone: 16,
    extra: &[
        1, 1, 1, 1, 2, 2, 3, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
    ],
};
const MATCH_LENGTHS: Lengths = Lengths {
    least: 3,
    alone: 32,
    extra: &[
        1, 1, 1, 1, 2, 2, 3, 3, 4, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
    ],
};
const USUAL_OF_LITERALS: Usual = Usual {
    log: 6,
    shares: &[
        4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 2, 1, 1, 1,
        1, 1, -1, -1, -1, -1,
    ],
    most_log: 9,
};
const USUAL_OF_MATCHES: Usual = Usual {
    log: 6,
    shares: &[
        1, 4, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
        1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1,
    ],
    most_log: 9,
};
const USUAL_OF_OFFSETS: Usual = Usual {
    log: 5,
    shares: &[
        1, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1,
    ],
    most_log: 8,
};

struct Lengths {
    least: u32,
    alone: u32,
    extra: &'static [u32],
}

struct Usual {
    log: u32,
    shares: &'static [i32],
    most_log: u32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Coded {
    code: u8,
    extra: u32,
    bits: u32,
}

enum Table {
    Usual(States),
    Alone(u8),
    Own(States),
}

#[derive(Clone, Copy)]
enum Sort {
    Raw,
    Alike,
    Compressed,
}

impl Lengths {
    fn coded(&self, length: u32) -> Coded {
        let beyond = length - self.least;

        if beyond < self.alone {
            return Coded {
                code: beyond as u8,
                ..Coded::default()
            };
        }

        let mut left = beyond - self.alone;

        for (code, &bits) in (self.alone as u8..).zip(self.extra) {
            if left < 1 << bits {
                return Coded {
                    code,
                    extra: left,
                    bits,
                };
            }

            left -= 1 << bits;
        }

        Coded::default()
    }
}

impl Table {
    fn of(codes: impl Iterator<Item = u8> + Clone, usual: &Usual) -> Self {
        let mut counts = [0; 64];

        for code in codes.clone() {
            counts[usize::from(code)] += 1;
        }

        let Some(last) = counts.iter().rposition(|count| *count > 0) else {
            return Self::Alone(0);
        };
        let counts = &counts[..=last];
        let given = States::of_shares(usual.shares, usual.log);

        let Some(own) = States::of_counts(counts, usual.most_log) else {
            return Self::Alone(last as u8);
        };
        let costs_of_its_own = own
            .costs(counts)
            .map(|costs| costs + own.told().len() as f32 * 8.0);

        match (given.costs(counts), costs_of_its_own) {
            (Some(given_costs), Some(own_costs)) if given_costs <= own_costs => Self::Usual(given),
            _ => Self::Own(own),
        }
    }

    const fn sort(&self) -> u8 {
        match self {
            Self::Usual(_) => 0,
            Self::Alone(_) => 1,
            Self::Own(_) => 2,
        }
    }

    fn told(&self) -> Vec<u8> {
        match self {
            Self::Usual(_) => Vec::new(),
            Self::Alone(code) => vec![*code],
            Self::Own(states) => states.told(),
        }
    }

    fn begins_with(&self, code: u8) -> u32 {
        match self {
            Self::Usual(states) | Self::Own(states) => states.begins_with(code),
            Self::Alone(_) => 0,
        }
    }

    fn goes_on(&self, state: &mut u32, code: u8, bits: &mut Bits) {
        if let Self::Usual(states) | Self::Own(states) = self {
            states.goes_on(state, code, bits);
        }
    }

    fn ends(&self, state: u32, bits: &mut Bits) {
        if let Self::Usual(states) | Self::Own(states) = self {
            states.ends(state, bits);
        }
    }
}

pub fn block_of(
    chains: &mut Chains<'_>,
    (begun, end): (usize, usize),
    is_last: bool,
    into: &mut Vec<u8>,
) {
    let plain = &chains.frame()[begun..end];

    if let [first, rest @ ..] = plain
        && !rest.is_empty()
        && rest.iter().all(|byte| byte == first)
    {
        heads(Sort::Alike, plain.len(), is_last, into);
        into.push(*first);
        return;
    }

    let recent = chains.recent;
    let sequences = chains.sequences((begun, end));
    let mut made = literals_of(plain, &sequences);

    made.extend(told(&sequences));

    if made.len() < plain.len() {
        heads(Sort::Compressed, made.len(), is_last, into);
        into.extend(made);
    } else {
        chains.recent = recent;
        heads(Sort::Raw, plain.len(), is_last, into);
        into.extend_from_slice(plain);
    }
}

fn heads(sort: Sort, length: usize, is_last: bool, into: &mut Vec<u8>) {
    let sort = match sort {
        Sort::Raw => 0,
        Sort::Alike => 1,
        Sort::Compressed => 2,
    };
    let head = u32::from(is_last) | sort << 1 | (length as u32) << 3;

    into.extend_from_slice(&head.to_le_bytes()[..3]);
}

fn literals_of(plain: &[u8], sequences: &[Sequence]) -> Vec<u8> {
    const IN_ONE: usize = 256;
    const COMPRESSED: u64 = 2;

    let mut literals = Vec::with_capacity(plain.len());
    let mut at = 0;

    for sequence in sequences {
        let end = at + sequence.literals as usize;

        literals.extend_from_slice(&plain[at..end]);
        at = end + sequence.length as usize;
    }

    literals.extend_from_slice(&plain[at..]);

    let mut counts = [0; 256];

    for literal in &literals {
        counts[usize::from(*literal)] += 1;
    }

    if let [first, rest @ ..] = literals.as_slice()
        && rest.len() > 2
        && counts[usize::from(*first)] as usize == literals.len()
    {
        return as_they_are(1, literals.len(), &[*first]);
    }

    let is_in_four = literals.len() >= IN_ONE;
    let coded = Huffman::of(&counts).map(|huffman| huffman.coded(&literals, is_in_four));

    let Some(coded) = coded.filter(|coded| coded.len() + 5 < literals.len()) else {
        return as_they_are(0, literals.len(), &literals);
    };
    let (sort, wide) = match literals.len() {
        ..IN_ONE => (0, 10),
        IN_ONE..0x400 => (1, 10),
        0x400..0x4000 => (2, 14),
        _ => (3, 18),
    };

    let head =
        COMPRESSED | sort << 2 | (literals.len() as u64) << 4 | (coded.len() as u64) << (4 + wide);

    let mut made = head.to_le_bytes()[..(4 + 2 * wide) / 8].to_vec();

    made.extend(coded);
    made
}

fn as_they_are(sort: u32, length: usize, bytes: &[u8]) -> Vec<u8> {
    let count = length as u32;

    let (head, wide) = match count {
        ..0x20 => (sort | count << 3, 1),
        0x20..0x1000 => (sort | 1 << 2 | count << 4, 2),
        _ => (sort | 3 << 2 | count << 4, 3),
    };

    let mut made = head.to_le_bytes()[..wide].to_vec();

    made.extend_from_slice(bytes);
    made
}

fn told(sequences: &[Sequence]) -> Vec<u8> {
    const IN_TWO: usize = 0x80;
    const IN_THREE: usize = 0x7f00;

    let count = sequences.len();

    let mut made = match count {
        ..IN_TWO => vec![count as u8],
        IN_TWO..IN_THREE => vec![(count >> 8) as u8 | 0x80, count as u8],

        _ => {
            let [low, high] = ((count - IN_THREE) as u16).to_le_bytes();

            vec![0xff, low, high]
        }
    };
    let coded: Vec<[Coded; 3]> = sequences
        .iter()
        .map(|sequence| {
            let log = sequence.offset.ilog2();

            [
                LITERAL_LENGTHS.coded(sequence.literals),
                Coded {
                    code: log as u8,
                    extra: sequence.offset - (1 << log),
                    bits: log,
                },
                MATCH_LENGTHS.coded(sequence.length),
            ]
        })
        .collect();

    let Some((last, before)) = coded.split_last() else {
        return made;
    };
    let codes = |which: usize| coded.iter().map(move |all| all[which].code);
    let literals = Table::of(codes(0), &USUAL_OF_LITERALS);
    let offsets = Table::of(codes(1), &USUAL_OF_OFFSETS);
    let matches = Table::of(codes(2), &USUAL_OF_MATCHES);

    made.push(literals.sort() << 6 | offsets.sort() << 4 | matches.sort() << 2);

    for table in [&literals, &offsets, &matches] {
        made.extend(table.told());
    }

    let mut bits = Bits::default();
    let mut of_literals = literals.begins_with(last[0].code);
    let mut of_offsets = offsets.begins_with(last[1].code);
    let mut of_matches = matches.begins_with(last[2].code);

    extras(last, &mut bits);

    for one in before.iter().rev() {
        offsets.goes_on(&mut of_offsets, one[1].code, &mut bits);
        matches.goes_on(&mut of_matches, one[2].code, &mut bits);
        literals.goes_on(&mut of_literals, one[0].code, &mut bits);
        extras(one, &mut bits);
    }

    matches.ends(of_matches, &mut bits);
    offsets.ends(of_offsets, &mut bits);
    literals.ends(of_literals, &mut bits);

    made.extend(bits.closed());
    made
}

fn extras([literals, offset, length]: &[Coded; 3], bits: &mut Bits) {
    for coded in [literals, length, offset] {
        bits.put(coded.extra, coded.bits);
    }
}

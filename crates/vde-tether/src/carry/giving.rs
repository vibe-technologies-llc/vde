use blake3::Hasher;

use super::{
    Fault, Item, ItemKind, Reached, Reading, Source,
    frames::{CarryFrame, PIECE},
};
use crate::{sealed::MOST_IN_A_RECORD, words::StopReason};

pub const MOST_OF_A_PIECE: usize = MOST_IN_A_RECORD - 1;

const BETWEEN_MARKS: u64 = 16 << 20;
const MOST_MARKS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Given {
    Frame,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeardGiving {
    Nothing,
    Kept { bytes: u64 },
    AllKept,
    Stopped(StopReason),
}

pub struct Giving {
    items: Vec<Item>,
    source: Box<dyn Source>,
    bytes: u64,
    kept: u64,
    at: At,
    marks: Marks,
}

enum At {
    Waits,
    Before { index: u32, offset: u64 },
    Within(Box<Within>),
    AllSent,
}

struct Within {
    index: u32,
    size: u64,
    offset: u64,
    reading: Box<dyn Reading>,
    hasher: Hasher,
}

struct Marks {
    index: u32,
    between: u64,
    all: Vec<(u64, Hasher)>,
}

impl Giving {
    pub fn new(items: Vec<Item>, source: Box<dyn Source>) -> Self {
        Self {
            bytes: items.iter().map(Item::size).sum(),
            items,
            source,
            kept: 0,
            at: At::Waits,
            marks: Marks::of(0),
        }
    }

    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    #[cfg(test)]
    pub const fn kept(&self) -> u64 {
        self.kept
    }

    pub fn line_is_gone(&mut self) {
        self.at = At::Waits;
    }

    pub fn heard(&mut self, frame: &[u8]) -> Result<HeardGiving, Fault> {
        match CarryFrame::read(frame)? {
            CarryFrame::From(Reached {
                index,
                offset,
                bytes,
            }) => {
                let size = self.items.get(index as usize).map(Item::size);

                if index as usize > self.items.len()
                    || offset > size.unwrap_or_default()
                    || bytes > self.bytes
                {
                    return Err(Fault::NotAsOffered { index });
                }

                self.at = At::Before { index, offset };
                self.kept = bytes;
                Ok(HeardGiving::Kept { bytes })
            }

            CarryFrame::Kept(Reached { bytes, .. }) => {
                self.kept = bytes.min(self.bytes);
                Ok(HeardGiving::Kept { bytes: self.kept })
            }

            CarryFrame::AllKept => {
                self.kept = self.bytes;
                Ok(HeardGiving::AllKept)
            }

            CarryFrame::Stop(why) => Ok(HeardGiving::Stopped(why)),
            _ => Ok(HeardGiving::Nothing),
        }
    }

    pub fn next(&mut self, frame: &mut Vec<u8>) -> Result<Given, Fault> {
        match std::mem::replace(&mut self.at, At::Waits) {
            At::Waits => Ok(Given::Nothing),

            At::AllSent => {
                self.at = At::AllSent;
                Ok(Given::Nothing)
            }

            At::Before { index, offset } => {
                self.begin(index, offset, frame)?;
                Ok(Given::Frame)
            }

            At::Within(within) => {
                self.go_on(within, frame)?;
                Ok(Given::Frame)
            }
        }
    }

    fn begin(&mut self, index: u32, offset: u64, frame: &mut Vec<u8>) -> Result<(), Fault> {
        frame.clear();

        let Some(item) = self.items.get(index as usize) else {
            self.at = At::AllSent;
            frame.extend(CarryFrame::AllSent.written());
            return Ok(());
        };

        frame.extend(
            CarryFrame::Begins {
                index,
                item: item.clone(),
                from: offset,
            }
            .written(),
        );

        let ItemKind::File { size } = item.kind else {
            self.at = At::Before {
                index: index + 1,
                offset: 0,
            };
            return Ok(());
        };

        let mut reading = self
            .source
            .open(index, item)
            .map_err(|source| could_not_be_read(index, source))?;

        if self.marks.index != index {
            self.marks = Marks::of(index);
        }

        let hasher = self.marks.hashed(index, offset, &mut *reading)?;

        self.at = At::Within(Box::new(Within {
            index,
            size,
            offset,
            reading,
            hasher,
        }));
        Ok(())
    }

    fn go_on(&mut self, mut within: Box<Within>, frame: &mut Vec<u8>) -> Result<(), Fault> {
        let Within {
            index,
            size,
            offset,
            ..
        } = *within;

        let left = size - offset;

        if left == 0 {
            frame.clear();
            frame.extend(CarryFrame::Ends(*within.hasher.finalize().as_bytes()).written());
            self.at = At::Before {
                index: index + 1,
                offset: 0,
            };
            return Ok(());
        }

        let wanted =
            usize::try_from(left).map_or(MOST_OF_A_PIECE, |left| left.min(MOST_OF_A_PIECE));

        frame.resize(1 + wanted, 0);
        frame[0] = PIECE;

        let length = within
            .reading
            .read_at(offset, &mut frame[1..])
            .map_err(|source| could_not_be_read(index, source))?;

        if length == 0 {
            return Err(Fault::Changed { index });
        }

        frame.truncate(1 + length);
        within.hasher.update(&frame[1..]);
        within.offset += length as u64;
        self.marks.pass(within.offset, &within.hasher);
        self.at = At::Within(within);
        Ok(())
    }
}

impl Marks {
    const fn of(index: u32) -> Self {
        Self {
            index,
            between: BETWEEN_MARKS,
            all: Vec::new(),
        }
    }

    fn pass(&mut self, offset: u64, hasher: &Hasher) {
        let last = self.all.last().map_or(0, |(at, _)| *at);

        if offset < last + self.between {
            return;
        }

        self.all.push((offset, hasher.clone()));

        if self.all.len() > MOST_MARKS {
            let mut number = 0;

            self.between *= 2;
            self.all.retain(|_| {
                number += 1;
                number % 2 == 0
            });
        }
    }

    fn hashed(&self, index: u32, offset: u64, reading: &mut dyn Reading) -> Result<Hasher, Fault> {
        let (at, hasher) = self
            .all
            .iter()
            .rev()
            .find(|(at, _)| *at <= offset)
            .map_or_else(|| (0, Hasher::new()), |(at, hasher)| (*at, hasher.clone()));

        super::taking::hashed_on(hasher, at, offset, reading)
            .map_err(|source| could_not_be_read(index, source))
    }
}

fn could_not_be_read(index: u32, source: std::io::Error) -> Fault {
    match source.kind() {
        std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof => {
            Fault::Changed { index }
        }

        _ => Fault::CannotBeRead { index, source },
    }
}

mod bits;
mod blocks;
mod chains;
mod checksum;
mod huffman;
mod states;

use std::{
    collections::VecDeque,
    io::{self, Write},
    num::NonZero,
    thread::{self, JoinHandle},
};

use self::{blocks::block_of, chains::Chains, checksum::checksum};

const BLOCK: usize = 128 << 10;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Effort {
    pub frame: usize,
    pub heads: u32,
    pub links: u32,
    pub tries: usize,
    pub looks_ahead: usize,
    pub enough: usize,
    pub hurries: u32,
}

pub(crate) struct ZstdWriter<W> {
    into: W,
    effort: Effort,
    frame: Vec<u8>,
    at_work: VecDeque<JoinHandle<Vec<u8>>>,
    hands: usize,
    has_written: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("a part of the archive could not be compressed")]
struct NotCompressed;

impl Effort {
    pub(crate) const FAST: Self = Self {
        frame: 4 << 20,
        heads: 16,
        links: 0,
        tries: 1,
        looks_ahead: 0,
        enough: 32,
        hurries: 6,
    };
    pub(crate) const NORMAL: Self = Self {
        frame: 8 << 20,
        heads: 18,
        links: 20,
        tries: 12,
        looks_ahead: 1,
        enough: 64,
        hurries: 8,
    };
    pub(crate) const SMALL: Self = Self {
        frame: 16 << 20,
        heads: 20,
        links: 24,
        tries: 48,
        looks_ahead: 2,
        enough: 128,
        hurries: 10,
    };
}

impl<W: Write> ZstdWriter<W> {
    pub(crate) fn new(into: W, effort: Effort) -> Self {
        const MOST_HANDS: usize = 8;

        Self {
            into,
            effort,
            frame: Vec::new(),
            at_work: VecDeque::new(),
            hands: thread::available_parallelism()
                .map_or(1, NonZero::get)
                .min(MOST_HANDS),
            has_written: false,
        }
    }

    pub(crate) fn finish(mut self) -> io::Result<W> {
        if !self.frame.is_empty() || !self.has_written {
            self.sends_off()?;
        }

        while !self.at_work.is_empty() {
            self.takes_the_first()?;
        }

        Ok(self.into)
    }

    fn sends_off(&mut self) -> io::Result<()> {
        if self.at_work.len() >= self.hands {
            self.takes_the_first()?;
        }

        let (frame, effort) = (std::mem::take(&mut self.frame), self.effort);

        self.has_written = true;
        self.at_work
            .push_back(thread::Builder::new().spawn(move || compressed(&frame, effort))?);
        Ok(())
    }

    fn takes_the_first(&mut self) -> io::Result<()> {
        let Some(first) = self.at_work.pop_front() else {
            return Ok(());
        };
        let frame = first.join().map_err(|_| io::Error::other(NotCompressed))?;

        self.into.write_all(&frame)
    }
}

impl<W: Write> Write for ZstdWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let taken = bytes.len().min(self.effort.frame - self.frame.len());

        self.frame.extend_from_slice(&bytes[..taken]);

        if self.frame.len() == self.effort.frame {
            self.sends_off()?;
        }

        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn compressed(frame: &[u8], effort: Effort) -> Vec<u8> {
    const MAGIC: [u8; 4] = 0xfd2f_b528_u32.to_le_bytes();
    const IN_ONE_PIECE_OF_A_TOLD_SIZE_AND_SUMMED: u8 = 0b1010_0100;

    let mut into = Vec::with_capacity(frame.len() / 2);
    let mut chains = Chains::over(frame, effort);
    let mut begun = 0;

    into.extend(MAGIC);
    into.push(IN_ONE_PIECE_OF_A_TOLD_SIZE_AND_SUMMED);
    into.extend((frame.len() as u32).to_le_bytes());

    loop {
        let end = (begun + BLOCK).min(frame.len());

        block_of(&mut chains, (begun, end), end == frame.len(), &mut into);
        begun = end;

        if begun == frame.len() {
            break;
        }
    }

    into.extend(checksum(frame).to_le_bytes());
    into
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use ruzstd::decoding::StreamingDecoder;

    use super::{BLOCK, Effort, ZstdWriter, compressed};

    const ALL: [Effort; 3] = [Effort::FAST, Effort::NORMAL, Effort::SMALL];

    struct Dice(u64);

    impl Dice {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, most: u64) -> usize {
            (self.next() >> 16) as usize % most as usize
        }

        fn mixed(&mut self, length: usize) -> Vec<u8> {
            let mut made = Vec::new();

            while made.len() < length {
                match self.below(4) {
                    0 => {
                        let byte = self.next() as u8;
                        let times = self.below(3000);

                        made.extend(std::iter::repeat_n(byte, times));
                    }

                    1 => {
                        let kinds = 1 + self.below(200);
                        let times = self.below(3000);

                        made.extend((0..times).map(|_| self.below(kinds as u64) as u8));
                    }

                    2 if !made.is_empty() => {
                        let from = self.below(made.len() as u64);
                        let to = (from + self.below(5000)).min(made.len());

                        made.extend_from_within(from..to);
                    }

                    _ => {
                        let times = self.below(200);

                        made.extend((0..times).map(|_| (self.next() >> 30) as u8));
                    }
                }
            }

            made.truncate(length);
            made
        }
    }

    fn back(mut frame: &[u8]) -> Vec<u8> {
        let mut held = Vec::new();

        StreamingDecoder::new(&mut frame)
            .unwrap()
            .read_to_end(&mut held)
            .unwrap();
        held
    }

    #[test]
    fn whatever_is_compressed_comes_back_as_it_was() {
        let mut dice = Dice(0x5eed);

        for round in 0..60 {
            let length = match round % 4 {
                0 => dice.below(64),
                1 => dice.below(BLOCK as u64),
                2 => BLOCK + dice.below(40),
                _ => dice.below(5 * BLOCK as u64),
            };
            let bytes = dice.mixed(length);

            for effort in ALL {
                assert_eq!(
                    back(&compressed(&bytes, effort)),
                    bytes,
                    "{round} {effort:?}"
                );
            }
        }
    }

    #[test]
    fn one_byte_over_and_over_and_noise_come_back_as_they_were() {
        let mut dice = Dice(11);

        let noise: Vec<u8> = (0..3 * BLOCK).map(|_| (dice.next() >> 30) as u8).collect();

        for bytes in [vec![], vec![7], vec![0; 3 * BLOCK + 5], noise] {
            for effort in ALL {
                assert_eq!(back(&compressed(&bytes, effort)), bytes);
            }
        }
    }

    #[test]
    fn frames_follow_one_another_in_the_order_they_were_written() {
        let effort = Effort {
            frame: 1000,
            ..Effort::FAST
        };
        let bytes = Dice(3).mixed(10_500);
        let mut writer = ZstdWriter::new(Vec::new(), effort);

        writer.write_all(&bytes).unwrap();

        let made = writer.finish().unwrap();
        let mut left = made.as_slice();
        let mut held = Vec::new();

        while !left.is_empty() {
            StreamingDecoder::new(&mut left)
                .unwrap()
                .read_to_end(&mut held)
                .unwrap();
        }

        assert_eq!(held, bytes);
    }
}

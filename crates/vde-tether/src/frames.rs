use std::time::Duration;

use crate::{
    Garbled,
    coding::{Message, Reader, Writer, picked, said},
    pulse::Pace,
};

const GREETING: u8 = 0;
const WORD: u8 = 1;
const LONG_BEGINS: u8 = 2;
const LONG_GOES_ON: u8 = 3;
const LONG_ENDS: u8 = 4;
const PASSING: u8 = 5;
const TAKEN: u8 = 6;
const BEAT: u8 = 7;
const BEAT_BACK: u8 = 8;
const PACE: u8 = 9;
const GOODBYE: u8 = 10;

picked! {
    pub enum Goodbye {
        1 Rests,
        2 Stops,
        3 Forgets,
        4 Replaced,
    } else Unknown
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Greeting {
        1 conversation: u64,
        2 yours: Option<u64>,
        3 taken: u64,
    }
}

said! {
    struct SaidPace {
        1 every_ms: u32,
        2 patience_ms: u32,
    }
}

said! {
    struct SaidGoodbye {
        1 why: Goodbye,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame<'a> {
    Greeting(Greeting),
    Word(&'a [u8]),
    LongBegins(&'a [u8]),
    LongGoesOn(&'a [u8]),
    LongEnds(&'a [u8]),
    Passing(&'a [u8]),
    Taken(u64),
    Beat(u64),
    BeatBack(u64),
    Pace(Pace),
    Goodbye(Goodbye),
    Unknown(u8),
}

impl<'a> Frame<'a> {
    pub fn written(&self) -> Vec<u8> {
        let (kind, rest) = match self {
            Self::Greeting(greeting) => (GREETING, greeting.written()),
            Self::Word(bytes) => (WORD, bytes.to_vec()),
            Self::LongBegins(bytes) => (LONG_BEGINS, bytes.to_vec()),
            Self::LongGoesOn(bytes) => (LONG_GOES_ON, bytes.to_vec()),
            Self::LongEnds(bytes) => (LONG_ENDS, bytes.to_vec()),
            Self::Passing(bytes) => (PASSING, bytes.to_vec()),
            Self::Taken(count) => (TAKEN, counted(*count)),
            Self::Beat(beat) => (BEAT, counted(*beat)),
            Self::BeatBack(beat) => (BEAT_BACK, counted(*beat)),

            Self::Pace(pace) => (
                PACE,
                SaidPace {
                    every_ms: milliseconds(pace.every),
                    patience_ms: milliseconds(pace.patience),
                }
                .written(),
            ),

            Self::Goodbye(why) => (GOODBYE, SaidGoodbye { why: *why }.written()),
            Self::Unknown(kind) => (*kind, Vec::new()),
        };

        let mut whole = Vec::with_capacity(1 + rest.len());

        whole.push(kind);
        whole.extend_from_slice(&rest);
        whole
    }

    pub fn read(bytes: &'a [u8]) -> Result<Self, Garbled> {
        let (&kind, rest) = bytes.split_first().ok_or(Garbled::CutOff)?;
        let mut reader = Reader::new(rest);

        Ok(match kind {
            GREETING => Self::Greeting(Greeting::read_from(reader)?),
            WORD => Self::Word(rest),
            LONG_BEGINS => Self::LongBegins(rest),
            LONG_GOES_ON => Self::LongGoesOn(rest),
            LONG_ENDS => Self::LongEnds(rest),
            PASSING => Self::Passing(rest),
            TAKEN => Self::Taken(reader.plain()?),
            BEAT => Self::Beat(reader.plain()?),
            BEAT_BACK => Self::BeatBack(reader.plain()?),

            PACE => {
                let SaidPace {
                    every_ms,
                    patience_ms,
                } = SaidPace::read_from(reader)?;

                Self::Pace(
                    Pace {
                        every: Duration::from_millis(every_ms.into()),
                        patience: Duration::from_millis(patience_ms.into()),
                    }
                    .within_reason(),
                )
            }

            GOODBYE => Self::Goodbye(SaidGoodbye::read_from(reader)?.why),
            _ => Self::Unknown(kind),
        })
    }
}

fn counted(count: u64) -> Vec<u8> {
    let mut out = Writer::default();

    out.plain(count);
    out.done()
}

fn milliseconds(time: Duration) -> u32 {
    u32::try_from(time.as_millis()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::{Frame, Goodbye, Greeting};
    use crate::{Garbled, pulse::Pace};

    #[test]
    fn every_frame_is_read_back_as_it_was_written_and_cut_off_it_never_panics() {
        for frame in [
            Frame::Greeting(Greeting {
                conversation: u64::MAX,
                yours: Some(7),
                taken: 300,
            }),
            Frame::Word(b"a word"),
            Frame::LongBegins(b"a"),
            Frame::LongGoesOn(b"long"),
            Frame::LongEnds(b"word"),
            Frame::Passing(b"moved"),
            Frame::Taken(1 << 40),
            Frame::Beat(1),
            Frame::BeatBack(1),
            Frame::Pace(Pace::SLOW),
            Frame::Goodbye(Goodbye::Forgets),
        ] {
            let whole = frame.written();

            assert_eq!(Frame::read(&whole), Ok(frame));

            for length in 0..whole.len() {
                let _ = Frame::read(&whole[..length]);
            }
        }

        assert_eq!(Frame::read(&[]), Err(Garbled::CutOff));
        assert_eq!(Frame::read(&[200, 1, 2]), Ok(Frame::Unknown(200)));
    }
}

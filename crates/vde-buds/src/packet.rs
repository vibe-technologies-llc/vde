use crate::{
    buds::{Part, Place},
    error::{Error, Result},
};

pub const LONGEST: usize = 1024;

pub(crate) const GREETING: [u8; 16] = [0, 0, 4, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0];
pub(crate) const ALLOWS_EVERY_MODE: [u8; 14] = [4, 0, 4, 0, 0x4d, 0, 0xff, 0, 0, 0, 0, 0, 0, 0];
pub(crate) const ASKS_FOR_NEWS: [u8; 10] = [4, 0, 4, 0, 0x0f, 0, 0xff, 0xff, 0xff, 0xff];
pub(crate) const MESSAGE: [u8; 4] = [4, 0, 4, 0];
pub(crate) const BATTERY: u16 = 0x04;
pub(crate) const EARS: u16 = 0x06;
pub(crate) const SETTING: u16 = 0x09;
pub(crate) const SPEAKING: u16 = 0x4b;
pub(crate) const MODE: u8 = 0x0d;
pub(crate) const LONG_PRESS: u8 = 0x1a;
pub(crate) const ONE_BUD_CANCELLING: u8 = 0x1b;
pub(crate) const ADAPTING_VOLUME: u8 = 0x26;
pub(crate) const CONVERSATION_AWARENESS: u8 = 0x28;
pub(crate) const ADAPTIVE_STRENGTH: u8 = 0x2e;
pub(crate) const ALLOWS_OFF: u8 = 0x34;
pub(crate) const IS_YES: u8 = 1;
pub(crate) const IS_NO: u8 = 2;
pub(crate) const OF_SPEAKING: [u8; 3] = [2, 0, 1];
pub(crate) const CHARGING: u8 = 1;
pub(crate) const AWAY: u8 = 4;

const HEAD: usize = MESSAGE.len() + 2;
const FULL: u8 = 100;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Told {
    Batteries(Vec<Battery>),
    Ears([Option<Place>; 2]),
    Setting { which: u8, value: u8 },
    Speaking { level: u8 },
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Battery {
    pub part: Part,
    pub share: Option<u8>,
    pub is_charging: bool,
}

impl Told {
    pub fn read(packet: &[u8]) -> Result<Self> {
        if packet.len() > LONGEST {
            return Err(Error::TooLong {
                length: packet.len(),
            });
        }

        if !packet.starts_with(&MESSAGE) {
            at_least(MESSAGE.len(), packet)?;
            return Ok(Self::Other);
        }

        at_least(HEAD, packet)?;

        let (head, said) = packet.split_at(HEAD);

        match u16::from_le_bytes([head[4], head[5]]) {
            BATTERY => batteries(packet, said).map(Self::Batteries),

            EARS => {
                at_least(HEAD + 2, packet)?;
                Ok(Self::Ears([Place::of(said[0]), Place::of(said[1])]))
            }

            SETTING => {
                at_least(HEAD + 2, packet)?;

                Ok(Self::Setting {
                    which: said[0],
                    value: said[1],
                })
            }

            SPEAKING => {
                at_least(HEAD + OF_SPEAKING.len() + 1, packet)?;

                Ok(match said.split_at(OF_SPEAKING.len()) {
                    (of, [level, ..]) if of == OF_SPEAKING => Self::Speaking { level: *level },
                    _ => Self::Other,
                })
            }

            _ => Ok(Self::Other),
        }
    }
}

pub(crate) const fn setting(which: u8, value: u8) -> [u8; 11] {
    [4, 0, 4, 0, 9, 0, which, value, 0, 0, 0]
}

fn batteries(packet: &[u8], said: &[u8]) -> Result<Vec<Battery>> {
    const EACH: usize = 5;
    const MOST: usize = 8;

    at_least(HEAD + 1, packet)?;

    let count = usize::from(said[0]);

    if count > MOST {
        return Err(Error::TooManyParts { count });
    }

    at_least(HEAD + 1 + count * EACH, packet)?;

    Ok(said[1..]
        .as_chunks::<EACH>()
        .0
        .iter()
        .take(count)
        .filter_map(|about| {
            const ALSO_CHARGING: u8 = 5;

            let (share, state) = (about[2], about[3]);

            Some(Battery {
                part: Part::of(about[0])?,
                share: (share <= FULL && state != AWAY).then_some(share),
                is_charging: matches!(state, CHARGING | ALSO_CHARGING),
            })
        })
        .collect())
}

const fn at_least(needed: usize, packet: &[u8]) -> Result<()> {
    let length = packet.len();

    if length < needed {
        return Err(Error::CutShort { needed, length });
    }

    Ok(())
}

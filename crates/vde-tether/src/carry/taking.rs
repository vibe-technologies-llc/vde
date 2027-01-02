use std::io;

use blake3::Hasher;

use super::{Destination, Fault, Item, ItemKind, Landing, Reached, Reading, frames::CarryFrame};
use crate::words::{Offering, StopReason};

const MOST_TRIES: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Took {
    Nothing,
    Piece,
    Again(Vec<u8>),
    All { names: Vec<String> },
    Stopped(StopReason),
}

pub struct Taking {
    count: u32,
    bytes: u64,
    into: Box<dyn Destination>,
    reached: Option<Reached>,
    tries: u8,
    within: Option<Within>,
    awaits_its_beginning: bool,
}

struct Within {
    item: Item,
    landing: Box<dyn Landing>,
    hasher: Hasher,
    offset: u64,
}

impl Taking {
    pub fn new(offer: &Offering, into: Box<dyn Destination>) -> Self {
        Self {
            count: offer.count,
            bytes: offer.bytes,
            into,
            reached: None,
            tries: 0,
            within: None,
            awaits_its_beginning: true,
        }
    }

    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn kept(&self) -> u64 {
        self.reached.map_or(0, |reached| reached.bytes)
    }

    pub fn begin(&mut self) -> Result<Vec<u8>, Fault> {
        let reached = match self.reached {
            Some(reached) => reached,

            None => {
                let reached = self
                    .into
                    .reached()
                    .map_err(|source| Fault::CannotBeWritten { index: 0, source })?;

                if reached.index > self.count || reached.bytes > self.bytes {
                    return Err(Fault::NotAsOffered {
                        index: reached.index,
                    });
                }

                self.reached = Some(reached);
                reached
            }
        };

        self.awaits_its_beginning = true;
        Ok(CarryFrame::From(reached).written())
    }

    pub fn kept_frame(&self) -> Vec<u8> {
        CarryFrame::Kept(self.reached.unwrap_or_default()).written()
    }

    pub fn abandon(&mut self) -> io::Result<()> {
        self.within = None;
        self.into.abandon()
    }

    pub fn heard(&mut self, frame: &[u8]) -> Result<Took, Fault> {
        let reached = self.reached.unwrap_or_default();
        let index = reached.index;

        match CarryFrame::read(frame)? {
            CarryFrame::Begins {
                index: begun,
                item,
                from,
            } => {
                if begun == index && from == reached.offset {
                    self.begins(reached, item)?;
                } else if !self.awaits_its_beginning {
                    return Err(Fault::NotAsOffered { index });
                }

                Ok(Took::Nothing)
            }

            _ if self.awaits_its_beginning && !is_about_all(frame) => Ok(Took::Nothing),

            CarryFrame::Piece(bytes) => {
                self.keep(reached, bytes)?;
                Ok(Took::Piece)
            }

            CarryFrame::Ends(hash) => self.ends(reached, hash),

            CarryFrame::AllSent => {
                if index < self.count {
                    if self.awaits_its_beginning {
                        return Ok(Took::Nothing);
                    }

                    return Err(Fault::NotAsOffered { index });
                }

                self.into
                    .finish()
                    .map(|names| Took::All { names })
                    .map_err(|source| Fault::CannotBeWritten { index, source })
            }

            CarryFrame::Stop(why) => Ok(Took::Stopped(why)),
            _ => Ok(Took::Nothing),
        }
    }

    fn begins(&mut self, reached: Reached, item: Item) -> Result<(), Fault> {
        let Reached {
            index,
            offset,
            bytes,
        } = reached;
        let could_not = |source| Fault::CannotBeWritten { index, source };

        if index >= self.count
            || item.path.is_empty()
            || offset > item.size()
            || (bytes - offset.min(bytes)).saturating_add(item.size()) > self.bytes
        {
            return Err(Fault::NotAsOffered { index });
        }

        self.awaits_its_beginning = false;

        if let Some(within) = &self.within
            && within.item == item
            && within.offset == offset
        {
            return Ok(());
        }

        let mut landing = self.into.begin(index, &item).map_err(could_not)?;

        if item.kind == ItemKind::Folder {
            self.within = None;
            self.into.ended(index, &item, landing).map_err(could_not)?;
            self.goes_on_to_the_next(reached);
            return Ok(());
        }

        landing.cut_to(offset).map_err(could_not)?;

        let hasher = hashed_on(Hasher::new(), 0, offset, &mut *landing).map_err(could_not)?;

        self.within = Some(Within {
            item,
            landing,
            hasher,
            offset,
        });
        Ok(())
    }

    fn keep(&mut self, reached: Reached, bytes: &[u8]) -> Result<(), Fault> {
        let index = reached.index;
        let within = self
            .within
            .as_mut()
            .filter(|within| within.offset + bytes.len() as u64 <= within.item.size())
            .ok_or(Fault::NotAsOffered { index })?;

        within
            .landing
            .write_at(within.offset, bytes)
            .map_err(|source| Fault::CannotBeWritten { index, source })?;
        within.hasher.update(bytes);
        within.offset += bytes.len() as u64;

        self.reached = Some(Reached {
            index,
            offset: within.offset,
            bytes: reached.bytes + bytes.len() as u64,
        });
        Ok(())
    }

    fn ends(&mut self, reached: Reached, hash: [u8; 32]) -> Result<Took, Fault> {
        let Reached {
            index,
            offset,
            bytes,
        } = reached;
        let Within {
            item,
            landing,
            hasher,
            ..
        } = self
            .within
            .take_if(|within| within.offset == within.item.size())
            .ok_or(Fault::NotAsOffered { index })?;

        if hasher.finalize() != hash {
            self.tries += 1;

            if self.tries >= MOST_TRIES {
                return Err(Fault::Spoilt { index });
            }

            self.reached = Some(Reached {
                index,
                offset: 0,
                bytes: bytes - offset,
            });
            return self.begin().map(Took::Again);
        }

        self.into
            .ended(index, &item, landing)
            .map_err(|source| Fault::CannotBeWritten { index, source })?;
        self.goes_on_to_the_next(reached);
        Ok(Took::Piece)
    }

    fn goes_on_to_the_next(&mut self, Reached { index, bytes, .. }: Reached) {
        self.tries = 0;
        self.reached = Some(Reached {
            index: index + 1,
            offset: 0,
            bytes,
        });
    }
}

fn is_about_all(frame: &[u8]) -> bool {
    matches!(
        CarryFrame::read(frame),
        Ok(CarryFrame::AllSent | CarryFrame::Stop(_))
    )
}

pub(super) fn hashed_on(
    mut hasher: Hasher,
    mut at: u64,
    end: u64,
    reading: &mut (impl Reading + ?Sized),
) -> io::Result<Hasher> {
    const AT_ONCE: usize = 256 << 10;

    let mut buffer = vec![0; AT_ONCE.min(usize::try_from(end - at).unwrap_or(AT_ONCE))];

    while at < end {
        let wanted = usize::try_from(end - at).map_or(buffer.len(), |left| left.min(buffer.len()));
        let length = reading.read_at(at, &mut buffer[..wanted])?;

        if length == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }

        hasher.update(&buffer[..length]);
        at += length as u64;
    }

    Ok(hasher)
}

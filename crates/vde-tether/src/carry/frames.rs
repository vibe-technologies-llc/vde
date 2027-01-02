use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{DEEPEST, Item, ItemKind, Reached};
use crate::{
    Garbled,
    coding::{Few, Message, Reader, Text, said},
    words::StopReason,
};

const FROM: u8 = 0;
const BEGINS: u8 = 1;
pub(super) const PIECE: u8 = 2;
const ENDS: u8 = 3;
const ALL_SENT: u8 = 4;
const KEPT: u8 = 5;
const ALL_KEPT: u8 = 6;
const STOP: u8 = 7;
const STILL: u8 = 8;

said! {
    struct SaidReached {
        1 index: u32,
        2 offset: u64,
        3 bytes: u64,
    }
}

said! {
    struct SaidItem {
        1 index: u32,
        2 path: Few<Text<255>, DEEPEST>,
        3 size: Option<u64>,
        4 modified_ms: Option<u64>,
        5 from: u64,
    }
}

said! {
    struct SaidHash {
        1 hash: [u8; 32],
    }
}

said! {
    struct SaidStop {
        1 why: StopReason,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CarryFrame<'a> {
    From(Reached),
    Begins { index: u32, item: Item, from: u64 },
    Piece(&'a [u8]),
    Ends([u8; 32]),
    AllSent,
    Kept(Reached),
    AllKept,
    Stop(StopReason),
    Still,
    Unknown(u8),
}

impl<'a> CarryFrame<'a> {
    pub fn written(&self) -> Vec<u8> {
        let (kind, rest) = match self {
            Self::From(reached) => (FROM, said(*reached)),
            Self::Kept(reached) => (KEPT, said(*reached)),

            Self::Begins { index, item, from } => (
                BEGINS,
                SaidItem {
                    index: *index,
                    path: Few::first(item.path.iter().map(|name| Text::cut(name))),
                    size: match item.kind {
                        ItemKind::File { size } => Some(size),
                        ItemKind::Folder => None,
                    },
                    modified_ms: item.modified.and_then(milliseconds),
                    from: *from,
                }
                .written(),
            ),

            Self::Piece(bytes) => (PIECE, bytes.to_vec()),
            Self::Ends(hash) => (ENDS, SaidHash { hash: *hash }.written()),
            Self::AllSent => (ALL_SENT, Vec::new()),
            Self::AllKept => (ALL_KEPT, Vec::new()),
            Self::Stop(why) => (STOP, SaidStop { why: *why }.written()),
            Self::Still => (STILL, Vec::new()),
            Self::Unknown(kind) => (*kind, Vec::new()),
        };

        [&[kind], &rest[..]].concat()
    }

    pub fn read(bytes: &'a [u8]) -> Result<Self, Garbled> {
        let (&kind, rest) = bytes.split_first().ok_or(Garbled::CutOff)?;
        let reader = Reader::new(rest);

        Ok(match kind {
            FROM => Self::From(reached(SaidReached::read_from(reader)?)),
            KEPT => Self::Kept(reached(SaidReached::read_from(reader)?)),

            BEGINS => {
                let SaidItem {
                    index,
                    path,
                    size,
                    modified_ms,
                    from,
                } = SaidItem::read_from(reader)?;

                Self::Begins {
                    index,
                    item: Item {
                        path: path.iter().map(|name| name.as_str().to_owned()).collect(),
                        kind: size.map_or(ItemKind::Folder, |size| ItemKind::File { size }),
                        modified: modified_ms
                            .and_then(|ms| UNIX_EPOCH.checked_add(Duration::from_millis(ms))),
                    },
                    from,
                }
            }

            PIECE => Self::Piece(rest),
            ENDS => Self::Ends(SaidHash::read_from(reader)?.hash),
            ALL_SENT => Self::AllSent,
            ALL_KEPT => Self::AllKept,
            STOP => Self::Stop(SaidStop::read_from(reader)?.why),
            STILL => Self::Still,
            _ => Self::Unknown(kind),
        })
    }
}

fn said(
    Reached {
        index,
        offset,
        bytes,
    }: Reached,
) -> Vec<u8> {
    SaidReached {
        index,
        offset,
        bytes,
    }
    .written()
}

const fn reached(
    SaidReached {
        index,
        offset,
        bytes,
    }: SaidReached,
) -> Reached {
    Reached {
        index,
        offset,
        bytes,
    }
}

fn milliseconds(time: SystemTime) -> Option<u64> {
    let since = time.duration_since(UNIX_EPOCH).ok()?;

    u64::try_from(since.as_millis()).ok()
}

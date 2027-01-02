use vde_tether::{CarryEnded, Event, NotPaired, PublicKey, words};

use crate::{
    errors::{HookError, StoreError},
    ids::{ComputerId, PictureId, TransferId},
    people::Computer,
    words::Word,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Attention {
    Front,
    Behind,
    Resting,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PhoneEvent {
    Paired {
        computer: Computer,
    },
    NotPaired {
        why: PairingFailed,
    },
    Near {
        computer: ComputerId,
        is_fresh: bool,
    },
    Away {
        computer: ComputerId,
    },
    Changed {
        computer: Computer,
    },
    ForgottenBy {
        computer: ComputerId,
    },
    Told {
        computer: ComputerId,
        word: Word,
    },
    Offered {
        computer: ComputerId,
        offer: Offer,
    },
    Carried {
        computer: ComputerId,
        transfer: TransferId,
        bytes: u64,
        of_bytes: u64,
    },
    TransferEnded {
        computer: ComputerId,
        transfer: TransferId,
        how: Ended,
    },
    PictureArrived {
        computer: ComputerId,
        picture: PictureId,
    },
    PictureMissed {
        computer: ComputerId,
        picture: PictureId,
    },
    NotSaved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PairingFailed {
    Unreachable,
    OtherComputer,
    CodeIsOver,
    CodeIsUsed,
    WrongSecret,
    ComputerTooOld,
    PhoneTooOld,
    TooManyKnown,
    CalledOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Arrival {
    Files,
    ClipboardPicture,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Offer {
    pub transfer: TransferId,
    pub offered_as: Arrival,
    pub count: u32,
    pub bytes: u64,
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Ended {
    Sent,
    Arrived { names: Vec<String> },
    RefusedByThem { why: Refusal },
    StoppedByThem { why: StopReason },
    StoppedHere { why: StopReason },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Refusal {
    ByThePerson,
    NotAllowed,
    NoRoom,
    TooManyAtOnce,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum StopReason {
    CalledOff,
    CannotBeRead,
    CannotBeWritten,
    Changed,
    Spoilt,
    NotAsOffered,
    Forgotten,
    Unknown,
}

#[uniffi::export(with_foreign)]
pub trait PhoneListener: Send + Sync {
    fn happened(&self, event: PhoneEvent) -> Result<(), HookError>;
}

#[uniffi::export(with_foreign)]
pub trait PhoneStore: Send + Sync {
    fn load(&self) -> Result<Option<Vec<u8>>, StoreError>;

    fn save(&self, bytes: Vec<u8>) -> Result<(), StoreError>;
}

impl From<Attention> for vde_tether::Attention {
    fn from(attention: Attention) -> Self {
        match attention {
            Attention::Front => Self::Front,
            Attention::Behind => Self::Behind,
            Attention::Resting => Self::Resting,
        }
    }
}

impl From<NotPaired> for PairingFailed {
    fn from(why: NotPaired) -> Self {
        match why {
            NotPaired::Unreachable => Self::Unreachable,
            NotPaired::OtherComputer => Self::OtherComputer,
            NotPaired::CodeIsOver => Self::CodeIsOver,
            NotPaired::CodeIsUsed => Self::CodeIsUsed,
            NotPaired::WrongSecret => Self::WrongSecret,
            NotPaired::ComputerTooOld => Self::ComputerTooOld,
            NotPaired::PhoneTooOld => Self::PhoneTooOld,
            NotPaired::TooManyKnown => Self::TooManyKnown,
            NotPaired::CalledOff => Self::CalledOff,
        }
    }
}

impl From<words::FileOffer> for Arrival {
    fn from(offered_as: words::FileOffer) -> Self {
        match offered_as {
            words::FileOffer::Files => Self::Files,
            words::FileOffer::ClipboardPicture => Self::ClipboardPicture,
            words::FileOffer::Unknown => Self::Unknown,
        }
    }
}

impl From<words::Refusal> for Refusal {
    fn from(why: words::Refusal) -> Self {
        match why {
            words::Refusal::ByThePerson => Self::ByThePerson,
            words::Refusal::NotAllowed => Self::NotAllowed,
            words::Refusal::NoRoom => Self::NoRoom,
            words::Refusal::TooManyAtOnce => Self::TooManyAtOnce,
            words::Refusal::Unknown => Self::Unknown,
        }
    }
}

impl From<Refusal> for words::Refusal {
    fn from(why: Refusal) -> Self {
        match why {
            Refusal::ByThePerson => Self::ByThePerson,
            Refusal::NotAllowed => Self::NotAllowed,
            Refusal::NoRoom => Self::NoRoom,
            Refusal::TooManyAtOnce => Self::TooManyAtOnce,
            Refusal::Unknown => Self::Unknown,
        }
    }
}

impl From<words::StopReason> for StopReason {
    fn from(why: words::StopReason) -> Self {
        match why {
            words::StopReason::CalledOff => Self::CalledOff,
            words::StopReason::CannotBeRead => Self::CannotBeRead,
            words::StopReason::CannotBeWritten => Self::CannotBeWritten,
            words::StopReason::Changed => Self::Changed,
            words::StopReason::Spoilt => Self::Spoilt,
            words::StopReason::NotAsOffered => Self::NotAsOffered,
            words::StopReason::Forgotten => Self::Forgotten,
            words::StopReason::Refused | words::StopReason::Unknown => Self::Unknown,
        }
    }
}

impl From<CarryEnded> for Ended {
    fn from(how: CarryEnded) -> Self {
        match how {
            CarryEnded::Sent => Self::Sent,
            CarryEnded::Arrived { names } => Self::Arrived { names },
            CarryEnded::RefusedByThem { why } => Self::RefusedByThem { why: why.into() },
            CarryEnded::StoppedByThem { why } => Self::StoppedByThem { why: why.into() },
            CarryEnded::StoppedHere { why } => Self::StoppedHere { why: why.into() },
        }
    }
}

impl PhoneEvent {
    pub(crate) fn of(event: Event) -> Option<Self> {
        let id = |key: PublicKey| ComputerId::from(key);

        Some(match event {
            Event::Paired { other } => Self::Paired {
                computer: (&other).into(),
            },
            Event::NotPaired { why } => Self::NotPaired { why: why.into() },
            Event::CodeEnded { .. } => return None,
            Event::Near { other, is_fresh } => Self::Near {
                computer: id(other),
                is_fresh,
            },
            Event::Away { other } => Self::Away {
                computer: id(other),
            },
            Event::Met { other } => Self::Changed {
                computer: (&other).into(),
            },
            Event::ForgottenBy { other } => Self::ForgottenBy {
                computer: id(other),
            },
            Event::Told { by, word } => Self::Told {
                computer: id(by),
                word: Word::heard(word)?,
            },
            Event::Offered { by, offer } => Self::Offered {
                computer: id(by),
                offer: Offer {
                    transfer: offer.transfer.into(),
                    offered_as: offer.offered_as.into(),
                    count: offer.count,
                    bytes: offer.bytes,
                    names: offer
                        .names
                        .iter()
                        .map(|name| vde_tether::safe_name(name.as_str()))
                        .collect(),
                },
            },
            Event::Carried {
                with,
                transfer,
                bytes,
                of,
            } => Self::Carried {
                computer: id(with),
                transfer: transfer.into(),
                bytes,
                of_bytes: of,
            },
            Event::CarryEnded {
                with,
                transfer,
                how,
            } => Self::TransferEnded {
                computer: id(with),
                transfer: transfer.into(),
                how: how.into(),
            },
            Event::PictureArrived { by, picture } => Self::PictureArrived {
                computer: id(by),
                picture: picture.into(),
            },
            Event::PictureMissed { by, picture } => Self::PictureMissed {
                computer: id(by),
                picture: picture.into(),
            },
            Event::NotSaved { .. } => Self::NotSaved,
        })
    }
}

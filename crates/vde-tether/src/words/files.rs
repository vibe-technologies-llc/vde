use crate::{
    coding::{Few, Text, picked, said},
    keys::TransferId,
};

picked! {
    pub enum FileOffer {
        1 Files,
        2 ClipboardPicture,
    } else Unknown
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Offering {
        1 transfer: TransferId,
        2 offered_as: FileOffer,
        3 count: u32,
        4 bytes: u64,
        5 names: Few<Text<255>, 16>,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Taken {
        1 transfer: TransferId,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Arrived {
        1 transfer: TransferId,
    }
}

picked! {
    pub enum StopReason {
        1 Refused,
        2 CalledOff,
        3 CannotBeRead,
        4 CannotBeWritten,
        5 Changed,
        6 Spoilt,
        7 NotAsOffered,
        8 Forgotten,
    } else Unknown
}

picked! {
    pub enum Refusal {
        1 ByThePerson,
        2 NotAllowed,
        3 NoRoom,
        4 TooManyAtOnce,
    } else Unknown
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Stopped {
        1 transfer: TransferId,
        2 why: StopReason,
        3 refusal: Option<Refusal>,
    }
}

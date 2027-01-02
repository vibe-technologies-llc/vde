use serde::{Deserialize, Serialize};

pub const SESSIONS_DOOR: &str = "/run/vde-dm/session";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum FromASession {
    AsksWhetherAnotherCanSignIn,
    AsksForTheLoginScreen,
    WaitsToBeOpened,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ToASession {
    Offers(bool),
    Shown,
    NotShown(NotShown),
    Opens,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum FromTheBus {
    AsksWho,
    WantsTheLoginScreen { by: u32 },
    WantsTheLock { by: u32, on: Option<u32> },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ToTheBus {
    SignedIn(Vec<(u32, String)>),
    Done,
    Not(NotShown),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum NotShown {
    NotLocked,
    NotInFront,
    TooSoon,
    NoFreeConsole,
    DidNotCome,
}

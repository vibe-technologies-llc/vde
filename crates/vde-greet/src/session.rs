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
pub enum NotShown {
    NotInFront,
    TooSoon,
    NoFreeConsole,
    DidNotCome,
}

mod error;
mod hidden;
mod login;
mod message;
mod session;
mod wire;

use std::path::{Path, PathBuf};

pub use vde_core::Secret;

pub use crate::{
    error::{Error, Result},
    login::{Authenticator, Launcher, Login, Step},
    message::{
        Desktop, Ending, FingerNews, Guest, Refusal, Reply, Request, Welcome, WithoutAPassword,
    },
    session::{FromASession, FromTheBus, NotShown, SESSIONS_DOOR, ToASession, ToTheBus},
    wire::Wire,
};

pub const DOOR: &str = "/run/vde-dm/greeter";
pub const SEATS_DOOR: &str = "/run/vde-dm/seats";
pub const LOOKS: &str = "/var/lib/vde-looks";
pub const LOOKS_LIKE: &str = "VDE_LOOKS_LIKE";
pub const SEAT_ON_THE_BUS: &str = "/org/freedesktop/DisplayManager/Seat0";

pub fn session_on_the_bus(console: u32) -> String {
    format!("/org/freedesktop/DisplayManager/Session{console}")
}

pub fn look_of(person: &str) -> PathBuf {
    Path::new(LOOKS).join(person)
}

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
    message::{Desktop, Ending, Guest, Refusal, Reply, Request, Welcome},
    session::{FromASession, NotShown, SESSIONS_DOOR, ToASession},
    wire::Wire,
};

pub const DOOR: &str = "/run/vde-dm/greeter";
pub const LOOKS: &str = "/var/lib/vde-looks";
pub const LOOKS_LIKE: &str = "VDE_LOOKS_LIKE";

pub fn look_of(person: &str) -> PathBuf {
    Path::new(LOOKS).join(person)
}

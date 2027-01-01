mod error;
mod hidden;
mod login;
mod message;
mod session;
mod wire;

pub use vde_core::Secret;

pub use crate::{
    error::{Error, Result},
    login::{Authenticator, Launcher, Login, Step},
    message::{Desktop, Ending, Guest, Refusal, Reply, Request, Welcome},
    session::{FromASession, NotShown, SESSIONS_DOOR, ToASession},
    wire::Wire,
};

pub const DOOR: &str = "/run/vde-dm/greeter";

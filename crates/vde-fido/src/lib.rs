mod cbor;
mod ctap;
mod error;
mod hid;
mod pin;
mod proof;
#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in;
#[cfg(test)]
mod tests;

pub use vde_password::SecurityKey;

pub use crate::{
    ctap::{Info, Key, PinIs, Proof, Status, THE_LOCK},
    error::{Error, Result},
    hid::Wait,
};

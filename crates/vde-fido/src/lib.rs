mod care;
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

pub use vde_proof::{
    Challenge, Error as Unproven, Purpose, SecurityKey, Signed, THE_LOCK, verified,
};

pub use crate::{
    care::{Care, Passkey, Print, Room, Sample},
    ctap::{Info, Key, Offers, PinIs, Proof, Status},
    error::{Error, Result},
    hid::Wait,
};

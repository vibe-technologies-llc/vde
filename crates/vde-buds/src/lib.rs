mod buds;
mod error;
mod packet;
#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in;
mod talk;
#[cfg(test)]
mod tests;

pub use crate::{
    buds::{Buds, Charge, Control, Controls, Mode, Part, Place},
    error::{Error, Result},
    packet::LONGEST,
    talk::{Talk, Wish},
};

pub const SERVICE: &str = "74ec2172-0bad-4d01-8f77-997b2be0722a";

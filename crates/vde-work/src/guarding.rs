mod hardening;
mod machine;
mod own;
mod plan;
mod sysctl;

use std::{
    io::{Read, Write},
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

pub use self::{
    hardening::Hardening,
    machine::{Iommu, Lockdown, Machine, SecureBoot, Standing, Weakness},
    sysctl::{Stance, Sysctl},
};
use crate::{
    error::Result,
    helper::{asked_once, hear_secret, say},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum HardeningErrand {
    Set(Hardening, i64),
    Reset(Hardening),
    ResetAll,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum HardeningTrouble {
    #[error("the password was not given")]
    Dismissed,
    #[error("this is not allowed")]
    NotAllowed,
    #[error("the helper could not be asked")]
    NoHelper,
    #[error("{value} is not a known value of {hardening:?}")]
    NotKnown { hardening: Hardening, value: i64 },
    #[error("the kernel does not have {hardening:?}")]
    NotSupported { hardening: Hardening },
    #[error("{} says otherwise and wins", file.display())]
    SetElsewhere { file: PathBuf },
    #[error("{} was not written by VDE", file.display())]
    NotOurs { file: PathBuf },
    #[error("{} could not be written", file.display())]
    NotKept { file: PathBuf },
    #[error("the kernel did not take {path}")]
    NotTaken { path: String },
}

pub fn serve_hardening(from: impl Read, into: impl Write) -> Result<()> {
    serves(&Sysctl::of_the_system(), from, into)
}

fn serves(sysctl: &Sysctl, mut from: impl Read, mut into: impl Write) -> Result<()> {
    let done = sysctl.does(hear_secret(&mut from)?);

    say(&mut into, &done)
}

pub fn hardening_does(errand: HardeningErrand) -> std::result::Result<(), HardeningTrouble> {
    const DISMISSED: i32 = 126;
    const REFUSED: i32 = 127;

    match asked_once("system-security", errand) {
        Ok((Ok(done), _)) => done,
        Ok((Err(_), Some(DISMISSED))) => Err(HardeningTrouble::Dismissed),
        Ok((Err(_), Some(REFUSED))) => Err(HardeningTrouble::NotAllowed),
        _ => Err(HardeningTrouble::NoHelper),
    }
}

#[cfg(test)]
mod tests;

mod hardening;
mod lockdown;
mod machine;
mod own;
mod plan;
mod sysctl;
mod unit;
mod whole;

use std::{
    io::{Read, Write},
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

pub use self::{
    hardening::Hardening,
    lockdown::{Lockdown, LockdownStance, LockedBy, NotHeld},
    machine::{Iommu, Machine, SecureBoot, Standing, Weakness},
    sysctl::Stance,
    unit::SKIPPED_BY,
};
use self::{lockdown::LockdownUnit, sysctl::Sysctl};
use crate::{
    error::Result,
    helper::{asked_once, hear_secret, say},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum HardeningErrand {
    Set(Hardening, i64),
    Reset(Hardening),
    ResetAll,
    Lockdown(Lockdown),
}

#[derive(Clone, Debug)]
pub struct Guards {
    sysctl: Sysctl,
    lockdown: LockdownUnit,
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
    #[error("the kernel does not have lockdown")]
    NoLockdown,
    #[error("systemd does not run this computer")]
    NoSystemd,
}

impl Guards {
    pub fn of_the_system() -> Self {
        Self::below(PathBuf::from("/"))
    }

    pub fn below(root: PathBuf) -> Self {
        Self {
            sysctl: Sysctl::below(root.clone()),
            lockdown: LockdownUnit::below(root),
        }
    }

    pub fn has_changes(&self) -> bool {
        self.sysctl.has_changes() || self.lockdown.is_there()
    }

    pub fn stance(&self, hardening: Hardening) -> Option<Stance> {
        self.sysctl.stance(hardening)
    }

    pub fn lockdown(&self) -> LockdownStance {
        self.lockdown.stance()
    }

    pub fn does(&self, errand: HardeningErrand) -> std::result::Result<(), HardeningTrouble> {
        match errand {
            HardeningErrand::Set(hardening, value) => self.sysctl.sets(hardening, value),
            HardeningErrand::Reset(hardening) => self.sysctl.gives_back(&[hardening]),

            HardeningErrand::ResetAll => {
                let values = self.sysctl.gives_back(&Hardening::ALL);
                let lockdown = self.lockdown.is_given_back();

                values.and(lockdown)
            }

            HardeningErrand::Lockdown(level) => self.lockdown.sets(level),
        }
    }
}

pub fn serve_hardening(from: impl Read, into: impl Write) -> Result<()> {
    serves(&Guards::of_the_system(), from, into)
}

fn serves(guards: &Guards, mut from: impl Read, mut into: impl Write) -> Result<()> {
    let done = guards.does(hear_secret(&mut from)?);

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

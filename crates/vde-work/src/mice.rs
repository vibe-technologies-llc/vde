use std::{
    io::{Read, Write},
    result::Result as Outcome,
};

use serde::{Deserialize, Serialize};
use vde_mice::{
    Devices, DpiApplied, DpiStorage, Error, ListedMouse, Mice, Mouse, MouseAddress, ProfileControl,
    ReportRateApplied, StepsApplied, validate_steps_shape,
};

use crate::{
    error::Result,
    helper::{asked_once, hear_secret, say},
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum MouseErrand {
    List,
    Read {
        target: MouseAddress,
    },
    SetDpi {
        target: MouseAddress,
        dpi: u16,
    },
    SetSteps {
        target: MouseAddress,
        steps: Vec<u16>,
        active: usize,
    },
    SetReportRate {
        target: MouseAddress,
        hz: u16,
    },
    SetProfileControl {
        target: MouseAddress,
        control: ProfileControl,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum MouseDone {
    Listed(Vec<ListedMouse>),
    Read(Mouse),
    DpiSet(DpiApplied),
    StepsSet(StepsApplied),
    ReportRateSet(ReportRateApplied),
    ProfileControlSet(DpiStorage),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum MouseTrouble {
    #[error("the password was not given")]
    Dismissed,
    #[error("this is not allowed")]
    NotAllowed,
    #[error("the helper could not be asked")]
    NoHelper,
    #[error("this is not a mouse device node")]
    NotADevice,
    #[error("this mouse cannot be asked")]
    NotSupported,
    #[error("this device is not a mouse")]
    NotAMouse,
    #[error("the mouse is not there")]
    NotFound,
    #[error("the mouse is asleep")]
    Asleep,
    #[error("the mouse is busy")]
    Busy,
    #[error("the mouse left in the middle")]
    Gone,
    #[error("the mouse did not answer in time")]
    NoAnswerInTime,
    #[error("the device flooded the line")]
    Flooded,
    #[error("the device answered with nonsense")]
    BadAnswer,
    #[error("unsupported protocol version {major}.{minor}")]
    UnsupportedProtocol { major: u8, minor: u8 },
    #[error("the mouse refused with protocol error {code:#04x}")]
    ProtocolError { code: u8 },
    #[error("the mouse holds its own profile in onboard memory")]
    HeldByMouse,
    #[error("dpi {dpi} is outside what the mouse offers")]
    OutOfRange { dpi: u16 },
    #[error("these dpi steps are not valid")]
    InvalidSteps,
    #[error("report rate {hz} Hz is not offered by the mouse")]
    NotARate { hz: u16 },
    #[error("the mouse reported {read_back} after asking for {asked}")]
    NotConfirmed { asked: u16, read_back: u16 },
    #[error("the mouse does not offer this feature")]
    FeatureNotSupported,
    #[error("reading or writing the device failed")]
    Io,
}

impl From<Error> for MouseTrouble {
    fn from(error: Error) -> Self {
        match error {
            Error::NotADevice => Self::NotADevice,
            Error::NotSupported => Self::NotSupported,
            Error::NotAMouse => Self::NotAMouse,
            Error::NotFound => Self::NotFound,
            Error::Asleep => Self::Asleep,
            Error::Busy => Self::Busy,
            Error::Gone => Self::Gone,
            Error::NoAnswerInTime => Self::NoAnswerInTime,
            Error::Flooded => Self::Flooded,
            Error::BadAnswer => Self::BadAnswer,

            Error::UnsupportedProtocol { major, minor } => {
                Self::UnsupportedProtocol { major, minor }
            }

            Error::ProtocolError { code } => Self::ProtocolError { code },
            Error::HeldByMouse => Self::HeldByMouse,
            Error::OutOfRange { dpi } => Self::OutOfRange { dpi },
            Error::InvalidSteps => Self::InvalidSteps,
            Error::NotARate { hz } => Self::NotARate { hz },
            Error::NotConfirmed { asked, read_back } => Self::NotConfirmed { asked, read_back },
            Error::FeatureNotSupported => Self::FeatureNotSupported,
            Error::Io(_) => Self::Io,
        }
    }
}

fn checked_target(target: &MouseAddress) -> Outcome<&MouseAddress, MouseTrouble> {
    target
        .is_valid()
        .then_some(target)
        .ok_or(MouseTrouble::NotADevice)
}

impl MouseErrand {
    pub fn done_by<D: Devices>(&self, mice: &Mice<D>) -> Outcome<MouseDone, MouseTrouble> {
        match self {
            Self::List => Ok(MouseDone::Listed(mice.list())),

            Self::Read { target } => mice
                .read(checked_target(target)?)
                .map(MouseDone::Read)
                .map_err(MouseTrouble::from),

            Self::SetDpi { target, dpi } => {
                if *dpi == 0 {
                    return Err(MouseTrouble::OutOfRange { dpi: *dpi });
                }

                mice.set_dpi(checked_target(target)?, *dpi)
                    .map(MouseDone::DpiSet)
                    .map_err(MouseTrouble::from)
            }

            Self::SetSteps {
                target,
                steps,
                active,
            } => {
                validate_steps_shape(steps, *active).map_err(MouseTrouble::from)?;

                mice.set_steps(checked_target(target)?, steps, *active)
                    .map(MouseDone::StepsSet)
                    .map_err(MouseTrouble::from)
            }

            Self::SetReportRate { target, hz } => {
                if *hz == 0 {
                    return Err(MouseTrouble::NotARate { hz: *hz });
                }

                mice.set_report_rate(checked_target(target)?, *hz)
                    .map(MouseDone::ReportRateSet)
                    .map_err(MouseTrouble::from)
            }

            Self::SetProfileControl { target, control } => mice
                .set_profile_control(checked_target(target)?, *control)
                .map(MouseDone::ProfileControlSet)
                .map_err(MouseTrouble::from),
        }
    }
}

pub fn serve_mice(from: impl Read, into: impl Write) -> Result<()> {
    serves(&Mice::of_the_machine(), from, into)
}

pub(crate) fn serves<D: Devices>(
    mice: &Mice<D>,
    mut from: impl Read,
    mut into: impl Write,
) -> Result<()> {
    let errand: MouseErrand = hear_secret(&mut from)?;

    say(&mut into, &errand.done_by(mice))
}

pub fn mice_does(errand: &MouseErrand) -> Outcome<MouseDone, MouseTrouble> {
    const DISMISSED: i32 = 126;
    const REFUSED: i32 = 127;

    match asked_once("mice", errand) {
        Ok((Ok(done), _)) => done,
        Ok((Err(_), Some(DISMISSED))) => Err(MouseTrouble::Dismissed),
        Ok((Err(_), Some(REFUSED))) => Err(MouseTrouble::NotAllowed),
        _ => Err(MouseTrouble::NoHelper),
    }
}

#[cfg(test)]
mod tests;

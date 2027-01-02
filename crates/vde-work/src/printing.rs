use std::{
    io::{Read, Write},
    result::Result as Outcome,
};

use serde::{Deserialize, Serialize};
use vde_printing::{
    Address, Chosen, Error, For, NewPrinter, Place, Printing, Subject, is_a_name, is_plain_text,
};

use crate::{
    error::Result,
    helper::{asked_once, hear_secret, say},
};

pub const LONGEST_PRINTER_TEXT: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum UsualChoice {
    Paper(String),
    Sides(String),
    Colour(String),
    Quality(String),
    Tray(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum PrintingErrand {
    Add {
        name: String,
        called: String,
        place: String,
        address: String,
    },
    Remove {
        name: String,
    },
    Rename {
        name: String,
        called: String,
    },
    Pause {
        name: String,
    },
    GoOn {
        name: String,
    },
    TakeJobs {
        name: String,
        takes: bool,
    },
    UsualForEveryone {
        name: String,
    },
    ChooseForEveryone {
        name: String,
        choice: UsualChoice,
    },
    CancelJob(u32),
    HoldJob(u32),
    ReleaseJob(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum PrintingTrouble {
    #[error("the password was not given")]
    Dismissed,
    #[error("this is not allowed")]
    NotAllowed,
    #[error("the helper could not be asked")]
    NoHelper,
    #[error("only one who manages printers may do this")]
    SignInNeeded,
    #[error("a printer cannot have this name")]
    NotAName,
    #[error("this cannot be said of a printer")]
    NotAText,
    #[error("no printer is reached at such an address")]
    NotAnAddress,
    #[error("the printer does not offer this")]
    NotAChoice,
    #[error("no job has the number {0}")]
    NotAJob(u32),
    #[error("another printer has this name")]
    NameTaken,
    #[error("the printer is not there")]
    NoSuchPrinter,
    #[error("the job {0} is not there")]
    NoSuchJob(u32),
    #[error("the printer did not answer: {said}")]
    NotReached { said: String },
    #[error("the printer takes no jobs")]
    TakesNoJobs,
    #[error("it cannot be done as things are: {said}")]
    NotPossible { said: String },
    #[error("the print service refused ({status:#06x}): {said}")]
    Refused { status: u16, said: String },
    #[error("no print service runs")]
    NoService,
    #[error("the print service did not answer as it should")]
    NoAnswer,
    #[error("nothing could be kept for this person")]
    NotKept,
}

impl From<Error> for PrintingTrouble {
    fn from(error: Error) -> Self {
        match error {
            Error::NotThere { .. } => Self::NoService,
            Error::NotAllowed { .. } | Error::SignInNeeded => Self::SignInNeeded,
            Error::NoSuchPrinter { .. } => Self::NoSuchPrinter,
            Error::NoSuchJob { number } => Self::NoSuchJob(number),
            Error::NameTaken { .. } => Self::NameTaken,
            Error::NotAName { .. } => Self::NotAName,
            Error::NotAnAddress { .. } => Self::NotAnAddress,
            Error::NotAChoice { .. } => Self::NotAChoice,
            Error::PrinterNotReached { said } => Self::NotReached { said },
            Error::TakesNoJobs { .. } => Self::TakesNoJobs,
            Error::NotPossible { said } => Self::NotPossible { said },

            Error::Refused { status, said } => Self::Refused {
                status: status.0,
                said,
            },

            Error::NoHome
            | Error::NotRead { .. }
            | Error::NotWritten { .. }
            | Error::TooLarge { .. } => Self::NotKept,

            Error::NoAnswerOfIpp { .. }
            | Error::CutOff
            | Error::TooSlow
            | Error::NotUnderstood(_)
            | Error::TooMuch(_)
            | Error::NotLooked(_)
            | Error::Io(_) => Self::NoAnswer,
        }
    }
}

impl From<&Chosen> for UsualChoice {
    fn from(chosen: &Chosen) -> Self {
        let word = chosen.word();

        match chosen.subject() {
            Subject::Paper => Self::Paper(word),
            Subject::Sides => Self::Sides(word),
            Subject::Colour => Self::Colour(word),
            Subject::Quality => Self::Quality(word),
            Subject::Tray => Self::Tray(word),
        }
    }
}

impl UsualChoice {
    fn checked(&self) -> Outcome<Chosen, PrintingTrouble> {
        let (about, word) = match self {
            Self::Paper(word) => (Subject::Paper, word),
            Self::Sides(word) => (Subject::Sides, word),
            Self::Colour(word) => (Subject::Colour, word),
            Self::Quality(word) => (Subject::Quality, word),
            Self::Tray(word) => (Subject::Tray, word),
        };

        Chosen::read(about, word).ok_or(PrintingTrouble::NotAChoice)
    }
}

fn named(name: &str) -> Outcome<&str, PrintingTrouble> {
    (is_a_name(name) && is_plain_text(name))
        .then_some(name)
        .ok_or(PrintingTrouble::NotAName)
}

fn said(text: &str) -> Outcome<&str, PrintingTrouble> {
    (text.len() <= LONGEST_PRINTER_TEXT && is_plain_text(text))
        .then_some(text)
        .ok_or(PrintingTrouble::NotAText)
}

fn called(text: &str) -> Outcome<&str, PrintingTrouble> {
    said(text).and_then(|text| {
        (!text.trim().is_empty())
            .then_some(text)
            .ok_or(PrintingTrouble::NotAText)
    })
}

fn numbered(job: u32) -> Outcome<u32, PrintingTrouble> {
    (1..=i32::MAX.unsigned_abs())
        .contains(&job)
        .then_some(job)
        .ok_or(PrintingTrouble::NotAJob(job))
}

impl PrintingErrand {
    pub fn done_by(&self, printing: &Printing) -> Outcome<(), PrintingTrouble> {
        let done = match self {
            Self::Add {
                name,
                called: shown,
                place,
                address,
            } => printing.add(&NewPrinter {
                name: named(name)?.to_owned(),
                called: called(shown)?.to_owned(),
                place: said(place)?.to_owned(),
                address: Address::read(address).ok_or(PrintingTrouble::NotAnAddress)?,
            }),

            Self::Remove { name } => printing.remove(named(name)?),

            Self::Rename {
                name,
                called: shown,
            } => printing.rename(named(name)?, called(shown)?),

            Self::Pause { name } => printing.pause(named(name)?),
            Self::GoOn { name } => printing.resume(named(name)?),
            Self::TakeJobs { name, takes } => printing.take_jobs(named(name)?, *takes),
            Self::UsualForEveryone { name } => printing.make_default(named(name)?, For::Everyone),

            Self::ChooseForEveryone { name, choice } => {
                printing.choose(named(name)?, &choice.checked()?, For::Everyone)
            }

            Self::CancelJob(number) => printing.cancel(numbered(*number)?),
            Self::HoldJob(number) => printing.hold(numbered(*number)?),
            Self::ReleaseJob(number) => printing.release(numbered(*number)?),
        };

        done.map_err(PrintingTrouble::from)
    }
}

pub fn serve_printing(from: impl Read, into: impl Write) -> Result<()> {
    serves(&Printing::at(Place::of_the_system()), from, into)
}

fn serves(printing: &Printing, mut from: impl Read, mut into: impl Write) -> Result<()> {
    let errand: PrintingErrand = hear_secret(&mut from)?;

    say(&mut into, &errand.done_by(printing))
}

pub fn printing_does(errand: &PrintingErrand) -> Outcome<(), PrintingTrouble> {
    const DISMISSED: i32 = 126;
    const REFUSED: i32 = 127;

    match asked_once("printing", errand) {
        Ok((Ok(done), _)) => done,
        Ok((Err(_), Some(DISMISSED))) => Err(PrintingTrouble::Dismissed),
        Ok((Err(_), Some(REFUSED))) => Err(PrintingTrouble::NotAllowed),
        _ => Err(PrintingTrouble::NoHelper),
    }
}

#[cfg(test)]
mod tests;

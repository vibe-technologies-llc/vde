mod choices;
mod client;
mod deeds;
mod description;
mod error;
mod found;
mod http;
mod ipp;
mod jobs;
mod limits;
mod listening;
mod looking;
mod news;
mod own;
mod person;
mod printers;
#[cfg(feature = "stand-in")]
pub mod stand_in;
mod test_page;
mod text;

pub use crate::{
    choices::{Choice, Choices, Chosen, Colour, For, Paper, Quality, Sides, Subject, Tray},
    client::{Place, Printing, Service},
    deeds::{NewPrinter, fitting_name},
    error::{Bound, Error, Garbled},
    found::{Address, Around, Found, Reached},
    ipp::Status,
    jobs::{Hold, Job, JobState, Whose},
    listening::{Listening, Told},
    news::News,
    printers::{Activity, Cause, Level, Printer, Rgb, Severity, Stuff, Supply, Trouble, is_a_name},
    text::is_plain_text,
};

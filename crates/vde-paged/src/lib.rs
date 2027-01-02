mod document;
mod drawing;
mod error;
mod leading;
mod said;
mod seeking;
mod serving;
#[cfg(any(test, feature = "stand-ins"))]
pub mod stand_ins;
#[cfg(test)]
mod tests;
mod wording;

pub use crate::{
    document::{Document, Numbered},
    error::Trouble,
    said::{Chapter, Cut, Goal, Job, Letter, Link, MOST_OF_A_SIDE, Opened, Spot, Tint, Words},
    seeking::{Hit, Needle},
    serving::PAGES,
};

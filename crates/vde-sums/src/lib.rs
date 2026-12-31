mod functions;
mod looks;
mod natural;
mod number;
mod parse;
mod ratio;
mod reckon;
mod scan;
mod trouble;
mod units;
mod ways;
mod write;

pub use crate::{
    looks::looks_like_a_sum,
    reckon::{converted, is_unfinished, reckoned},
    trouble::{Result, Trouble},
    units::Kind,
    ways::{Angles, DecimalMark, Grouping, Room, Ways, Word},
    write::{Answer, Face, Precision},
};

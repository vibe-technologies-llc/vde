mod ending;
mod error;
mod files;
mod lately;
mod opening;
mod search;
mod sought;
mod typed;
mod words;

pub use crate::{
    ending::Ending,
    error::{Error, Result},
    files::{OwnFile, open},
    lately::{used_lately, used_lately_and_when},
    opening::{pick_a_color, second_screen, settings_at, settings_of_a_window},
    search::{Does, Finding, Learned, Search},
    sought::{away_from, words_of},
    typed::Typed,
};

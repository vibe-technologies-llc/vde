mod brackets;
mod code;
mod colouring;
mod cursor;
mod data;
mod language;
mod long;
mod markdown;
mod markup;
mod recipes;
mod rules;
mod scan;
mod shell;
mod specials;
mod style;

#[cfg(test)]
mod tests;
mod words;

pub use crate::{
    brackets::{is_in_prose, matching_bracket},
    colouring::Colouring,
    language::Language,
    scan::{Kind, Span, State, scan},
};

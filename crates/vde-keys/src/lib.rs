mod board;
mod drawn;
mod inside;
mod layout;
#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in;
mod words;

pub use crate::{
    board::{Board, Strike},
    inside::Inside,
};

pub const UNITS_ACROSS: f32 = layout::ACROSS;
pub const ROWS: f32 = layout::ROWS;

pub fn name() -> &'static str {
    words::name()
}

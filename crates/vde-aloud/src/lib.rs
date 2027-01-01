mod answer;
mod bus;
mod error;
mod event;
mod node;
mod text;
mod tree;

pub use crate::{
    bus::{Aloud, Program, Voice},
    error::{Error, Result},
    node::{
        Act, Acts, Amount, Asked, Bounds, Node, Role, SeenLetter, SeenRow, State, States, Urgency,
        Written,
    },
    text::{Pages, Unit, slice},
};

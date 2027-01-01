mod counter;
mod error;
mod program;
#[cfg(all(test, feature = "machine-of-its-own"))]
mod tests;

pub use crate::{
    counter::Counter,
    error::{Error, Result},
};

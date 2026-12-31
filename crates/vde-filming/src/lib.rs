mod error;
mod sound;
mod writer;

pub use crate::{
    error::{Error, Result},
    sound::{Hears, Microphones, Sound},
    writer::{Said, Says, Writer},
};

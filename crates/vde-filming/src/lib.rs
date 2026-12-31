mod error;
mod sound;
mod writer;

pub use vde_reel::is_key;

pub use crate::{
    error::{Error, Result},
    sound::{Hears, Microphones, Sound},
    writer::{Said, Says, Writer},
};

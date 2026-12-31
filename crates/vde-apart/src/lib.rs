mod bounds;
mod error;
mod reading;
mod system;

pub use crate::{
    bounds::may_only_reckon,
    error::{Error, Result},
    reading::{Reader, Tells, read, served_over, serves},
    system::is_of_the_system,
};

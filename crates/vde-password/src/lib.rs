mod change;
mod checker;
mod directory;
mod error;
mod people;

pub use crate::{
    change::{Changing, Turn},
    checker::{Checker, Standing, waits_after},
    directory::{Directory, is_a_name, may_hold_others},
    error::{Error, Result},
    people::{People, Person, administrators, person_named, picture_of},
};

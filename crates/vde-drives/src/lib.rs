mod abilities;
mod begins;
mod deed;
mod disk;
mod drives;
mod error;
mod health;
mod image;
#[cfg(any(test, feature = "imagined-drives"))]
mod imagined;
mod job;
mod machine;
mod objects;
mod speed;
mod starting;
mod table_of_files;
#[cfg(all(test, feature = "throwaway-drives"))]
mod tests;
mod wim;

pub use vde_packing::{Watching, reads_apart};

pub use crate::{
    abilities::{Abilities, Format, Resizes},
    begins::Begins,
    deed::{Deed, Done, Fill},
    disk::{Disk, Free, Holds, Kind, Part, Piece, Table},
    drives::{Drives, Told},
    error::{Error, Result},
    health::{Health, Reading, Readings, Test, Unit, Verdict},
    image::Saved,
    job::{Job, Task},
    speed::{Read, Speed},
    starting::Image,
};

mod bands;
mod bounds;
mod colour;
mod cutting;
mod deep;
mod error;
mod exposed;
mod gain;
mod levels;
mod look;
#[cfg(test)]
mod made;
mod moving;
mod outside;
mod parts;
mod preview;
mod raw;
mod read;
mod round;
mod shot;
#[cfg(test)]
mod shown;
mod turn;
mod turning;
mod written;

pub use crate::{
    colour::shown_in_srgb,
    cutting::{Coding, Grid, cut_out},
    error::{Error, Result},
    gain::Headroom,
    levels::halvings,
    look::{Looked, look},
    moving::{Frame, Moving},
    outside::{
        Call, Cut, Playing, Seen, Wanted, first_preview, made_small, made_small_outside,
        made_until_left_by, makes_pictures, makes_pictures_by, preview, preview_of, read_outside,
        seen, warms_up,
    },
    parts::said_in_a_png,
    preview::Small,
    read::{decoded, opened, read},
    round::round,
    shot::{Shot, Taken, shot, shot_in},
    turn::Side,
    turning::{turn_the_file, written_like},
    written::{Format, write_a_png, write_an_opaque_png},
};

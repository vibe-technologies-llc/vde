mod document;
mod format;
mod former;
mod manners;
mod needle;
mod one_byte;
mod rope;
mod rows;
mod span;
mod walking;

pub use crate::{
    document::{Action, Document, Dropped, Selection, Snapshot},
    format::{
        Encoding, Ending, Error, Format, Result, decoded, decoded_as, encoded, first_unwritable,
        is_of_another_encoding,
    },
    former::{Differing, Former},
    manners::{Indentation, Manners},
    needle::{Needle, Tally},
    one_byte::OneByte,
    rope::{Change, Rope},
    rows::{Advances, Piece, Row, Rows},
    span::{TabStop, advanced},
};

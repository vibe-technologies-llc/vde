mod apart;
mod error;
mod kind;
mod made;
mod names;
mod packing;
mod parts;
mod plain;
#[cfg(test)]
mod scratch;
mod seven;
mod skipping;
mod streams;
mod tar;
#[cfg(test)]
mod tests;
mod tree;
mod twice;
mod unpacking;
mod watching;
mod whole;
mod zipped;
mod zstd;

pub fn zstd_compressed(bytes: &[u8], level: Level) -> Vec<u8> {
    let effort = match level {
        Level::Fast => zstd::Effort::FAST,
        Level::Normal => zstd::Effort::NORMAL,
        Level::Small => zstd::Effort::SMALL,
    };

    zstd::compressed(bytes, effort)
}

pub use crate::{
    apart::{list_apart, reads_apart},
    error::{Error, Result},
    kind::Kind,
    made::made_at,
    names::name_without_ending,
    packing::{Change, Format, Level, Packing, edit, pack, pack_with},
    parts::{Part, parts_of_a_zip},
    skipping::{Skips, Weighed, weighed},
    streams::unzipped,
    tree::{LeftOut, Limits, Top, Unpacked, Why},
    unpacking::{
        Listed, Owner, Reading, Sort, list, list_each, list_each_in, opened, poured_from,
        read_entries, read_entries_in, test, unpack, unpack_chosen,
    },
    watching::{Unwatched, Watching},
    whole::{is_a_first_part, name_without_a_number, parts_of},
};

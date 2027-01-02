mod compress;
mod counting;
mod pane;
mod remembered;
#[cfg(test)]
mod tests;
mod view;
mod words;

pub use crate::{
    compress::{Compress, Order, Part, PartSize, Said, Then, name_for},
    view::{Art, kind_of},
};

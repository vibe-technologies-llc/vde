mod desktop;
mod groves;
mod popup;
mod share;
mod spread;
mod standing;
mod tile;
mod tree;
mod window;

pub use crate::{
    desktop::{Desktop, Order, whole_within, with_its_bar_in_reach},
    groves::Root,
    popup::{Along, Rules, Toward},
    spread::spread,
    standing::{Beside, Stand, Standing, stood},
    tile::{NoTile, Span, Split, Step, Tile},
    tree::{NoPath, Path, Spot, Tree},
    window::{Placement, Window, WindowId},
};

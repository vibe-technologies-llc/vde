mod chosen;
mod clock;
mod items;
mod pace;
mod playing;
mod quick;
mod words;

use vde_config::Panel;
use vde_core::Edge;

pub use self::{
    chosen::{key_of, part_called},
    clock::clock,
    items::{
        Own, icon_of, icon_of_an_own, icon_of_the_arrow, name_of, name_of_an_own, own_tile,
        pressed, running, shows_the_title,
    },
    pace::Pace,
    playing::{Press, Song, music},
    quick::{icon_of_a_part, icon_of_a_tile, name_of_a_part, name_of_a_tile, place_of_a_tile},
};

pub const fn is_upright(taskbar: &Panel) -> bool {
    matches!(taskbar.edge, Edge::Left | Edge::Right)
}

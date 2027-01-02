mod chosen;
mod clock;
mod items;
mod pace;
mod playing;
mod words;

use vde_config::Panel;
use vde_core::Edge;

pub use self::{
    chosen::Chosen,
    clock::clock,
    items::{
        Own, icon_of, icon_of_an_own, icon_of_the_arrow, name_of, name_of_an_own, own_tile,
        pressed, running, shows_the_title_of,
    },
    pace::Pace,
    playing::{Press, Song, music},
};

pub const fn is_upright(taskbar: &Panel) -> bool {
    matches!(taskbar.edge, Edge::Left | Edge::Right)
}

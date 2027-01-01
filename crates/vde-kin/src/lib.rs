mod game;
mod kin;
mod naming;

pub use crate::{
    game::was_begun_as_a_game,
    kin::{Keeper, Kin, Known, Process, Session, who_is},
    naming::{APP_IMAGE, FLATPAK, SCRIPT, is_the_portal, of_a_command, of_a_process, sandbox_of},
};

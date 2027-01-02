use vde_config::taskbar::{Player, PlayerButtons};
use vde_core::Picture;
use vde_toolkit::{Music, Square, widgets::Icon};

use crate::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Previous,
    PlayOrPause,
    Next,
}

#[derive(Clone, Debug)]
pub struct Song {
    pub title: String,
    pub cover: Option<Picture>,
    pub is_playing: bool,
    pub has_a_previous: bool,
    pub has_a_next: bool,
}

pub fn music<M>(
    song: Song,
    look: &Player,
    leaf: &'static str,
    means: impl Fn(Press) -> M,
) -> Music<M> {
    let button = |icon, can: bool, press, told: &str| Square {
        icon,
        means: can.then(|| means(press)),
        told: told.to_owned(),
    };
    let (icon, told) = if song.is_playing {
        (Icon::Paused, words::pause())
    } else {
        (Icon::Playing, words::play())
    };

    let play = button(icon, true, Press::PlayOrPause, told);

    let buttons = match look.buttons {
        PlayerButtons::PlayAndPause => vec![play],

        PlayerButtons::All => vec![
            button(
                Icon::Backward,
                song.has_a_previous,
                Press::Previous,
                words::one_before(),
            ),
            play,
            button(
                Icon::Forward,
                song.has_a_next,
                Press::Next,
                words::next_one(),
            ),
        ],
    };

    Music {
        cover: song.cover,
        title: look.shows_the_title.then(|| song.title.clone()),
        told: song.title,
        leaf,
        buttons,
        menu: None,
        carried: None,
    }
}

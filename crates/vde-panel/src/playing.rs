use std::time::{Duration, Instant};

use vde_core::Picture;
use vde_status::{Play, Playing, Timeline};
use vde_taskbar::{Press, Song};
use vde_toolkit::{
    Area, Element, Music, Named, Quick, Room, Seek, Square, Tone, Wide,
    config::taskbar::Player as PlayerLook, in_a_card, widgets::Icon,
};

use crate::{
    Message,
    faces::{Drawing, Faces},
    quick, words,
};

const APART: u16 = 12;
const BUTTON: f32 = 30.0;
const BETWEEN_BUTTONS: f32 = 2.0;

pub struct Block<'a> {
    pub current: &'a Playing,
    pub all: &'a [Playing],
    pub sought: Option<&'a Sought>,
    pub faces: Option<&'a Faces>,
    pub now: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sought {
    pub player: String,
    pub to: Duration,
    pub at: Instant,
}

impl Block<'_> {
    pub fn view(&self) -> Element<Message> {
        const ABOVE_THE_POSITION: f32 = 6.0;
        const ABOVE_THE_OTHERS: f32 = 14.0;
        const BETWEEN_THE_OTHERS: f32 = 6.0;
        const AROUND: Room = Room {
            before: 4.0,
            after: 4.0,
            above: 2.0,
            below: 4.0,
        };
        const TALLEST: f32 = 126.0;

        let position = self
            .position()
            .map(|position| [Element::gap(ABOVE_THE_POSITION), position]);
        let current = std::iter::once(self.head()).chain(position.into_iter().flatten());
        let others: Vec<Element<Message>> = self
            .all
            .iter()
            .filter(|playing| playing.player != self.current.player)
            .flat_map(|playing| [Element::gap(BETWEEN_THE_OTHERS), self.row_of(playing)])
            .skip(1)
            .collect();
        let room = if others.is_empty() {
            AROUND
        } else {
            Room {
                below: 0.0,
                ..AROUND
            }
        };
        let others = (!others.is_empty()).then(|| {
            [
                Element::gap(ABOVE_THE_OTHERS),
                Element::no_taller_than(TALLEST, "players", Element::stacked(others)),
            ]
        });

        Element::with_room(
            room,
            Element::stacked(current.chain(others.into_iter().flatten()).collect()),
        )
    }

    fn head(&self) -> Element<Message> {
        const COVER: f32 = 46.0;
        const CORNER: f32 = 7.0;
        const SIGN: f32 = 22.0;

        let playing = self.current;
        let cover = picture_of(playing, self.faces).map_or_else(
            || in_the_middle_of(COVER, in_a_card::sign_of(SIGN, Icon::Music, Tone::Faint)),
            |cover| Quick::Rounded(CORNER, Element::Picture(cover, COVER)).into(),
        );

        Element::apart(
            APART,
            vec![
                cover,
                named(&playing.title, who_plays(playing), true),
                transport(playing),
            ],
        )
    }

    fn position(&self) -> Option<Element<Message>> {
        let playing = self.current;
        let timeline = self.timeline()?;

        let at = timeline.at(self.now, playing.is_playing);
        let player = playing.player.clone();
        let length = timeline.length;

        let sought = timeline.can_be_dragged().then(|| {
            let sought: vde_toolkit::Turned<Message, f64> = std::rc::Rc::new(move |share| {
                let to = length.mul_f64(share.clamp(0.0, 1.0));

                Message::Quick(quick::Asked::Seek(player.clone(), to))
            });

            sought
        });

        Some(
            Quick::Seek(Seek {
                gone: clock(at),
                whole: clock(length),
                share: at.as_secs_f64() / length.as_secs_f64(),
                sought,
            })
            .into(),
        )
    }

    fn timeline(&self) -> Option<Timeline> {
        let timeline = self.current.timeline.clone()?;
        let sought = self
            .sought
            .filter(|sought| sought.player == self.current.player)
            .filter(|sought| sought.at > timeline.since());

        Some(match sought {
            Some(sought) => timeline.moved_to(sought.to, sought.at),
            None => timeline,
        })
    }

    fn row_of(&self, playing: &Playing) -> Element<Message> {
        const COLUMN: f32 = 46.0;
        const COVER: f32 = 34.0;
        const CORNER: f32 = 6.0;
        const SIGN: f32 = 18.0;
        const TALL: f32 = 38.0;

        let choose = Message::Quick(quick::Asked::ChoosePlayer(playing.player.clone()));
        let cover = picture_of(playing, self.faces).map_or_else(
            || in_a_card::sign_of(SIGN, Icon::Music, Tone::Faint),
            |cover| Quick::Rounded(CORNER, Element::Picture(cover, COVER)).into(),
        );
        let (icon, told) = play_or_pause(playing);

        let turned = Square {
            icon,
            means: Some(Message::Play(playing.player.clone(), Play::PlayOrPause)),
            told: told.to_owned(),
        };
        let below_the_pause = Room {
            after: BUTTON + BETWEEN_BUTTONS,
            ..Room::default()
        };

        let row = Element::apart(
            APART,
            vec![
                in_the_middle_of(COLUMN, cover),
                named(&playing.title, &playing.program, false),
                Element::with_room(below_the_pause, Quick::Squares(BUTTON, vec![turned]).into()),
            ],
        );

        Area {
            least: TALL,
            means: Some(choose),
            ..Area::of(format!("player {}", playing.player), row)
        }
        .into()
    }
}

fn who_plays(playing: &Playing) -> &str {
    if playing.by.is_empty() && playing.title != playing.program {
        &playing.program
    } else {
        &playing.by
    }
}

fn named(title: &str, by: &str, is_bold: bool) -> Element<Message> {
    Quick::Named(Named {
        name: title.to_owned(),
        about: by.to_owned(),
        is_bold,
    })
    .into()
}

fn in_the_middle_of(wide: f32, inner: Element<Message>) -> Element<Message> {
    Area {
        wide: Wide::Fixed(wide),
        ..Area::of("cover", Element::middle(inner))
    }
    .into()
}

fn play_or_pause(playing: &Playing) -> (Icon, &'static str) {
    if playing.is_playing {
        (Icon::Paused, words::pause())
    } else {
        (Icon::Playing, words::play())
    }
}

pub fn cover_of(playing: &Playing) -> Option<Drawing> {
    Some(Drawing {
        name: playing.cover.clone()?,
        folder: None,
    })
}

pub fn music(playing: &Playing, look: &PlayerLook, faces: Option<&Faces>) -> Music<Message> {
    let song = Song {
        title: playing.title.clone(),
        cover: picture_of(playing, faces),
        is_playing: playing.is_playing,
        has_a_previous: playing.has_a_previous,
        has_a_next: playing.has_a_next,
    };

    vde_taskbar::music(song, look, quick::NAME, |press| {
        let play = match press {
            Press::Previous => Play::Previous,
            Press::PlayOrPause => Play::PlayOrPause,
            Press::Next => Play::Next,
        };

        Message::Play(playing.player.clone(), play)
    })
}

fn transport(playing: &Playing) -> Element<Message> {
    let button = |icon, play, can: bool, told: &str| Square {
        icon,
        means: can.then(|| Message::Play(playing.player.clone(), play)),
        told: told.to_owned(),
    };
    let (icon, says) = play_or_pause(playing);

    Quick::Squares(
        BUTTON,
        vec![
            button(
                Icon::Backward,
                Play::Previous,
                playing.has_a_previous,
                words::one_before(),
            ),
            button(icon, Play::PlayOrPause, true, says),
            button(
                Icon::Forward,
                Play::Next,
                playing.has_a_next,
                words::next_one(),
            ),
        ],
    )
    .into()
}

fn picture_of(playing: &Playing, faces: Option<&Faces>) -> Option<Picture> {
    let faces = faces?;

    cover_of(playing)
        .and_then(|cover| faces.drawn(&cover))
        .or_else(|| program_picture(playing, Some(faces)))
}

fn program_picture(playing: &Playing, faces: Option<&Faces>) -> Option<Picture> {
    faces?.of(playing.icon.as_deref()?)?.picture.clone()
}

pub fn clock(time: Duration) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;

    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / HOUR, seconds % HOUR / MINUTE, seconds % MINUTE);

    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

use std::time::{Duration, Instant};

use vde_core::Picture;
use vde_status::{Play, Playing, Timeline};
use vde_toolkit::{
    Chip, Element, Mark, Music, Quick, Row, RowEnd, Seek, Square, Text, Tone,
    widgets::{Icon, Size},
};

use crate::{
    Message,
    faces::{Drawing, Faces},
    quick, words,
};

pub struct Block<'a> {
    pub current: &'a Playing,
    pub all: &'a [Playing],
    pub shows_all: bool,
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
        const AROUND: f32 = 8.0;

        let parts = [Some(self.head()), self.position(), self.others()];

        Quick::Boxed(Element::stacked(
            parts
                .into_iter()
                .flatten()
                .flat_map(|part| [Element::gap(AROUND), part])
                .skip(1)
                .collect(),
        ))
        .into()
    }

    fn head(&self) -> Element<Message> {
        const COVER: f32 = 48.0;
        const WIDEST_NAME: f32 = 156.0;

        let playing = self.current;
        let by = if playing.by.is_empty() && playing.title != playing.program {
            &playing.program
        } else {
            &playing.by
        };

        let named = Element::close(vec![
            Element::Text(Text {
                text: playing.title.clone(),
                is_bold: true,
                ..Text::default()
            }),
            Element::Text(Text {
                text: by.clone(),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]);
        let cover = picture_of(playing, self.faces).map_or_else(
            || Element::icon(Icon::Music, None),
            |cover| Quick::Rounded(7.0, Element::Picture(cover, COVER)).into(),
        );

        Element::row(vec![
            cover,
            Element::at_most(WIDEST_NAME, named),
            Element::Spread,
            transport(playing),
        ])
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

    fn others(&self) -> Option<Element<Message>> {
        let others = self.all.len().checked_sub(1).filter(|others| *others > 0)?;

        if self.shows_all {
            let rows = self.all.iter().map(|playing| self.row_of(playing));

            return Some(Element::close(rows.collect()));
        }

        const SIDE: f32 = 13.0;

        let program = Element::toned(&self.current.program, Tone::Faint);
        let icon =
            program_picture(self.current, self.faces).map(|icon| Element::Picture(icon, SIDE));
        let more = words::more_players(others);
        let unfold = Chip {
            after: Some(Icon::Down),
            is_flat: true,
            tone: Tone::Faint,
            ..Chip::of(more, Message::Quick(quick::Asked::ShowPlayers(true)))
        };

        Some(Element::row(
            icon.into_iter()
                .chain([program, Element::Spread, Quick::Chip(unfold).into()])
                .collect(),
        ))
    }

    fn row_of(&self, playing: &Playing) -> Element<Message> {
        const COVER: f32 = 30.0;
        const PROGRAM: f32 = 18.0;

        let is_current = playing.player == self.current.player;
        let lead = if is_current {
            program_picture(playing, self.faces).map(|picture| Mark::Picture(picture, PROGRAM))
        } else {
            picture_of(playing, self.faces).map(|picture| Mark::Picture(picture, COVER))
        };
        let (name, about, end, means) = if is_current {
            (
                playing.program.clone(),
                String::new(),
                RowEnd::Icon(Icon::Check),
                quick::Asked::ShowPlayers(false),
            )
        } else {
            let play = Message::Play(playing.player.clone(), Play::PlayOrPause);
            let about = if playing.is_playing {
                words::now_playing(&playing.program)
            } else {
                words::now_paused(&playing.program)
            };

            (
                playing.title.clone(),
                about,
                RowEnd::Play(play),
                quick::Asked::ChoosePlayer(playing.player.clone()),
            )
        };

        Quick::Row(Row {
            lead: lead.or(Some(Mark::Icon(Icon::Music))),
            about,
            end,
            is_chosen: is_current,
            means: Some(Message::Quick(means)),
            ..Row::of(Icon::Music, name)
        })
        .into()
    }
}

pub fn cover_of(playing: &Playing) -> Option<Drawing> {
    Some(Drawing {
        name: playing.cover.clone()?,
        folder: None,
    })
}

pub fn music(playing: &Playing, faces: Option<&Faces>) -> Music<Message> {
    let (icon, told) = if playing.is_playing {
        (Icon::Paused, words::pause())
    } else {
        (Icon::Playing, words::play())
    };

    Music {
        cover: picture_of(playing, faces),
        told: playing.title.clone(),
        leaf: quick::NAME,
        buttons: vec![
            Square {
                icon,
                means: Some(Message::Play(playing.player.clone(), Play::PlayOrPause)),
                told: told.to_owned(),
            },
            Square {
                icon: Icon::Forward,
                means: playing
                    .has_a_next
                    .then(|| Message::Play(playing.player.clone(), Play::Next)),
                told: words::next_one().to_owned(),
            },
        ],
        carried: None,
    }
}

fn transport(playing: &Playing) -> Element<Message> {
    const BUTTON: f32 = 32.0;

    let button = |icon, play, can: bool, told: &str| Square {
        icon,
        means: can.then(|| Message::Play(playing.player.clone(), play)),
        told: told.to_owned(),
    };
    let (icon, says) = if playing.is_playing {
        (Icon::Paused, words::pause())
    } else {
        (Icon::Playing, words::play())
    };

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

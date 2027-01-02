use vde_tether::{
    Few, Text,
    words::{
        self, Battery, Call, Clip, KeyPress, Link, NoticeAnswered, NoticeEnded, NoticePress,
        NoticePutAway, PlayerOrder, Playing, PlayingEnded, PointerButton, PointerMove, Ring,
        Scroll, Typed,
    },
};

use crate::{errors::PhoneError, ids::PictureId};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Word {
    Battery {
        percent: u8,
        is_charging: bool,
    },
    Clipboard {
        text: String,
    },
    Link {
        address: String,
    },
    NoticeShown {
        notice: Notice,
    },
    NoticeEnded {
        key: String,
    },
    NoticePressed {
        key: String,
        button: Option<u32>,
    },
    NoticeAnswered {
        key: String,
        button: u32,
        answer: String,
    },
    NoticePutAway {
        key: String,
    },
    Plays {
        player: Player,
    },
    PlayingEnded {
        key: String,
    },
    PlayerOrdered {
        key: String,
        command: PlayerCommand,
    },
    Ring {
        rings: bool,
    },
    PointerMoved {
        right: i32,
        down: i32,
    },
    PointerPressed {
        button: u32,
        is_down: bool,
    },
    Scrolled {
        right: i32,
        down: i32,
        is_over: bool,
    },
    KeyPressed {
        key: u32,
        is_down: bool,
    },
    Typed {
        text: String,
    },
    Call {
        is_on: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Notice {
    pub key: String,
    pub app_id: String,
    pub app_name: String,
    pub app_picture: Option<PictureId>,
    pub title: String,
    pub text: String,
    pub picture: Option<PictureId>,
    pub posted_at_ms: u64,
    pub can_be_put_away: bool,
    pub is_secret: bool,
    pub is_silent: bool,
    pub buttons: Vec<NoticeButton>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct NoticeButton {
    pub number: u32,
    pub label: String,
    pub answer_hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Player {
    pub key: String,
    pub name: String,
    pub state: PlayerState,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: Option<PictureId>,
    pub position_ms: Option<u64>,
    pub position_age_ms: u32,
    pub length_ms: Option<u64>,
    pub volume_percent: Option<u8>,
    pub can: Vec<PlayerPower>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PlayerState {
    Plays,
    Rests,
    Loads,
    Unknown,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, uniffi::Enum)]
pub enum PlayerPower {
    PlayOrPause,
    Play,
    Pause,
    Next,
    Previous,
    Stop,
    Seek,
    SetVolume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PlayerCommand {
    PlayOrPause,
    Play,
    Pause,
    Next,
    Previous,
    Stop,
    SeekTo { position_ms: u64 },
    SetVolume { percent: u8 },
}

const fn stands_for(power: PlayerPower) -> words::PlayerCommand {
    match power {
        PlayerPower::PlayOrPause => words::PlayerCommand::PlayOrPause,
        PlayerPower::Play => words::PlayerCommand::Play,
        PlayerPower::Pause => words::PlayerCommand::Pause,
        PlayerPower::Next => words::PlayerCommand::Next,
        PlayerPower::Previous => words::PlayerCommand::Previous,
        PlayerPower::Stop => words::PlayerCommand::Stop,
        PlayerPower::Seek => words::PlayerCommand::SeekTo,
        PlayerPower::SetVolume => words::PlayerCommand::SetVolume,
    }
}

const fn power_of(command: words::PlayerCommand) -> Option<PlayerPower> {
    Some(match command {
        words::PlayerCommand::PlayOrPause => PlayerPower::PlayOrPause,
        words::PlayerCommand::Play => PlayerPower::Play,
        words::PlayerCommand::Pause => PlayerPower::Pause,
        words::PlayerCommand::Next => PlayerPower::Next,
        words::PlayerCommand::Previous => PlayerPower::Previous,
        words::PlayerCommand::Stop => PlayerPower::Stop,
        words::PlayerCommand::SeekTo => PlayerPower::Seek,
        words::PlayerCommand::SetVolume => PlayerPower::SetVolume,
        words::PlayerCommand::Unknown => return None,
    })
}

impl PlayerCommand {
    fn split(self) -> (words::PlayerCommand, Option<u64>) {
        let (power, value) = match self {
            Self::PlayOrPause => (PlayerPower::PlayOrPause, None),
            Self::Play => (PlayerPower::Play, None),
            Self::Pause => (PlayerPower::Pause, None),
            Self::Next => (PlayerPower::Next, None),
            Self::Previous => (PlayerPower::Previous, None),
            Self::Stop => (PlayerPower::Stop, None),
            Self::SeekTo { position_ms } => (PlayerPower::Seek, Some(position_ms)),
            Self::SetVolume { percent } => (PlayerPower::SetVolume, Some(percent.into())),
        };

        (stands_for(power), value)
    }

    fn joined(command: words::PlayerCommand, value: Option<u64>) -> Option<Self> {
        Some(match power_of(command)? {
            PlayerPower::PlayOrPause => Self::PlayOrPause,
            PlayerPower::Play => Self::Play,
            PlayerPower::Pause => Self::Pause,
            PlayerPower::Next => Self::Next,
            PlayerPower::Previous => Self::Previous,
            PlayerPower::Stop => Self::Stop,
            PlayerPower::Seek => Self::SeekTo {
                position_ms: value?,
            },
            PlayerPower::SetVolume => Self::SetVolume {
                percent: value?.min(100) as u8,
            },
        })
    }
}

impl TryFrom<Word> for words::Word {
    type Error = PhoneError;

    fn try_from(word: Word) -> Result<Self, PhoneError> {
        Ok(match word {
            Word::Battery {
                percent,
                is_charging,
            } => Battery {
                percent: percent.min(100),
                is_charging,
            }
            .into(),

            Word::Clipboard { text } => Clip {
                text: Text::new(text)?,
            }
            .into(),

            Word::Link { address } => Link {
                address: Text::new(address)?,
            }
            .into(),

            Word::NoticeShown { notice } => words::Notice::try_from(notice)?.into(),

            Word::NoticeEnded { key } => NoticeEnded {
                key: Text::new(key)?,
            }
            .into(),

            Word::NoticePressed { key, button } => NoticePress {
                key: Text::new(key)?,
                button,
            }
            .into(),

            Word::NoticeAnswered {
                key,
                button,
                answer,
            } => NoticeAnswered {
                key: Text::new(key)?,
                button,
                answer: Text::new(answer)?,
            }
            .into(),

            Word::NoticePutAway { key } => NoticePutAway {
                key: Text::new(key)?,
            }
            .into(),

            Word::Plays { player } => Playing::try_from(player)?.into(),

            Word::PlayingEnded { key } => PlayingEnded {
                player: Text::new(key)?,
            }
            .into(),

            Word::PlayerOrdered { key, command } => {
                let (command, value) = command.split();

                PlayerOrder {
                    player: Text::new(key)?,
                    command,
                    value,
                }
                .into()
            }

            Word::Ring { rings } => Ring { rings }.into(),
            Word::PointerMoved { right, down } => PointerMove { right, down }.into(),
            Word::PointerPressed { button, is_down } => PointerButton { button, is_down }.into(),

            Word::Scrolled {
                right,
                down,
                is_over,
            } => Scroll {
                right,
                down,
                is_over,
            }
            .into(),

            Word::KeyPressed { key, is_down } => KeyPress { key, is_down }.into(),

            Word::Typed { text } => Typed {
                text: Text::new(text)?,
            }
            .into(),

            Word::Call { is_on } => Call { is_on }.into(),
        })
    }
}

impl TryFrom<Notice> for words::Notice {
    type Error = PhoneError;

    fn try_from(notice: Notice) -> Result<Self, PhoneError> {
        Ok(Self {
            key: Text::new(notice.key)?,
            app: Text::cut(&notice.app_name),
            app_id: Text::cut(&notice.app_id),
            app_picture: notice.app_picture.map(Into::into),
            title: Text::cut(&notice.title),
            text: Text::cut(&notice.text),
            posted_at_ms: notice.posted_at_ms,
            can_be_put_away: notice.can_be_put_away,
            is_secret: notice.is_secret,
            is_silent: notice.is_silent,
            picture: notice.picture.map(Into::into),
            buttons: Few::first(notice.buttons.into_iter().map(|button| words::Button {
                number: button.number,
                label: Text::cut(&button.label),
                answer_hint: button.answer_hint.map(|hint| Text::cut(&hint)),
            })),
        })
    }
}

impl TryFrom<Player> for Playing {
    type Error = PhoneError;

    fn try_from(player: Player) -> Result<Self, PhoneError> {
        Ok(Self {
            player: Text::new(player.key)?,
            name: Text::cut(&player.name),
            state: match player.state {
                PlayerState::Plays => words::PlayingState::Plays,
                PlayerState::Rests => words::PlayingState::Rests,
                PlayerState::Loads => words::PlayingState::Loads,
                PlayerState::Unknown => words::PlayingState::Unknown,
            },
            title: Text::cut(&player.title),
            artist: Text::cut(&player.artist),
            album: Text::cut(&player.album),
            art: player.art.map(Into::into),
            position_ms: player.position_ms,
            position_age_ms: player.position_age_ms,
            length_ms: player.length_ms,
            volume_percent: player.volume_percent,
            can: Few::first(player.can.into_iter().map(stands_for)),
        })
    }
}

impl Word {
    pub(crate) fn heard(word: words::Word) -> Option<Self> {
        Some(match word {
            words::Word::Battery(said) => Self::Battery {
                percent: said.percent.min(100),
                is_charging: said.is_charging,
            },
            words::Word::Clip(said) => Self::Clipboard {
                text: said.text.into_string(),
            },
            words::Word::Link(said) => Self::Link {
                address: said.address.into_string(),
            },
            words::Word::Notice(said) => Self::NoticeShown {
                notice: said.into(),
            },
            words::Word::NoticeEnded(said) => Self::NoticeEnded {
                key: said.key.into_string(),
            },
            words::Word::NoticePress(said) => Self::NoticePressed {
                key: said.key.into_string(),
                button: said.button,
            },
            words::Word::NoticeAnswered(said) => Self::NoticeAnswered {
                key: said.key.into_string(),
                button: said.button,
                answer: said.answer.into_string(),
            },
            words::Word::NoticePutAway(said) => Self::NoticePutAway {
                key: said.key.into_string(),
            },
            words::Word::Playing(said) => Self::Plays {
                player: said.into(),
            },
            words::Word::PlayingEnded(said) => Self::PlayingEnded {
                key: said.player.into_string(),
            },
            words::Word::PlayerOrder(said) => Self::PlayerOrdered {
                command: PlayerCommand::joined(said.command, said.value)?,
                key: said.player.into_string(),
            },
            words::Word::Ring(said) => Self::Ring { rings: said.rings },
            words::Word::PointerMove(said) => Self::PointerMoved {
                right: said.right,
                down: said.down,
            },
            words::Word::PointerButton(said) => Self::PointerPressed {
                button: said.button,
                is_down: said.is_down,
            },
            words::Word::Scroll(said) => Self::Scrolled {
                right: said.right,
                down: said.down,
                is_over: said.is_over,
            },
            words::Word::KeyPress(said) => Self::KeyPressed {
                key: said.key,
                is_down: said.is_down,
            },
            words::Word::Typed(said) => Self::Typed {
                text: said.text.into_string(),
            },
            words::Word::Call(said) => Self::Call { is_on: said.is_on },

            words::Word::Who(_)
            | words::Word::Offering(_)
            | words::Word::Taken(_)
            | words::Word::Arrived(_)
            | words::Word::Stopped(_)
            | words::Word::PictureWanted(_)
            | words::Word::Picture(_)
            | words::Word::BrowseWanted(_)
            | words::Word::BrowseRefused(_) => return None,
        })
    }
}

impl From<words::Notice> for Notice {
    fn from(notice: words::Notice) -> Self {
        Self {
            key: notice.key.into_string(),
            app_id: notice.app_id.into_string(),
            app_name: notice.app.into_string(),
            app_picture: notice.app_picture.map(Into::into),
            title: notice.title.into_string(),
            text: notice.text.into_string(),
            picture: notice.picture.map(Into::into),
            posted_at_ms: notice.posted_at_ms,
            can_be_put_away: notice.can_be_put_away,
            is_secret: notice.is_secret,
            is_silent: notice.is_silent,
            buttons: notice
                .buttons
                .into_vec()
                .into_iter()
                .map(|button| NoticeButton {
                    number: button.number,
                    label: button.label.into_string(),
                    answer_hint: button.answer_hint.map(Text::into_string),
                })
                .collect(),
        }
    }
}

impl From<Playing> for Player {
    fn from(playing: Playing) -> Self {
        Self {
            key: playing.player.into_string(),
            name: playing.name.into_string(),
            state: match playing.state {
                words::PlayingState::Plays => PlayerState::Plays,
                words::PlayingState::Rests => PlayerState::Rests,
                words::PlayingState::Loads => PlayerState::Loads,
                words::PlayingState::Unknown => PlayerState::Unknown,
            },
            title: playing.title.into_string(),
            artist: playing.artist.into_string(),
            album: playing.album.into_string(),
            art: playing.art.map(Into::into),
            position_ms: playing.position_ms,
            position_age_ms: playing.position_age_ms,
            length_ms: playing.length_ms,
            volume_percent: playing.volume_percent.map(|percent| percent.min(100)),
            can: playing.can.iter().copied().filter_map(power_of).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_tether::words;

    use super::{Notice, NoticeButton, Player, PlayerCommand, PlayerPower, PlayerState, Word};
    use crate::{errors::PhoneError, ids::PictureId};

    fn one_of_each() -> Vec<Word> {
        let key = || "a key".to_owned();
        let picture = PictureId(vde_tether::PictureId::of(b"a picture"));

        vec![
            Word::Battery {
                percent: 80,
                is_charging: true,
            },
            Word::Clipboard { text: key() },
            Word::Link { address: key() },
            Word::NoticeShown {
                notice: Notice {
                    key: key(),
                    app_id: "org.example.mail".to_owned(),
                    app_name: "Mail".to_owned(),
                    app_picture: Some(picture),
                    title: "Ada".to_owned(),
                    text: "See you at eight?".to_owned(),
                    picture: None,
                    posted_at_ms: 5,
                    can_be_put_away: true,
                    is_secret: false,
                    is_silent: true,
                    buttons: vec![NoticeButton {
                        number: 1,
                        label: "Answer".to_owned(),
                        answer_hint: Some("Message".to_owned()),
                    }],
                },
            },
            Word::NoticeEnded { key: key() },
            Word::NoticePressed {
                key: key(),
                button: Some(1),
            },
            Word::NoticeAnswered {
                key: key(),
                button: 1,
                answer: "Yes".to_owned(),
            },
            Word::NoticePutAway { key: key() },
            Word::Plays {
                player: Player {
                    key: key(),
                    name: "Music".to_owned(),
                    state: PlayerState::Plays,
                    title: "A song".to_owned(),
                    artist: "Ada".to_owned(),
                    album: "Songs".to_owned(),
                    art: Some(picture),
                    position_ms: Some(1),
                    position_age_ms: 2,
                    length_ms: Some(3),
                    volume_percent: Some(4),
                    can: vec![PlayerPower::Next, PlayerPower::Seek],
                },
            },
            Word::PlayingEnded { key: key() },
            Word::PlayerOrdered {
                key: key(),
                command: PlayerCommand::SeekTo { position_ms: 9 },
            },
            Word::Ring { rings: true },
            Word::PointerMoved { right: -1, down: 2 },
            Word::PointerPressed {
                button: 1,
                is_down: true,
            },
            Word::Scrolled {
                right: 0,
                down: -3,
                is_over: true,
            },
            Word::KeyPressed {
                key: 30,
                is_down: false,
            },
            Word::Typed { text: key() },
            Word::Call { is_on: true },
        ]
    }

    #[test]
    fn every_word_comes_out_as_it_went_in() {
        for word in one_of_each() {
            let told = words::Word::try_from(word.clone()).unwrap();

            assert_eq!(Word::heard(told), Some(word));
        }
    }

    #[test]
    fn a_long_title_is_cut_and_a_long_key_or_text_to_copy_is_refused() {
        let long = "ż".repeat(2 << 20);
        let [Word::NoticeShown { notice }, ..] = &one_of_each()[3..] else {
            panic!("the fourth is a notice");
        };

        let told = words::Word::try_from(Word::NoticeShown {
            notice: Notice {
                title: long.clone(),
                ..notice.clone()
            },
        });

        assert!(
            matches!(told, Ok(words::Word::Notice(notice)) if notice.title.as_str().len() == 1024)
        );

        for refused in [
            Word::Clipboard { text: long.clone() },
            Word::NoticeEnded { key: long },
        ] {
            assert!(matches!(
                words::Word::try_from(refused),
                Err(PhoneError::TooLong {
                    length: 4_194_304,
                    ..
                })
            ));
        }
    }
}

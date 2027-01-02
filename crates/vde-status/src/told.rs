use crate::{
    fingers::{Scan, Slip, Touched},
    security_keys::{KeyStands, Proves},
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Offers,
    Plain,
    Warns,
    Fails,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToldOfAReader {
    pub text: String,
    pub mood: Mood,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BesideThePassword {
    Nothing,
    Says(ToldOfAReader),
    OffersThePin { text: &'static str },
}

impl ToldOfAReader {
    fn of(text: impl Into<String>, mood: Mood) -> Self {
        Self {
            text: text.into(),
            mood,
        }
    }
}

impl Touched {
    pub fn told(self) -> Option<ToldOfAReader> {
        let (text, mood) = match self {
            Self::Silent | Self::Matched => return None,
            Self::Listening(Scan::Press) => (words::or_touch_the_reader(), Mood::Offers),
            Self::Listening(Scan::Swipe) => (words::or_swipe_a_finger(), Mood::Offers),
            Self::Slipped(Slip::Unread) => (words::finger_not_read(), Mood::Warns),
            Self::Slipped(Slip::TooShort) => (words::finger_too_short(), Mood::Warns),
            Self::Slipped(Slip::NotCentred) => (words::finger_not_centred(), Mood::Warns),
            Self::Slipped(Slip::StillThere) => (words::finger_lift_first(), Mood::Warns),
            Self::NotThatOne => (words::finger_not_that_one(), Mood::Fails),
            Self::GivenUp => (words::finger_given_up(), Mood::Fails),
        };

        Some(ToldOfAReader::of(text, mood))
    }
}

impl KeyStands {
    pub const fn takes_a_pin(self) -> bool {
        matches!(
            self,
            Self::WantsPin | Self::AwaitsOrWantsPin(_) | Self::WrongPin { .. }
        )
    }

    pub const fn is_at_its_pin(self) -> bool {
        self.takes_a_pin() || matches!(self, Self::TriesPin)
    }

    pub fn offers_its_pin_beside_a_touch(self) -> Option<&'static str> {
        matches!(self, Self::AwaitsOrWantsPin(_)).then(words::use_the_security_key)
    }

    pub fn beside_the_password(self) -> BesideThePassword {
        let (text, mood) = match self {
            Self::Silent | Self::Matched => return BesideThePassword::Nothing,

            Self::WantsPin | Self::WrongPin { .. } => {
                return BesideThePassword::OffersThePin {
                    text: words::use_the_security_key(),
                };
            }

            Self::Awaits(Proves::Touch)
            | Self::AwaitsOrWantsPin(Proves::Touch)
            | Self::TriesPin => (words::or_touch_the_security_key(), Mood::Offers),

            Self::Awaits(Proves::Finger) | Self::AwaitsOrWantsPin(Proves::Finger) => {
                (words::or_a_finger_on_the_security_key(), Mood::Offers)
            }

            Self::WrongFinger => (words::security_key_finger_wrong(), Mood::Fails),
            Self::BlockedUntilReplugged => (words::security_key_plug_in_again(), Mood::Warns),
            Self::Blocked => (words::security_key_blocked(), Mood::Fails),
            Self::MayBeACopy => (words::security_key_may_be_a_copy(), Mood::Fails),
            Self::NotBelieved => (words::security_key_not_believed(), Mood::Fails),
        };

        BesideThePassword::Says(ToldOfAReader::of(text, mood))
    }

    pub fn below_its_pin(self) -> Option<ToldOfAReader> {
        Some(match self {
            Self::TriesPin => ToldOfAReader::of(words::touch_the_security_key(), Mood::Plain),

            Self::WrongPin { left: 0 } => {
                ToldOfAReader::of(words::security_key_pin_wrong(), Mood::Fails)
            }

            Self::WrongPin { left } => {
                ToldOfAReader::of(words::security_key_pin_wrong_left(left), Mood::Fails)
            }

            _ => return None,
        })
    }

    pub fn name_of_its_pin() -> &'static str {
        words::security_key_pin()
    }

    pub fn back_to_the_password() -> &'static str {
        words::use_the_password()
    }
}

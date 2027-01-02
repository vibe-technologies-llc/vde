use std::{mem, path::PathBuf, time::Duration};

use postcard::experimental::serialized_size;
use serde::{Deserialize, Serialize};
use vde_core::Secret;

use crate::{hidden, wire::LONGEST};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum Request {
    Begin {
        user: String,
    },
    Answer(#[serde(with = "hidden")] Secret),
    Start {
        desktop: String,
    },
    Cancel,
    AsksForAChallenge {
        user: String,
    },
    Signed {
        which: usize,
        data: Vec<u8>,
        signature: Vec<u8>,
    },
    ReadsFingers {
        user: String,
    },
    LeavesFingers,
    WasTheFinger,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Reply {
    Ask {
        prompt: String,
        is_hidden: bool,
    },
    Granted,
    Refused(Refusal),
    Change {
        said: Vec<String>,
        prompt: String,
    },
    Changed {
        said: Vec<String>,
    },
    Unchanged {
        said: Vec<String>,
    },
    Starting,
    NoSuchDesktop,
    Cancelled,
    OutOfTurn,
    Challenge {
        challenge: [u8; 32],
        keys: Vec<String>,
    },
    ReadsFingers(FingerNews),
    Finger(FingerNews),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum FingerNews {
    Silent,
    Press,
    Swipe,
    Unread,
    TooShort,
    NotCentred,
    StillThere,
    NotThatOne,
    GivenUp,
    Matched,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Refusal {
    Wrong { again_in: Duration },
    TooSoon { again_in: Duration },
    MustChangeThePassword,
    HasExpired,
    CannotBeChecked,
    NotOffered,
    NotProven,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct WithoutAPassword {
    pub by_a_key: bool,
    pub by_a_finger: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Welcome {
    pub people: Vec<Guest>,
    pub desktops: Vec<Desktop>,
    pub last: Option<Ending>,
    pub takes_a_name: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Guest {
    pub name: String,
    pub called: String,
    pub picture: Option<PathBuf>,
    pub desktop: Option<String>,
    pub is_signed_in: bool,
    pub without_a_password: WithoutAPassword,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Desktop {
    pub id: String,
    pub name: String,
    pub speaks_x11: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Ending {
    pub user: String,
    pub desktop: String,
    pub ended_at_once: bool,
}

impl FingerNews {
    const TOLD: [(u8, Self); 10] = [
        (b'-', Self::Silent),
        (b'p', Self::Press),
        (b's', Self::Swipe),
        (b'u', Self::Unread),
        (b't', Self::TooShort),
        (b'c', Self::NotCentred),
        (b'h', Self::StillThere),
        (b'n', Self::NotThatOne),
        (b'g', Self::GivenUp),
        (b'm', Self::Matched),
    ];

    pub fn of(letter: u8) -> Option<Self> {
        Self::TOLD
            .into_iter()
            .find(|(known, _)| *known == letter)
            .map(|(_, news)| news)
    }

    pub fn letter(self) -> u8 {
        Self::TOLD
            .into_iter()
            .find(|(_, news)| *news == self)
            .map_or(b'-', |(letter, _)| letter)
    }
}

impl Welcome {
    #[must_use]
    pub fn that_fits(mut self) -> Self {
        const LENGTH_OF_A_COUNT: usize = 10;

        let people = mem::take(&mut self.people);
        let many = people.len();
        let without_them = serialized_size(&self).unwrap_or(LONGEST) + LENGTH_OF_A_COUNT;
        let mut left = LONGEST.saturating_sub(without_them);

        self.people = people
            .into_iter()
            .map(Guest::with_a_short_name)
            .map_while(|guest| {
                left = left.checked_sub(serialized_size(&guest).ok()?)?;
                Some(guest)
            })
            .collect();
        self.takes_a_name |= self.people.len() < many;
        self
    }
}

impl Guest {
    fn with_a_short_name(mut self) -> Self {
        const LONGEST_NAME: usize = 80;

        if let Some((end, _)) = self.called.char_indices().nth(LONGEST_NAME) {
            self.called.truncate(end);
            self.called.push('…');
        }

        self
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;

    use super::{FingerNews, Request};

    #[test]
    fn a_secret_is_never_written_out() {
        let request = Request::Answer(Secret::new("hunter2".to_owned()));

        assert!(!format!("{request:?}").contains("hunter2"));
    }

    #[test]
    fn each_letter_about_a_finger_means_one_thing_and_any_other_means_nothing() {
        let known: Vec<FingerNews> = (0..=u8::MAX)
            .filter_map(|letter| {
                FingerNews::of(letter).inspect(|news| assert_eq!(news.letter(), letter))
            })
            .collect();

        assert_eq!(known.len(), FingerNews::TOLD.len());
        assert_eq!(FingerNews::of(b'M'), None);
    }
}

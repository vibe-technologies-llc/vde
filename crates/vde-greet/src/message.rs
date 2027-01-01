use std::{mem, path::PathBuf, time::Duration};

use postcard::experimental::serialized_size;
use serde::{Deserialize, Serialize};
use vde_core::Secret;

use crate::{hidden, wire::LONGEST};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum Request {
    Begin { user: String },
    Answer(#[serde(with = "hidden")] Secret),
    Start { desktop: String },
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Reply {
    Ask { prompt: String, is_hidden: bool },
    Granted,
    Refused(Refusal),
    Change { said: Vec<String>, prompt: String },
    Changed { said: Vec<String> },
    Unchanged { said: Vec<String> },
    Starting,
    NoSuchDesktop,
    Cancelled,
    OutOfTurn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Refusal {
    Wrong { again_in: Duration },
    TooSoon { again_in: Duration },
    MustChangeThePassword,
    HasExpired,
    CannotBeChecked,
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

    use super::Request;

    #[test]
    fn a_secret_is_never_written_out() {
        let request = Request::Answer(Secret::new("hunter2".to_owned()));

        assert!(!format!("{request:?}").contains("hunter2"));
    }
}

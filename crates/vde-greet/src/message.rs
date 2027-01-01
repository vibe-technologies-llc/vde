use std::{path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};
use vde_core::Secret;

use crate::hidden;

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

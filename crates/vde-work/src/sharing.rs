use std::io;

use serde::{Deserialize, Serialize};

use crate::{
    asking::{Asked, answered_with},
    said::{heard, told},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Seen {
    Screen,
    Window,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ToShare {
    pub seen: Seen,
    pub id: String,
    pub name: String,
    pub about: String,
    pub program: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Sharing {
    pub title: String,
    pub program: String,
    pub all: Vec<ToShare>,
    pub takes_several: bool,
    pub can_be_remembered: bool,
    pub controls: u32,
    pub sends: u32,
    pub offers_a_region: bool,
    pub wants_the_clipboard: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SharedRegion {
    pub screen: usize,
    pub of: (i32, i32),
    pub at: (i32, i32),
    pub size: (i32, i32),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Shared {
    pub chosen: Vec<usize>,
    pub region: Option<SharedRegion>,
    pub is_remembered: bool,
    pub is_controlled: bool,
    pub has_the_clipboard: bool,
}

impl Sharing {
    pub const ASKED_BY: &str = "--share";
    pub const KEYBOARD: u32 = 1;
    pub const POINTER: u32 = 2;
    pub const TOUCH: u32 = 4;

    pub fn put(&self, asked: &Asked) -> io::Result<Option<Shared>> {
        self.put_to_one_who_has(None, asked)
    }

    pub fn put_to_one_who_has(
        &self,
        handed_over: Option<(&str, &str)>,
        asked: &Asked,
    ) -> io::Result<Option<Shared>> {
        const CONSENT: &str = "vde-consent";

        let mut told = Vec::new();

        self.told(&mut told)?;

        let answer = answered_with(
            CONSENT,
            [Self::ASKED_BY.to_owned()],
            handed_over,
            &told,
            asked,
        )?;

        Ok(answer.and_then(|answer| Shared::heard(answer.as_slice()).ok()))
    }

    pub fn heard(source: impl io::Read) -> io::Result<Self> {
        heard(source)
    }

    pub fn told(&self, to: impl io::Write) -> io::Result<()> {
        told(self, to)
    }
}

impl Shared {
    pub fn heard(source: impl io::Read) -> io::Result<Self> {
        heard(source)
    }

    pub fn told(&self, to: impl io::Write) -> io::Result<()> {
        told(self, to)
    }
}

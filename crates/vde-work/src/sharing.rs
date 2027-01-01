use std::io;

use serde::{Deserialize, Serialize};

use crate::{
    asking::{Asked, answered_by},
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
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Shared {
    pub chosen: Vec<usize>,
    pub is_remembered: bool,
    pub is_controlled: bool,
}

impl Sharing {
    pub const ASKED_BY: &str = "--share";
    pub const KEYBOARD: u32 = 1;
    pub const POINTER: u32 = 2;
    pub const TOUCH: u32 = 4;

    pub fn put(&self, asked: &Asked) -> io::Result<Option<Shared>> {
        const CONSENT: &str = "vde-consent";

        let mut told = Vec::new();

        self.told(&mut told)?;

        let answer = answered_by(CONSENT, [Self::ASKED_BY.to_owned()], &told, asked)?;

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

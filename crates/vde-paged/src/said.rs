use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use zeroize::Zeroizing;

use crate::{
    error::Trouble,
    seeking::{Hit, Needle},
};

pub const MOST_OF_A_SIDE: u32 = 4096;
const LARGEST_HEAD: u32 = 64 << 20;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum Tint {
    AsWritten,
    Dark { paper: [u8; 3], ink: [u8; 3] },
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct Cut {
    pub page: u32,
    pub whole: (u32, u32),
    pub from: (u32, u32),
    pub size: (u32, u32),
    pub tint: Tint,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum Job {
    Draw(Cut),
    Words(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Spot {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct Letter {
    pub letter: char,
    pub spot: Spot,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum Goal {
    Page { page: u32, top: Option<f32> },
    Address(String),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Link {
    pub spot: Spot,
    pub goal: Goal,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Words {
    pub letters: Vec<Letter>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Chapter {
    pub title: String,
    pub depth: u16,
    pub page: Option<u32>,
    pub top: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Opened {
    pub title: Option<String>,
    pub sizes: Vec<(f32, f32)>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Beginning {
    pub hands: u8,
    pub password: Zeroizing<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Seek {
    pub number: u64,
    pub needle: Needle,
    pub pages: Vec<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Said {
    Unlock(Zeroizing<String>),
    Wants { heard: u64, jobs: Vec<Job> },
    Seeks(Option<Seek>),
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Told {
    Locked,
    Unreadable(Trouble),
    Opened(Opened),
    Chapters(Vec<Chapter>),
    Begun(Job),
    Drawn(Cut),
    Words(u32, Words),
    Sought {
        number: u64,
        page: u32,
    },
    Found {
        number: u64,
        page: u32,
        hits: Vec<Hit>,
    },
}

impl Job {
    pub const fn page(&self) -> u32 {
        match self {
            Self::Draw(cut) => cut.page,
            Self::Words(page) => *page,
        }
    }
}

impl Cut {
    pub const fn bytes(&self) -> usize {
        self.size.0 as usize * self.size.1 as usize * 4
    }

    pub const fn can_be_drawn(&self) -> bool {
        const MOST_OF_A_WHOLE: u32 = 1 << 20;

        let (width, height) = self.size;
        let (across, down) = self.whole;
        let (left, top) = self.from;

        width > 0
            && height > 0
            && width <= MOST_OF_A_SIDE
            && height <= MOST_OF_A_SIDE
            && across <= MOST_OF_A_WHOLE
            && down <= MOST_OF_A_WHOLE
            && left < across
            && top < down
    }
}

impl Spot {
    pub const fn width(&self) -> f32 {
        self.right - self.left
    }

    pub const fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn holds(&self, (x, y): (f32, f32)) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub const fn with(&self, other: &Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

pub(crate) fn tells(out: &mut impl Write, head: &impl Serialize, body: &[u8]) -> io::Result<()> {
    let head = framed(head, body.len())?;

    out.write_all(&head)?;
    out.write_all(body)
}

pub(crate) fn framed(head: &impl Serialize, body: usize) -> io::Result<Zeroizing<Vec<u8>>> {
    let head = Zeroizing::new(postcard::to_stdvec(head).map_err(io::Error::other)?);
    let lengths = [head.len(), body].map(u32::try_from);
    let [Ok(length), Ok(body)] = lengths else {
        return Err(io::ErrorKind::InvalidInput.into());
    };

    let mut framed = Zeroizing::new(Vec::with_capacity(head.len() + 8));

    framed.extend_from_slice(&length.to_ne_bytes());
    framed.extend_from_slice(&body.to_ne_bytes());
    framed.extend_from_slice(&head);
    Ok(framed)
}

pub(crate) fn hears<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<Option<(T, u32)>> {
    let mut lengths = [0; 8];

    if from.read(&mut lengths[..1])? == 0 {
        return Ok(None);
    }

    from.read_exact(&mut lengths[1..])?;

    let [one, two, three, four, rest @ ..] = lengths;

    let (length, body) = (
        u32::from_ne_bytes([one, two, three, four]),
        u32::from_ne_bytes(rest),
    );

    if length > LARGEST_HEAD {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let mut head = Zeroizing::new(vec![0; length as usize]);

    from.read_exact(&mut head)?;

    let heard = postcard::from_bytes(&head).map_err(io::Error::other)?;

    Ok(Some((heard, body)))
}

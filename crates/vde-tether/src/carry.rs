mod folder;
mod frames;
mod giving;
mod paths;
mod system;
mod taking;

use std::{io, time::SystemTime};

use thiserror::Error;

pub(crate) use self::frames::CarryFrame;
pub use self::{
    folder::IntoFolder,
    giving::{Given, Giving, HeardGiving},
    paths::{FromPaths, gathered},
    taking::{Taking, Took},
};
use crate::{Garbled, words::StopReason};

pub const DEEPEST: usize = 32;
pub const MOST_ITEMS: usize = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: Vec<String>,
    pub kind: ItemKind,
    pub modified: Option<SystemTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    File { size: u64 },
    Folder,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reached {
    pub index: u32,
    pub offset: u64,
    pub bytes: u64,
}

pub trait Source: Send {
    fn open(&mut self, index: u32, item: &Item) -> io::Result<Box<dyn Reading>>;
}

pub trait Reading: Send {
    fn read_at(&mut self, at: u64, into: &mut [u8]) -> io::Result<usize>;
}

pub trait Destination: Send {
    fn reached(&mut self) -> io::Result<Reached>;

    fn begin(&mut self, index: u32, item: &Item) -> io::Result<Box<dyn Landing>>;

    fn ended(&mut self, index: u32, item: &Item, landing: Box<dyn Landing>) -> io::Result<()>;

    fn finish(&mut self) -> io::Result<Vec<String>>;

    fn abandon(&mut self) -> io::Result<()>;
}

pub trait Landing: Reading {
    fn write_at(&mut self, at: u64, bytes: &[u8]) -> io::Result<()>;

    fn cut_to(&mut self, length: u64) -> io::Result<()>;
}

#[derive(Debug, Error)]
pub enum Fault {
    #[error("item {index} cannot be read")]
    CannotBeRead {
        index: u32,
        #[source]
        source: io::Error,
    },
    #[error("item {index} was changed while it was sent")]
    Changed { index: u32 },
    #[error("item {index} cannot be written")]
    CannotBeWritten {
        index: u32,
        #[source]
        source: io::Error,
    },
    #[error("item {index} arrived spoilt again and again")]
    Spoilt { index: u32 },
    #[error("item {index} is not what was offered")]
    NotAsOffered { index: u32 },
    #[error("the other side cannot be understood: {0}")]
    Garbled(#[from] Garbled),
}

impl Item {
    pub const fn size(&self) -> u64 {
        match self.kind {
            ItemKind::File { size } => size,
            ItemKind::Folder => 0,
        }
    }
}

impl Fault {
    pub const fn reason(&self) -> StopReason {
        match self {
            Self::CannotBeRead { .. } => StopReason::CannotBeRead,
            Self::Changed { .. } => StopReason::Changed,
            Self::CannotBeWritten { .. } => StopReason::CannotBeWritten,
            Self::Spoilt { .. } => StopReason::Spoilt,
            Self::NotAsOffered { .. } | Self::Garbled(_) => StopReason::NotAsOffered,
        }
    }
}

#[cfg(test)]
mod tests;

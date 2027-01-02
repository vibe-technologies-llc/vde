use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use crate::sftp::{Answer, Opens, Room};

pub const TOP: u64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    Link,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct About {
    pub number: u64,
    pub kind: Kind,
    pub size: u64,
    pub mode: u16,
    pub read: u32,
    pub changed: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    Now,
    At(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub mode: Option<u32>,
    pub person: Option<u32>,
    pub group: Option<u32>,
    pub size: Option<u64>,
    pub read: Option<Moment>,
    pub changed: Option<Moment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replacing {
    Replaces,
    KeepsWhatIsThere,
    Swaps,
}

pub type Take<'a> = &'a mut dyn FnMut(&OsStr, u64, &About) -> bool;

pub trait Served: Send + Sync + 'static {
    fn looks_up(&self, folder: u64, name: &OsStr) -> Answer<About>;

    fn forgets(&self, number: u64, times: u64);

    fn tells(&self, number: u64, open: Option<u64>) -> Answer<About>;

    fn changes(&self, number: u64, open: Option<u64>, change: Change) -> Answer<About>;

    fn reads_a_link(&self, number: u64) -> Answer<PathBuf>;

    fn makes_a_folder(&self, folder: u64, name: &OsStr, mode: u32) -> Answer<About>;

    fn makes_a_file(&self, folder: u64, name: &OsStr, mode: u32) -> Answer<About>;

    fn makes_a_link(&self, folder: u64, name: &OsStr, target: &Path) -> Answer<About>;

    fn links(&self, number: u64, folder: u64, name: &OsStr) -> Answer<About>;

    fn removes_a_file(&self, folder: u64, name: &OsStr) -> Answer<()>;

    fn removes_a_folder(&self, folder: u64, name: &OsStr) -> Answer<()>;

    fn renames(&self, from: (u64, &OsStr), to: (u64, &OsStr), replacing: Replacing) -> Answer<()>;

    fn opens(&self, number: u64, opens: Opens) -> Answer<u64>;

    fn creates(&self, folder: u64, name: &OsStr, mode: u32, opens: Opens) -> Answer<(About, u64)>;

    fn reads(&self, open: u64, offset: u64, size: u32) -> Answer<Vec<u8>>;

    fn writes(&self, open: u64, offset: u64, data: &[u8]) -> Answer<u32>;

    fn flushes(&self, open: u64) -> Answer<()>;

    fn syncs(&self, open: u64) -> Answer<()>;

    fn closes(&self, open: u64) -> Answer<()>;

    fn copies(&self, from: (u64, u64), to: (u64, u64), length: u64) -> Answer<u64>;

    fn opens_a_folder(&self, number: u64) -> Answer<u64>;

    fn lists(&self, open: u64, offset: u64, is_counted: bool, take: Take) -> Answer<()>;

    fn closes_a_folder(&self, open: u64);

    fn measures(&self, number: u64) -> Answer<Room>;

    fn settles(&self);
}

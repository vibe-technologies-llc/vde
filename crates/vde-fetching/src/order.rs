use std::{fmt, path::PathBuf};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{Checksum, DownloadLimits, Source};

#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: Secret,
    pub domain: String,
    pub with_subdomains: bool,
    pub path: String,
    pub only_secure: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignIn {
    Password { user: String, password: Secret },
    Cookies(Vec<Cookie>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Clash {
    #[default]
    AddNumber,
    Replace,
    Ask,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClashAnswer {
    AddNumber,
    Replace,
    Rename(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Start {
    #[default]
    InTurn,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leftover {
    Keep,
    Delete,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum Priority {
    Skip,
    #[default]
    Usual,
    First,
}

#[derive(Clone, Debug)]
pub struct Order {
    pub source: Source,
    pub folder: PathBuf,
    pub name: Option<String>,
    pub clash: Clash,
    pub checksum: Option<Checksum>,
    pub sign_in: Option<SignIn>,
    pub referrer: Option<String>,
    pub limits: DownloadLimits,
    pub start: Start,
    pub files: Vec<Priority>,
}

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(Zeroizing::new(text.into()))
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret")
    }
}

impl Order {
    pub fn new(source: Source, folder: impl Into<PathBuf>) -> Self {
        Self {
            source,
            folder: folder.into(),
            name: None,
            clash: Clash::default(),
            checksum: None,
            sign_in: None,
            referrer: None,
            limits: DownloadLimits::default(),
            start: Start::default(),
            files: Vec::new(),
        }
    }
}

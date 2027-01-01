use std::{ffi::OsString, os::fd::OwnedFd, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Importance {
    Vital,
    Replaceable,
}

#[derive(Debug)]
pub struct Part {
    pub name: &'static str,
    pub program: PathBuf,
    pub arguments: Vec<OsString>,
    pub environment: Vec<(&'static str, OsString)>,
    pub importance: Importance,
    pub stdin: Option<OwnedFd>,
    pub own_socket: Option<PathBuf>,
}

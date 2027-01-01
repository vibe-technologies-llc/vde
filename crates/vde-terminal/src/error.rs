use std::{ffi::OsString, io, path::PathBuf};

use crate::errand::Refusal;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Toolkit(#[from] vde_toolkit::Error),

    #[error(transparent)]
    Programs(#[from] vde_programs::Error),

    #[error("no app opens links that begin with {scheme:?}")]
    NothingOpensLinks { scheme: String },

    #[error("no app opens folders")]
    NothingOpensFolders,

    #[error(transparent)]
    Settings(#[from] vde_toolkit::config::Error),

    #[error("{} could not be read", path.display())]
    NotRead { path: PathBuf, source: io::Error },

    #[error("{} could not be written", path.display())]
    NotWritten { path: PathBuf, source: io::Error },

    #[error("`{option}` is not an option of vde-terminal; see --help")]
    UnknownOption { option: String },

    #[error("`{option}` needs a folder behind it")]
    NoFolder { option: String },

    #[error("`{option}` needs a command behind it")]
    NoCommand { option: String },

    #[error("{argument:?} is one folder too many")]
    SecondFolder { argument: OsString },

    #[error("`{option}` needs a text behind it")]
    NoText { option: String },

    #[error("`{option}` needs the number of a tab behind it; see --list")]
    NoTab { option: String },

    #[error("`{one}` and `{other}` do not go together")]
    NotTogether { one: String, other: String },

    #[error("`{option}` goes with `{with}`; see --help")]
    OnlyWith {
        option: &'static str,
        with: &'static str,
    },

    #[error("no terminal is open")]
    NotRunning,

    #[error("the open terminal could not be asked")]
    NotAsked { source: io::Error },

    #[error("the open terminal is of another version")]
    NotUnderstood,

    #[error("the open terminal did not answer")]
    NoAnswer,

    #[error("there is no tab {tab}; see --list")]
    NoSuchTab { tab: u64 },

    #[error("the tab was closed before its command was done")]
    ClosedBefore,

    #[error(transparent)]
    Refused(Box<Refusal>),
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}

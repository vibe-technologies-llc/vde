use std::{io, path::PathBuf};

use crate::words;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", words::nothing_to_start(name))]
    NothingToStart { name: String },
    #[error("{}", words::needs_a_terminal(name))]
    NoTerminal { name: String },
    #[error("{}", words::no_terminal_found())]
    NoTerminalFound,
    #[error("{}", words::not_started(name, vde_words::reason(source)))]
    NotStarted {
        name: String,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::not_installed(name, program))]
    NotInstalled { name: String, program: String },
    #[error("{}", words::not_marked_as_a_program(name))]
    NotMarkedAsAProgram { name: String },
    #[error("{}", words::nothing_runs_it(name))]
    NothingRunsIt { name: String },
    #[error("{}", words::no_folder_for_settings())]
    NoFolderForSettings,
    #[error("{id:?} is no name of a program")]
    NotAnAppId { id: String },
    #[error("{id} is to begin with no command or one too long")]
    NotACommand { id: String },
    #[error("{}", words::not_written(path.display(), vde_words::reason(source)))]
    NotKept {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}

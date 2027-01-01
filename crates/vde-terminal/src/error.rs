use std::ffi::OsString;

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

    #[error("`{option}` is not an option of vde-terminal; see --help")]
    UnknownOption { option: String },

    #[error("`{option}` needs a folder behind it")]
    NoFolder { option: String },

    #[error("`{option}` needs a command behind it")]
    NoCommand { option: String },

    #[error("{argument:?} is one folder too many")]
    SecondFolder { argument: OsString },
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}

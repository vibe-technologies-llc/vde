use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("it was not said what leave is asked for")]
    NotAsked {
        #[source]
        source: io::Error,
    },
    #[error("this program does not know where it lies")]
    NotFound {
        #[source]
        source: io::Error,
    },
    #[error("no browser is installed")]
    NoBrowser,
    #[error("the browser does not open")]
    NotOpened {
        #[from]
        source: vde_programs::Error,
    },
    #[error(transparent)]
    Toolkit(#[from] vde_toolkit::Error),
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}

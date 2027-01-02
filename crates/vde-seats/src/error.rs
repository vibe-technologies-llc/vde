pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("it reads the fingers of one person, or answers on the bus when nothing is said")]
    SaidNothingKnown,
    #[error("other programs cannot ask for the login screen on the bus")]
    NotOffered {
        #[source]
        source: Box<zbus::Error>,
    },
    #[error("who asked for a finger hears nothing any longer")]
    AskerIsGone {
        #[source]
        source: std::io::Error,
    },
    #[error("this process would stay when who began it ends")]
    Unbound {
        #[source]
        source: std::io::Error,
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

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("`{text}` is not a color written as #rrggbb")]
    NotAColour { text: String },
    #[error("`{text}` is not a key with what is held, such as ctrl+shift+c")]
    NotAChord { text: String },
    #[error("`{text}` is nothing to hold, such as ctrl+super")]
    NothingToHold { text: String },
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}

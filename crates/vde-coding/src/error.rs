pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("no film is {width} by {height}")]
    NoSuchSize { width: i32, height: i32 },
    #[error("a plane of a picture holds {found} bytes and not {wanted}")]
    OtherLength { wanted: usize, found: usize },
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}

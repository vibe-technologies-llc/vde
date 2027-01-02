pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("no chance could be drawn")]
    NoChance {
        #[source]
        source: getrandom::Error,
    },
    #[error("the security key left out {what}")]
    Missing { what: &'static str },
    #[error("the security key offered a point that is on no curve")]
    BadPoint,
    #[error("the answer was made for another place than the lock")]
    OtherPlace,
    #[error("the security key did not say that it was touched")]
    NobodyThere,
    #[error("the security key did not say that it knows who holds it")]
    NotVerified,
    #[error("the security key counts {told}, which is no more than {kept} before")]
    OldCount { kept: u32, told: u32 },
    #[error("the answer is not signed by the key that was kept")]
    NotSigned,
    #[error("the security key answered with another key than was asked for")]
    OtherKey,
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}

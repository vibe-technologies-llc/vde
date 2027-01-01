use std::io;

use crate::{cbor::Broken, ctap::Status};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the security key could not be written to")]
    NotSent {
        #[source]
        source: io::Error,
    },
    #[error("the security key could not be read")]
    NotHeard {
        #[source]
        source: io::Error,
    },
    #[error("the security key is gone")]
    Gone,
    #[error("the security key did not answer in time")]
    NoAnswerInTime,
    #[error("the security key was not waited for any longer")]
    CalledOff,
    #[error("the security key sent a report of {length} bytes")]
    ReportCutShort { length: usize },
    #[error("the security key announced an answer of {length} bytes")]
    AnswerTooLong { length: usize },
    #[error("the security key sent part {got} where part {expected} was due")]
    OutOfOrder { expected: u8, got: u8 },
    #[error("the security key refused the line with code {code}")]
    LineRefused { code: u8 },
    #[error("this is no security key of the second version of the protocol")]
    TooOld,
    #[error("what the security key said cannot be read")]
    Broken(#[from] Broken),
    #[error("the security key left out {what}")]
    Missing { what: &'static str },
    #[error("the security key answered {0:?}")]
    Said(Status),
    #[error("no chance could be drawn")]
    NoChance {
        #[source]
        source: getrandom::Error,
    },
    #[error("the security key offered a point that is on no curve")]
    BadPoint,
    #[error("the security key sealed {length} bytes, which is no whole number of blocks")]
    BadSeal { length: usize },
    #[error("the security key knows no way to hear a PIN that is known here")]
    NoPinProtocol,
    #[error("a PIN of {length} bytes cannot be right")]
    PinOfNoLength { length: usize },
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

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum Trouble {
    #[error("the file is damaged or no PDF document")]
    Damaged,
    #[error("the document is locked in a way that is not known")]
    LockedInAnUnknownWay,
    #[error("the document has {bytes} bytes, more than the {most} that are read")]
    TooLarge { bytes: u64, most: u64 },
    #[error("the document has no pages")]
    WithoutPages,
    #[error("the process that reads the document could not be started or ended early")]
    Broke,
}

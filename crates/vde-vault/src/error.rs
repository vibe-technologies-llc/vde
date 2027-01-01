use std::{io, path::PathBuf};

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{} cannot be read", path.display())]
    NotRead { path: PathBuf, source: io::Error },

    #[error("{} cannot be written", path.display())]
    NotWritten { path: PathBuf, source: io::Error },

    #[error("this is no vault")]
    NoVault,

    #[error("the vault is of version {version}, which only a newer VDE reads")]
    Newer { version: u8 },

    #[error("the front of the vault is not understood")]
    HeadNotUnderstood { source: serde_json::Error },

    #[error("what lies in the vault is not understood")]
    NotUnderstood { source: serde_json::Error },

    #[error("the vault could not be put into words")]
    NotWorded { source: serde_json::Error },

    #[error("nothing opens this vault in that way")]
    NoSuchLock,

    #[error("the key does not fit")]
    WrongKey,

    #[error("the key fits, but the vault was changed or damaged")]
    Damaged,

    #[error("the vault asks for {memory} KiB, {passes} passes and {lanes} lanes to make a key")]
    OddRecipe {
        memory: u32,
        passes: u32,
        lanes: u32,
    },

    #[error("the key could not be made")]
    KeyNotMade { source: argon2::Error },

    #[error("the system gives no randomness")]
    NoRandomness { source: getrandom::Error },

    #[error("nothing with the number {id} is kept")]
    NotKept { id: u64 },

    #[error("there is no keyring {ring}")]
    NoRing { ring: String },

    #[error("nobody keeps secrets at {}", path.display())]
    NobodyHome { path: PathBuf, source: io::Error },

    #[error("another program answers at {} in place of the keyring, so nothing was sent to it", path.display())]
    AnotherAtTheDoor { path: PathBuf },

    #[error("it cannot be told who answers at {}, so nothing was sent there", path.display())]
    DoorNotKnown { path: PathBuf },

    #[error("the line to the keeper of secrets broke")]
    LineBroke { source: io::Error },

    #[error("a message of {long} bytes is longer than any may be")]
    TooLong { long: usize },
}

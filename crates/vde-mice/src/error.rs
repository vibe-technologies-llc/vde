use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a hidraw device name")]
    NotADevice,
    #[error("device cannot be asked")]
    NotSupported,
    #[error("device is not a mouse")]
    NotAMouse,
    #[error("mouse is not found")]
    NotFound,
    #[error("mouse is asleep")]
    Asleep,
    #[error("mouse is busy")]
    Busy,
    #[error("mouse left in the middle")]
    Gone,
    #[error("mouse did not answer in time")]
    NoAnswerInTime,
    #[error("device flooded the line")]
    Flooded,
    #[error("device answered with nonsense")]
    BadAnswer,
    #[error("unsupported protocol version {major}.{minor}")]
    UnsupportedProtocol { major: u8, minor: u8 },
    #[error("device refused with protocol error {code:#04x}")]
    ProtocolError { code: u8 },
    #[error("mouse holds its own profile in onboard memory")]
    HeldByMouse,
    #[error("dpi {dpi} is outside what the mouse offers")]
    OutOfRange { dpi: u16 },
    #[error("dpi steps are invalid")]
    InvalidSteps,
    #[error("report rate {hz} Hz is not offered by the mouse")]
    NotARate { hz: u16 },
    #[error("mouse reported {read_back} after asking for {asked}")]
    NotConfirmed { asked: u16, read_back: u16 },
    #[error("mouse does not offer this feature")]
    FeatureNotSupported,
    #[error("device io failed: {0}")]
    Io(#[from] io::Error),
}

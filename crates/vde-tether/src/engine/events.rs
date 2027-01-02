use std::{fmt, io, net::SocketAddr, sync::Arc, time::Duration};

use thiserror::Error;
use zeroize::Zeroizing;

use crate::{
    PORT,
    coding::{Text, TooLong},
    kept::{Known, NotKept},
    keys::{NoChance, PictureId, PublicKey, TransferId},
    powers::{Power, Powers},
    pulse::Pace,
    words::{Kind, Offering, Refusal, StopReason, Word},
};

#[derive(Clone, Debug)]
pub struct Settings {
    pub name: Text<64>,
    pub kind: Kind,
    pub system: Text<64>,
    pub version: Text<32>,
    pub can: Powers,
    pub may: Powers,
    pub quick: Pace,
    pub slow: Pace,
    pub grace: Duration,
    pub port: u16,
    pub places: Option<Vec<SocketAddr>>,
    pub is_on_the_network: bool,
    pub code_lives: Duration,
}

impl Settings {
    pub const GRACE: Duration = Duration::from_millis(1500);
    pub const CODE_LIVES: Duration = Duration::from_mins(2);

    pub fn new(name: &str, kind: Kind) -> Self {
        Self {
            name: Text::cut(name),
            kind,
            system: Text::default(),
            version: Text::default(),
            can: Powers::all(),
            may: Powers::all(),
            quick: Pace::QUICK,
            slow: Pace::SLOW,
            grace: Self::GRACE,
            port: PORT,
            places: None,
            is_on_the_network: true,
            code_lives: Self::CODE_LIVES,
        }
    }
}

pub trait Store: Send + Sync + 'static {
    fn load(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>>;

    fn save(&self, bytes: &[u8]) -> io::Result<()>;
}

pub trait Listener: Send + Sync + 'static {
    fn happened(&self, event: Event);
}

impl<F: Fn(Event) + Send + Sync + 'static> Listener for F {
    fn happened(&self, event: Event) {
        self(event);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Paired {
        other: Known,
    },
    NotPaired {
        why: NotPaired,
    },
    CodeEnded {
        why: CodeEnded,
    },
    Near {
        other: PublicKey,
        is_fresh: bool,
    },
    Away {
        other: PublicKey,
    },
    Met {
        other: Known,
    },
    ForgottenBy {
        other: PublicKey,
    },
    Told {
        by: PublicKey,
        word: Word,
    },
    Offered {
        by: PublicKey,
        offer: Offering,
    },
    Carried {
        with: PublicKey,
        transfer: TransferId,
        bytes: u64,
        of: u64,
    },
    CarryEnded {
        with: PublicKey,
        transfer: TransferId,
        how: CarryEnded,
    },
    PictureArrived {
        by: PublicKey,
        picture: PictureId,
    },
    PictureMissed {
        by: PublicKey,
        picture: PictureId,
    },
    NotSaved {
        why: io::ErrorKind,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CarryEnded {
    Sent,
    Arrived { names: Vec<String> },
    RefusedByThem { why: Refusal },
    StoppedByThem { why: StopReason },
    StoppedHere { why: StopReason },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum CodeEnded {
    #[error("a phone was paired with it")]
    Used,
    #[error("it lived its time")]
    TooOld,
    #[error("somebody tried it with a wrong secret")]
    WrongTry,
    #[error("it was taken back")]
    TakenBack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum NotPaired {
    #[error("no address of the computer answers")]
    Unreachable,
    #[error("another computer answers at the addresses of the code")]
    OtherComputer,
    #[error("the code is too old, or was taken back")]
    CodeIsOver,
    #[error("another phone was paired with the code")]
    CodeIsUsed,
    #[error("the secret of the code is not the computer's")]
    WrongSecret,
    #[error("the computer is too old for this phone")]
    ComputerTooOld,
    #[error("the phone is too old for this computer")]
    PhoneTooOld,
    #[error("no more can be known here")]
    TooManyKnown,
    #[error("it was called off")]
    CalledOff,
}

#[derive(Debug, Error)]
pub enum CannotStart {
    #[error("what was kept cannot be loaded")]
    NotLoaded(#[source] io::Error),
    #[error("what was kept cannot be used")]
    NotKept(#[from] NotKept),
    #[error("nothing was kept yet, and only the app itself may begin it")]
    NothingKept,
    #[error("no identity could be made")]
    NoChance(#[from] NoChance),
    #[error("a new identity could not be kept")]
    NotSaved(#[source] io::Error),
    #[error("no thread could be begun")]
    NoThread(#[source] io::Error),
    #[error("no port can be listened at")]
    NoPort(#[source] io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum Refused {
    #[error("nobody with that key is known")]
    Unknown,
    #[error("the other side is away")]
    Away,
    #[error("the other side does not allow {power:?}")]
    NotAllowed { power: Power },
    #[error("too much waits to be sent already")]
    TooMuchWaits,
    #[error("that is longer than anything told here")]
    LongerThanAWord,
    #[error(transparent)]
    TooLong(#[from] TooLong),
    #[error("there are {free} bytes of room, and {needed} are needed")]
    NoRoom { free: u64, needed: u64 },
    #[error("no more can be known here")]
    TooManyKnown,
    #[error("no secret could be made")]
    NoChance,
    #[error("nothing is offered")]
    Nothing,
    #[error("no transfer of that number stands")]
    NoSuchTransfer,
    #[error("that transfer was answered already")]
    Answered,
    #[error("that is not an address")]
    NotAnAddress,
    #[error("it has stopped")]
    Stopped,
}

pub(crate) enum Job {
    Happened(Box<Event>),
    Save(Zeroizing<Vec<u8>>),
}

impl fmt::Debug for Job {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Happened(_) => "Happened(…)",
            Self::Save(_) => "Save(…)",
        })
    }
}

pub(crate) fn tell_all(
    jobs: &smol::channel::Receiver<Job>,
    listener: &dyn Listener,
    store: &Arc<dyn Store>,
) {
    while let Ok(job) = jobs.recv_blocking() {
        match job {
            Job::Happened(event) => listener.happened(*event),

            Job::Save(bytes) => {
                if let Err(error) = store.save(&bytes) {
                    tracing::warn!(%error, "what is known could not be kept");
                    listener.happened(Event::NotSaved { why: error.kind() });
                }
            }
        }
    }
}

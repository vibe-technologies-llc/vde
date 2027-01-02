use std::{fmt, io, path::PathBuf};

use crate::limits;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Already {
    Running,
    Stopped,
    Paused,
    NotPaused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    Pod,
    UserMapping,
    Secrets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    HeadLine,
    HeadLines,
    ChunkLine,
    Body,
    Depth,
    Entries,
    StreamedLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Garbled {
    StatusLine,
    Header,
    Length,
    Chunk,
    Json,
    Shape,
    Frame,
    Version,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("nothing answers at {}", socket.display())]
    NotThere {
        socket: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("not allowed to speak to {}", socket.display())]
    NotAllowed { socket: PathBuf },
    #[error("there is no container {name}")]
    NoSuchContainer { name: String },
    #[error("there is no image {name}")]
    NoSuchImage { name: String },
    #[error("there is no volume {name}")]
    NoSuchVolume { name: String },
    #[error("there is no network {name}")]
    NoSuchNetwork { name: String },
    #[error("there is no such command session")]
    NoSuchSession,
    #[error("it is so already: {0:?}")]
    AlreadySo(Already),
    #[error("the container is not running")]
    NotRunning,
    #[error("the container is running")]
    StillRunning,
    #[error("the name {name} is taken")]
    NameTaken { name: String },
    #[error("in use: {said}")]
    InUse { by: Vec<String>, said: String },
    #[error("the image was not fetched: {said}")]
    PullFailed { said: String },
    #[error("refused ({status}): {said}")]
    Refused { status: u16, said: String },
    #[error("the answer was cut off")]
    CutOff,
    #[error("no answer in time")]
    TooSlow,
    #[error("the answer was not understood: {0:?}")]
    NotUnderstood(Garbled),
    #[error("the answer was longer than is taken: {0:?}")]
    TooMuch(Bound),
    #[error(
        "it speaks version {theirs} of the interface, and {least} is the least that is understood"
    )]
    TooOld { theirs: String, least: String },
    #[error("it speaks no version below {theirs}, and {ours} is the newest that is understood")]
    TooNew { theirs: String, ours: String },
    #[error("there is no shell inside the container")]
    NoShell,
    #[error("the program {program} is not installed")]
    NoCommandLine { program: &'static str },
    #[error("the container cannot be made anew without losing a setting: {0:?}")]
    WouldLose(Lost),
    #[error("the container could not be made anew: {why}")]
    NotRemade {
        #[source]
        why: Box<Self>,
        left_as: Option<String>,
    },
    #[error("the socket of Podman could not be started: {said}")]
    NotStarted { said: String },
    #[error("speaking over the socket failed")]
    Io(#[source] io::Error),
}

#[derive(Clone, Debug)]
pub(crate) enum About {
    Nothing,
    Container(String),
    Image(String),
    Volume(String),
    Network(String),
    Session,
    Renaming { container: String, to: String },
    Creating { image: String, name: String },
}

impl fmt::Display for About {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing | Self::Session => Ok(()),
            Self::Container(name)
            | Self::Image(name)
            | Self::Volume(name)
            | Self::Network(name)
            | Self::Renaming { to: name, .. }
            | Self::Creating { name, .. } => formatter.write_str(name),
        }
    }
}

impl Error {
    pub(crate) fn from_io(source: io::Error) -> Self {
        match source.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Self::TooSlow,

            io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::BrokenPipe => Self::CutOff,

            _ => Self::Io(source),
        }
    }

    pub(crate) fn from_status(status: u16, said: String, about: &About) -> Self {
        let lower = said.to_lowercase();
        let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));

        if status == 404 {
            return Self::missing(status, said, about);
        }

        if status < 400 || !matches!(status, 400 | 409 | 500) {
            return Self::Refused { status, said };
        }

        if says(&["already paused", "is already in pause"]) {
            Self::AlreadySo(Already::Paused)
        } else if says(&["is not paused", "not paused, can't unpause"]) {
            Self::AlreadySo(Already::NotPaused)
        } else if says(&[
            "running or paused containers cannot be removed",
            "cannot remove a running container",
            "container is running: stop",
        ]) {
            Self::StillRunning
        } else if says(&[
            "can only kill running",
            "is not running",
            "can't pause",
            "container is stopped",
        ]) {
            Self::NotRunning
        } else if says(&[
            "unique constraint failed: containerconfig.name",
            "name is already in use",
        ]) || (matches!(about, About::Renaming { .. } | About::Creating { .. })
            && says(&["already in use"]))
        {
            Self::NameTaken {
                name: about.to_string(),
            }
        } else if says(&[
            "is in use",
            "is being used",
            "being used by",
            "has active endpoints",
            "has associated containers",
            "image is being used",
        ]) {
            Self::InUse {
                by: ids_named(&said),
                said,
            }
        } else {
            Self::Refused { status, said }
        }
    }

    fn missing(status: u16, said: String, about: &About) -> Self {
        match about {
            About::Container(name)
            | About::Renaming {
                container: name, ..
            } => Self::NoSuchContainer { name: name.clone() },

            About::Image(name) | About::Creating { image: name, .. } => {
                Self::NoSuchImage { name: name.clone() }
            }

            About::Volume(name) => Self::NoSuchVolume { name: name.clone() },
            About::Network(name) => Self::NoSuchNetwork { name: name.clone() },
            About::Session => Self::NoSuchSession,
            About::Nothing => Self::Refused { status, said },
        }
    }
}

fn ids_named(said: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();

    for word in said.split(|letter: char| !letter.is_ascii_alphanumeric()) {
        let is_an_id = word.len() >= 12 && word.bytes().all(|byte| byte.is_ascii_hexdigit());

        if is_an_id && !found.iter().any(|known| known == word) {
            found.push(word.to_owned());
        }

        if found.len() == limits::NAMED_IN_A_REFUSAL {
            break;
        }
    }

    found
}

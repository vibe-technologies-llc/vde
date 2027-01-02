use std::{os::unix::net::UnixStream, path::PathBuf, time::Duration};

use rustix::net::sockopt::socket_peercred;
use vde_greet::{Error, FromTheBus, NotShown, SEATS_DOOR, ToTheBus, Wire};

#[derive(Clone, Debug)]
pub struct LoginManager {
    path: PathBuf,
    owner: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum NotDone {
    #[error("the login manager is not reached")]
    NotReached {
        #[source]
        source: std::io::Error,
    },
    #[error("what answers as the login manager runs as {user} and is not believed")]
    NotBelieved { user: u32 },
    #[error("the login manager did not answer")]
    Unanswered(#[from] Error),
    #[error("{}", told_of(*.why))]
    Not { why: NotShown },
}

impl LoginManager {
    pub fn of_the_system() -> Self {
        const ROOT: u32 = 0;

        Self::at(PathBuf::from(SEATS_DOOR), ROOT)
    }

    pub const fn at(path: PathBuf, owner: u32) -> Self {
        Self { path, owner }
    }

    pub fn signed_in(&self) -> Vec<(u32, String)> {
        match self.asks(FromTheBus::AsksWho) {
            Ok(ToTheBus::SignedIn(signed_in)) => signed_in,
            _ => Vec::new(),
        }
    }

    pub fn shows_the_login_screen(&self, by: u32) -> Result<(), NotDone> {
        self.does(FromTheBus::WantsTheLoginScreen { by })
    }

    pub fn locks(&self, by: u32, on: Option<u32>) -> Result<(), NotDone> {
        self.does(FromTheBus::WantsTheLock { by, on })
    }

    fn does(&self, asked: FromTheBus) -> Result<(), NotDone> {
        match self.asks(asked)? {
            ToTheBus::Not(why) => Err(NotDone::Not { why }),
            ToTheBus::Done | ToTheBus::SignedIn(_) => Ok(()),
        }
    }

    fn asks(&self, asked: FromTheBus) -> Result<ToTheBus, NotDone> {
        const PATIENCE: Duration = Duration::from_secs(20);

        let not_reached = |source| NotDone::NotReached { source };
        let stream = UnixStream::connect(&self.path).map_err(not_reached)?;

        let user = socket_peercred(&stream)
            .map_err(|errno| not_reached(errno.into()))?
            .uid
            .as_raw();

        if user != self.owner {
            return Err(NotDone::NotBelieved { user });
        }

        stream
            .set_read_timeout(Some(PATIENCE))
            .map_err(not_reached)?;

        let mut wire = Wire::over(stream);

        wire.say(&asked)?;
        Ok(wire.hear()?)
    }
}

const fn told_of(why: NotShown) -> &'static str {
    match why {
        NotShown::NotLocked => "the session did not lock, so it is not left",
        NotShown::NotInFront => "only who sits in front of the screen can ask for this",
        NotShown::TooSoon => "this was asked for a moment ago",
        NotShown::NoFreeConsole => "no console is free for the login screen",
        NotShown::DidNotCome => "the login screen did not come",
    }
}

use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::Duration,
};

use rustix::{net::sockopt::socket_peercred, process::getuid};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use zeroize::Zeroizing;

use crate::{
    bytes::Bytes,
    content::{Read as WasRead, Ring, Rule},
    error::{Error, Result},
    item::Id,
    key::{Key, Recipe},
};

pub const PASSING: &str = "session";

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct Place {
    pub ring: String,
    pub item: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Request {
    Stands,
    Opens {
        recipe: Recipe,
        key: Key,
        is_checked: bool,
    },
    BeginsAnew,
    Closes,
    ScreenIsLocked,
    ScreenIsOpen,
    Lists,
    Reveals(Place),
    Changes {
        place: Place,
        change: Change,
    },
    AddsARing {
        label: String,
    },
    ChangesTheRing {
        ring: String,
        change: RingChange,
    },
    Rules {
        program: String,
        rule: Rule,
    },
    ForgetsTheOwn {
        program: String,
    },
    ForgetsWhatWasRead,
    Copies {
        recipe: Recipe,
        key: Key,
    },
    BringsBack {
        copy: Bytes,
        key: Key,
    },
    BeginsWithACopy {
        copy: Bytes,
        key: Key,
        recipe: Recipe,
        login: Key,
    },
    HasMoved {
        program: String,
        to: String,
    },
    Watches,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Change {
    Label(String),
    Value(Bytes),
    IsNoLongerReadBy(String),
    MovesTo(String),
    IsForgotten,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum RingChange {
    Label(String),
    IsTheUsual,
    IsRemoved,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Reply {
    Stands(Stands),
    WrongKey,
    IsClosed,
    IsNotThere,
    Done,
    Listed(Listed),
    Revealed(Bytes),
    Copied(Bytes),
    BroughtBack { many: usize },
    Changed,
    Failed { why: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Stands {
    pub recipe: Recipe,
    pub is_new: bool,
    pub is_open: bool,
    pub wants_the_former_password: bool,
    #[serde(default)]
    pub trouble: Option<Trouble>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Trouble {
    IsDamaged,
    IsOfANewerVersion,
    IsNotReached,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Listed {
    pub rings: Vec<Ring>,
    pub usual: String,
    pub rules: BTreeMap<String, Rule>,
    pub lately: Vec<WasRead>,
    pub own: Vec<String>,
}

#[derive(Debug)]
pub struct Line(UnixStream);

impl Line {
    const LONGEST: usize = 64 * 1024 * 1024;

    pub const fn over(stream: UnixStream) -> Self {
        Self(stream)
    }

    pub fn here() -> Result<Self> {
        Self::at(&door())
    }

    pub fn at(path: &Path) -> Result<Self> {
        UnixStream::connect(path)
            .map(Self)
            .map_err(|source| Error::NobodyHome {
                path: path.to_path_buf(),
                source,
            })
    }

    pub const fn stream(&self) -> &UnixStream {
        &self.0
    }

    pub fn asks(&mut self, request: &Request) -> Result<Reply> {
        self.says(request)?;
        self.hears()
    }

    pub fn says(&mut self, message: &impl Serialize) -> Result<()> {
        let told = worded(message)?;

        self.0
            .write_all(&(told.len() as u32).to_le_bytes())
            .and_then(|()| self.0.write_all(&told))
            .map_err(|source| Error::LineBroke { source })
    }

    pub fn hears<M: DeserializeOwned>(&mut self) -> Result<M> {
        let broke = |source| Error::LineBroke { source };
        let mut long = [0; size_of::<u32>()];

        self.0.read_exact(&mut long).map_err(broke)?;

        let long = u32::from_le_bytes(long) as usize;

        if long > Self::LONGEST {
            return Err(Error::TooLong { long });
        }

        let mut heard = Zeroizing::new(vec![0; long]);

        self.0.read_exact(&mut heard).map_err(broke)?;
        serde_json::from_slice(&heard).map_err(|source| Error::NotUnderstood { source })
    }
}

pub fn door() -> PathBuf {
    const NAME: &str = "vde-secrets";

    env::var_os("XDG_RUNTIME_DIR")
        .filter(|folder| !folder.is_empty())
        .map_or_else(
            || PathBuf::from(format!("/run/user/{}", getuid().as_raw())),
            PathBuf::from,
        )
        .join(NAME)
}

pub fn handed_over_at(whose: u32) -> PathBuf {
    PathBuf::from(format!("/run/vde-dm/key-{whose}"))
}

pub fn key_handed_over(path: &Path, recipe: &Recipe) -> Result<Option<Key>> {
    const PATIENCE: Duration = Duration::from_secs(10);

    let mut line = Line::at(path)?;

    let is_of_root = socket_peercred(line.stream()).is_ok_and(|peer| peer.uid.is_root());

    if !is_of_root {
        return Ok(None);
    }

    line.stream()
        .set_read_timeout(Some(PATIENCE))
        .and_then(|()| line.stream().set_write_timeout(Some(PATIENCE)))
        .map_err(|source| Error::LineBroke { source })?;

    line.says(recipe)?;
    line.hears().map(Some)
}

pub fn opened_door(path: &Path) -> Result<UnixListener> {
    const ONLY_THE_OWNER: u32 = 0o600;

    let opened = || {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }

        let listener = UnixListener::bind(path)?;

        fs::set_permissions(path, fs::Permissions::from_mode(ONLY_THE_OWNER))?;
        Ok(listener)
    };

    opened().map_err(|source| Error::NotWritten {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn worded(message: &impl Serialize) -> Result<Zeroizing<Vec<u8>>> {
    #[derive(Default)]
    struct Counted(usize);

    impl Write for Counted {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let not_worded = |source| Error::NotWorded { source };
    let mut counted = Counted::default();

    serde_json::to_writer(&mut counted, message).map_err(not_worded)?;

    let mut told = Zeroizing::new(Vec::with_capacity(counted.0));

    serde_json::to_writer(&mut *told, message).map_err(not_worded)?;
    Ok(told)
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        io::Write,
        os::unix::{fs::PermissionsExt, net::UnixStream},
        process, thread,
    };

    use super::{Line, Reply, Request, opened_door};
    use crate::{bytes::Bytes, error::Error};

    #[test]
    fn what_is_asked_at_the_door_is_answered() {
        let path = env::temp_dir().join(format!("vde-vault-door-{}", process::id()));
        let door = opened_door(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();

        assert_eq!(mode & 0o777, 0o600);

        let answers = thread::spawn(move || {
            let (stream, _) = door.accept().unwrap();

            let mut line = Line::over(stream);

            assert_eq!(line.hears::<Request>().unwrap(), Request::Closes);

            line.says(&Reply::Revealed(Bytes::of(b"hunter2"))).unwrap();
        });
        let reply = Line::at(&path).unwrap().asks(&Request::Closes).unwrap();

        assert_eq!(reply, Reply::Revealed(Bytes::of(b"hunter2")));

        answers.join().unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn nobody_is_made_to_wait_for_more_than_a_message_may_be() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();

        theirs.write_all(&u32::MAX.to_le_bytes()).unwrap();

        assert!(matches!(
            Line::over(ours).hears::<Reply>(),
            Err(Error::TooLong { .. })
        ));
    }
}

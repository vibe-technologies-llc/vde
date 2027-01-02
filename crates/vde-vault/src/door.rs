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
use vde_kin::{Keeper, Session};
use zeroize::Zeroizing;

use crate::{
    bytes::Bytes,
    content::{Heed, Read as WasRead, Ring, Rule},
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
    AsksBeforeReading(bool),
    HeedIsTaken,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct LocksWithin {
    pub seconds: u64,
    pub of: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Listed {
    pub rings: Vec<Ring>,
    pub usual: String,
    pub rules: BTreeMap<String, Rule>,
    pub lately: Vec<WasRead>,
    pub own: Vec<String>,
    pub asks: bool,
    pub heed: Option<Heed>,
    pub answered_by_another: Option<String>,
    pub asking: Option<String>,
    pub locks_within: Option<LocksWithin>,
}

#[derive(Debug)]
pub struct Line(UnixStream);

impl Default for Listed {
    fn default() -> Self {
        Self {
            rings: Vec::new(),
            usual: String::new(),
            rules: BTreeMap::new(),
            lately: Vec::new(),
            own: Vec::new(),
            asks: true,
            heed: None,
            answered_by_another: None,
            asking: None,
            locks_within: None,
        }
    }
}

#[derive(Debug)]
pub struct HandedOver(Line);

impl Line {
    const LONGEST: usize = 64 * 1024 * 1024;

    pub const fn over(stream: UnixStream) -> Self {
        Self(stream)
    }

    pub fn here() -> Result<Self> {
        const LEADER: &str = "vde-session";

        let path = door();
        let line = Self::at(&path)?;

        match Session::that_began_this_process(LEADER).who_keeps(line.stream()) {
            Keeper::OfTheSession => Ok(line),
            Keeper::Another => Err(Error::AnotherAtTheDoor { path }),
            Keeper::CannotBeTold => Err(Error::DoorNotKnown { path }),
        }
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

impl HandedOver {
    pub fn by_the_login(path: &Path) -> Result<Option<Self>> {
        const PATIENCE: Duration = Duration::from_secs(10);

        let line = Line::at(path)?;

        let is_of_root = socket_peercred(line.stream()).is_ok_and(|peer| peer.uid.is_root());

        if !is_of_root {
            return Ok(None);
        }

        line.stream()
            .set_read_timeout(Some(PATIENCE))
            .and_then(|()| line.stream().set_write_timeout(Some(PATIENCE)))
            .map_err(|source| Error::LineBroke { source })?;
        Ok(Some(Self(line)))
    }

    pub fn key(&mut self, recipe: &Recipe) -> Result<Key> {
        self.0.says(recipe)?;
        self.0.hears()
    }

    pub fn key_of_the_former_password(&mut self, recipe: &Recipe) -> Option<Key> {
        self.key(recipe).ok()
    }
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
        io::{Read as _, Write},
        os::unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
        path::{Path, PathBuf},
        process::{self, Command},
        thread,
    };

    use super::{Line, Reply, Request, opened_door};
    use crate::{bytes::Bytes, error::Error};

    const ROLE: &str = "VDE_TEST_ROLE_AT_THE_DOOR";
    const PLAYS: &str = "door::tests::whoever_plays_a_role_at_the_door";

    fn plays(role: &str, program: &Path, folder: &Path) -> String {
        let played = Command::new(program)
            .args(["--exact", PLAYS, "--nocapture"])
            .env(ROLE, role)
            .env("XDG_RUNTIME_DIR", folder)
            .output()
            .unwrap();

        assert!(played.status.success());

        String::from_utf8_lossy(&played.stdout).into_owned()
    }

    fn all_heard_at(door: &UnixListener) -> Vec<u8> {
        let mut heard = Vec::new();

        door.accept().unwrap().0.read_to_end(&mut heard).unwrap();
        heard
    }

    struct Stage {
        programs: PathBuf,
        runtime: PathBuf,
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.programs);
            let _ = fs::remove_dir_all(&self.runtime);
        }
    }

    fn with_our_programs(name: &str) -> Stage {
        let tests = env::current_exe().unwrap();
        let folder = tests.with_file_name(format!("vde-door-{name}-{}", process::id()));

        let runtime = env::temp_dir().join(format!("vde-at-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&runtime).unwrap();

        for program in ["vde-session", "vde-visitor"] {
            let program = folder.join(program);

            fs::hard_link(&tests, &program)
                .or_else(|_| fs::copy(&tests, &program).map(drop))
                .unwrap();
        }

        Stage {
            programs: folder,
            runtime,
        }
    }

    #[test]
    fn whoever_plays_a_role_at_the_door() {
        let Ok(role) = env::var(ROLE) else {
            return;
        };
        let folder = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap());
        let visitor = env::current_exe().unwrap().with_file_name("vde-visitor");

        match role.as_str() {
            "session" => {
                let door = UnixListener::bind(folder.join("vde-secrets")).unwrap();
                let visits = thread::spawn(move || plays("visitor", &visitor, &folder));

                println!("heard {} bytes", all_heard_at(&door).len());
                println!("{}", visits.join().unwrap());
            }

            "session without a door" => println!("{}", plays("visitor", &visitor, &folder)),

            _ => match Line::here() {
                Ok(mut line) => line.says(&Request::Closes).unwrap(),
                Err(error) => println!("{error}"),
            },
        }
    }

    #[test]
    fn what_the_session_keeps_open_is_spoken_to() {
        let stage = with_our_programs("kept");
        let said = plays(
            "session",
            &stage.programs.join("vde-session"),
            &stage.runtime,
        );

        assert!(
            said.contains("heard ") && !said.contains("heard 0 bytes"),
            "{said}"
        );
    }

    #[test]
    fn who_took_the_door_over_hears_nothing_and_is_told_of() {
        let stage = with_our_programs("taken");
        let door = UnixListener::bind(stage.runtime.join("vde-secrets")).unwrap();
        let hears = thread::spawn(move || all_heard_at(&door));
        let said = plays(
            "session without a door",
            &stage.programs.join("vde-session"),
            &stage.runtime,
        );

        assert_eq!(hears.join().unwrap(), b"");
        assert!(said.contains("another program answers"), "{said}");
    }

    #[test]
    fn where_no_session_is_above_nothing_is_said_and_that_is_told() {
        let stage = with_our_programs("unknown");
        let door = UnixListener::bind(stage.runtime.join("vde-secrets")).unwrap();
        let hears = thread::spawn(move || all_heard_at(&door));
        let said = plays(
            "visitor",
            &stage.programs.join("vde-visitor"),
            &stage.runtime,
        );

        assert_eq!(hears.join().unwrap(), b"");
        assert!(said.contains("cannot be told who answers"), "{said}");
    }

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

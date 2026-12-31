use std::{
    fs::{self, Permissions},
    io,
    os::unix::{
        fs::{PermissionsExt, chown},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::net::sockopt::socket_peercred;
use vde_greet::{
    Authenticator, Ending, Error as NotHeard, Guest, Launcher, Login, Reply, Request, Welcome, Wire,
};
use vde_password::{Checker, People, Person, picture_of};

use crate::{
    desktops::Desktops,
    error::{Error, Result},
    keeper::{Granted, Keeper},
    memory::Memory,
    run::{self, SCREEN},
    threshold::{Chosen, Threshold, Turn},
};

pub struct Door {
    listener: UnixListener,
    only: u32,
    host: Host,
}

#[derive(Debug)]
pub struct Host {
    pub memory: Memory,
    pub last: Arc<Mutex<Option<Ending>>>,
    pub threshold: Threshold,
}

struct Chooses {
    desktops: Desktops,
    threshold: Threshold,
    turn: Turn,
    granted_by: Granted,
}

impl Launcher for Chooses {
    fn start(&mut self, user: &str, desktop: &str) -> bool {
        let person = known_here().named(user).cloned();
        let found = self.desktops.named(desktop).cloned();

        match (person, found) {
            (Some(person), Some(found)) => self.threshold.crossed(
                self.turn,
                Chosen {
                    person,
                    found,
                    password: self.granted_by.taken(),
                },
            ),

            _ => false,
        }
    }
}

impl Door {
    pub fn opened(path: &Path, only: u32, host: Host) -> Result<Self> {
        const ONLY_THE_OWNER: u32 = 0o600;

        let opened = || {
            match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }

            let listener = UnixListener::bind(path)?;

            fs::set_permissions(path, Permissions::from_mode(ONLY_THE_OWNER))?;
            chown(path, Some(only), None)?;
            Ok(listener)
        };

        Ok(Self {
            listener: opened().map_err(|source| Error::Door {
                path: path.to_path_buf(),
                source,
            })?,
            only,
            host,
        })
    }

    pub fn attended(self, checker: Checker) {
        let Self {
            listener,
            only,
            mut host,
        } = self;

        thread::spawn(move || {
            let mut keeper = Keeper::new(checker, known_here, run::password_change);

            for asking in listener.incoming() {
                let asking = match asking {
                    Ok(asking) => asking,

                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "somebody at the door was not let in"
                        );
                        continue;
                    }
                };

                let is_the_screen =
                    socket_peercred(&asking).is_ok_and(|peer| peer.uid.as_raw() == only);

                if !is_the_screen {
                    tracing::warn!("somebody else than the login screen was at the door");
                    continue;
                }

                let attended = host.attend(Wire::over(asking), &mut keeper);

                keeper.cancel();

                if let Err(error) = attended {
                    tracing::info!(
                        why = &error as &dyn std::error::Error,
                        "the login screen left"
                    );
                }
            }
        });
    }
}

impl Host {
    fn attend(
        &mut self,
        mut wire: Wire<UnixStream>,
        keeper: &mut Keeper,
    ) -> std::result::Result<(), NotHeard> {
        let turn = self.threshold.asked_by(wire.stream().try_clone().ok());
        let (people, desktops) = (known_here(), Desktops::here());

        wire.say(&welcome(
            &people,
            &desktops,
            &self.memory,
            self.last.lock().take(),
        ))?;

        let granted_by = keeper.granted_by();
        let mut login = Login::new(
            keeper,
            Chooses {
                desktops,
                threshold: self.threshold.clone(),
                turn,
                granted_by,
            },
        );
        let mut whose = String::new();

        loop {
            let request: Request = wire.hear()?;

            if let Request::Begin { user } = &request {
                whose.clone_from(user);
            }

            let wished = match &request {
                Request::Start { desktop } => Some(desktop.clone()),
                _ => None,
            };
            let reply = login.told(request);

            if let (Reply::Starting, Some(desktop)) = (&reply, wished)
                && let Err(error) = self.memory.keep(&whose, &desktop)
            {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "the desktop is not remembered"
                );
            }

            let was_heard = wire.say(&reply);

            if reply == Reply::Starting {
                see_the_screen_off();
                return was_heard;
            }

            was_heard?;
        }
    }
}

fn see_the_screen_off() {
    const GOES_WITHIN: Duration = Duration::from_secs(3);
    const LOOKS_EVERY: Duration = Duration::from_millis(50);

    let until = Instant::now() + GOES_WITHIN;

    while run::is_open(SCREEN) && Instant::now() < until {
        thread::sleep(LOOKS_EVERY);
    }

    run::stop(SCREEN);
}

fn known_here() -> People {
    People::here().unwrap_or_else(|error| {
        tracing::error!(
            error = &error as &dyn std::error::Error,
            "nobody is known here"
        );
        People::default()
    })
}

fn welcome(people: &People, desktops: &Desktops, memory: &Memory, last: Option<Ending>) -> Welcome {
    let mut known: Vec<&Person> = people.who_may_log_in().collect();

    known.sort_by_key(|person| memory.place_of(&person.name));

    Welcome {
        people: known
            .into_iter()
            .map(|person| Guest {
                name: person.name.clone(),
                called: person.called.clone(),
                picture: picture_of(&person.name),
                desktop: memory
                    .desktop_of(&person.name)
                    .filter(|desktop| desktops.named(desktop).is_some())
                    .map(str::to_owned),
            })
            .collect(),
        desktops: desktops.all().cloned().collect(),
        last,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::{fs::PermissionsExt, net::UnixStream},
        path::PathBuf,
        process,
        sync::Arc,
    };

    use vde_greet::{Refusal, Reply, Request, Secret, Welcome, Wire};
    use vde_password::Checker;

    use super::{Door, Host};
    use crate::{memory::Memory, threshold::Threshold};

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-door-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn opened(folder: &std::path::Path, only: u32) -> Door {
        Door::opened(
            &folder.join("greeter"),
            only,
            Host {
                memory: Memory::kept_at(folder.join("last")),
                last: Arc::default(),
                threshold: Threshold::default(),
            },
        )
        .unwrap()
    }

    #[test]
    fn the_screen_is_welcomed_and_a_wrong_password_begins_nothing() {
        let folder = folder("wrong");
        let door = opened(&folder, rustix::process::getuid().as_raw());
        let mode = fs::metadata(folder.join("greeter"))
            .unwrap()
            .permissions()
            .mode();

        assert_eq!(mode & 0o777, 0o600);

        door.attended(Checker::with("/bin/false".into()));

        let mut wire = Wire::over(UnixStream::connect(folder.join("greeter")).unwrap());

        wire.hear::<Welcome>().unwrap();
        wire.say(&Request::Begin {
            user: "nobody-here".to_owned(),
        })
        .unwrap();

        assert!(matches!(wire.hear().unwrap(), Reply::Ask { .. }));

        wire.say(&Request::Answer(Secret::of("guess"))).unwrap();

        assert!(matches!(
            wire.hear().unwrap(),
            Reply::Refused(Refusal::Wrong { .. })
        ));

        wire.say(&Request::Start {
            desktop: "vde".to_owned(),
        })
        .unwrap();

        assert_eq!(wire.hear::<Reply>().unwrap(), Reply::OutOfTurn);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn anybody_else_is_turned_away_without_a_word() {
        let folder = folder("else");
        let mut door = opened(&folder, rustix::process::getuid().as_raw());

        door.only = u32::MAX;
        door.attended(Checker::with("/bin/true".into()));

        let mut wire = Wire::over(UnixStream::connect(folder.join("greeter")).unwrap());

        assert!(wire.hear::<Welcome>().is_err());

        fs::remove_dir_all(folder).unwrap();
    }
}

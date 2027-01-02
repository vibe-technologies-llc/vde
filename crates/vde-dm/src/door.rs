use std::{
    fs::{self, Permissions},
    io,
    os::{
        fd::AsFd,
        unix::{
            fs::{PermissionsExt, chown},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::net::sockopt::socket_peercred;
use vde_greet::{
    Ending, Error as NotHeard, Guest, Launcher, Login, Reply, Request, Welcome, Wire,
    WithoutAPassword,
};
use vde_password::{
    Checker, Directory, People, Person, is_a_name, may_hold_others, person_named, picture_of,
};

use crate::{
    desktops::Desktops,
    error::{Error, Result},
    keeper::{Granted, Keeper},
    memory::Memory,
    other_ways::OtherWays,
    run::{self, SCREEN},
    signed_in::SignedIn,
    threshold::{Chosen, Threshold, Turn},
};

pub type Offers = fn(&Person) -> WithoutAPassword;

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
    pub signed_in: SignedIn,
}

struct Chooses {
    desktops: Desktops,
    threshold: Threshold,
    turn: Turn,
    granted_by: Granted,
}

impl Launcher for Chooses {
    fn start(&mut self, _: &str, desktop: &str) -> bool {
        let Some(found) = self.desktops.named(desktop).cloned() else {
            return false;
        };

        self.granted_by.taken().is_some_and(|(person, proof)| {
            self.threshold.crossed(
                self.turn,
                Chosen {
                    person,
                    found,
                    proof,
                },
            )
        })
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

    pub fn attended(self, checker: Checker, offers: Offers, others: fn() -> OtherWays) {
        let Self {
            listener,
            only,
            mut host,
        } = self;

        thread::spawn(move || {
            let mut keeper = Keeper::new(checker, person_named, run::password_change, others());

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

                let attended = host.attend(Wire::over(asking), &mut keeper, offers);

                keeper.leaves();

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
        offers: Offers,
    ) -> std::result::Result<(), NotHeard> {
        let turn = self.threshold.asked_by(wire.stream().try_clone().ok());
        let (people, desktops) = (known_here(), Desktops::here());

        let signed_in = self.signed_in.names();
        let elsewhere = those_elsewhere(&people, &self.memory);

        let welcome = Welcome {
            takes_a_name: may_hold_others(),
            ..welcome(
                &people,
                &elsewhere,
                &desktops,
                &self.memory,
                self.last.lock().take(),
                (&signed_in, offers),
            )
        };

        wire.say(&welcome.that_fits())?;

        let granted_by = keeper.granted_by();
        let mut login = Login::new(
            keeper,
            Chooses {
                desktops,
                threshold: self.threshold.clone(),
                turn,
                granted_by: granted_by.clone(),
            },
        );

        loop {
            while let Some(news) = login
                .authenticator()
                .finger_news_before(wire.stream().as_fd())
            {
                wire.say(&Reply::Finger(news))?;
            }

            let request: Request = wire.hear()?;
            let whose = granted_by.person();

            let wished = match &request {
                Request::Start { desktop } => Some(desktop.clone()),
                _ => None,
            };
            let reply = login.told(request);

            if let (Reply::Starting, Some(desktop), Some(whose)) = (&reply, wished, whose)
                && self.signed_in.console_of(whose.number).is_none()
                && let Err(error) = self.memory.keep(&whose.name, &desktop)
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

pub fn may_another_sign_in() -> bool {
    let people = known_here();

    may_hold_others()
        || people.who_may_log_in().count()
            + those_elsewhere(
                &people,
                &Memory::kept_at(PathBuf::from(crate::REMEMBERS_AT)),
            )
            .len()
            > 1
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

fn those_elsewhere(listed: &People, memory: &Memory) -> Vec<Person> {
    const PATIENCE: Duration = Duration::from_secs(2);
    const MOST_OF_THE_MACHINE: usize = 50;
    const MOST_REMEMBERED: usize = 8;

    let directory = match Directory::found() {
        Ok(directory) => directory,
        Err(error) => return nobody_elsewhere(&error),
    };
    let of_the_machine = directory.of_the_machine(PATIENCE).map_or_else(
        |error| nobody_elsewhere(&error),
        |found| {
            found
                .who_may_log_in()
                .filter(|person| listed.named(&person.name).is_none())
                .take(MOST_OF_THE_MACHINE)
                .cloned()
                .collect()
        },
    );
    let remembered: Vec<&str> = memory
        .names()
        .filter(|name| listed.named(name).is_none())
        .filter(|name| of_the_machine.iter().all(|person| person.name != *name))
        .filter(|name| is_a_name(name))
        .take(MOST_REMEMBERED)
        .collect();

    let remembered = directory.all_known(&remembered, PATIENCE).map_or_else(
        |error| nobody_elsewhere(&error),
        |found| found.who_may_log_in().cloned().collect(),
    );

    of_the_machine.into_iter().chain(remembered).collect()
}

fn nobody_elsewhere(error: &vde_password::Error) -> Vec<Person> {
    tracing::warn!(
        error = error as &dyn std::error::Error,
        "who is not in /etc/passwd is not listed"
    );
    Vec::new()
}

fn welcome(
    people: &People,
    elsewhere: &[Person],
    desktops: &Desktops,
    memory: &Memory,
    last: Option<Ending>,
    (signed_in, offers): (&[String], Offers),
) -> Welcome {
    let mut known: Vec<&Person> = people.who_may_log_in().chain(elsewhere).collect();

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
                is_signed_in: signed_in.contains(&person.name),
                without_a_password: offers(person),
            })
            .collect(),
        desktops: desktops.all().cloned().collect(),
        last,
        takes_a_name: false,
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

    use vde_greet::{Refusal, Reply, Request, Secret, Welcome, Wire, WithoutAPassword};
    use vde_password::{Checker, People};

    use super::{Door, Host, welcome};
    use crate::{
        desktops::Desktops,
        memory::Memory,
        other_ways::{self, OtherWays},
        signed_in::SignedIn,
        threshold::Threshold,
    };

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-door-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn nobody_else() -> OtherWays {
        other_ways::tests::none_in(&env::temp_dir().join("vde-door-no-other-ways"))
    }

    fn opened(folder: &std::path::Path, only: u32) -> Door {
        Door::opened(
            &folder.join("greeter"),
            only,
            Host {
                memory: Memory::kept_at(folder.join("last")),
                last: Arc::default(),
                threshold: Threshold::default(),
                signed_in: SignedIn::default(),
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

        door.attended(
            Checker::with("/bin/false".into()),
            |_| WithoutAPassword::default(),
            nobody_else,
        );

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
        door.attended(
            Checker::with("/bin/true".into()),
            |_| WithoutAPassword::default(),
            nobody_else,
        );

        let mut wire = Wire::over(UnixStream::connect(folder.join("greeter")).unwrap());

        assert!(wire.hear::<Welcome>().is_err());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn people_from_elsewhere_are_listed_among_the_others_and_who_was_last_comes_first() {
        let folder = folder("elsewhere");
        let mut memory = Memory::kept_at(folder.join("last"));
        let listed = People::read("ada:x:1000:1000:Ada:/home/ada:/bin/sh\n");
        let elsewhere = People::read("nora lee:x:60123:60123:Nora:/home/nora:/bin/sh\n");

        memory.keep("nora lee", "vde").unwrap();

        let welcome = welcome(
            &listed,
            &elsewhere.who_may_log_in().cloned().collect::<Vec<_>>(),
            &Desktops::default(),
            &memory,
            None,
            (&["ada".to_owned()], |person| WithoutAPassword {
                by_a_key: person.name == "ada",
                by_a_finger: false,
            }),
        );
        let names: Vec<&str> = welcome
            .people
            .iter()
            .map(|guest| guest.name.as_str())
            .collect();

        assert_eq!(names, ["nora lee", "ada"]);
        assert_eq!(
            welcome
                .people
                .iter()
                .map(|guest| guest.is_signed_in)
                .collect::<Vec<_>>(),
            [false, true]
        );
        assert!(
            !welcome.people[0].without_a_password.by_a_key
                && welcome.people[1].without_a_password.by_a_key
        );

        fs::remove_dir_all(folder).unwrap();
    }
}

use std::{
    fs::{self, Permissions},
    io,
    os::unix::{
        fs::{PermissionsExt, chown},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::mpsc::{Sender, channel},
    thread,
    time::{Duration, Instant},
};

use rustix::net::sockopt::socket_peercred;
use vde_greet::{Error as NotHeard, FromTheBus, NotShown, ToASession, ToTheBus, Wire};

use crate::{
    error::{Error, Result},
    seating::Event,
    signed_in::SignedIn,
};

const ROOT: u32 = 0;

#[derive(Debug)]
pub struct SeatsDoor {
    listener: UnixListener,
    only: u32,
    served: Served,
}

#[derive(Debug)]
pub struct Served {
    pub signed_in: SignedIn,
    pub events: Sender<Event>,
    pub front_console: fn() -> Option<u32>,
    pub locks: fn(u32) -> bool,
}

impl SeatsDoor {
    pub fn opened(path: &Path, only: u32, served: Served) -> Result<Self> {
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
            served,
        })
    }

    pub fn attended(self) {
        let Self {
            listener,
            only,
            served,
        } = self;

        thread::spawn(move || {
            let mut asked_at = None;

            for asking in listener.incoming().flatten() {
                let is_the_bus =
                    socket_peercred(&asking).is_ok_and(|peer| peer.uid.as_raw() == only);

                if !is_the_bus {
                    tracing::warn!("somebody else was at the door of what answers on the bus");
                    continue;
                }

                if let Err(error) = served.attend(asking, &mut asked_at) {
                    tracing::debug!(
                        why = &error as &dyn std::error::Error,
                        "what answers on the bus was not heard out"
                    );
                }
            }
        });
    }
}

impl Served {
    fn attend(
        &self,
        asking: UnixStream,
        asked_at: &mut Option<Instant>,
    ) -> std::result::Result<(), NotHeard> {
        const PATIENCE: Duration = Duration::from_secs(5);

        asking
            .set_read_timeout(Some(PATIENCE))
            .and_then(|()| asking.set_write_timeout(Some(PATIENCE)))
            .map_err(|source| NotHeard::Broken { source })?;

        let mut wire = Wire::over(asking);

        let answer = match wire.hear::<FromTheBus>()? {
            FromTheBus::AsksWho => ToTheBus::SignedIn(self.signed_in.consoles_and_names()),

            FromTheBus::WantsTheLock { by, on } => self
                .locks_the_session_of(by, on, asked_at)
                .map_or_else(ToTheBus::Not, |_| ToTheBus::Done),

            FromTheBus::WantsTheLoginScreen { by } => self
                .locks_the_session_of(by, None, asked_at)
                .and_then(|console| self.brings_the_login_screen(console))
                .map_or_else(ToTheBus::Not, |()| ToTheBus::Done),
        };

        wire.say(&answer)
    }

    fn locks_the_session_of(
        &self,
        by: u32,
        on: Option<u32>,
        asked_at: &mut Option<Instant>,
    ) -> std::result::Result<u32, NotShown> {
        const AT_MOST_EVERY: Duration = Duration::from_secs(2);

        let front = (self.front_console)().filter(|console| self.signed_in.holds(*console));
        let console = front
            .filter(|console| by == ROOT || self.signed_in.console_of(by) == Some(*console))
            .filter(|console| on.is_none_or(|on| on == *console))
            .ok_or(NotShown::NotInFront)?;

        if asked_at.is_some_and(|at| at.elapsed() < AT_MOST_EVERY) {
            return Err(NotShown::TooSoon);
        }

        *asked_at = Some(Instant::now());

        if (self.locks)(console) {
            Ok(console)
        } else {
            Err(NotShown::NotLocked)
        }
    }

    fn brings_the_login_screen(&self, console: u32) -> std::result::Result<(), NotShown> {
        const ANSWERED_WITHIN: Duration = Duration::from_secs(10);

        let (answers, answered) = channel();
        let _ = self.events.send(Event::Asks { console, answers });

        match answered.recv_timeout(ANSWERED_WITHIN) {
            Ok(ToASession::Shown) => Ok(()),
            Ok(ToASession::NotShown(why)) => Err(why),
            Ok(_) | Err(_) => Err(NotShown::DidNotCome),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::{fs::PermissionsExt, net::UnixStream},
        path::{Path, PathBuf},
        process,
        sync::mpsc::{Receiver, channel},
        thread,
        time::Duration,
    };

    use rustix::process::getuid;
    use vde_greet::{FromTheBus, NotShown, ToASession, ToTheBus, Wire};

    use super::{SeatsDoor, Served};
    use crate::{seating::Event, signed_in::SignedIn};

    const SOON: Duration = Duration::from_secs(20);
    const ADA: u32 = 1000;
    const BEA: u32 = 1001;

    struct Bus {
        folder: PathBuf,
        events: Receiver<Event>,
    }

    impl Bus {
        fn opened(name: &str, only: u32, locks: fn(u32) -> bool) -> Self {
            let folder = env::temp_dir().join(format!("vde-seats-{name}-{}", process::id()));
            let signed_in = SignedIn::default();
            let (events, heard) = channel();

            fs::create_dir_all(&folder).unwrap();
            signed_in.enters(7, "ada", ADA);
            signed_in.enters(8, "bea", BEA);

            let mut door = SeatsDoor::opened(
                &folder.join("seats"),
                getuid().as_raw(),
                Served {
                    signed_in,
                    events,
                    front_console: || Some(7),
                    locks,
                },
            )
            .unwrap();

            door.only = only;
            door.attended();
            Self {
                folder,
                events: heard,
            }
        }

        fn ours(name: &str, locks: fn(u32) -> bool) -> Self {
            Self::opened(name, getuid().as_raw(), locks)
        }

        fn asks(&self, asked: FromTheBus) -> Result<ToTheBus, vde_greet::Error> {
            asked_at(&self.folder.join("seats"), asked)
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn asked_at(path: &Path, asked: FromTheBus) -> Result<ToTheBus, vde_greet::Error> {
        let stream = UnixStream::connect(path).unwrap();

        stream.set_read_timeout(Some(SOON)).unwrap();

        let mut wire = Wire::over(stream);

        wire.say(&asked)?;
        wire.hear()
    }

    #[test]
    fn the_login_screen_comes_only_for_who_is_in_front_and_only_once_their_session_is_locked() {
        let bus = Bus::ours("front", |console| console == 7);

        assert_eq!(
            bus.asks(FromTheBus::WantsTheLoginScreen { by: BEA })
                .unwrap(),
            ToTheBus::Not(NotShown::NotInFront)
        );
        assert_eq!(
            bus.asks(FromTheBus::WantsTheLoginScreen { by: 4711 })
                .unwrap(),
            ToTheBus::Not(NotShown::NotInFront)
        );
        assert!(bus.events.try_recv().is_err());

        let path = bus.folder.join("seats");

        thread::scope(|scope| {
            let asks = scope.spawn(|| asked_at(&path, FromTheBus::WantsTheLoginScreen { by: ADA }));
            let Event::Asks { console, answers } = bus.events.recv_timeout(SOON).unwrap() else {
                panic!("something else was asked");
            };

            assert_eq!(console, 7);

            answers.send(ToASession::Shown).unwrap();

            assert_eq!(asks.join().unwrap().unwrap(), ToTheBus::Done);
        });

        assert_eq!(
            bus.asks(FromTheBus::WantsTheLoginScreen { by: ADA })
                .unwrap(),
            ToTheBus::Not(NotShown::TooSoon)
        );
    }

    #[test]
    fn a_session_that_does_not_lock_is_never_left() {
        let bus = Bus::ours("unlocked", |_| false);

        assert_eq!(
            bus.asks(FromTheBus::WantsTheLoginScreen { by: 0 }).unwrap(),
            ToTheBus::Not(NotShown::NotLocked)
        );
        assert!(bus.events.try_recv().is_err());
    }

    #[test]
    fn a_lock_alone_leaves_the_session_where_it_is() {
        let bus = Bus::ours("lock", |_| true);

        assert_eq!(
            bus.asks(FromTheBus::WantsTheLock {
                by: ADA,
                on: Some(8)
            })
            .unwrap(),
            ToTheBus::Not(NotShown::NotInFront)
        );
        assert_eq!(
            bus.asks(FromTheBus::WantsTheLock { by: ADA, on: None })
                .unwrap(),
            ToTheBus::Done
        );
        assert!(bus.events.try_recv().is_err());
        assert_eq!(
            bus.asks(FromTheBus::AsksWho).unwrap(),
            ToTheBus::SignedIn(vec![(7, "ada".to_owned()), (8, "bea".to_owned())])
        );
    }

    #[test]
    fn nobody_but_what_answers_on_the_bus_is_heard() {
        let bus = Bus::opened("else", u32::MAX, |_| true);
        let mode = fs::metadata(bus.folder.join("seats"))
            .unwrap()
            .permissions()
            .mode();

        assert_eq!(mode & 0o777, 0o600);
        assert!(
            bus.asks(FromTheBus::WantsTheLock { by: ADA, on: None })
                .is_err()
        );
    }
}

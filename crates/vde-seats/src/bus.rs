use std::{ops::RangeInclusive, thread};

use vde_greet::{NotShown, SEAT_ON_THE_BUS, session_on_the_bus};
use zbus::{
    Connection, ObjectPath, OwnedObjectPath, block_on, connection::Builder, fdo, interface,
    message::Header,
};

use crate::{
    error::{Error, Result},
    login_manager::{LoginManager, NotDone},
};

const NAME: &str = "org.freedesktop.DisplayManager";
const MANAGER_AT: &str = "/org/freedesktop/DisplayManager";
const CONSOLES: RangeInclusive<u32> = 7..=12;

struct Manager(LoginManager);

struct Seat(LoginManager);

struct Session {
    login_manager: LoginManager,
    console: u32,
}

#[interface(name = "org.freedesktop.DisplayManager")]
impl Manager {
    #[zbus(property(emits_changed_signal = "false"))]
    fn seats(&self) -> Vec<OwnedObjectPath> {
        vec![seat()]
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn sessions(&self) -> Vec<OwnedObjectPath> {
        sessions_of(&self.0)
    }
}

#[interface(name = "org.freedesktop.DisplayManager.Seat")]
impl Seat {
    async fn switch_to_greeter(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<()> {
        let by = who_asks(&header, bus).await?;

        self.0.shows_the_login_screen(by).map_err(refused)
    }

    async fn switch_to_user(
        &self,
        _username: &str,
        _session_name: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<()> {
        let by = who_asks(&header, bus).await?;

        self.0.shows_the_login_screen(by).map_err(refused)
    }

    fn switch_to_guest(&self, _session_name: &str) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported(
            "there is no guest account".to_owned(),
        ))
    }

    async fn lock(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<()> {
        let by = who_asks(&header, bus).await?;

        self.0.locks(by, None).map_err(refused)
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_switch(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn has_guest_account(&self) -> bool {
        false
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn sessions(&self) -> Vec<OwnedObjectPath> {
        sessions_of(&self.0)
    }
}

#[interface(name = "org.freedesktop.DisplayManager.Session")]
impl Session {
    async fn lock(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<()> {
        let by = who_asks(&header, bus).await?;

        self.login_manager
            .locks(by, Some(self.console))
            .map_err(refused)
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn seat(&self) -> OwnedObjectPath {
        seat()
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn user_name(&self) -> String {
        self.login_manager
            .signed_in()
            .into_iter()
            .find(|(console, _)| *console == self.console)
            .map(|(_, name)| name)
            .unwrap_or_default()
    }
}

pub fn answers(login_manager: LoginManager) -> Result<()> {
    let _bus = block_on(offered(Builder::system(), login_manager)).map_err(|source| {
        Error::NotOffered {
            source: Box::new(source),
        }
    })?;

    loop {
        thread::park();
    }
}

async fn offered(builder: Builder<'_>, login_manager: LoginManager) -> zbus::Result<Connection> {
    let mut builder = builder
        .serve_at(MANAGER_AT, Manager(login_manager.clone()))
        .serve_at(SEAT_ON_THE_BUS, Seat(login_manager.clone()));

    for console in CONSOLES {
        builder = builder.serve_at(
            session_on_the_bus(console),
            Session {
                login_manager: login_manager.clone(),
                console,
            },
        );
    }

    builder.name(NAME).build().await
}

async fn who_asks(header: &Header<'_>, bus: &Connection) -> fdo::Result<u32> {
    let asker = header
        .sender()
        .ok_or_else(|| fdo::Error::AccessDenied("nobody asks".to_owned()))?;

    Ok(bus
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetConnectionUnixUser",
            &asker.as_str(),
        )
        .await?
        .body()
        .deserialize()?)
}

fn refused(error: NotDone) -> fdo::Error {
    let said = error.to_string();

    match error {
        NotDone::Not {
            why: NotShown::NotInFront,
        } => fdo::Error::AccessDenied(said),
        NotDone::Not {
            why: NotShown::TooSoon,
        } => fdo::Error::LimitsExceeded(said),
        _ => fdo::Error::Failed(said),
    }
}

fn seat() -> OwnedObjectPath {
    ObjectPath::from_static_str_unchecked(SEAT_ON_THE_BUS).into()
}

fn sessions_of(login_manager: &LoginManager) -> Vec<OwnedObjectPath> {
    login_manager
        .signed_in()
        .into_iter()
        .filter_map(|(console, _)| OwnedObjectPath::try_from(session_on_the_bus(console)).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::net::UnixListener,
        path::PathBuf,
        process,
        sync::mpsc::{Receiver, channel},
        thread,
    };

    use rustix::process::getuid;
    use vde_greet::{FromTheBus, NotShown, SEAT_ON_THE_BUS, ToTheBus, Wire, session_on_the_bus};
    use vde_status::PrivateBus;
    use zbus::{Connection, OwnedObjectPath, OwnedVariant, block_on, connection::Builder};

    use super::{MANAGER_AT, NAME, offered};
    use crate::login_manager::LoginManager;

    const SEAT: &str = "org.freedesktop.DisplayManager.Seat";
    const SESSION: &str = "org.freedesktop.DisplayManager.Session";

    struct Trial {
        folder: PathBuf,
        bus: PrivateBus,
        asked: Receiver<FromTheBus>,
        _offers: Connection,
    }

    impl Trial {
        fn new(name: &str, answer: fn(FromTheBus) -> ToTheBus) -> Self {
            let folder = env::temp_dir().join(format!("vde-bus-of-seats-{name}-{}", process::id()));
            let path = folder.join("seats");
            let bus = PrivateBus::new(&format!("seats-{name}"));
            let (tells, asked) = channel();

            fs::create_dir_all(&folder).unwrap();

            let listener = UnixListener::bind(&path).unwrap();

            thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let mut wire = Wire::over(stream);

                    let request: FromTheBus = wire.hear().unwrap();

                    wire.say(&answer(request)).unwrap();

                    if request != FromTheBus::AsksWho {
                        let _ = tells.send(request);
                    }
                }
            });

            Self {
                _offers: block_on(offered(
                    Builder::address(bus.address.as_str()),
                    LoginManager::at(path, getuid().as_raw()),
                ))
                .unwrap(),
                folder,
                bus,
                asked,
            }
        }

        fn calls(&self, at: &str, interface: &str, method: &str) -> zbus::Result<()> {
            block_on(
                self.bus
                    .joined()
                    .call_method(Some(NAME), at, Some(interface), method, &()),
            )
            .map(|_| ())
        }

        fn property<T>(&self, at: &str, interface: &str, name: &str) -> T
        where
            T: TryFrom<OwnedVariant>,
            T::Error: std::fmt::Debug,
        {
            let value: OwnedVariant = block_on(self.bus.joined().call_method(
                Some(NAME),
                at,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(interface, name),
            ))
            .unwrap()
            .body()
            .deserialize()
            .unwrap();

            T::try_from(value).unwrap()
        }
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn answers(asked: FromTheBus) -> ToTheBus {
        match asked {
            FromTheBus::AsksWho => ToTheBus::SignedIn(vec![(7, "ada".to_owned())]),
            FromTheBus::WantsTheLock { on: Some(8), .. } => ToTheBus::Not(NotShown::NotInFront),
            _ => ToTheBus::Done,
        }
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn what_lightdm_and_sddm_answer_is_answered_and_who_asks_is_said_by_the_bus() {
        let trial = Trial::new("answers", answers);
        let by = getuid().as_raw();

        trial
            .calls(SEAT_ON_THE_BUS, SEAT, "SwitchToGreeter")
            .unwrap();

        assert_eq!(
            trial.asked.recv().unwrap(),
            FromTheBus::WantsTheLoginScreen { by }
        );

        trial.calls(SEAT_ON_THE_BUS, SEAT, "Lock").unwrap();

        assert_eq!(
            trial.asked.recv().unwrap(),
            FromTheBus::WantsTheLock { by, on: None }
        );
        assert!(
            trial
                .calls(&session_on_the_bus(8), SESSION, "Lock")
                .is_err_and(|error| error.to_string().contains("AccessDenied"))
        );
        assert!(trial.property::<bool>(SEAT_ON_THE_BUS, SEAT, "CanSwitch"));
        assert!(!trial.property::<bool>(SEAT_ON_THE_BUS, SEAT, "HasGuestAccount"));
        assert_eq!(
            trial.property::<String>(&session_on_the_bus(7), SESSION, "UserName"),
            "ada"
        );
        assert_eq!(
            trial
                .property::<Vec<OwnedObjectPath>>(MANAGER_AT, NAME, "Sessions")
                .iter()
                .map(|path| path.as_str().to_owned())
                .collect::<Vec<_>>(),
            [session_on_the_bus(7)]
        );
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn what_the_login_manager_refuses_is_refused_on_the_bus() {
        let trial = Trial::new("refuses", |_| ToTheBus::Not(NotShown::NotLocked));

        assert!(
            trial
                .calls(SEAT_ON_THE_BUS, SEAT, "SwitchToGreeter")
                .is_err()
        );
        assert!(trial.calls(SEAT_ON_THE_BUS, SEAT, "Lock").is_err());
    }
}

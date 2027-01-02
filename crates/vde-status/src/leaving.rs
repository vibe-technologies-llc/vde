use std::thread;

use rustix::process::getuid;
use zbus::{Connection, OwnedObjectPath, block_on, proxy};

use crate::{refusal::Refusal, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    Sleep,
    Restart,
    TurnOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotLeft {
    #[error("{}", words::not_done_not_allowed())]
    NotAllowed,
    #[error("{}", words::not_left_blocked())]
    Blocked,
    #[error("{}", words::not_left_sleep())]
    StaysAwake,
    #[error("{}", words::not_left_restart())]
    NotRestarted,
    #[error("{}", words::not_left_turn_off())]
    NotTurnedOff,
}

#[proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait Manager {
    fn suspend(&self, may_ask: bool) -> zbus::Result<()>;

    fn reboot(&self, may_ask: bool) -> zbus::Result<()>;

    fn power_off(&self, may_ask: bool) -> zbus::Result<()>;

    fn can_suspend(&self) -> zbus::Result<String>;

    fn can_hibernate(&self) -> zbus::Result<String>;

    fn can_reboot(&self) -> zbus::Result<String>;

    fn can_power_off(&self) -> zbus::Result<String>;

    fn list_sessions(&self) -> zbus::Result<Vec<(String, u32, String, String, OwnedObjectPath)>>;
}

#[proxy(
    interface = "org.freedesktop.login1.Session",
    default_service = "org.freedesktop.login1"
)]
trait Session {
    #[zbus(property)]
    fn class(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn state(&self) -> zbus::Result<String>;
}

impl Leaving {
    pub const ALL: [Self; 3] = [Self::Sleep, Self::Restart, Self::TurnOff];

    pub fn possible(told: impl FnOnce(Vec<Self>) + Send + 'static) {
        thread::spawn(move || told(block_on(allowed(is_allowed)).unwrap_or_default()));
    }

    pub fn possible_without_asking(told: impl FnOnce(Vec<Self>) + Send + 'static) {
        thread::spawn(move || told(block_on(allowed(is_allowed_unasked)).unwrap_or_default()));
    }

    pub fn are_others_signed_in(told: impl FnOnce(bool) + Send + 'static) {
        thread::spawn(move || told(block_on(others_here()).unwrap_or(false)));
    }

    pub fn can_hibernate(told: impl FnOnce(bool) + Send + 'static) {
        thread::spawn(move || told(block_on(hibernate_allowed()).unwrap_or(false)));
    }

    pub fn begin(self, failed: impl FnOnce(NotLeft) + Send + 'static) {
        thread::spawn(move || {
            if let Err(error) = block_on(self.done()) {
                eprintln!("vde-status: {self:?} did not begin: {error}");

                if let Some(why) = NotLeft::of(&error, self) {
                    failed(why);
                }
            }
        });
    }

    async fn done(self) -> zbus::Result<()> {
        let connection = Connection::system().await?;
        let manager = ManagerProxy::new(&connection).await?;

        match self {
            Self::Sleep => manager.suspend(true).await,
            Self::Restart => manager.reboot(true).await,
            Self::TurnOff => manager.power_off(true).await,
        }
    }
}

impl NotLeft {
    fn of(error: &zbus::Error, leaving: Leaving) -> Option<Self> {
        let kind = Refusal::of(error).map_or_else(String::new, |refusal| refusal.kind);

        Some(match kind.as_str() {
            "OperationInProgress" => return None,
            "AccessDenied" | "InteractiveAuthorizationRequired" => Self::NotAllowed,
            "BlockedByInhibitorLock" => Self::Blocked,

            _ => match leaving {
                Leaving::Sleep => Self::StaysAwake,
                Leaving::Restart => Self::NotRestarted,
                Leaving::TurnOff => Self::NotTurnedOff,
            },
        })
    }
}

fn is_allowed(answer: zbus::Result<String>) -> bool {
    answer.is_ok_and(|answer| matches!(answer.as_str(), "yes" | "challenge"))
}

fn is_allowed_unasked(answer: zbus::Result<String>) -> bool {
    answer.is_ok_and(|answer| answer == "yes")
}

async fn allowed(counts: fn(zbus::Result<String>) -> bool) -> zbus::Result<Vec<Leaving>> {
    let connection = Connection::system().await?;

    allowed_on(&connection, counts).await
}

async fn allowed_on(
    connection: &Connection,
    counts: fn(zbus::Result<String>) -> bool,
) -> zbus::Result<Vec<Leaving>> {
    let manager = ManagerProxy::new(connection).await?;
    let mut allowed = Vec::new();

    for leaving in Leaving::ALL {
        let answer = match leaving {
            Leaving::Sleep => manager.can_suspend().await,
            Leaving::Restart => manager.can_reboot().await,
            Leaving::TurnOff => manager.can_power_off().await,
        };

        if counts(answer) {
            allowed.push(leaving);
        }
    }

    Ok(allowed)
}

async fn others_here() -> zbus::Result<bool> {
    let connection = Connection::system().await?;

    others_on(&connection, getuid().as_raw()).await
}

async fn others_on(connection: &Connection, mine: u32) -> zbus::Result<bool> {
    let manager = ManagerProxy::new(connection).await?;

    for (_, user, _, _, path) in manager.list_sessions().await? {
        if user == mine {
            continue;
        }

        let session = SessionProxy::builder(connection).path(path).build().await?;
        let is_a_persons = session
            .class()
            .await
            .is_ok_and(|class| class.starts_with("user"));

        if is_a_persons && session.state().await.is_ok_and(|state| state != "closing") {
            return Ok(true);
        }
    }

    Ok(false)
}

async fn hibernate_allowed() -> zbus::Result<bool> {
    let connection = Connection::system().await?;

    can_hibernate_on(&connection).await
}

async fn can_hibernate_on(connection: &Connection) -> zbus::Result<bool> {
    let manager = ManagerProxy::new(connection).await?;

    Ok(is_allowed(manager.can_hibernate().await))
}

#[cfg(test)]
mod tests {
    use std::{os::unix::net::UnixStream, thread};

    use zbus::{Connection, Guid, OwnedObjectPath, block_on, connection::Builder, interface};

    use super::{
        Leaving, NotLeft, allowed_on, can_hibernate_on, is_allowed, is_allowed_unasked, others_on,
    };
    use crate::refusal::tests::refused;

    #[test]
    fn why_the_computer_stays_on_is_told_in_plain_words() {
        let told = |name: &str, leaving| {
            NotLeft::of(&refused(name, "Never shown"), leaving).map(|why| why.to_string())
        };

        assert_eq!(
            told("org.freedesktop.DBus.Error.AccessDenied", Leaving::Restart).as_deref(),
            Some("Permission denied. Only an administrator can do this.")
        );
        assert_eq!(
            told(
                "org.freedesktop.login1.BlockedByInhibitorLock",
                Leaving::TurnOff
            )
            .as_deref(),
            Some("An app is blocking this. Close it, then try again.")
        );
        assert_eq!(
            told("org.freedesktop.login1.OperationInProgress", Leaving::Sleep),
            None
        );

        for (leaving, expected) in [
            (
                Leaving::Sleep,
                "Could not put the computer to sleep. Try again.",
            ),
            (
                Leaving::Restart,
                "Could not restart the computer. Try again.",
            ),
            (
                Leaving::TurnOff,
                "Could not shut down the computer. Try again.",
            ),
        ] {
            assert_eq!(
                told("org.freedesktop.DBus.Error.Failed", leaving).as_deref(),
                Some(expected)
            );
        }
    }

    struct Seated(Vec<(u32, &'static str)>);

    struct One {
        class: &'static str,
        state: &'static str,
    }

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Seated {
        fn list_sessions(&self) -> Vec<(String, u32, String, String, OwnedObjectPath)> {
            self.0
                .iter()
                .enumerate()
                .map(|(place, (user, _))| {
                    let path = format!("/org/freedesktop/login1/session/_{place}");

                    (
                        place.to_string(),
                        *user,
                        String::new(),
                        "seat0".to_owned(),
                        OwnedObjectPath::try_from(path).unwrap(),
                    )
                })
                .collect()
        }
    }

    #[interface(name = "org.freedesktop.login1.Session")]
    impl One {
        #[zbus(property)]
        fn class(&self) -> String {
            self.class.to_owned()
        }

        #[zbus(property)]
        fn state(&self) -> String {
            self.state.to_owned()
        }
    }

    fn seated(sessions: &[(u32, &'static str, &'static str)]) -> (Connection, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let listed = Seated(
            sessions
                .iter()
                .map(|(user, class, _)| (*user, *class))
                .collect(),
        );
        let told: Vec<One> = sessions
            .iter()
            .map(|(_, class, state)| One { class, state })
            .collect();

        let server = thread::spawn(move || {
            let mut served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at("/org/freedesktop/login1", listed);

            for (place, one) in told.into_iter().enumerate() {
                let path = format!("/org/freedesktop/login1/session/_{place}");

                served = served.serve_at(path, one);
            }

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        (client, server.join().unwrap())
    }

    #[test]
    fn only_another_persons_own_session_that_is_not_closing_counts_as_somebody_else() {
        for (sessions, are_others_in) in [
            (&[(1000, "user", "active")][..], false),
            (&[(1000, "user", "online"), (1000, "user", "active")], false),
            (
                &[(899, "greeter", "online"), (1000, "user", "active")],
                false,
            ),
            (&[(1001, "manager", "online")], false),
            (&[(1001, "user", "closing")], false),
            (&[(1000, "user", "active"), (1001, "user", "online")], true),
        ] {
            let (client, _server) = seated(sessions);

            assert_eq!(
                block_on(others_on(&client, 1000)).unwrap(),
                are_others_in,
                "{sessions:?}"
            );
        }
    }

    #[test]
    fn who_has_nobody_to_ask_is_offered_only_what_needs_no_question() {
        let (client, _server) = connected(Told {
            suspend: "yes",
            hibernate: "yes",
            reboot: "challenge",
            power_off: "yes",
        });

        assert_eq!(
            block_on(allowed_on(&client, is_allowed_unasked)).unwrap(),
            [Leaving::Sleep, Leaving::TurnOff]
        );
    }

    #[derive(Clone, Copy)]
    struct Told {
        suspend: &'static str,
        hibernate: &'static str,
        reboot: &'static str,
        power_off: &'static str,
    }

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Told {
        fn can_suspend(&self) -> String {
            self.suspend.to_owned()
        }

        fn can_hibernate(&self) -> String {
            self.hibernate.to_owned()
        }

        fn can_reboot(&self) -> String {
            self.reboot.to_owned()
        }

        fn can_power_off(&self) -> String {
            self.power_off.to_owned()
        }
    }

    fn connected(told: Told) -> (Connection, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at("/org/freedesktop/login1", told);

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        (client, server.join().unwrap())
    }

    #[test]
    fn logind_tells_which_ways_of_leaving_and_hibernation_are_allowed() {
        let (client, _server) = connected(Told {
            suspend: "yes",
            hibernate: "challenge",
            reboot: "no",
            power_off: "na",
        });

        assert_eq!(
            block_on(allowed_on(&client, is_allowed)).unwrap(),
            [Leaving::Sleep]
        );
        assert!(block_on(can_hibernate_on(&client)).unwrap());

        let (client, _server) = connected(Told {
            suspend: "no",
            hibernate: "no",
            reboot: "yes",
            power_off: "yes",
        });

        assert_eq!(
            block_on(allowed_on(&client, is_allowed)).unwrap(),
            [Leaving::Restart, Leaving::TurnOff]
        );
        assert!(!block_on(can_hibernate_on(&client)).unwrap());
    }
}

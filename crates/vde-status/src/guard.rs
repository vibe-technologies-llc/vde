use std::{env, os::fd::OwnedFd as Fd, sync::Arc, thread, time::Duration};

use futures_core::Stream;
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedFd, OwnedObjectPath, OwnedVariant,
    block_on, message::Type,
};

use crate::words;

const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_AT: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

#[derive(Clone, Debug)]
pub enum Guarded {
    IsToLock,
    FallsAsleep(Held),
    Wakes,
    IsInFront(bool),
}

#[derive(Clone, Debug)]
pub struct Held(#[expect(dead_code, reason = "the machine sleeps once it is dropped")] Arc<Fd>);

#[derive(Debug)]
pub struct Guard;

impl Guard {
    pub fn watched(told: impl Fn(Guarded) -> bool + Send + 'static) {
        thread::spawn(move || {
            const BETWEEN_TRIES: Duration = Duration::from_secs(30);

            while !matches!(block_on(watch_the_system(&told)), Ok(false)) {
                thread::sleep(BETWEEN_TRIES);
            }
        });
    }

    pub fn is_locked(is_locked: bool) {
        thread::spawn(move || {
            let _ = block_on(hint(is_locked));
        });
    }
}

async fn watch_the_system(told: &impl Fn(Guarded) -> bool) -> zbus::Result<bool> {
    watch(&Connection::system().await?, told).await
}

async fn watch(connection: &Connection, told: &impl Fn(Guarded) -> bool) -> zbus::Result<bool> {
    let session = session_on(connection).await?;
    let mut held = Some(hold(connection).await?);
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(LOGIND)
        .build()?;

    let mut heard = MessageStream::for_match_rule(rule, connection, None).await?;

    if let Ok(is_in_front) = is_in_front(connection, &session).await
        && !told(Guarded::IsInFront(is_in_front))
    {
        return Ok(false);
    }

    while let Some(message) =
        std::future::poll_fn(|context| std::pin::Pin::new(&mut heard).poll_next(context)).await
    {
        let message: Message = message?;
        let header = message.header();
        let is_of_the_session = header.path().is_some_and(|path| *path == *session);

        let goes_on = match header.member().map(|member| member.as_str()) {
            Some("PrepareForSleep") => {
                if message.body().deserialize::<bool>()? {
                    held.take()
                        .is_none_or(|held| told(Guarded::FallsAsleep(held)))
                } else {
                    held = Some(hold(connection).await?);
                    told(Guarded::Wakes)
                }
            }

            Some("Lock") if is_of_the_session => told(Guarded::IsToLock),

            Some("PropertiesChanged") if is_of_the_session => is_in_front(connection, &session)
                .await
                .map_or(true, |is_in_front| told(Guarded::IsInFront(is_in_front))),

            _ => true,
        };

        if !goes_on {
            return Ok(false);
        }
    }

    Ok(true)
}

async fn hold(connection: &Connection) -> zbus::Result<Held> {
    let held: OwnedFd = connection
        .call_method(
            Some(LOGIND),
            LOGIND_AT,
            Some(MANAGER),
            "Inhibit",
            &("sleep", "VDE", words::locked_first(), "delay"),
        )
        .await?
        .body()
        .deserialize()?;

    Ok(Held(Arc::new(held.into())))
}

async fn session_on(connection: &Connection) -> zbus::Result<OwnedObjectPath> {
    let answer = match env::var("XDG_SESSION_ID") {
        Ok(id) => {
            connection
                .call_method(Some(LOGIND), LOGIND_AT, Some(MANAGER), "GetSession", &id)
                .await?
        }

        Err(_) => {
            connection
                .call_method(
                    Some(LOGIND),
                    LOGIND_AT,
                    Some(MANAGER),
                    "GetSessionByPID",
                    &0_u32,
                )
                .await?
        }
    };

    answer.body().deserialize()
}

async fn is_in_front(connection: &Connection, session: &OwnedObjectPath) -> zbus::Result<bool> {
    let told: OwnedVariant = connection
        .call_method(
            Some(LOGIND),
            &**session,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(SESSION, "Active"),
        )
        .await?
        .body()
        .deserialize()?;

    bool::try_from(told)
}

async fn hint(is_locked: bool) -> zbus::Result<()> {
    let connection = Connection::system().await?;
    let session = session_on(&connection).await?;

    connection
        .call_method(
            Some(LOGIND),
            &*session,
            Some(SESSION),
            "SetLockedHint",
            &is_locked,
        )
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc::channel,
        },
        thread,
        time::Duration,
    };

    use zbus::{Connection, Message, OwnedFd, OwnedObjectPath, Variant, block_on, interface};

    use super::{Guarded, LOGIND, LOGIND_AT, SESSION, watch};
    use crate::private_bus::Bus;

    const SESSION_AT: &str = "/org/freedesktop/login1/session/_7";
    const SOON: Duration = Duration::from_secs(20);

    struct Manager;

    struct Seated(Arc<AtomicBool>);

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Manager {
        fn get_session(&self, _id: &str) -> OwnedObjectPath {
            OwnedObjectPath::try_from(SESSION_AT).unwrap()
        }

        #[zbus(name = "GetSessionByPID")]
        fn get_session_by_pid(&self, _pid: u32) -> OwnedObjectPath {
            OwnedObjectPath::try_from(SESSION_AT).unwrap()
        }

        fn inhibit(&self, _what: &str, _who: &str, _why: &str, _mode: &str) -> OwnedFd {
            let (_, held) = std::os::unix::net::UnixStream::pair().unwrap();

            std::os::fd::OwnedFd::from(held).into()
        }
    }

    #[interface(name = "org.freedesktop.login1.Session")]
    impl Seated {
        #[zbus(property)]
        fn active(&self) -> bool {
            self.0.load(Ordering::Acquire)
        }
    }

    fn says_it_changed(from: &Connection) {
        let changed = Message::signal(
            SESSION_AT,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        )
        .build(&(
            SESSION,
            std::collections::HashMap::<&str, Variant<'_>>::new(),
            vec!["Active"],
        ))
        .unwrap();

        block_on(from.send(&changed)).unwrap();
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn whether_the_session_is_in_front_is_asked_of_logind_and_never_taken_from_a_signal() {
        let bus = Bus::new("guard");
        let is_active = Arc::new(AtomicBool::new(true));

        let logind = bus.joined();

        block_on(async {
            logind.object_server().at(LOGIND_AT, Manager).await?;
            logind
                .object_server()
                .at(SESSION_AT, Seated(Arc::clone(&is_active)))
                .await?;
            logind.request_name(LOGIND).await?;
            zbus::Result::Ok(())
        })
        .unwrap();

        let watching = bus.joined();
        let (tells, told) = channel();

        thread::spawn(move || {
            let _ = block_on(watch(&watching, &|guarded| {
                if let Guarded::IsInFront(is_in_front) = guarded {
                    let _ = tells.send(is_in_front);
                }

                true
            }));
        });

        assert!(told.recv_timeout(SOON).unwrap());

        is_active.store(false, Ordering::Release);
        says_it_changed(&logind);

        assert!(!told.recv_timeout(SOON).unwrap());

        says_it_changed(&logind);

        assert!(!told.recv_timeout(SOON).unwrap());
    }
}

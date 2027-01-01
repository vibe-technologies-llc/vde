use std::{env, os::fd::OwnedFd as Fd, sync::Arc, thread, time::Duration};

use futures_core::Stream;
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedFd, OwnedObjectPath, block_on,
    message::Type,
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
}

#[derive(Clone, Debug)]
pub struct Held(#[expect(dead_code, reason = "the machine sleeps once it is dropped")] Arc<Fd>);

#[derive(Debug)]
pub struct Guard;

impl Guard {
    pub fn watched(told: impl Fn(Guarded) -> bool + Send + 'static) {
        thread::spawn(move || {
            const BETWEEN_TRIES: Duration = Duration::from_secs(30);

            while !matches!(block_on(watch(&told)), Ok(false)) {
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

async fn watch(told: &impl Fn(Guarded) -> bool) -> zbus::Result<bool> {
    let connection = Connection::system().await?;
    let session = session_on(&connection).await?;
    let mut held = Some(hold(&connection).await?);
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(LOGIND)
        .build()?;

    let mut heard = MessageStream::for_match_rule(rule, &connection, None).await?;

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
                    held = Some(hold(&connection).await?);
                    told(Guarded::Wakes)
                }
            }

            Some("Lock") if is_of_the_session => told(Guarded::IsToLock),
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

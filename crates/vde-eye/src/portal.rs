use std::{
    collections::HashMap,
    future::poll_fn,
    os::{fd::OwnedFd, unix::net::UnixStream},
    pin::Pin,
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Waker},
    thread,
};

use futures_core::Stream;
use parking_lot::Mutex;
use zbus::{
    Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant, block_on,
    message::Type,
};

use crate::error::{Error, Result};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const DESKTOP_AT: &str = "/org/freedesktop/portal/desktop";
const CAMERA: &str = "org.freedesktop.portal.Camera";

pub trait Gate: Send {
    fn opened(&mut self) -> Result<()>;

    fn remote(&mut self) -> Result<UnixStream>;

    fn forget_the_refusal(&mut self) -> Result<()>;
}

pub struct Portal {
    program: &'static str,
    bus: Option<Connection>,
    asked: u32,
}

impl Portal {
    pub const fn for_program(program: &'static str) -> Self {
        Self {
            program,
            bus: None,
            asked: 0,
        }
    }

    #[cfg(test)]
    pub fn on(program: &'static str, bus: Connection) -> Self {
        Self {
            program,
            bus: Some(bus),
            asked: 0,
        }
    }

    fn bus(&mut self) -> Result<Connection> {
        if let Some(bus) = &self.bus {
            return Ok(bus.clone());
        }

        let bus = block_on(Connection::session())?;

        self.bus = Some(bus.clone());
        Ok(bus)
    }
}

impl Gate for Portal {
    fn opened(&mut self) -> Result<()> {
        self.asked += 1;

        let name = self.program.replace('-', "_");
        let token = format!("{name}_{}_{}", process::id(), self.asked);
        let bus = self.bus()?;

        block_on(asked(&bus, &token))
    }

    fn remote(&mut self) -> Result<UnixStream> {
        let bus = self.bus()?;

        block_on(remote_of(&bus)).map(UnixStream::from)
    }

    fn forget_the_refusal(&mut self) -> Result<()> {
        let bus = self.bus()?;

        block_on(forgotten(&bus, self.program))
    }
}

async fn asked(bus: &Connection, token: &str) -> Result<()> {
    const ALLOWED: u32 = 0;
    const TURNED_DOWN: u32 = 1;

    let sender = bus
        .unique_name()
        .map(|name| name.as_str().trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let request = format!("{DESKTOP_AT}/request/{sender}/{token}");
    let answer = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .member("Response")
        .path(request.as_str())
        .build()?;
    let mut answers = MessageStream::for_match_rule(answer, bus, None).await?;
    let options = HashMap::from([("handle_token", Variant::from(token))]);
    let _: OwnedObjectPath = bus
        .call_method(
            Some(DESKTOP),
            DESKTOP_AT,
            Some(CAMERA),
            "AccessCamera",
            &(options,),
        )
        .await?
        .body()
        .deserialize()?;

    let heard = poll_fn(|context| Pin::new(&mut answers).poll_next(context))
        .await
        .ok_or(Error::NoAnswer)??;
    let (answer, _): (u32, HashMap<String, OwnedVariant>) = heard.body().deserialize()?;

    match answer {
        ALLOWED => Ok(()),
        TURNED_DOWN => Err(Error::Refused),
        _ => Err(Error::NoAnswer),
    }
}

async fn remote_of(bus: &Connection) -> Result<OwnedFd> {
    let options: HashMap<&str, Variant<'_>> = HashMap::new();
    let remote: zbus::OwnedFd = bus
        .call_method(
            Some(DESKTOP),
            DESKTOP_AT,
            Some(CAMERA),
            "OpenPipeWireRemote",
            &(options,),
        )
        .await?
        .body()
        .deserialize()?;

    Ok(remote.into())
}

async fn forgotten(bus: &Connection, program: &str) -> Result<()> {
    const STORE: &str = "org.freedesktop.impl.portal.PermissionStore";
    const STORE_AT: &str = "/org/freedesktop/impl/portal/PermissionStore";
    const TABLE: &str = "devices";
    const OF_THE_CAMERA: &str = "camera";

    let (answers, _): (HashMap<String, Vec<String>>, OwnedVariant) = bus
        .call_method(
            Some(STORE),
            STORE_AT,
            Some(STORE),
            "Lookup",
            &(TABLE, OF_THE_CAMERA),
        )
        .await?
        .body()
        .deserialize()?;

    for known_as in [program, ""] {
        let was_turned_down = answers
            .get(known_as)
            .is_some_and(|said| said.iter().any(|word| word == "no"));

        if was_turned_down {
            bus.call_method(
                Some(STORE),
                STORE_AT,
                Some(STORE),
                "DeletePermission",
                &(TABLE, OF_THE_CAMERA, known_as),
            )
            .await?;
        }
    }

    Ok(())
}

pub struct Presence {
    stop: Arc<Stop>,
}

struct Stop {
    stopped: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Stop {
    fn new() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            waker: Mutex::new(None),
        }
    }

    fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);

        if let Some(waker) = self.waker.lock().take() {
            waker.wake();
        }
    }

    fn is_cancelled(&self, context: &Context<'_>) -> bool {
        if self.stopped.load(Ordering::Acquire) {
            return true;
        }

        *self.waker.lock() = Some(context.waker().clone());
        self.stopped.load(Ordering::Acquire)
    }
}

impl Drop for Presence {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl Presence {
    pub fn watched(told: impl Fn(bool) + Send + 'static) -> Self {
        let stop = Arc::new(Stop::new());
        let stopped = Arc::clone(&stop);

        thread::spawn(move || {
            let _ = block_on(async move {
                let bus = Connection::session().await?;

                watch_presence_on(&bus, &stopped, &told).await
            });
        });

        Self { stop }
    }

    #[cfg(test)]
    pub fn watched_on(bus: Connection, told: impl Fn(bool) + Send + 'static) -> Self {
        let stop = Arc::new(Stop::new());
        let stopped = Arc::clone(&stop);

        thread::spawn(move || {
            let _ = block_on(watch_presence_on(&bus, &stopped, &told));
        });

        Self { stop }
    }
}

async fn watch_presence_on(
    bus: &Connection,
    stop: &Stop,
    told: &impl Fn(bool),
) -> Result<()> {
    const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(PROPERTIES)
        .member("PropertiesChanged")
        .path(DESKTOP_AT)
        .build()?;
    let mut changes = MessageStream::for_match_rule(rule, bus, None).await?;

    if let Ok(reply) = bus
        .call_method(
            Some(DESKTOP),
            DESKTOP_AT,
            Some(PROPERTIES),
            "Get",
            &(CAMERA, "IsCameraPresent"),
        )
        .await
        && let Ok(value) = reply.body().deserialize::<OwnedVariant>()
        && let Ok(is_present) = bool::try_from(value)
    {
        told(is_present);
    }

    while let Some(heard) = poll_fn(|context| {
        if stop.is_cancelled(context) {
            return Poll::Ready(None);
        }

        Pin::new(&mut changes).poll_next(context)
    })
    .await
    {
        let Ok(message) = heard else {
            break;
        };
        let Ok((iface, changed, _)): zbus::Result<(
            String,
            HashMap<String, OwnedVariant>,
            Vec<String>,
        )> = message.body().deserialize()
        else {
            continue;
        };

        if iface == CAMERA
            && let Some(value) = changed.get("IsCameraPresent")
            && let Ok(is_present) = bool::try_from(value)
        {
            told(is_present);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests;

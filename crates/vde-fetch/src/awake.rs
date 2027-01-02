use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use zbus::{Connection, block_on, connection::Builder};

use crate::{behind::PROGRAM, words};

const POWER: &str = "org.freedesktop.PowerManagement";
const POWER_AT: &str = "/org/freedesktop/PowerManagement/Inhibit";
const INHIBIT: &str = "org.freedesktop.PowerManagement.Inhibit";

const LINGERS: Duration = Duration::from_millis(1500);
const LOOKS_AGAIN: Duration = Duration::from_secs(10);
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);

pub struct Awake {
    wanted: AtomicBool,
    says: Sender<bool>,
}

struct Held {
    connection: Connection,
    keeper: String,
    cookie: u32,
}

impl Awake {
    pub fn on_the_session_bus() -> Self {
        Self::at(None)
    }

    pub fn at(address: Option<String>) -> Self {
        let (says, heard) = channel();

        thread::spawn(move || keeps(&heard, address.as_deref()));

        Self {
            wanted: AtomicBool::new(false),
            says,
        }
    }

    pub fn wants(&self, is_wanted: bool) {
        if self.wanted.swap(is_wanted, Ordering::Relaxed) != is_wanted {
            let _ = self.says.send(is_wanted);
        }
    }
}

fn keeps(heard: &Receiver<bool>, address: Option<&str>) {
    let mut is_wanted = false;
    let mut lets_go_at: Option<Instant> = None;
    let mut held: Option<Held> = None;

    loop {
        let said = match lets_go_at {
            Some(at) => heard.recv_timeout(at.saturating_duration_since(Instant::now())),
            None if is_wanted => heard.recv_timeout(LOOKS_AGAIN),
            None => heard.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };

        match said {
            Ok(true) => {
                is_wanted = true;
                lets_go_at = None;
            }

            Ok(false) => {
                is_wanted = false;
                lets_go_at = Some(Instant::now() + LINGERS);
            }

            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        if is_wanted {
            held = held.filter(|held| block_on(held.is_still_kept()));

            if held.is_none() {
                held = block_on(Held::taken(address)).ok();
            }
        } else if lets_go_at.is_some_and(|at| at <= Instant::now()) {
            lets_go_at = None;

            if let Some(held) = held.take() {
                let _ = block_on(held.let_go());
            }
        }
    }
}

impl Held {
    async fn taken(address: Option<&str>) -> zbus::Result<Self> {
        let builder = match address {
            Some(address) => Builder::address(address),
            None => Builder::session(),
        };
        let connection = builder.method_timeout(ANSWERS_WITHIN).build().await?;
        let keeper = owner(&connection).await?;

        let cookie = connection
            .call_method(
                Some(POWER),
                POWER_AT,
                Some(INHIBIT),
                "Inhibit",
                &(PROGRAM, words::downloading()),
            )
            .await?
            .body()
            .deserialize()?;

        Ok(Self {
            connection,
            keeper,
            cookie,
        })
    }

    async fn is_still_kept(&self) -> bool {
        owner(&self.connection)
            .await
            .is_ok_and(|owner| owner == self.keeper)
    }

    async fn let_go(self) -> zbus::Result<()> {
        self.connection
            .call_method(
                Some(POWER),
                POWER_AT,
                Some(INHIBIT),
                "UnInhibit",
                &self.cookie,
            )
            .await?;
        Ok(())
    }
}

async fn owner(connection: &Connection) -> zbus::Result<String> {
    connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &POWER,
        )
        .await?
        .body()
        .deserialize()
}

#[cfg(test)]
mod tests;

use std::{collections::HashMap, future::poll_fn, pin::Pin};

use futures_core::Stream;
use parking_lot::Mutex;
use vde_vault::UNKNOWN_PROGRAM;
use zbus::{Connection, MatchRule, MessageStream, fdo::DBusProxy, message::Type};

use crate::safe::Asker;

#[derive(Default)]
pub struct Askers(Mutex<HashMap<String, String>>);

impl Askers {
    pub async fn who(&self, name: Option<&str>, bus: &Connection) -> (Asker, bool) {
        const NEAR: &str = "next to us";

        let Some(name) = name else {
            let asker = Asker {
                name: NEAR.to_owned(),
                program: NEAR.to_owned(),
            };

            return (asker, false);
        };
        let known = self.0.lock().get(name).cloned();
        let is_new = known.is_none();

        let program = match known {
            Some(program) => program,

            None => {
                let program = program_behind(name, bus).await;

                self.0.lock().insert(name.to_owned(), program.clone());
                program
            }
        };

        (
            Asker {
                name: name.to_owned(),
                program,
            },
            is_new,
        )
    }

    pub fn all(&self) -> Vec<Asker> {
        self.0
            .lock()
            .iter()
            .map(|(name, program)| Asker {
                name: name.clone(),
                program: program.clone(),
            })
            .collect()
    }

    pub fn is_gone(&self, name: &str) {
        self.0.lock().remove(name);
    }
}

async fn program_behind(name: &str, bus: &Connection) -> String {
    match process_behind(name, bus).await {
        Some(process) => smol::unblock(move || vde_programs::of_a_process(process)).await,
        None => None,
    }
    .unwrap_or_else(|| UNKNOWN_PROGRAM.to_owned())
}

pub async fn is_the_portal(name: Option<&str>, bus: &Connection) -> bool {
    let Some(name) = name else {
        return true;
    };

    match process_behind(name, bus).await {
        Some(process) => smol::unblock(move || vde_programs::is_the_portal(process)).await,
        None => false,
    }
}

async fn process_behind(name: &str, bus: &Connection) -> Option<u32> {
    DBusProxy::new(bus)
        .await
        .ok()?
        .get_connection_credentials(name.try_into().ok()?)
        .await
        .ok()?
        .process_id()
}

pub async fn is_gone(name: &str, bus: &Connection) -> zbus::Result<()> {
    let left = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, name)
        .build()?;
    let mut left = MessageStream::for_match_rule(left, bus, None).await?;
    let is_there = DBusProxy::new(bus)
        .await?
        .name_has_owner(name.try_into()?)
        .await?;

    if is_there {
        poll_fn(|context| Pin::new(&mut left).poll_next(context)).await;
    }

    Ok(())
}

use std::{
    collections::HashMap,
    future::poll_fn,
    os::fd::{AsFd, OwnedFd},
    pin::Pin,
};

use futures_core::Stream;
use parking_lot::Mutex;
use vde_kin::Process;
use vde_vault::UNKNOWN_PROGRAM;
use zbus::{Connection, MatchRule, MessageStream, fdo::DBusProxy, message::Type};

use crate::safe::Asker;

#[derive(Clone)]
struct Behind {
    process: Option<Process>,
    program: String,
}

#[derive(Default)]
pub struct Askers(Mutex<HashMap<String, Behind>>);

impl Behind {
    fn asks_as(&self, name: &str) -> Asker {
        Asker {
            name: name.to_owned(),
            process: self.process,
            program: self.program.clone(),
        }
    }
}

impl Askers {
    pub async fn who(&self, name: Option<&str>, bus: &Connection) -> (Asker, bool) {
        const NEAR: &str = "next to us";

        let Some(name) = name else {
            let near = Behind {
                process: None,
                program: NEAR.to_owned(),
            };

            return (near.asks_as(NEAR), false);
        };
        let known = self.0.lock().get(name).cloned();
        let is_new = known.is_none();

        let behind = match known {
            Some(behind) => behind,

            None => {
                let behind = who_is_behind(name, bus).await;

                self.0.lock().insert(name.to_owned(), behind.clone());
                behind
            }
        };

        (behind.asks_as(name), is_new)
    }

    pub fn all(&self) -> Vec<Asker> {
        self.0
            .lock()
            .iter()
            .map(|(name, behind)| behind.asks_as(name))
            .collect()
    }

    pub fn is_gone(&self, name: &str) {
        self.0.lock().remove(name);
    }
}

async fn who_is_behind(name: &str, bus: &Connection) -> Behind {
    let known = match process_behind(name, bus).await {
        Some((process, held)) => smol::unblock(move || vde_kin::who_is(process, held)).await,
        None => None,
    };

    Behind {
        process: known.as_ref().map(|known| known.process),
        program: known
            .and_then(|known| known.program)
            .unwrap_or_else(|| UNKNOWN_PROGRAM.to_owned()),
    }
}

pub async fn is_the_portal(name: Option<&str>, bus: &Connection) -> bool {
    let Some(name) = name else {
        return true;
    };

    match process_behind(name, bus).await {
        Some((process, held)) => {
            smol::unblock(move || {
                vde_programs::is_the_portal(process) && vde_kin::who_is(process, held).is_some()
            })
            .await
        }

        None => false,
    }
}

async fn process_behind(name: &str, bus: &Connection) -> Option<(u32, Option<OwnedFd>)> {
    let told = DBusProxy::new(bus)
        .await
        .ok()?
        .get_connection_credentials(name.try_into().ok()?)
        .await
        .ok()?;
    let held = told
        .process_fd()
        .and_then(|held| held.as_fd().try_clone_to_owned().ok());

    Some((told.process_id()?, held))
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

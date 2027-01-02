use std::{os::unix::net::UnixStream, sync::Arc};

use parking_lot::Mutex;
use rustix::{net::sockopt::socket_peercred, process::Pid};
use vde_greet::{ToASession, Wire};
use vde_kin::{Kin, Session};

#[derive(Debug)]
struct Open {
    console: u32,
    name: String,
    number: u32,
    leader: Option<Pid>,
    lock: Option<Wire<UnixStream>>,
}

#[derive(Clone, Debug, Default)]
pub struct SignedIn(Arc<Mutex<Vec<Open>>>);

impl SignedIn {
    pub fn enters(&self, console: u32, name: &str, number: u32) {
        let mut open = self.0.lock();

        open.retain(|one| one.console != console);
        open.push(Open {
            console,
            name: name.to_owned(),
            number,
            leader: None,
            lock: None,
        });
    }

    pub fn leaves(&self, console: u32) -> Option<u32> {
        let mut open = self.0.lock();

        let at = open.iter().position(|one| one.console == console)?;

        Some(open.remove(at).number)
    }

    pub fn is_empty(&self) -> bool {
        self.0.lock().is_empty()
    }

    pub fn holds(&self, console: u32) -> bool {
        self.0.lock().iter().any(|one| one.console == console)
    }

    pub fn console_of(&self, number: u32) -> Option<u32> {
        self.0
            .lock()
            .iter()
            .find(|one| one.number == number)
            .map(|one| one.console)
    }

    pub fn names(&self) -> Vec<String> {
        self.0.lock().iter().map(|one| one.name.clone()).collect()
    }

    pub fn consoles_and_names(&self) -> Vec<(u32, String)> {
        self.0
            .lock()
            .iter()
            .map(|one| (one.console, one.name.clone()))
            .collect()
    }

    pub fn console_of_the_part(
        &self,
        asking: &UnixStream,
        leader_of: impl Fn(u32) -> Option<Pid>,
    ) -> Option<u32> {
        let asks = socket_peercred(asking).ok()?.uid.as_raw();

        self.0
            .lock()
            .iter_mut()
            .filter(|one| one.number == asks)
            .find_map(|one| {
                one.leader = one.leader.or_else(|| leader_of(one.console));

                let is_a_part = one.leader.is_some_and(|leader| {
                    Session::led_by(Some(leader), None).knows(asking) == Kin::Part
                });

                is_a_part.then_some(one.console)
            })
    }

    pub fn lock_waits(&self, console: u32, lock: Wire<UnixStream>) {
        if let Some(one) = self.0.lock().iter_mut().find(|one| one.console == console) {
            one.lock = Some(lock);
        }
    }

    pub fn opens(&self, console: u32) {
        let mut open = self.0.lock();

        let Some(one) = open.iter_mut().find(|one| one.console == console) else {
            return;
        };

        if let Some(Err(error)) = one.lock.as_mut().map(|lock| lock.say(&ToASession::Opens)) {
            tracing::info!(
                console,
                why = &error as &dyn std::error::Error,
                "the lock of the session is not there to be opened, so it asks for itself"
            );
            one.lock = None;
        }
    }
}

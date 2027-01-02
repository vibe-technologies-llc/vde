use std::{
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::PathBuf,
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use rustix::{
    io::{read, write},
    pipe::{PipeFlags, pipe_with},
};
use vde_fido::stand_in::SoftKey;

use crate::security_keys::plugged::{Changes, Holes, Keyholes, Port};

#[derive(Default)]
struct Rack {
    keys: Vec<(String, SoftKey)>,
    hearing: Vec<OwnedFd>,
    looks: usize,
    looks_when_pulled_out: usize,
}

#[derive(Clone, Default)]
pub struct KeyRack(Arc<Mutex<Rack>>);

struct Heard(OwnedFd);

impl KeyRack {
    pub fn keyholes(&self) -> Keyholes {
        Keyholes::of(self.clone())
    }

    pub fn plugs_in(&self, name: &str, key: &SoftKey) {
        let mut rack = self.0.lock();

        rack.keys.push((name.to_owned(), key.clone()));
        rack.tells();
    }

    pub fn pulls_out(&self, name: &str) {
        let mut rack = self.0.lock();

        for (known, key) in &rack.keys {
            if known == name {
                key.is_pulled_out();
            }
        }

        rack.keys.retain(|(known, _)| known != name);
        rack.looks_when_pulled_out = rack.looks;
        rack.tells();
    }

    pub fn looks(&self) -> usize {
        self.0.lock().looks
    }

    pub fn is_looked_at_once_more(&self) {
        const AGAIN: Duration = Duration::from_millis(5);

        let has_been = || {
            let rack = self.0.lock();

            rack.looks > rack.looks_when_pulled_out
        };

        while !has_been() {
            thread::sleep(AGAIN);
        }
    }
}

impl Rack {
    fn tells(&mut self) {
        self.hearing.retain(|told| write(told, &[1]).is_ok());
    }
}

impl Holes for KeyRack {
    fn plugged(&self) -> Vec<Port> {
        let mut rack = self.0.lock();

        rack.looks += 1;
        rack.keys
            .iter()
            .map(|(name, _)| Port {
                at: PathBuf::from(name),
                name: name.clone(),
            })
            .collect()
    }

    fn opened(&self, port: &Port) -> io::Result<OwnedFd> {
        self.0
            .lock()
            .keys
            .iter()
            .find(|(name, _)| *name == port.name)
            .map(|(_, key)| key.plugged_in())
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn changes(&self) -> io::Result<Box<dyn Changes>> {
        let (heard, told) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;

        self.0.lock().hearing.push(told);
        Ok(Box::new(Heard(heard)))
    }
}

impl AsFd for Heard {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Changes for Heard {
    fn has_heard(&self) -> bool {
        let mut told = [0; 64];
        let mut is_heard = false;

        while read(&self.0, &mut told).is_ok_and(|read| read > 0) {
            is_heard = true;
        }

        is_heard
    }
}

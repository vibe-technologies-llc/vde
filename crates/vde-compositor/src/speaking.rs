use std::{
    collections::{HashMap, HashSet},
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    sync::Arc,
};

use rustix::{
    event::{EventfdFlags, eventfd},
    io::{read, write},
};
use vde_aloud::{Aloud, Asked, Node, Program, Voice};

use crate::shell::{Shell, Voiced};

#[derive(Debug, thiserror::Error)]
pub enum NotSpoken {
    #[error("the compositor cannot be woken by a screen reader")]
    NoBell {
        #[source]
        source: io::Error,
    },
    #[error("the compositor tells a screen reader nothing")]
    NoVoice {
        #[source]
        source: vde_aloud::Error,
    },
}

pub struct Speaking {
    aloud: Aloud,
    bell: Arc<OwnedFd>,
    ear: Voice,
    shown: HashMap<Voiced, (Voice, Node)>,
}

impl Speaking {
    pub fn on_the_session_bus() -> Result<Self, NotSpoken> {
        Self::over(Aloud::on_the_session_bus(program()))
    }

    #[cfg(test)]
    pub fn on_the_bus_at(address: String) -> Result<Self, NotSpoken> {
        Self::over(Aloud::on_the_bus_at(address, program()))
    }

    fn over(aloud: vde_aloud::Result<Aloud>) -> Result<Self, NotSpoken> {
        let aloud = aloud.map_err(|source| NotSpoken::NoVoice { source })?;
        let bell = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)
            .map(Arc::new)
            .map_err(|errno| NotSpoken::NoBell {
                source: errno.into(),
            })?;

        let ear = voice(&aloud, &bell);

        Ok(Self {
            aloud,
            bell,
            ear,
            shown: HashMap::new(),
        })
    }

    pub fn bell(&self) -> BorrowedFd<'_> {
        self.bell.as_fd()
    }

    pub fn is_woken(&self) {
        let _ = read(&*self.bell, &mut [0; 8]);
    }

    pub fn tells(&mut self, shell: &mut Shell) {
        if !self.ear.is_heard() {
            self.shown.clear();
            return;
        }

        let asked: Vec<(Voiced, Asked)> = self
            .shown
            .iter()
            .flat_map(|(of, (voice, _))| voice.asked().map(|asked| (*of, asked)))
            .collect();

        for (of, asked) in asked {
            shell.does_what_was_asked(of, &asked);
        }

        let now = shell.voiced();
        let there: HashSet<Voiced> = now.iter().map(|(of, _)| *of).collect();

        self.shown.retain(|of, _| there.contains(of));

        for (of, node) in now {
            match self.shown.get_mut(&of) {
                Some((_, before)) if *before == node => {}

                Some((voice, before)) => {
                    voice.shows(node.clone());
                    *before = node;
                }

                None => {
                    let voice = voice(&self.aloud, &self.bell);

                    voice.shows(node.clone());
                    self.shown.insert(of, (voice, node));
                }
            }
        }
    }
}

fn program() -> Program {
    Program {
        name: env!("CARGO_PKG_NAME").to_owned(),
        toolkit: "vde".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        locale: vde_words::spoken().code().to_owned(),
    }
}

fn voice(aloud: &Aloud, bell: &Arc<OwnedFd>) -> Voice {
    let bell = Arc::clone(bell);

    aloud.window(move || {
        let _ = write(&*bell, &1_u64.to_ne_bytes());
    })
}

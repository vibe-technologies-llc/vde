use vde_protocol::client::{
    vde_locker_v1::{self, VdeLockerV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::{Offers, Queue},
    summons::Reached,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gated {
    IsLocked,
    IsCovered,
    AnotherIsWanted,
}

#[derive(Clone, Debug)]
pub struct Latch {
    locker: VdeLockerV1,
    shell: VdeShellV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct Gate {
    queue: Queue<Heard>,
    heard: Heard,
    latch: Latch,
}

#[derive(Debug, Default)]
struct Heard(Vec<Gated>);

impl Gate {
    pub fn kept() -> Result<Self> {
        Self::as_locker(|shell, handle| shell.get_locker(handle, ()))
    }

    pub fn unable() -> Result<Self> {
        Self::as_locker(|shell, handle| shell.get_unable_locker(handle, ()))
    }

    fn as_locker(
        asked_for: impl FnOnce(&VdeShellV1, &QueueHandle<Heard>) -> VdeLockerV1,
    ) -> Result<Self> {
        let Reached {
            connection,
            queue,
            shell,
        } = Reached::new()?;

        let locker = asked_for(&shell, &queue.handle());

        Ok(Self {
            latch: Latch {
                locker,
                shell,
                connection,
            },
            queue,
            heard: Heard::default(),
        })
    }

    pub fn latch(&self) -> Latch {
        self.latch.clone()
    }

    pub fn wait(&mut self) -> Result<Vec<Gated>> {
        while self.heard.0.is_empty() {
            self.queue
                .hear(&mut self.heard)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(std::mem::take(&mut self.heard.0))
    }
}

impl Latch {
    pub fn locks(&self) {
        self.shell.lock();

        let _ = self.connection.flush();
    }

    pub fn unlocks(&self) {
        self.locker.unlock();

        let _ = self.connection.flush();
    }
}

impl Dispatch<WlRegistry, Offers> for Heard {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Heard: VdeShellV1);

impl Dispatch<VdeLockerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeLockerV1,
        event: vde_locker_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_locker_v1::Event::Asked => heard.0.push(Gated::IsLocked),
            vde_locker_v1::Event::Locked => heard.0.push(Gated::IsCovered),
            vde_locker_v1::Event::AnotherIsWanted => heard.0.push(Gated::AnotherIsWanted),
            _ => {}
        }
    }
}

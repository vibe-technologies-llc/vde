use std::{thread, time::Duration};

use vde_protocol::client::{
    vde_graphics_memory_v1::{self, VdeGraphicsMemoryV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::{Offers, Queue},
    summons::Reached,
};

const TOLD_SINCE: u32 = 3;

#[derive(Debug)]
pub struct GraphicsMemory {
    queue: Queue<Heard>,
    _raw: VdeGraphicsMemoryV1,
}

#[derive(Debug, Default)]
struct Heard(Vec<bool>);

impl GraphicsMemory {
    pub fn heard() -> Result<Self> {
        let Reached { queue, shell, .. } = Reached::new()?;

        if shell.version() < TOLD_SINCE {
            return Err(Error::NotOffered {
                interface: VdeGraphicsMemoryV1::interface().name,
            });
        }

        let raw = shell.get_graphics_memory(&queue.handle(), ());

        shell.destroy();
        Ok(Self { queue, _raw: raw })
    }

    pub fn watched(tells: impl Fn(bool) -> bool + Send + 'static) {
        const BETWEEN_TRIES: Duration = Duration::from_secs(5);

        thread::spawn(move || {
            loop {
                let heard = Self::heard();

                if let Err(Error::NotOffered { .. }) = heard {
                    return;
                }

                let Ok(mut memory) = heard else {
                    thread::sleep(BETWEEN_TRIES);
                    continue;
                };

                while let Ok(news) = memory.wait() {
                    if !news.into_iter().all(&tells) {
                        return;
                    }
                }

                if !tells(false) {
                    return;
                }
            }
        });
    }

    pub fn wait(&mut self) -> Result<Vec<bool>> {
        let mut heard = Heard::default();

        while heard.0.is_empty() {
            self.queue
                .hear(&mut heard)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(heard.0)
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

impl Dispatch<VdeGraphicsMemoryV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeGraphicsMemoryV1,
        event: vde_graphics_memory_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_graphics_memory_v1::Event::State { is_full } = event {
            heard.0.push(is_full != 0);
        }
    }
}

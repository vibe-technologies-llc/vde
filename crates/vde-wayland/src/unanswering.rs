use std::thread;

use vde_protocol::client::{
    vde_shell_v1::{self, VdeShellV1},
    vde_unanswering_v1::{self, VdeUnansweringV1},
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

#[derive(Clone, Debug)]
pub struct Unanswering {
    pub window: String,
    pub app_id: String,
    pub title: String,
    pub is_paused: bool,
    raw: VdeUnansweringV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct WhatHangs {
    queue: Queue<Heard>,
}

struct Heard {
    asks: Box<dyn Fn(Unanswering) + Send>,
}

impl Unanswering {
    pub fn end(&self) {
        self.raw.end(self.window.clone());

        let _ = self.connection.flush();
    }
}

impl WhatHangs {
    pub fn watched() -> Result<Self> {
        let Reached { queue, shell, .. } = Reached::new()?;

        if shell.version() < vde_shell_v1::REQ_GET_UNANSWERING_SINCE {
            return Err(Error::NotOffered {
                interface: VdeUnansweringV1::interface().name,
            });
        }

        shell.get_unanswering(&queue.handle(), ());
        shell.destroy();
        Ok(Self { queue })
    }

    pub fn tell(mut self, asks: impl Fn(Unanswering) + Send + 'static) {
        let mut heard = Heard {
            asks: Box::new(asks),
        };

        thread::spawn(move || while self.queue.hear(&mut heard).is_ok() {});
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

impl Dispatch<VdeUnansweringV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &VdeUnansweringV1,
        event: vde_unanswering_v1::Event,
        (): &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_unanswering_v1::Event::Asks {
            window,
            app_id,
            title,
            is_paused,
        } = event
        {
            (heard.asks)(Unanswering {
                window,
                app_id,
                title,
                is_paused: is_paused != 0,
                raw: raw.clone(),
                connection: connection.clone(),
            });
        }
    }
}

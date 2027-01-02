use std::os::unix::net::UnixStream;

use vde_protocol::client::{
    vde_press_v1::{self, FindStatus, PressFailure, VdePressV1},
    vde_shell_v1::{self, VdeShellV1},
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressAsk {
    Find {
        request: u32,
        process: i32,
        width: i32,
        height: i32,
    },
    Press {
        request: u32,
        target: u32,
        is_secondary: bool,
    },
    Cancel {
        request: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressFound {
    Ok,
    NoAccessibility,
    JustEnabled,
    TimedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressFailed {
    Gone,
    NotPressed,
}

#[derive(Clone, Debug)]
pub struct PressReport {
    raw: VdePressV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct Press {
    queue: Queue<Heard>,
    heard: Heard,
    report: PressReport,
}

#[derive(Debug, Default)]
struct Heard(Vec<PressAsk>);

impl PressReport {
    pub fn target(&self, request: u32, target: u32, x: i32, y: i32, width: i32, height: i32) {
        self.raw.target(request, target, x, y, width, height);
    }

    pub fn batch(&self, request: u32) {
        self.raw.batch(request);

        let _ = self.connection.flush();
    }

    pub fn done(&self, request: u32, status: PressFound) {
        let status = match status {
            PressFound::Ok => FindStatus::Ok,
            PressFound::NoAccessibility => FindStatus::NoAccessibility,
            PressFound::JustEnabled => FindStatus::JustEnabled,
            PressFound::TimedOut => FindStatus::TimedOut,
        };

        self.raw.done(request, status);

        let _ = self.connection.flush();
    }

    pub fn pressed(&self, request: u32) {
        self.raw.pressed(request);

        let _ = self.connection.flush();
    }

    pub fn click(&self, request: u32, x: i32, y: i32, width: i32, height: i32, is_secondary: bool) {
        self.raw
            .click(request, x, y, width, height, u32::from(is_secondary));

        let _ = self.connection.flush();
    }

    pub fn failed(&self, request: u32, reason: PressFailed) {
        let reason = match reason {
            PressFailed::Gone => PressFailure::Gone,
            PressFailed::NotPressed => PressFailure::NotPressed,
        };

        self.raw.failed(request, reason);

        let _ = self.connection.flush();
    }
}

impl Press {
    pub fn taken() -> Result<Self> {
        Reached::new().and_then(Self::of)
    }

    pub fn over(socket: UnixStream) -> Result<Self> {
        let connection =
            Connection::from_socket(socket).map_err(|source| Error::NoCompositor { source })?;

        Reached::over(connection).and_then(Self::of)
    }

    fn of(reached: Reached<Heard>) -> Result<Self> {
        let Reached {
            queue,
            shell,
            connection,
        } = reached;

        if shell.version() < vde_shell_v1::REQ_GET_PRESS_SINCE {
            shell.destroy();
            return Err(Error::NotOffered {
                interface: "vde_press_v1",
            });
        }

        let raw = shell.get_press(&queue.handle(), ());

        shell.destroy();

        Ok(Self {
            queue,
            heard: Heard::default(),
            report: PressReport { raw, connection },
        })
    }

    pub fn report(&self) -> PressReport {
        self.report.clone()
    }

    pub fn wait(&mut self) -> Result<Vec<PressAsk>> {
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

impl Dispatch<VdePressV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdePressV1,
        event: vde_press_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_press_v1::Event::Find {
                request,
                process,
                width,
                height,
            } => heard.0.push(PressAsk::Find {
                request,
                process,
                width,
                height,
            }),

            vde_press_v1::Event::Press {
                request,
                target,
                secondary,
            } => heard.0.push(PressAsk::Press {
                request,
                target,
                is_secondary: secondary != 0,
            }),

            vde_press_v1::Event::Cancel { request } => {
                heard.0.push(PressAsk::Cancel { request });
            }

            _ => {}
        }
    }
}

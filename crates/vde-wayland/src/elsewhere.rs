use std::{
    io,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
};

use vde_core::Rect;
use vde_protocol::client::{
    vde_elsewhere_v1::{self, VdeElsewhereV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    backend::WaylandError,
    delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::{Offers, Queue},
    summons::Reached,
};

#[derive(Clone, Debug, PartialEq)]
pub enum AskedElsewhere {
    Barriers {
        zone_set: u32,
        barriers: Vec<(u32, [i32; 4])>,
    },
    Enable,
    Disable,
    Release {
        activation: u32,
        place: Option<(f64, f64)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SentElsewhere {
    Motion {
        dx: f64,
        dy: f64,
    },
    Button {
        code: u32,
        is_pressed: bool,
    },
    Scroll {
        dx: f64,
        dy: f64,
    },
    Notches {
        x: i32,
        y: i32,
    },
    ScrollEnds,
    Key {
        code: u32,
        is_pressed: bool,
    },
    Modifiers {
        pressed: u32,
        latched: u32,
        locked: u32,
        group: u32,
    },
    Frame {
        microseconds: u64,
    },
}

#[derive(Debug)]
pub enum FromElsewhere {
    Zones {
        screens: Vec<Rect>,
        keymap: Option<(OwnedFd, u32)>,
        zone_set: u32,
    },
    Activated {
        activation: u32,
        barrier: u32,
        at: (f64, f64),
    },
    Deactivated {
        activation: u32,
        at: (f64, f64),
    },
    Sent(SentElsewhere),
}

#[derive(Debug)]
pub struct Elsewhere {
    queue: Queue<Told>,
    told: Told,
    raw: VdeElsewhereV1,
}

#[derive(Debug, Default)]
struct Told {
    screens: Vec<Rect>,
    keymap: Option<(OwnedFd, u32)>,
    news: Vec<FromElsewhere>,
}

impl Elsewhere {
    pub fn taken(devices: u32) -> Result<Self> {
        let connection =
            Connection::connect_to_env().map_err(|source| Error::NoCompositor { source })?;

        Self::asked_over(connection, devices)
    }

    pub fn over(socket: UnixStream, devices: u32) -> Result<Self> {
        let connection =
            Connection::from_socket(socket).map_err(|source| Error::NoCompositor { source })?;

        Self::asked_over(connection, devices)
    }

    fn asked_over(connection: Connection, devices: u32) -> Result<Self> {
        let Reached {
            mut queue, shell, ..
        } = Reached::<Told>::over(connection)?;
        let mut told = Told::default();

        let raw = shell.get_elsewhere(devices, &queue.handle(), ());

        shell.destroy();
        queue
            .catch_up(&mut told)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })?;

        Ok(Self { queue, told, raw })
    }

    pub fn asks(&mut self, asked: &AskedElsewhere) -> Result<()> {
        match asked {
            AskedElsewhere::Barriers { zone_set, barriers } => {
                for &(number, [x1, y1, x2, y2]) in barriers {
                    self.raw.barrier(number, x1, y1, x2, y2);
                }

                self.raw.barriers_are_set(*zone_set);
            }

            AskedElsewhere::Enable => self.raw.enable(),
            AskedElsewhere::Disable => self.raw.disable(),

            &AskedElsewhere::Release { activation, place } => {
                let (x, y) = place.unwrap_or_default();

                self.raw.release(activation, place.is_some().into(), x, y);
            }
        }

        self.flush()
    }

    pub fn flush(&self) -> Result<()> {
        match self.queue.flush() {
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            flushed => flushed.map_err(lost),
        }
    }

    pub fn hears(&mut self) -> Result<Vec<FromElsewhere>> {
        if let Some(reading) = self.queue.prepare_read() {
            match reading.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(source) => return Err(lost(source)),
            }
        }

        self.queue
            .dispatch_pending(&mut self.told)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })?;

        Ok(std::mem::take(&mut self.told.news))
    }
}

impl AsFd for Elsewhere {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.queue.as_fd()
    }
}

fn lost(source: WaylandError) -> Error {
    Error::ConnectionLost { source }
}

impl Dispatch<WlRegistry, Offers> for Told {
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

delegate_noop!(Told: VdeShellV1);

impl Dispatch<VdeElsewhereV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &VdeElsewhereV1,
        event: vde_elsewhere_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let sent = match event {
            vde_elsewhere_v1::Event::Screen {
                x,
                y,
                width,
                height,
            } => {
                told.screens.push(Rect::new(x, y, width, height));
                return;
            }

            vde_elsewhere_v1::Event::Keymap { keymap, size } => {
                told.keymap = Some((keymap, size));
                return;
            }

            vde_elsewhere_v1::Event::Done { zone_set } => {
                told.news.push(FromElsewhere::Zones {
                    screens: std::mem::take(&mut told.screens),
                    keymap: told.keymap.take(),
                    zone_set,
                });
                return;
            }

            vde_elsewhere_v1::Event::Activated {
                activation,
                barrier,
                x,
                y,
            } => {
                told.news.push(FromElsewhere::Activated {
                    activation,
                    barrier,
                    at: (x, y),
                });
                return;
            }

            vde_elsewhere_v1::Event::Deactivated { activation, x, y } => {
                told.news.push(FromElsewhere::Deactivated {
                    activation,
                    at: (x, y),
                });
                return;
            }

            vde_elsewhere_v1::Event::Motion { dx, dy } => SentElsewhere::Motion { dx, dy },

            vde_elsewhere_v1::Event::Button { button, is_pressed } => SentElsewhere::Button {
                code: button,
                is_pressed: is_pressed != 0,
            },

            vde_elsewhere_v1::Event::Scroll { dx, dy } => SentElsewhere::Scroll { dx, dy },
            vde_elsewhere_v1::Event::Notches { x, y } => SentElsewhere::Notches { x, y },
            vde_elsewhere_v1::Event::ScrollEnds => SentElsewhere::ScrollEnds,

            vde_elsewhere_v1::Event::Key { code, is_pressed } => SentElsewhere::Key {
                code,
                is_pressed: is_pressed != 0,
            },

            vde_elsewhere_v1::Event::Modifiers {
                pressed,
                latched,
                locked,
                group,
            } => SentElsewhere::Modifiers {
                pressed,
                latched,
                locked,
                group,
            },

            vde_elsewhere_v1::Event::Frame {
                microseconds_high,
                microseconds_low,
            } => SentElsewhere::Frame {
                microseconds: u64::from(microseconds_high) << 32 | u64::from(microseconds_low),
            },

            _ => return,
        };

        told.news.push(FromElsewhere::Sent(sent));
    }
}

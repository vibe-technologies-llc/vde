use std::{
    io,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
};

use vde_core::Rect;
use vde_protocol::client::{
    vde_remote_v1::{self, VdeRemoteV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    backend::WaylandError,
    delegate_noop,
    protocol::{
        wl_callback::{self, WlCallback},
        wl_registry::{self, WlRegistry},
    },
};

use crate::{
    Error, Result,
    hearing::{Offers, Queue},
    summons::Reached,
};

#[derive(Clone, Debug, PartialEq)]
pub enum RemoteInput {
    MoveBy {
        dx: f64,
        dy: f64,
    },
    Point {
        x: f64,
        y: f64,
    },
    PointAtWindow {
        window: String,
        x: f64,
        y: f64,
        of: (u32, u32),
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
    Touch {
        finger: u32,
        is_new: bool,
        x: f64,
        y: f64,
    },
    TouchAtWindow {
        finger: u32,
        is_new: bool,
        window: String,
        x: f64,
        y: f64,
        of: (u32, u32),
    },
    Lift {
        finger: u32,
    },
    TouchesTold,
    Key {
        code: u32,
        is_pressed: bool,
    },
    Symbol {
        keysym: u32,
        is_pressed: bool,
    },
    LetGo,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RemoteScreen {
    pub name: String,
    pub area: Rect,
    pub scale: f64,
}

#[derive(Debug)]
pub enum FromTheDesktop {
    Desk {
        screens: Vec<RemoteScreen>,
        keymap: Option<(OwnedFd, u32)>,
    },
    CaughtUp,
    Ended,
}

#[derive(Debug)]
pub struct Remote {
    queue: Queue<Told>,
    told: Told,
    raw: VdeRemoteV1,
    connection: Connection,
}

#[derive(Debug, Default)]
struct Told {
    screens: Vec<RemoteScreen>,
    keymap: Option<(OwnedFd, u32)>,
    news: Vec<FromTheDesktop>,
}

impl Remote {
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
            mut queue,
            shell,
            connection,
        } = Reached::<Told>::over(connection)?;
        let mut told = Told::default();

        let raw = shell.get_remote(devices, &queue.handle(), ());

        shell.destroy();
        queue
            .catch_up(&mut told)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })?;

        Ok(Self {
            queue,
            told,
            raw,
            connection,
        })
    }

    pub fn asks(&mut self, inputs: &[RemoteInput]) -> Result<()> {
        for input in inputs {
            match input {
                &RemoteInput::MoveBy { dx, dy } => self.raw.move_by(dx, dy),
                &RemoteInput::Point { x, y } => self.raw.point(x, y),

                RemoteInput::PointAtWindow {
                    window,
                    x,
                    y,
                    of: (wide, tall),
                } => {
                    self.raw
                        .point_at_window(window.clone(), *x, *y, *wide, *tall);
                }

                &RemoteInput::Button { code, is_pressed } => {
                    self.raw.button(code, is_pressed.into());
                }

                &RemoteInput::Scroll { dx, dy } => self.raw.scroll(dx, dy),
                &RemoteInput::Notches { x, y } => self.raw.notches(x, y),
                RemoteInput::ScrollEnds => self.raw.scroll_ends(),

                &RemoteInput::Touch {
                    finger,
                    is_new,
                    x,
                    y,
                } => self.raw.touch(finger, is_new.into(), x, y),

                RemoteInput::TouchAtWindow {
                    finger,
                    is_new,
                    window,
                    x,
                    y,
                    of: (wide, tall),
                } => {
                    self.raw.touch_window(
                        *finger,
                        (*is_new).into(),
                        window.clone(),
                        *x,
                        *y,
                        *wide,
                        *tall,
                    );
                }

                &RemoteInput::Lift { finger } => self.raw.lift(finger),
                RemoteInput::TouchesTold => self.raw.touches_told(),

                &RemoteInput::Key { code, is_pressed } => self.raw.key(code, is_pressed.into()),

                &RemoteInput::Symbol { keysym, is_pressed } => {
                    self.raw.symbol(keysym, is_pressed.into());
                }

                RemoteInput::LetGo => self.raw.let_go(),
            }
        }

        self.connection.display().sync(&self.queue.handle(), ());
        self.flush()
    }

    pub fn flush(&self) -> Result<()> {
        match self.queue.flush() {
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            flushed => flushed.map_err(lost),
        }
    }

    pub fn hears(&mut self) -> Result<Vec<FromTheDesktop>> {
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

impl AsFd for Remote {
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

impl Dispatch<WlCallback, ()> for Told {
    fn event(
        told: &mut Self,
        _: &WlCallback,
        _: wl_callback::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        told.news.push(FromTheDesktop::CaughtUp);
    }
}

impl Dispatch<VdeRemoteV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &VdeRemoteV1,
        event: vde_remote_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_remote_v1::Event::Screen {
                name,
                x,
                y,
                width,
                height,
                scale,
            } => told.screens.push(RemoteScreen {
                name,
                area: Rect::new(x, y, width, height),
                scale,
            }),

            vde_remote_v1::Event::Keymap { keymap, size } => told.keymap = Some((keymap, size)),

            vde_remote_v1::Event::Done => told.news.push(FromTheDesktop::Desk {
                screens: std::mem::take(&mut told.screens),
                keymap: told.keymap.take(),
            }),

            vde_remote_v1::Event::Ended => told.news.push(FromTheDesktop::Ended),
            _ => {}
        }
    }
}

use vde_core::Rect;
use vde_protocol::client::{
    vde_launcher_v1::{self, VdeLauncherV1},
    vde_shell_v1::{VdeShellV1, Way},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::{Globals, Offers, Queue},
};

pub(crate) struct Reached<S> {
    pub connection: Connection,
    pub queue: Queue<S>,
    pub shell: VdeShellV1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choosing {
    BySearch,
    FromAMenu,
    OfWhatWasCopied,
    OfEmoji,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caret {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug)]
pub struct Bell {
    pub(crate) shell: VdeShellV1,
    pub(crate) connection: Connection,
}

#[derive(Debug)]
pub struct Summons {
    queue: Queue<Asked>,
    asked: Asked,
}

#[derive(Debug, Default)]
struct Asked {
    how: Option<Choosing>,
    screen: String,
    over: String,
    pointed: (i32, i32),
    caret: Option<Caret>,
    window: Option<Rect>,
}

impl<S> Reached<S>
where
    S: Dispatch<WlRegistry, Offers> + Dispatch<VdeShellV1, ()> + 'static,
{
    pub fn new() -> Result<Self> {
        let connection =
            Connection::connect_to_env().map_err(|source| Error::NoCompositor { source })?;

        Self::over(connection)
    }

    pub fn over(connection: Connection) -> Result<Self> {
        let (globals, queue) =
            Globals::offered::<S>(&connection).map_err(|source| Error::NoRegistry { source })?;

        let shell = globals
            .bind(&queue.handle(), 1..=11, ())
            .map_err(|_| Error::NotOffered {
                interface: VdeShellV1::interface().name,
            })?;

        Ok(Self {
            connection,
            queue,
            shell,
        })
    }
}

impl From<Choosing> for Way {
    fn from(choosing: Choosing) -> Self {
        match choosing {
            Choosing::BySearch => Self::Search,
            Choosing::FromAMenu => Self::Menu,
            Choosing::OfWhatWasCopied => Self::Copied,
            Choosing::OfEmoji => Self::Emoji,
        }
    }
}

impl Bell {
    pub fn found() -> Result<Self> {
        let Reached {
            shell, connection, ..
        } = Reached::<Asked>::new()?;

        Ok(Self { shell, connection })
    }

    pub fn is_heard(&self) {
        let _ = self.connection.roundtrip();
    }

    pub fn stop_the_films(&self) {
        self.shell.stop_films();

        let _ = self.connection.flush();
    }

    pub fn end_the_remotes(&self) {
        self.shell.end_remotes();

        let _ = self.connection.flush();
    }

    pub fn ring(&self, choosing: Choosing) {
        self.shell.open_launcher(choosing.into());

        let _ = self.connection.flush();
    }

    pub fn show_the_desktop(&self) {
        self.shell.show_desktop();

        let _ = self.connection.flush();
    }

    pub fn use_layout(&self, layout: u32) {
        self.shell.use_layout(layout);

        let _ = self.connection.flush();
    }

    pub fn show_all_windows(&self) {
        self.shell.show_all_windows();

        let _ = self.connection.flush();
    }

    pub fn lock_for_another(&self) {
        self.shell.lock_for_another();

        let _ = self.connection.flush();
    }

    pub fn lock(&self) {
        self.shell.lock();

        let _ = self.connection.flush();
    }

    pub fn leave(&self) {
        self.shell.leave();

        let _ = self.connection.flush();
    }
}

impl Summons {
    pub fn awaited(ways: &[Choosing]) -> Result<Self> {
        let Reached { queue, shell, .. } = Reached::new()?;

        for choosing in ways {
            shell.get_launcher((*choosing).into(), &queue.handle(), *choosing);
        }

        shell.destroy();

        Ok(Self {
            queue,
            asked: Asked::default(),
        })
    }

    pub fn over(&self) -> &str {
        &self.asked.over
    }

    pub fn screen(&self) -> &str {
        &self.asked.screen
    }

    pub const fn pointed(&self) -> (i32, i32) {
        self.asked.pointed
    }

    pub const fn caret(&self) -> Option<Caret> {
        self.asked.caret
    }

    pub const fn window(&self) -> Option<Rect> {
        self.asked.window
    }

    pub fn wait(&mut self) -> Result<Choosing> {
        loop {
            if let Some(choosing) = self.asked.how.take() {
                return Ok(choosing);
            }

            self.queue
                .hear(&mut self.asked)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }
    }
}

impl Dispatch<WlRegistry, Offers> for Asked {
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

delegate_noop!(Asked: VdeShellV1);

impl Dispatch<VdeLauncherV1, Choosing> for Asked {
    fn event(
        asked: &mut Self,
        _: &VdeLauncherV1,
        event: vde_launcher_v1::Event,
        choosing: &Choosing,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_launcher_v1::Event::Over { app_id } => {
                asked.over = app_id;
                asked.caret = None;
                asked.window = None;
            }

            vde_launcher_v1::Event::Window {
                x,
                y,
                width,
                height,
            } => asked.window = Some(Rect::new(x, y, width, height)),

            vde_launcher_v1::Event::Caret {
                x,
                y,
                width,
                height,
            } => {
                asked.caret = Some(Caret {
                    x,
                    y,
                    width,
                    height,
                });
            }

            vde_launcher_v1::Event::Pointed { x, y } => asked.pointed = (x, y),

            vde_launcher_v1::Event::Asked { screen } => {
                asked.how = Some(*choosing);
                asked.screen = screen;
            }

            _ => {}
        }
    }
}

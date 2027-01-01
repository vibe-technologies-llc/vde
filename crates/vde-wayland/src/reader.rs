use std::os::unix::net::UnixStream;

use vde_protocol::client::{
    vde_reader_v1::{self, VdeReaderV1},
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

#[derive(Clone, Debug)]
pub struct Grabbing {
    raw: VdeReaderV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct Reader {
    queue: Queue<Told>,
    told: Told,
    grabbing: Grabbing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyRead {
    pub is_pressed: bool,
    pub modifiers: u32,
    pub keysym: u32,
    pub unichar: u32,
    pub keycode: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnderPointer {
    pub process: i32,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForTheReader {
    Key(KeyRead),
    Asked,
    Pointed(Option<UnderPointer>),
    PointerMoved,
}

#[derive(Debug, Default)]
struct Told(Vec<ForTheReader>);

impl Grabbing {
    pub fn locates_the_pointer(&self) {
        self.raw.locates_the_pointer();

        let _ = self.connection.flush();
    }

    pub fn watches(&self, is_watching: bool) {
        self.raw.watches(u32::from(is_watching));

        let _ = self.connection.flush();
    }

    pub fn grabs_all(&self, is_grabbing: bool) {
        self.raw.grabs_all(u32::from(is_grabbing));

        let _ = self.connection.flush();
    }

    pub fn grabs(&self, modifiers: &[u32], strokes: &[(u32, u32)]) {
        const AT_ONCE: usize = 128;

        for keysym in modifiers {
            self.raw.grabs_a_modifier(*keysym);
        }

        for some in strokes.chunks(AT_ONCE) {
            for (keysym, held) in some {
                self.raw.grabs_a_stroke(*keysym, *held);
            }

            let _ = self.connection.flush();
        }

        self.raw.grabs_those();

        let _ = self.connection.flush();
    }
}

impl Reader {
    pub fn taken() -> Result<Self> {
        Reached::new().map(Self::of)
    }

    pub fn over(socket: UnixStream) -> Result<Self> {
        let connection =
            Connection::from_socket(socket).map_err(|source| Error::NoCompositor { source })?;

        Reached::over(connection).map(Self::of)
    }

    fn of(reached: Reached<Told>) -> Self {
        let Reached {
            queue,
            shell,
            connection,
        } = reached;

        let raw = shell.get_reader(&queue.handle(), ());

        shell.destroy();

        Self {
            queue,
            told: Told::default(),
            grabbing: Grabbing { raw, connection },
        }
    }

    pub fn grabbing(&self) -> Grabbing {
        self.grabbing.clone()
    }

    pub fn wait(&mut self) -> Result<Vec<ForTheReader>> {
        while self.told.0.is_empty() {
            self.queue
                .hear(&mut self.told)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(std::mem::take(&mut self.told.0))
    }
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

impl Dispatch<VdeReaderV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &VdeReaderV1,
        event: vde_reader_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_reader_v1::Event::Struck {
                is_pressed,
                modifiers,
                keysym,
                unichar,
                keycode,
            } => told.0.push(ForTheReader::Key(KeyRead {
                is_pressed: is_pressed != 0,
                modifiers,
                keysym,
                unichar,
                keycode,
            })),

            vde_reader_v1::Event::Asked => told.0.push(ForTheReader::Asked),

            vde_reader_v1::Event::Pointed { process, x, y } => {
                told.0
                    .push(ForTheReader::Pointed(Some(UnderPointer { process, x, y })));
            }

            vde_reader_v1::Event::Withheld => told.0.push(ForTheReader::Pointed(None)),
            vde_reader_v1::Event::PointerMoved => told.0.push(ForTheReader::PointerMoved),
            _ => {}
        }
    }
}

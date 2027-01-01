use std::{
    fs::File,
    io,
    os::{fd::AsFd, unix::fs::FileExt},
};

use rustix::fs::{MemfdFlags, memfd_create};
use vde_core::{Pixels, Point, Rect, Size};
use vde_protocol::client::vde_passes_v1::VdePassesV1;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::{self, WlOutput},
        wl_pointer::WlPointer,
        wl_registry::{self, WlRegistry},
        wl_seat::{self, Capability, WlSeat},
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
    },
};
use wayland_protocols::{
    ext::{
        image_capture_source::v1::client::{
            ext_image_capture_source_v1::ExtImageCaptureSourceV1,
            ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
        },
        image_copy_capture::v1::client::{
            ext_image_copy_capture_cursor_session_v1::{self, ExtImageCopyCaptureCursorSessionV1},
            ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
            ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
            ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
        },
    },
    xdg::xdg_output::zv1::client::{
        zxdg_output_manager_v1::ZxdgOutputManagerV1,
        zxdg_output_v1::{self, ZxdgOutputV1},
    },
};

use crate::{
    Error, Result, Screen, Wire,
    hearing::{Globals, Offers, Queue},
    passes::enters_with_its_pass,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub screen: Screen,
    pub name: String,
    pub area: Rect,
    pub pixels: Pixels,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointedOn {
    pub screen: Screen,
    pub origin: Point,
    pub pixels: Pixels,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PointerApart {
    On(Vec<PointedOn>),
    NotTold,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenApart {
    pub screens: Vec<Taken>,
    pub pointer: PointerApart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    TheScreen,
    ThePointer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pointer {
    LeftOut,
    Painted,
    Apart,
}

#[derive(Debug, Default)]
struct Progress {
    size: Option<Size>,
    knows_the_size: bool,
    is_over: bool,
    is_ready: bool,
    has_failed: bool,
}

#[derive(Debug, Default)]
struct Told {
    name: String,
    area: Rect,
    has_a_pointer: bool,
    is_pointed_in: bool,
    place: Point,
    tip: Point,
    picture: Progress,
    pointer: Progress,
}

struct Sessions<'a> {
    queue: Queue<Told>,
    captures: &'a ExtImageCopyCaptureManagerV1,
    shm: &'a WlShm,
    pointer: Option<WlPointer>,
}

impl Told {
    const fn of(&mut self, what: Of) -> &mut Progress {
        match what {
            Of::TheScreen => &mut self.picture,
            Of::ThePointer => &mut self.pointer,
        }
    }

    const fn is_waited_for(&mut self, what: Of) -> bool {
        let is_gone = matches!(what, Of::ThePointer) && !self.is_pointed_in;
        let progress = self.of(what);

        !progress.is_ready && !progress.has_failed && !progress.is_over && !is_gone
    }
}

impl Wire {
    pub fn pictures_of_the_screens(&self, shows_the_pointer: bool) -> Result<Vec<Taken>> {
        self.pictures(if shows_the_pointer {
            Pointer::Painted
        } else {
            Pointer::LeftOut
        })
        .map(|taken| taken.screens)
    }

    pub fn pictures_and_the_pointer(&self) -> Result<TakenApart> {
        self.pictures(Pointer::Apart)
    }

    fn pictures(&self, wanted: Pointer) -> Result<TakenApart> {
        let (globals, mut queue) = Globals::offered::<Told>(&self.connection)
            .map_err(|source| Error::NoRegistry { source })?;
        let handle = queue.handle();

        enters_with_its_pass(&globals, &handle);

        let sources: ExtOutputImageCaptureSourceManagerV1 = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| not_offered::<ExtOutputImageCaptureSourceManagerV1>())?;
        let captures: ExtImageCopyCaptureManagerV1 = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| not_offered::<ExtImageCopyCaptureManagerV1>())?;
        let shm: WlShm = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| not_offered::<WlShm>())?;
        let places: ZxdgOutputManagerV1 = globals
            .bind(&handle, 1..=3, ())
            .map_err(|_| not_offered::<ZxdgOutputManagerV1>())?;
        let screens: Vec<Screen> = globals.contents().with_list(|offered| {
            offered
                .iter()
                .filter(|global| global.interface == WlOutput::interface().name)
                .map(|global| Screen(global.name))
                .collect()
        });
        let pointer = if wanted == Pointer::Apart {
            pointer_of_the_seat(&globals, &mut queue)?
        } else {
            None
        };
        let options = if wanted == Pointer::Painted {
            Options::PaintCursors
        } else {
            Options::empty()
        };

        let mut is_told = pointer.is_some();
        let mut sessions = Sessions {
            queue,
            captures: &captures,
            shm: &shm,
            pointer,
        };
        let (mut taken, mut pointed) = (Vec::new(), Vec::new());

        for screen in screens {
            const NAMED_SINCE: u32 = 4;

            let output: WlOutput = globals.registry().bind(screen.0, NAMED_SINCE, &handle, ());
            let place = places.get_xdg_output(&output, &handle, ());
            let source = sources.create_source(&output, &handle, ());
            let mut told = Told::default();

            let (pixels, pointer) = sessions.pictures_of(&source, options, &mut told)?;

            is_told &= !told.pointer.is_over;
            source.destroy();
            place.destroy();
            pointed.extend(pointer.map(|pixels| PointedOn {
                screen,
                origin: Point {
                    x: told.place.x - told.tip.x,
                    y: told.place.y - told.tip.y,
                },
                pixels,
            }));
            taken.extend(pixels.map(|pixels| Taken {
                screen,
                name: told.name,
                area: told.area,
                pixels,
            }));
        }

        if let Some(pointer) = sessions
            .pointer
            .take()
            .filter(|pointer| pointer.version() >= 3)
        {
            pointer.release();
        }

        places.destroy();
        captures.destroy();
        sources.destroy();

        Ok(TakenApart {
            screens: taken,
            pointer: if is_told {
                PointerApart::On(pointed)
            } else {
                PointerApart::NotTold
            },
        })
    }
}

impl Sessions<'_> {
    fn pictures_of(
        &mut self,
        source: &ExtImageCaptureSourceV1,
        options: Options,
        told: &mut Told,
    ) -> Result<(Option<Pixels>, Option<Pixels>)> {
        let handle = self.queue.handle();

        let pointing = self.pointer.as_ref().map(|pointer| {
            let pointing =
                self.captures
                    .create_pointer_cursor_session(source, pointer, &handle, ());
            let session = pointing.get_capture_session(&handle, Of::ThePointer);

            (pointing, session)
        });
        let session = self
            .captures
            .create_session(source, options, &handle, Of::TheScreen);

        let picture = self.picture_of(&session, Of::TheScreen, told)?;
        let pointer = match &pointing {
            Some((_, session)) if told.is_pointed_in => self.pointer_of(session, told)?,
            _ => None,
        };

        session.destroy();

        if let Some((pointing, session)) = pointing {
            session.destroy();
            pointing.destroy();
        }

        Ok((picture, pointer))
    }

    fn pointer_of(
        &mut self,
        session: &ExtImageCopyCaptureSessionV1,
        told: &mut Told,
    ) -> Result<Option<Pixels>> {
        const AS_ITS_SIZE_CHANGES: usize = 3;

        for _ in 0..AS_ITS_SIZE_CHANGES {
            let taken = self.picture_of(session, Of::ThePointer, told)?;

            if taken.is_some() || !told.is_pointed_in || told.pointer.is_over {
                return Ok(taken);
            }

            told.pointer.has_failed = false;
        }

        Ok(None)
    }

    fn picture_of(
        &mut self,
        session: &ExtImageCopyCaptureSessionV1,
        what: Of,
        told: &mut Told,
    ) -> Result<Option<Pixels>> {
        while !told.of(what).knows_the_size && !told.of(what).is_over {
            self.hear(told)?;
        }

        let progress = told.of(what);
        let Some(size) = progress.size.filter(|_| !progress.is_over) else {
            return Ok(None);
        };
        let handle = self.queue.handle();
        let waiting = |source: io::Error| Error::Waiting { source };
        let mut pixels = Pixels::clear(size);

        let length = pixels.bytes.len();
        let memory = memfd_create("picture", MemfdFlags::CLOEXEC)
            .map(File::from)
            .map_err(|errno| waiting(errno.into()))?;

        memory.set_len(length as u64).map_err(waiting)?;

        let pool = self
            .shm
            .create_pool(memory.as_fd(), length as i32, &handle, ());
        let buffer = pool.create_buffer(
            0,
            size.width,
            size.height,
            size.width * Pixels::BYTES_OF_ONE as i32,
            match what {
                Of::TheScreen => Format::Xrgb8888,
                Of::ThePointer => Format::Argb8888,
            },
            &handle,
            (),
        );
        let frame = session.create_frame(&handle, what);

        frame.attach_buffer(&buffer);
        frame.damage_buffer(0, 0, size.width, size.height);
        frame.capture();

        while told.is_waited_for(what) {
            self.hear(told)?;
        }

        frame.destroy();
        buffer.destroy();
        pool.destroy();

        if !told.of(what).is_ready {
            return Ok(None);
        }

        memory
            .read_exact_at(&mut pixels.bytes, 0)
            .map_err(waiting)?;

        if what == Of::TheScreen {
            for [.., alpha] in pixels.bytes.as_chunks_mut::<4>().0 {
                *alpha = u8::MAX;
            }
        }

        Ok(Some(pixels))
    }

    fn hear(&mut self, told: &mut Told) -> Result<()> {
        self.queue
            .hear(told)
            .map(|_| ())
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })
    }
}

fn pointer_of_the_seat(globals: &Globals, queue: &mut Queue<Told>) -> Result<Option<WlPointer>> {
    let handle = queue.handle();
    let Ok(seat) = globals.bind::<WlSeat, Told, ()>(&handle, 1..=5, ()) else {
        return Ok(None);
    };
    let mut told = Told::default();

    queue
        .catch_up(&mut told)
        .map_err(|source| Error::NotUnderstood {
            source: Box::new(source),
        })?;

    Ok(told.has_a_pointer.then(|| seat.get_pointer(&handle, ())))
}

fn not_offered<I: Proxy>() -> Error {
    Error::NotOffered {
        interface: I::interface().name,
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

impl Dispatch<WlOutput, ()> for Told {
    fn event(
        told: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            told.name = name;
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, Of> for Told {
    fn event(
        told: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        what: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let progress = told.of(*what);

        match event {
            ext_image_copy_capture_session_v1::Event::BufferSize { width, height } => {
                progress.size = i32::try_from(width)
                    .ok()
                    .zip(i32::try_from(height).ok())
                    .map(|(width, height)| Size { width, height });
            }

            ext_image_copy_capture_session_v1::Event::Done => progress.knows_the_size = true,
            ext_image_copy_capture_session_v1::Event::Stopped => progress.is_over = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, Of> for Told {
    fn event(
        told: &mut Self,
        _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        what: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_image_copy_capture_frame_v1::Event::Ready => told.of(*what).is_ready = true,

            ext_image_copy_capture_frame_v1::Event::Failed { .. } => {
                told.of(*what).has_failed = true
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureCursorSessionV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &ExtImageCopyCaptureCursorSessionV1,
        event: ext_image_copy_capture_cursor_session_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_cursor_session_v1::Event;

        match event {
            Event::Enter => told.is_pointed_in = true,
            Event::Leave => told.is_pointed_in = false,
            Event::Position { x, y } => told.place = Point { x, y },
            Event::Hotspot { x, y } => told.tip = Point { x, y },
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for Told {
    fn event(
        told: &mut Self,
        _: &WlSeat,
        event: wl_seat::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(able),
        } = event
        {
            told.has_a_pointer = able.contains(Capability::Pointer);
        }
    }
}

impl Dispatch<ZxdgOutputV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                told.area.origin = Point { x, y };
            }

            zxdg_output_v1::Event::LogicalSize { width, height } => {
                told.area.size = Size { width, height };
            }

            _ => {}
        }
    }
}

delegate_noop!(Told: VdePassesV1);
delegate_noop!(Told: ignore WlPointer);
delegate_noop!(Told: ZxdgOutputManagerV1);
delegate_noop!(Told: ExtImageCaptureSourceV1);
delegate_noop!(Told: ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(Told: ExtImageCopyCaptureManagerV1);
delegate_noop!(Told: ignore WlShm);
delegate_noop!(Told: WlShmPool);
delegate_noop!(Told: ignore WlBuffer);

#[cfg(test)]
mod tests;

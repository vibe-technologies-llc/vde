use std::{
    fs::File,
    io,
    os::{fd::AsFd, unix::fs::FileExt},
};

use rustix::fs::{MemfdFlags, memfd_create};
use vde_core::{Pixels, Point, Rect, Size};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::{self, WlOutput},
        wl_registry::{self, WlRegistry},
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
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub screen: Screen,
    pub name: String,
    pub area: Rect,
    pub pixels: Pixels,
}

#[derive(Debug, Default)]
struct Told {
    name: String,
    area: Rect,
    size: Option<Size>,
    knows_the_size: bool,
    is_ready: bool,
    has_failed: bool,
}

impl Wire {
    pub fn pictures_of_the_screens(&self, shows_the_pointer: bool) -> Result<Vec<Taken>> {
        let (globals, mut queue) = Globals::offered::<Told>(&self.connection)
            .map_err(|source| Error::NoRegistry { source })?;
        let handle = queue.handle();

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
        let options = if shows_the_pointer {
            Options::PaintCursors
        } else {
            Options::empty()
        };
        let mut taken = Vec::new();

        for screen in screens {
            const NAMED_SINCE: u32 = 4;

            let output: WlOutput = globals.registry().bind(screen.0, NAMED_SINCE, &handle, ());
            let place = places.get_xdg_output(&output, &handle, ());
            let source = sources.create_source(&output, &handle, ());
            let session = captures.create_session(&source, options, &handle, ());
            let mut told = Told::default();

            let pixels = picture_of(&session, &shm, &mut queue, &mut told)?;

            session.destroy();
            source.destroy();
            place.destroy();
            taken.extend(pixels.map(|pixels| Taken {
                screen,
                name: told.name,
                area: told.area,
                pixels,
            }));
        }

        places.destroy();
        captures.destroy();
        sources.destroy();
        Ok(taken)
    }
}

fn picture_of(
    session: &ExtImageCopyCaptureSessionV1,
    shm: &WlShm,
    queue: &mut Queue<Told>,
    told: &mut Told,
) -> Result<Option<Pixels>> {
    let handle = queue.handle();
    let mut heard = |told: &mut Told| {
        queue.hear(told).map_err(|source| Error::NotUnderstood {
            source: Box::new(source),
        })
    };

    while !told.knows_the_size && !told.has_failed {
        heard(told)?;
    }

    let Some(size) = told.size.filter(|_| !told.has_failed) else {
        return Ok(None);
    };
    let waiting = |source: io::Error| Error::Waiting { source };
    let mut pixels = Pixels::clear(size);

    let length = pixels.bytes.len();
    let memory = memfd_create("picture", MemfdFlags::CLOEXEC)
        .map(File::from)
        .map_err(|errno| waiting(errno.into()))?;

    memory.set_len(length as u64).map_err(waiting)?;

    let pool = shm.create_pool(memory.as_fd(), length as i32, &handle, ());
    let buffer = pool.create_buffer(
        0,
        size.width,
        size.height,
        size.width * Pixels::BYTES_OF_ONE as i32,
        Format::Xrgb8888,
        &handle,
        (),
    );
    let frame = session.create_frame(&handle, ());

    frame.attach_buffer(&buffer);
    frame.damage_buffer(0, 0, size.width, size.height);
    frame.capture();

    while !told.is_ready && !told.has_failed {
        heard(told)?;
    }

    frame.destroy();
    buffer.destroy();
    pool.destroy();

    if told.has_failed {
        return Ok(None);
    }

    memory
        .read_exact_at(&mut pixels.bytes, 0)
        .map_err(waiting)?;

    for [.., alpha] in pixels.bytes.as_chunks_mut::<4>().0 {
        *alpha = u8::MAX;
    }

    Ok(Some(pixels))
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

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_image_copy_capture_session_v1::Event::BufferSize { width, height } => {
                told.size = i32::try_from(width)
                    .ok()
                    .zip(i32::try_from(height).ok())
                    .map(|(width, height)| Size { width, height });
            }

            ext_image_copy_capture_session_v1::Event::Done => told.knows_the_size = true,
            ext_image_copy_capture_session_v1::Event::Stopped => told.has_failed = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_image_copy_capture_frame_v1::Event::Ready => told.is_ready = true,
            ext_image_copy_capture_frame_v1::Event::Failed { .. } => told.has_failed = true,
            _ => {}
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

delegate_noop!(Told: ZxdgOutputManagerV1);
delegate_noop!(Told: ExtImageCaptureSourceV1);
delegate_noop!(Told: ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(Told: ExtImageCopyCaptureManagerV1);
delegate_noop!(Told: ignore WlShm);
delegate_noop!(Told: WlShmPool);
delegate_noop!(Told: ignore WlBuffer);

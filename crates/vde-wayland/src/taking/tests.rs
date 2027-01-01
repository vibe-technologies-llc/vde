use std::{
    fs::File,
    os::{
        fd::OwnedFd,
        unix::{fs::FileExt, net::UnixStream},
    },
    sync::Arc,
    thread,
};

use rustix::event::{PollFd, PollFlags, poll};
use vde_core::{Point, Rect, Size};
use wayland_protocols::{
    ext::{
        image_capture_source::v1::server::{
            ext_image_capture_source_v1::ExtImageCaptureSourceV1,
            ext_output_image_capture_source_manager_v1::{
                self, ExtOutputImageCaptureSourceManagerV1,
            },
        },
        image_copy_capture::v1::server::{
            ext_image_copy_capture_cursor_session_v1::{self, ExtImageCopyCaptureCursorSessionV1},
            ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1, FailureReason},
            ext_image_copy_capture_manager_v1::{self, ExtImageCopyCaptureManagerV1},
            ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
        },
    },
    xdg::xdg_output::zv1::server::{
        zxdg_output_manager_v1::{self, ZxdgOutputManagerV1},
        zxdg_output_v1::ZxdgOutputV1,
    },
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource,
    backend::{ClientData, ClientId, DisconnectReason},
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::WlOutput,
        wl_pointer::WlPointer,
        wl_seat::{self, Capability, WlSeat},
        wl_shm::{self, WlShm},
        wl_shm_pool::{self, WlShmPool},
    },
};

use super::{Of, PointerApart};
use crate::Wire;

const SCREEN: Size = Size {
    width: 8,
    height: 4,
};
const POINTER: Size = Size {
    width: 2,
    height: 3,
};

struct Guest;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    ThePointer,
    AnotherSizeAtFirst,
    NoPointer,
    NotApart,
}

struct Server {
    shows: Shows,
    buffer: Option<WlBuffer>,
    pointing: Option<ExtImageCopyCaptureCursorSessionV1>,
    pointers_session: Option<ExtImageCopyCaptureSessionV1>,
    refusals: usize,
}

impl ClientData for Guest {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

fn told_its_size(session: &ExtImageCopyCaptureSessionV1, Size { width, height }: Size) {
    session.buffer_size(width as u32, height as u32);
    session.done();
}

macro_rules! global {
    ($($interface:ty => $says:expr),* $(,)?) => {
        $(
            impl GlobalDispatch<$interface, ()> for Server {
                fn bind(
                    _: &mut Self,
                    _: &DisplayHandle,
                    _: &Client,
                    new: New<$interface>,
                    (): &(),
                    data: &mut DataInit<'_, Self>,
                ) {
                    let made = data.init(new, ());
                    let says: fn(&$interface) = $says;

                    says(&made);
                }
            }
        )*
    };
}

macro_rules! answers {
    ($($interface:ty, $held:ty, $request:ty => $answers:expr),* $(,)?) => {
        $(
            impl Dispatch<$interface, $held> for Server {
                fn request(
                    server: &mut Self,
                    _: &Client,
                    raw: &$interface,
                    request: $request,
                    held: &$held,
                    _: &DisplayHandle,
                    data: &mut DataInit<'_, Self>,
                ) {
                    let answers: fn(
                        &mut Self,
                        &$interface,
                        $request,
                        &$held,
                        &mut DataInit<'_, Self>,
                    ) = $answers;

                    answers(server, raw, request, held, data);
                }
            }
        )*
    };
}

global!(
    WlOutput => |output| output.name("DP-1".to_owned()),
    WlSeat => |seat| seat.capabilities(Capability::Pointer),
    WlShm => |_| {},
    ZxdgOutputManagerV1 => |_| {},
    ExtOutputImageCaptureSourceManagerV1 => |_| {},
    ExtImageCopyCaptureManagerV1 => |_| {},
);

answers!(
    WlSeat, (), wl_seat::Request => |_, _, request, (), data| {
        if let wl_seat::Request::GetPointer { id } = request {
            data.init(id, ());
        }
    },

    WlShm, (), wl_shm::Request => |_, _, request, (), data| {
        if let wl_shm::Request::CreatePool { id, fd, .. } = request {
            data.init(id, fd);
        }
    },

    WlShmPool, OwnedFd, wl_shm_pool::Request => |_, _, request, memory, data| {
        if let wl_shm_pool::Request::CreateBuffer { id, .. } = request {
            data.init(id, File::from(memory.try_clone().unwrap()));
        }
    },

    ZxdgOutputManagerV1, (), zxdg_output_manager_v1::Request => |_, _, request, (), data| {
        if let zxdg_output_manager_v1::Request::GetXdgOutput { id, .. } = request {
            let place = data.init(id, ());

            place.logical_position(10, 20);
            place.logical_size(SCREEN.width, SCREEN.height);
        }
    },

    ExtOutputImageCaptureSourceManagerV1, (), ext_output_image_capture_source_manager_v1::Request =>
        |_, _, request, (), data| {
            if let ext_output_image_capture_source_manager_v1::Request::CreateSource {
                source, ..
            } = request
            {
                data.init(source, ());
            }
        },

    ExtImageCopyCaptureManagerV1, (), ext_image_copy_capture_manager_v1::Request =>
        |server, _, request, (), data| match request {
            ext_image_copy_capture_manager_v1::Request::CreateSession { session, .. } => {
                told_its_size(&data.init(session, Of::TheScreen), SCREEN);
            }

            ext_image_copy_capture_manager_v1::Request::CreatePointerCursorSession {
                session,
                ..
            } => server.pointing = Some(data.init(session, ())),

            _ => {}
        },

    ExtImageCopyCaptureCursorSessionV1, (), ext_image_copy_capture_cursor_session_v1::Request =>
        |server, _, request, (), data| {
            if let ext_image_copy_capture_cursor_session_v1::Request::GetCaptureSession {
                session,
            } = request
            {
                let session = data.init(session, Of::ThePointer);

                if server.shows == Shows::NotApart {
                    session.stopped();
                } else {
                    told_its_size(&session, POINTER);
                }

                server.pointers_session = Some(session);
            }
        },

    ExtImageCopyCaptureSessionV1, Of, ext_image_copy_capture_session_v1::Request =>
        |_, _, request, of, data| {
            if let ext_image_copy_capture_session_v1::Request::CreateFrame { frame } = request {
                data.init(frame, *of);
            }
        },

    ExtImageCopyCaptureFrameV1, Of, ext_image_copy_capture_frame_v1::Request =>
        |server, raw, request, of, _| match request {
            ext_image_copy_capture_frame_v1::Request::AttachBuffer { buffer } => {
                server.buffer = Some(buffer);
            }

            ext_image_copy_capture_frame_v1::Request::Capture => server.captures(raw, *of),
            _ => {}
        },

    WlOutput, (), <WlOutput as Resource>::Request => |_, _, _, (), _| {},
    WlPointer, (), <WlPointer as Resource>::Request => |_, _, _, (), _| {},
    WlBuffer, File, <WlBuffer as Resource>::Request => |_, _, _, _, _| {},
    ZxdgOutputV1, (), <ZxdgOutputV1 as Resource>::Request => |_, _, _, (), _| {},
    ExtImageCaptureSourceV1, (), <ExtImageCaptureSourceV1 as Resource>::Request =>
        |_, _, _, (), _| {},
);

impl Server {
    fn captures(&mut self, frame: &ExtImageCopyCaptureFrameV1, of: Of) {
        let size = match of {
            Of::TheScreen => SCREEN,
            Of::ThePointer => POINTER,
        };
        let is_there = matches!(self.shows, Shows::ThePointer | Shows::AnotherSizeAtFirst);

        if of == Of::TheScreen
            && is_there
            && let Some(pointing) = &self.pointing
        {
            pointing.enter();
            pointing.position(3, 1);
            pointing.hotspot(1, 2);
        }

        if of == Of::ThePointer && self.shows == Shows::AnotherSizeAtFirst && self.refusals == 0 {
            self.refusals += 1;

            if let Some(session) = &self.pointers_session {
                told_its_size(session, POINTER);
            }

            frame.failed(FailureReason::BufferConstraints);
            return;
        }

        let dot = match of {
            Of::TheScreen => [5; 4],
            Of::ThePointer => [7; 4],
        };
        let memory = self.buffer.take().unwrap();

        memory
            .data::<File>()
            .unwrap()
            .write_all_at(&dot.repeat((size.width * size.height) as usize), 0)
            .unwrap();
        frame.ready();
    }
}

fn wire_to_who(shows: Shows) -> Wire {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut server = Server {
        shows,
        buffer: None,
        pointing: None,
        pointers_session: None,
        refusals: 0,
    };

    thread::spawn(move || {
        let mut display = Display::<Server>::new().unwrap();

        let mut handle = display.handle();

        handle.create_global::<Server, WlOutput, _>(4, ());
        handle.create_global::<Server, WlSeat, _>(5, ());
        handle.create_global::<Server, WlShm, _>(1, ());
        handle.create_global::<Server, ZxdgOutputManagerV1, _>(3, ());
        handle.create_global::<Server, ExtOutputImageCaptureSourceManagerV1, _>(1, ());
        handle.create_global::<Server, ExtImageCopyCaptureManagerV1, _>(1, ());
        handle.insert_client(theirs, Arc::new(Guest)).unwrap();

        loop {
            let backend = display.backend();
            let mut watched = [PollFd::from_borrowed_fd(backend.poll_fd(), PollFlags::IN)];

            if poll(&mut watched, None).is_err()
                || display.dispatch_clients(&mut server).is_err()
                || display.flush_clients().is_err()
            {
                return;
            }
        }
    });

    Wire::over(ours, |_| {}).unwrap()
}

#[test]
fn the_pointer_is_taken_apart_from_the_screen_it_is_on() {
    for shows in [Shows::ThePointer, Shows::AnotherSizeAtFirst] {
        let taken = wire_to_who(shows).pictures_and_the_pointer().unwrap();

        assert_eq!(taken.screens.len(), 1);
        assert_eq!(taken.screens[0].name, "DP-1");
        assert_eq!(taken.screens[0].area, Rect::new(10, 20, 8, 4));
        assert_eq!(taken.screens[0].pixels.bytes[..4], [5, 5, 5, 255]);

        let PointerApart::On(pointed) = taken.pointer else {
            panic!("the pointer was not told apart");
        };

        assert_eq!(pointed.len(), 1);
        assert_eq!(pointed[0].screen, taken.screens[0].screen);
        assert_eq!(pointed[0].origin, Point { x: 2, y: -1 });
        assert_eq!(pointed[0].pixels.size, POINTER);
        assert_eq!(pointed[0].pixels.bytes, [7; 24]);
    }
}

#[test]
fn a_screen_is_taken_where_no_pointer_is_or_none_is_told_apart() {
    let without = wire_to_who(Shows::NoPointer)
        .pictures_and_the_pointer()
        .unwrap();
    let not_apart = wire_to_who(Shows::NotApart)
        .pictures_and_the_pointer()
        .unwrap();

    assert_eq!(without.screens.len(), 1);
    assert_eq!(without.pointer, PointerApart::On(Vec::new()));
    assert_eq!(not_apart.screens.len(), 1);
    assert_eq!(not_apart.pointer, PointerApart::NotTold);
}

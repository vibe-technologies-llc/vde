use std::sync::atomic::{AtomicBool, Ordering};

use vde_color::Display;
use vde_core::{DmaBuf, Point, Rect, Size, Turn};
use wayland_protocols_wlr::screencopy::v1::server::{
    zwlr_screencopy_frame_v1::{self, Flags, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::ClientId,
    protocol::{wl_output::WlOutput, wl_shm::Format},
};

use super::{
    Shell,
    buffer::Buffer,
    capture::{Asks, Source, buffer_of},
    leaves::Leave,
};

const DRAWN_SINCE: u32 = 3;
const BYTES_OF_A_PIXEL: u32 = 4;

#[derive(Debug)]
pub struct Older {
    pub frame: ZwlrScreencopyFrameV1,
    pub tells_what_changed: bool,
}

#[derive(Clone, Debug)]
pub struct Framed {
    screen: String,
    region: Rect,
    turned: Turn,
    has_the_pointer: bool,
}

#[derive(Debug)]
pub struct Frame {
    framed: Option<Framed>,
    is_used: AtomicBool,
}

impl Framed {
    fn source(&self) -> Source {
        Source::Screen(self.screen.clone())
    }

    const fn size_as_the_screen_lies(&self) -> Size {
        self.turned.size(self.region.size)
    }
}

impl Older {
    pub fn was_taken(
        &self,
        (width, height): (i32, i32),
        (seconds_high, seconds_low, nanoseconds): (u32, u32, u32),
    ) {
        self.frame.flags(Flags::empty());

        if self.tells_what_changed {
            self.frame
                .damage(0, 0, width.unsigned_abs(), height.unsigned_abs());
        }

        self.frame.ready(seconds_high, seconds_low, nanoseconds);
    }
}

impl Shell {
    fn frame(
        &self,
        output: &WlOutput,
        region: Option<Rect>,
        has_the_pointer: bool,
    ) -> Option<Framed> {
        let name = output.data::<String>()?;
        let screen = self
            .screens
            .iter()
            .find(|screen| screen.shown.name == *name)?;
        let whole = Rect {
            size: screen.shown.size,
            ..Rect::default()
        };

        let region = region.map_or(whole, |region| {
            let wanted = screen.shown.scale.area(region);
            let width = whole.size.width.max(0);
            let height = whole.size.height.max(0);

            let left = wanted.origin.x.clamp(0, width);
            let top = wanted.origin.y.clamp(0, height);

            Rect {
                origin: Point { x: left, y: top },
                size: Size {
                    width: wanted.right().clamp(left, width) - left,
                    height: wanted.bottom().clamp(top, height) - top,
                },
            }
        });

        (!region.is_empty()).then(|| Framed {
            screen: name.clone(),
            region,
            turned: screen.shown.turned,
            has_the_pointer,
        })
    }

    fn offer_a_frame(&self, raw: &ZwlrScreencopyFrameV1, framed: &Framed) {
        let Size { width, height } = framed.size_as_the_screen_lies();

        let (width, height) = (width.unsigned_abs(), height.unsigned_abs());

        raw.buffer(Format::Xrgb8888, width, height, width * BYTES_OF_A_PIXEL);

        if raw.version() >= DRAWN_SINCE {
            if self
                .cards
                .draws_on_whatever_programs_bring(&framed.screen, DmaBuf::XRGB8888)
            {
                raw.linux_dmabuf(DmaBuf::XRGB8888, width, height);
            }

            raw.buffer_done();
        }
    }
}

impl Shell {
    pub(super) fn offer_the_awaited_frames(&mut self) {
        let awaited = std::mem::take(&mut self.captures.awaited);

        for (raw, framed) in awaited {
            let leave = raw
                .client()
                .and_then(|client| self.leave_of(&client, &framed.source()))
                .unwrap_or(Leave::Refused);

            match leave {
                Leave::Awaited => self.captures.awaited.push((raw, framed)),
                Leave::Given => self.offer_a_frame(&raw, &framed),
                Leave::Refused => raw.failed(),
            }
        }
    }
}

impl Dispatch<ZwlrScreencopyManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let (frame, framed) = match request {
            zwlr_screencopy_manager_v1::Request::CaptureOutput {
                frame,
                overlay_cursor,
                output,
            } => (frame, shell.frame(&output, None, overlay_cursor != 0)),

            zwlr_screencopy_manager_v1::Request::CaptureOutputRegion {
                frame,
                overlay_cursor,
                output,
                x,
                y,
                width,
                height,
            } => (
                frame,
                shell.frame(
                    &output,
                    Some(Rect::new(x, y, width, height)),
                    overlay_cursor != 0,
                ),
            ),

            _ => return,
        };

        let framed = framed.filter(|_| shell.lets::<ZwlrScreencopyManagerV1>(client));
        let made = data.init(
            frame,
            Frame {
                framed: framed.clone(),
                is_used: AtomicBool::new(false),
            },
        );

        let Some(framed) = framed else {
            made.failed();
            return;
        };

        match shell.asks_for_leave(client, &framed.source()) {
            Leave::Awaited => shell.captures.awaited.push((made, framed)),
            Leave::Given => shell.offer_a_frame(&made, &framed),
            Leave::Refused => made.failed(),
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, Frame> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ZwlrScreencopyFrameV1,
        request: zwlr_screencopy_frame_v1::Request,
        frame: &Frame,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let (buffer, tells_what_changed) = match request {
            zwlr_screencopy_frame_v1::Request::Copy { buffer } => (buffer, false),
            zwlr_screencopy_frame_v1::Request::CopyWithDamage { buffer } => (buffer, true),
            _ => return,
        };
        let Some(framed) = &frame.framed else {
            return;
        };

        if frame.is_used.swap(true, Ordering::Relaxed) {
            raw.post_error(
                zwlr_screencopy_frame_v1::Error::AlreadyUsed,
                "the frame was copied already",
            );
            return;
        }

        let may_capture = shell.lets::<ZwlrScreencopyManagerV1>(client)
            && shell.may_see(client, &framed.source());

        if !may_capture {
            shell.captures.awaited.retain(|(frame, _)| frame != raw);
            raw.failed();
            return;
        }

        let fits = |buffer: &Buffer| {
            buffer.size() == framed.size_as_the_screen_lies() && buffer.is_for_screencopy()
        };

        let Some(buffer) = buffer_of(&buffer).filter(fits) else {
            raw.post_error(
                zwlr_screencopy_frame_v1::Error::InvalidBuffer,
                "the buffer is not as large as was said",
            );
            return;
        };
        let seen = shell
            .captures
            .seen_by_the_older(&client.id())
            .filter(|_| tells_what_changed);

        shell.capture_later(
            (framed.source(), false),
            Some(framed.region),
            Display::SRGB,
            false,
            framed.has_the_pointer,
            seen,
            buffer,
            Asks::Older(Older {
                frame: raw.clone(),
                tells_what_changed,
            }),
        );
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwlrScreencopyFrameV1, _: &Frame) {
        shell.captures.awaited.retain(|(frame, _)| frame != raw);
        shell.forget_the_older(raw);
    }
}

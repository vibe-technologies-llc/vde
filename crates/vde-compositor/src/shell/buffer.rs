use std::{
    any::Any,
    collections::HashMap,
    os::fd::{AsFd, OwnedFd},
    rc::Rc,
    sync::{Arc, Weak},
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use vde_core::Size;
use vde_render::Depth;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::ClientId,
    protocol::wl_buffer::{self, WlBuffer},
};

use super::{Shell, drawn::Drawn, shm, timeline::Point};

#[derive(Clone, Debug)]
pub enum Buffer {
    Written(shm::Buffer),
    Drawn(Arc<Drawn>),
}

impl Buffer {
    pub fn size(&self) -> Size {
        match self {
            Self::Written(buffer) => buffer.size,
            Self::Drawn(drawn) => drawn.memory.size,
        }
    }

    pub fn depth(&self) -> Option<Depth> {
        match self {
            Self::Written(buffer) => Some(buffer.depth()),
            Self::Drawn(drawn) => Depth::of_code(drawn.memory.format),
        }
    }

    pub fn format_code(&self) -> u32 {
        match self {
            Self::Written(buffer) => buffer.format_code(),
            Self::Drawn(drawn) => drawn.memory.format,
        }
    }

    pub fn is_for_windows(&self) -> bool {
        match self {
            Self::Written(buffer) => buffer.is_for_windows(),
            Self::Drawn(_) => true,
        }
    }

    pub fn is_for_screencopy(&self) -> bool {
        self.depth() == Some(Depth::Eight)
    }

    pub fn is_in_floats(&self) -> bool {
        matches!(self, Self::Drawn(drawn) if drawn.memory.is_in_floats())
    }

    pub fn is_in_yuv(&self) -> bool {
        matches!(self, Self::Drawn(drawn) if drawn.memory.is_in_yuv())
    }

    pub fn has_alpha(&self) -> bool {
        match self {
            Self::Written(buffer) => buffer.has_alpha,
            Self::Drawn(drawn) => drawn.memory.has_alpha(),
        }
    }
}

#[derive(Debug)]
pub struct Attached {
    pub raw: WlBuffer,
    pub buffer: Buffer,
    pub release: Option<Point>,
    pub copy: Option<Rc<dyn Any>>,
    lent: Option<Arc<Lent>>,
}

#[derive(Debug)]
struct Lent(WlBuffer);

#[derive(Debug, Default)]
pub struct Lending(HashMap<WlBuffer, Weak<Lent>>);

impl Lending {
    pub fn is_committed(&mut self, attached: &mut Attached) {
        let lent = self.0.entry(attached.raw.clone()).or_default();

        attached.lent = Some(lent.upgrade().unwrap_or_else(|| {
            let new = Arc::new(Lent(attached.raw.clone()));

            *lent = Arc::downgrade(&new);
            new
        }));
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        self.0.release();
    }
}

impl Attached {
    pub fn of(raw: WlBuffer) -> Option<Self> {
        let buffer = raw
            .data::<Option<Buffer>>()?
            .clone()
            .filter(Buffer::is_for_windows)?;

        Some(Self {
            raw,
            buffer,
            release: None,
            copy: None,
            lent: None,
        })
    }

    pub const fn drawn(&self) -> Option<&Arc<Drawn>> {
        match &self.buffer {
            Buffer::Written(_) => None,
            Buffer::Drawn(drawn) => Some(drawn),
        }
    }

    pub fn fences(&self) -> Vec<Fence> {
        self.drawn()
            .into_iter()
            .flat_map(|drawn| {
                [
                    Some(&drawn.memory.memory),
                    drawn.memory.memory_of_colour.as_ref(),
                ]
            })
            .flatten()
            .filter_map(|memory| memory.try_clone().ok())
            .map(Fence)
            .collect()
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        if let Some(release) = self.release.as_ref().filter(|_| self.lent.is_some()) {
            release.reach();
        }
    }
}

#[derive(Debug)]
pub struct Fence(pub OwnedFd);

impl Fence {
    pub fn is_reached(&self) -> bool {
        let mut polled = [PollFd::from_borrowed_fd(self.0.as_fd(), PollFlags::IN)];

        poll(&mut polled, Some(&Timespec::default())) != Ok(0)
    }
}

impl Dispatch<WlBuffer, Option<Buffer>> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WlBuffer,
        request: wl_buffer::Request,
        _: &Option<Buffer>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if matches!(request, wl_buffer::Request::Destroy) {
            shell.icon_buffer_destroyed(raw);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WlBuffer, buffer: &Option<Buffer>) {
        shell.lending.0.remove(raw);

        if let Some(Buffer::Drawn(drawn)) = buffer {
            shell.discarded.push(drawn.number);
        }
    }
}

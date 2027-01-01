use std::{os::fd::AsFd, rc::Rc};

use drm::{
    buffer::{DrmFourcc, DrmModifier, Handle, PlanarBuffer},
    control::{Device as ControlDevice, FbCmd2Flags, framebuffer},
};
use vde_core::{DmaBuf, PlaneLayout, Size};

use crate::{
    error::{Error, Result},
    node::Node,
};

const MOST_PLANES: usize = 4;

struct Laid {
    size: (u32, u32),
    format: DrmFourcc,
    modifier: Option<DrmModifier>,
    planes: [Option<(Handle, PlaneLayout)>; MOST_PLANES],
}

impl PlanarBuffer for Laid {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn format(&self) -> DrmFourcc {
        self.format
    }

    fn modifier(&self) -> Option<DrmModifier> {
        self.modifier
    }

    fn pitches(&self) -> [u32; MOST_PLANES] {
        self.planes
            .map(|plane| plane.map_or(0, |(_, layout)| layout.stride))
    }

    fn handles(&self) -> [Option<Handle>; MOST_PLANES] {
        self.planes.map(|plane| plane.map(|(handle, _)| handle))
    }

    fn offsets(&self) -> [u32; MOST_PLANES] {
        self.planes
            .map(|plane| plane.map_or(0, |(_, layout)| layout.offset))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LaidAs {
    pub size: Size,
    pub format: u32,
}

pub struct Picture {
    pub(crate) handle: framebuffer::Handle,
    pub(crate) laid_as: LaidAs,
    node: Rc<Node>,
}

impl Picture {
    pub(crate) fn made(node: &Rc<Node>, handle: framebuffer::Handle, laid_as: LaidAs) -> Self {
        Self {
            handle,
            laid_as,
            node: Rc::clone(node),
        }
    }

    pub(crate) fn of(node: &Rc<Node>, buffer: &DmaBuf, takes_modifiers: bool) -> Result<Self> {
        Self::of_format(node, buffer, buffer.format, takes_modifiers)
    }

    pub(crate) fn of_format(
        node: &Rc<Node>,
        buffer: &DmaBuf,
        format: u32,
        takes_modifiers: bool,
    ) -> Result<Self> {
        let refused = |source| Error::Picture {
            path: node.path.clone(),
            source,
        };
        let laid_as = LaidAs {
            size: buffer.size,
            format,
        };
        let format = DrmFourcc::try_from(format).map_err(|_| Error::Format { format })?;
        let (Ok(width), Ok(height)) = (
            u32::try_from(buffer.size.width),
            u32::try_from(buffer.size.height),
        ) else {
            return Err(refused(std::io::ErrorKind::InvalidInput.into()));
        };

        let held = node
            .prime_fd_to_buffer(buffer.memory.as_fd())
            .map_err(refused)?;
        let mut planes = [None; MOST_PLANES];

        for (plane, layout) in planes.iter_mut().zip(&buffer.planes) {
            *plane = Some((held, *layout));
        }

        let made = node.add_planar_framebuffer(
            &Laid {
                size: (width, height),
                format,
                modifier: takes_modifiers.then(|| DrmModifier::from(buffer.modifier)),
                planes,
            },
            if takes_modifiers {
                FbCmd2Flags::MODIFIERS
            } else {
                FbCmd2Flags::empty()
            },
        );

        node.close_buffer(held).map_err(refused)?;

        Ok(Self::made(node, made.map_err(refused)?, laid_as))
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = self.node.destroy_framebuffer(self.handle);
    }
}

use std::{io, rc::Rc};

use drm::{
    buffer::{Buffer, DrmFourcc},
    control::{Device as ControlDevice, dumbbuffer::DumbBuffer},
};
use vde_core::Size;

use crate::{
    error::{Error, Result},
    node::Node,
    picture::{LaidAs, Picture},
};

const BYTES_OF_A_PIXEL: usize = 4;
const BITS_OF_A_PIXEL: u32 = 32;

pub struct Written {
    picture: Picture,
    memory: DumbBuffer,
    node: Rc<Node>,
}

impl Written {
    pub(crate) fn of(node: &Rc<Node>, size: Size) -> Result<Self> {
        let refused = |source| Error::Picture {
            path: node.path.clone(),
            source,
        };
        let (Ok(width), Ok(height)) = (u32::try_from(size.width), u32::try_from(size.height))
        else {
            return Err(refused(io::ErrorKind::InvalidInput.into()));
        };

        let memory = node
            .create_dumb_buffer((width, height), DrmFourcc::Argb8888, BITS_OF_A_PIXEL)
            .map_err(refused)?;
        let handle = match node.add_framebuffer(&memory, BITS_OF_A_PIXEL, BITS_OF_A_PIXEL) {
            Ok(handle) => handle,

            Err(source) => {
                let _ = node.destroy_dumb_buffer(memory);

                return Err(refused(source));
            }
        };
        let laid_as = LaidAs {
            size,
            format: DrmFourcc::Argb8888 as u32,
        };

        Ok(Self {
            picture: Picture::made(node, handle, laid_as),
            memory,
            node: Rc::clone(node),
        })
    }

    pub const fn picture(&self) -> &Picture {
        &self.picture
    }

    pub fn write(&mut self, pixels: &[u8]) -> Result<()> {
        let (width, _) = self.memory.size();
        let row = width as usize * BYTES_OF_A_PIXEL;
        let apart = self.memory.pitch() as usize;

        let mut mapped = self
            .node
            .map_dumb_buffer(&mut self.memory)
            .map_err(|source| Error::Writing {
                path: self.node.path.clone(),
                source,
            })?;

        lay_the_rows(pixels, &mut mapped, row, apart);
        Ok(())
    }
}

impl Drop for Written {
    fn drop(&mut self) {
        let _ = self.node.destroy_dumb_buffer(self.memory);
    }
}

fn lay_the_rows(from: &[u8], onto: &mut [u8], row: usize, apart: usize) {
    for (from, onto) in from
        .chunks_exact(row.max(1))
        .zip(onto.chunks_mut(apart.max(1)))
    {
        if let Some(onto) = onto.get_mut(..row) {
            onto.copy_from_slice(from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::lay_the_rows;

    #[test]
    fn rows_are_written_as_far_apart_as_the_card_keeps_them() {
        let mut onto = [0; 7];

        lay_the_rows(&[1, 2, 3, 4], &mut onto, 2, 4);

        assert_eq!(onto, [1, 2, 0, 0, 3, 4, 0]);
    }
}

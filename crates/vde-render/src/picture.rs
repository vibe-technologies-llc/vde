use std::{any::Any, io, ops::Range, rc::Rc};

use vde_core::{DmaBuf, Size};
use vde_vk::{Content, Depth, Parcel, Pipelines, Texture};

use crate::error::Result;

#[derive(Clone, Debug)]
pub struct Picture {
    pub(crate) texture: Rc<Texture>,
    pub(crate) lent: Option<Rc<dyn Any>>,
    pub(crate) content: Option<Rc<Content>>,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.texture, &other.texture)
    }
}

impl Eq for Picture {}

impl Picture {
    pub(crate) fn new(pipelines: &Rc<Pipelines>, size: Size, has_alpha: bool) -> Result<Self> {
        Self::in_depth(pipelines, size, Depth::Eight, has_alpha)
    }

    pub(crate) fn in_depth(
        pipelines: &Rc<Pipelines>,
        size: Size,
        depth: Depth,
        has_alpha: bool,
    ) -> Result<Self> {
        Ok(Self {
            texture: Rc::new(Texture::in_depth(pipelines, size, depth, has_alpha)?),
            lent: None,
            content: None,
        })
    }

    pub(crate) fn over(pipelines: &Rc<Pipelines>, memory: &DmaBuf) -> Result<Self> {
        Ok(Self {
            texture: Rc::new(Texture::over(pipelines, memory)?),
            lent: None,
            content: None,
        })
    }

    pub(crate) fn to_fill_in(pipelines: &Rc<Pipelines>, size: Size, format: u32) -> Result<Self> {
        Ok(Self {
            texture: Rc::new(Texture::to_fill_in(pipelines, size, format)?),
            lent: None,
            content: None,
        })
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub(crate) fn in_yuv(
        pipelines: &Rc<Pipelines>,
        size: Size,
        format: u32,
        planes: [&[u8]; 2],
    ) -> Result<Self> {
        Ok(Self {
            texture: Rc::new(Texture::in_yuv(pipelines, size, format, planes)?),
            lent: None,
            content: None,
        })
    }

    pub(crate) fn is_used_elsewhere(&self) -> bool {
        Rc::strong_count(&self.texture) > 1
    }

    pub fn lent_by(&self, lender: Rc<dyn Any>) -> Self {
        Self {
            texture: Rc::clone(&self.texture),
            lent: Some(lender),
            content: self.content.clone(),
        }
    }

    #[must_use]
    pub fn holding(self, content: Rc<Content>) -> Self {
        Self {
            content: Some(content),
            ..self
        }
    }

    pub fn fill(&self, stride: u32, read: impl FnOnce(&mut [u8]) -> io::Result<()>) -> Result<()> {
        Ok(self.texture.fill(stride, read)?)
    }

    pub fn fill_from(&self, parcel: &Parcel, format: u32, rows: &Range<u32>) -> Result<()> {
        Ok(self.texture.fill_from(parcel, format, rows)?)
    }

    pub fn fill_rows(
        &self,
        stride: u32,
        rows: Range<u32>,
        read: impl FnOnce(Range<u32>, &mut [u8]) -> io::Result<()>,
    ) -> Result<()> {
        Ok(self.texture.fill_rows(stride, rows, read)?)
    }
}

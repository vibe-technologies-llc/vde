use crate::{
    error::{Error, Result},
    score::Planes,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plane {
    Y,
    U,
    V,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subsampling {
    Yuv420,
    Yuv422,
    Yuv444,
}

impl Subsampling {
    pub fn chroma_size(self, size: Size) -> Size {
        match self {
            Self::Yuv420 => Size {
                width: size.width.div_ceil(2),
                height: size.height.div_ceil(2),
            },
            Self::Yuv422 => Size {
                width: size.width.div_ceil(2),
                height: size.height,
            },
            Self::Yuv444 => size,
        }
    }

    pub fn shifts(self) -> (usize, usize) {
        match self {
            Self::Yuv420 => (1, 1),
            Self::Yuv422 => (1, 0),
            Self::Yuv444 => (0, 0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    Eight,
    Ten,
    Twelve,
}

impl Depth {
    pub fn from_bits(bits: u8) -> Result<Self> {
        match bits {
            8 => Ok(Self::Eight),
            10 => Ok(Self::Ten),
            12 => Ok(Self::Twelve),
            other => Err(Error::UnknownDepth(other)),
        }
    }

    pub fn bits(self) -> u8 {
        match self {
            Self::Eight => 8,
            Self::Ten => 10,
            Self::Twelve => 12,
        }
    }

    pub fn max_sample(self) -> u16 {
        (1_u16 << self.bits()) - 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: usize,
    pub height: usize,
}

impl Size {
    pub fn new(width: usize, height: usize) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::EmptyPicture { width, height });
        }

        Ok(Self { width, height })
    }

    pub fn pixels(self) -> usize {
        self.width * self.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub size: Size,
    pub subsampling: Subsampling,
    pub depth: Depth,
}

impl Layout {
    pub fn new(width: usize, height: usize, subsampling: Subsampling, bits: u8) -> Result<Self> {
        let size = Size::new(width, height)?;
        let depth = Depth::from_bits(bits)?;

        Ok(Self {
            size,
            subsampling,
            depth,
        })
    }

    pub fn chroma_size(self) -> Size {
        self.subsampling.chroma_size(self.size)
    }

    pub fn check_matches(self, found: Self) -> Result<()> {
        if self.size != found.size {
            return Err(Error::SizeMismatch {
                expected: self.size,
                found: found.size,
            });
        }

        if self.subsampling != found.subsampling {
            return Err(Error::SubsamplingMismatch {
                expected: self.subsampling,
                found: found.subsampling,
            });
        }

        if self.depth != found.depth {
            return Err(Error::DepthMismatch {
                expected: self.depth,
                found: found.depth,
            });
        }

        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PlaneView<'a, T> {
    pub data: &'a [T],
    pub stride: usize,
}

impl<'a, T> PlaneView<'a, T> {
    pub fn new(data: &'a [T], stride: usize) -> Self {
        Self { data, stride }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Samples<'a> {
    Bytes(Planes<PlaneView<'a, u8>>),
    Words(Planes<PlaneView<'a, u16>>),
}

impl Samples<'_> {
    fn plane_metrics(self) -> Planes<(usize, usize)> {
        match self {
            Self::Bytes(planes) => Planes {
                y: (planes.y.stride, planes.y.data.len()),
                u: (planes.u.stride, planes.u.data.len()),
                v: (planes.v.stride, planes.v.data.len()),
            },
            Self::Words(planes) => Planes {
                y: (planes.y.stride, planes.y.data.len()),
                u: (planes.u.stride, planes.u.data.len()),
                v: (planes.v.stride, planes.v.data.len()),
            },
        }
    }

    fn matches_depth(self, depth: Depth) -> bool {
        matches!(
            (self, depth),
            (Self::Bytes(_), Depth::Eight) | (Self::Words(_), Depth::Ten | Depth::Twelve)
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Picture<'a> {
    layout: Layout,
    samples: Samples<'a>,
}

impl<'a> Picture<'a> {
    pub fn new(layout: Layout, samples: Samples<'a>) -> Result<Self> {
        if layout.size.width == 0 || layout.size.height == 0 {
            return Err(Error::EmptyPicture {
                width: layout.size.width,
                height: layout.size.height,
            });
        }

        if !samples.matches_depth(layout.depth) {
            return Err(Error::SampleWidthMismatch {
                depth: layout.depth,
            });
        }

        let chroma = layout.chroma_size();
        let metrics = samples.plane_metrics();

        check_plane(Plane::Y, layout.size, metrics.y.0, metrics.y.1)?;
        check_plane(Plane::U, chroma, metrics.u.0, metrics.u.1)?;
        check_plane(Plane::V, chroma, metrics.v.0, metrics.v.1)?;

        Ok(Self { layout, samples })
    }

    pub fn from_bytes(
        size: Size,
        subsampling: Subsampling,
        planes: Planes<PlaneView<'a, u8>>,
    ) -> Result<Self> {
        let layout = Layout {
            size,
            subsampling,
            depth: Depth::Eight,
        };

        Self::new(layout, Samples::Bytes(planes))
    }

    pub fn from_words(
        size: Size,
        subsampling: Subsampling,
        depth: Depth,
        planes: Planes<PlaneView<'a, u16>>,
    ) -> Result<Self> {
        let layout = Layout {
            size,
            subsampling,
            depth,
        };

        Self::new(layout, Samples::Words(planes))
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn samples(&self) -> Samples<'a> {
        self.samples
    }
}

fn check_plane(plane: Plane, size: Size, stride: usize, len: usize) -> Result<()> {
    if stride < size.width {
        return Err(Error::StrideTooShort {
            plane,
            stride,
            width: size.width,
        });
    }

    let needed = (size.height - 1)
        .saturating_mul(stride)
        .saturating_add(size.width);

    if len < needed {
        return Err(Error::PlaneTooShort { plane, len, needed });
    }

    Ok(())
}

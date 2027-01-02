use crate::picture::{Depth, Plane, Size, Subsampling};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("picture dimensions {width}x{height} must be non-zero")]
    EmptyPicture { width: usize, height: usize },
    #[error("unsupported bit depth {0}; expected 8, 10, or 12")]
    UnknownDepth(u8),
    #[error("frame rate {0} must be finite and positive")]
    InvalidRate(f64),
    #[error("plane {plane:?} stride {stride} is shorter than row width {width}")]
    StrideTooShort {
        plane: Plane,
        stride: usize,
        width: usize,
    },
    #[error("plane {plane:?} buffer has {len} samples, needs at least {needed}")]
    PlaneTooShort {
        plane: Plane,
        len: usize,
        needed: usize,
    },
    #[error("picture size {found:?} does not match expected {expected:?}")]
    SizeMismatch { expected: Size, found: Size },
    #[error("picture subsampling {found:?} does not match expected {expected:?}")]
    SubsamplingMismatch {
        expected: Subsampling,
        found: Subsampling,
    },
    #[error("picture depth {found:?} does not match expected {expected:?}")]
    DepthMismatch { expected: Depth, found: Depth },
    #[error("sample slice width does not match bit depth {depth:?}")]
    SampleWidthMismatch { depth: Depth },
    #[error("no pictures have been measured")]
    NoPictures,
}

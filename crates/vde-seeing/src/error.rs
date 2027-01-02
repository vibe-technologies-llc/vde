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
    #[error("picture {size:?} is smaller than the {minimum} samples a side that VMAF needs")]
    PictureTooSmall { size: Size, minimum: usize },
    #[error("model of {len} bytes is larger than {limit}")]
    ModelTooLarge { len: usize, limit: usize },
    #[error("model is not readable JSON at line {line}, column {column}")]
    ModelMalformed { line: usize, column: usize },
    #[error("model type {0:?} is not understood")]
    UnknownModelType(String),
    #[error("model normalisation {0:?} is not understood")]
    UnknownNormalisation(String),
    #[error("model asks for the feature {0:?}, which is not measured")]
    UnknownFeature(String),
    #[error("model does not ask for the feature {0:?} exactly once")]
    FeatureNotOnce(&'static str),
    #[error("model has {found} entries in {list} where {expected} are needed")]
    ModelListLength {
        list: &'static str,
        expected: usize,
        found: usize,
    },
    #[error("model sets an option of a feature that cannot be set so")]
    UnknownFeatureOption,
    #[error("model has a number that is not finite or out of range")]
    ModelNumberOutOfRange,
    #[error("line {line} of the support vectors is not understood")]
    SupportVectorMalformed { line: usize },
    #[error("support vector setting {0:?} is not understood")]
    UnknownSupportSetting(String),
    #[error("model declares {declared} support vectors and holds {found}")]
    SupportVectorCount { declared: usize, found: usize },
}

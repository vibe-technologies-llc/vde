use std::fmt;

use ash::vk;
use rustix::io::Errno;

use crate::Version;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the Vulkan loader could not be loaded")]
    LoaderMissing {
        #[source]
        source: Box<ash::LoadingError>,
    },
    #[error("the Vulkan loader offers {found}, and VDE needs {needed}")]
    LoaderTooOld { found: Version, needed: Version },
    #[error("Vulkan failed while {op}")]
    Vulkan {
        op: Op,
        #[source]
        source: vk::Result,
    },
    #[error("the Vulkan device {name} is no longer there")]
    DeviceGone { name: String },
    #[error("the Vulkan device {name} cannot draw")]
    CannotDraw { name: String },
    #[error("the Vulkan device {name} cannot share pictures")]
    CannotShare { name: String },
    #[error("the Vulkan device was not opened to share pictures")]
    NotOpenedToShare,
    #[error("the Vulkan device {name} has no queue that draws")]
    NoQueue { name: String },
    #[error("the Vulkan device {name} films nothing")]
    FilmsNothing { name: String },
    #[error("the Vulkan device films nothing of {width} by {height}")]
    NotFilmed { width: i32, height: i32 },
    #[error("the Vulkan device was not opened to film")]
    NotOpenedToFilm,
    #[error("a picture that was filmed got lost")]
    LostPicture,
    #[error("no memory of the Vulkan device suits what is to be kept in it")]
    NoMemoryType,
    #[error("no picture is {width} by {height}")]
    NoSuchSize { width: i32, height: i32 },
    #[error("a picture is larger than the {longest} pixels the Vulkan device takes to a side")]
    TooLarge { longest: u32 },
    #[error("a picture cannot be read in rows of {stride} bytes")]
    Stride { stride: u32 },
    #[error("a picture in the format {format:#010x} is not known")]
    Format { format: u32 },
    #[error("a picture whose colour is kept for two pixels at once is not {width} by {height}")]
    OddSize { width: u32, height: u32 },
    #[error("a picture in YUV has two planes and not {found}")]
    Planes { found: usize },
    #[error("the Vulkan device does not write the planes of a film")]
    PartsNothing,
    #[error("the Vulkan device does not measure the light of pictures")]
    MeasuresNothing,
    #[error("the light of a picture is still being measured")]
    StillMeasuring,
    #[error("a picture is not drawn from the planes it has")]
    OtherPlanes,
    #[error("a picture needs {needed} bytes, and its memory has {found}")]
    TooShort { needed: u64, found: u64 },
    #[error("the memory of a picture could not be measured")]
    Unmeasured {
        #[source]
        source: std::io::Error,
    },
    #[error("a picture drawn by a program is not written to")]
    NotOurs,
    #[error("a picture could not be read")]
    Unreadable {
        #[source]
        source: std::io::Error,
    },
    #[error("a picture is kept by another Vulkan device than the one that draws")]
    ForeignPicture,
    #[error("a picture is not drawn onto one of another size")]
    OtherSize,
    #[error("a picture is not parted into planes of another format")]
    OtherFormat,
    #[error("a picture is not drawn onto one of another depth")]
    OtherDepth,
    #[error("the Vulkan device draws none of the layouts the screen takes")]
    NoCommonLayout,
    #[error("the Vulkan device copies nothing out of a picture in the layout {modifier:#x}")]
    CopiesNothing { modifier: u64 },
    #[error("the Vulkan device lends no rows of a picture to another")]
    LendsNoRows,
    #[error("the painter owns no halves to draw into or export")]
    NoHalves,
    #[error("the painter has no third image now")]
    NoThird,
    #[error("the painter does not read pictures back")]
    NotReading,
    #[error("the painter does not draw onto papers")]
    NotOntoPapers,
}

impl Error {
    pub const fn is_of_a_lost_device(&self) -> bool {
        matches!(
            self,
            Self::Vulkan {
                source: vk::Result::ERROR_DEVICE_LOST,
                ..
            }
        )
    }

    pub fn is_for_want_of_memory(&self) -> bool {
        match self {
            Self::Vulkan { source, .. } => matches!(
                *source,
                vk::Result::ERROR_OUT_OF_HOST_MEMORY
                    | vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
                    | vk::Result::ERROR_TOO_MANY_OBJECTS
            ),

            Self::Unmeasured { source } => matches!(
                Errno::from_io_error(source),
                Some(Errno::MFILE | Errno::NFILE | Errno::NOMEM)
            ),

            _ => false,
        }
    }

    pub fn may_pass(&self) -> bool {
        self.is_for_want_of_memory()
            || matches!(
                self,
                Self::Vulkan {
                    source: vk::Result::ERROR_UNKNOWN,
                    ..
                }
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    AskingTheLoaderItsVersion,
    CreatingTheInstance,
    ListingDevices,
    ListingExtensions,
    CreatingTheDevice,
    CreatingThePipelines,
    CreatingAPainter,
    CreatingAnImage,
    CreatingABuffer,
    Allocating,
    ExportingAnImage,
    ImportingAnImage,
    SendingAPicture,
    Drawing,
    WaitingForTheGpu,
    ReadingBack,
    AskingWhatIsFilmed,
    BeginningAFilm,
    Filming,
    BeginningToMeasure,
    Measuring,
}

impl Op {
    pub(crate) fn failed(self) -> impl FnOnce(vk::Result) -> Error {
        move |source| Error::Vulkan { op: self, source }
    }
}

impl fmt::Display for Op {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::AskingTheLoaderItsVersion => "asking the loader its version",
            Self::CreatingTheInstance => "creating the instance",
            Self::ListingDevices => "listing devices",
            Self::ListingExtensions => "listing a device's extensions",
            Self::CreatingTheDevice => "creating the device",
            Self::CreatingThePipelines => "creating the pipelines",
            Self::CreatingAPainter => "creating a painter",
            Self::CreatingAnImage => "creating an image",
            Self::CreatingABuffer => "creating a buffer",
            Self::Allocating => "allocating memory",
            Self::ExportingAnImage => "exporting an image",
            Self::ImportingAnImage => "importing an image",
            Self::SendingAPicture => "sending a picture",
            Self::Drawing => "drawing",
            Self::WaitingForTheGpu => "waiting for the GPU",
            Self::ReadingBack => "reading an image back",
            Self::AskingWhatIsFilmed => "asking what is filmed",
            Self::BeginningAFilm => "beginning a film",
            Self::Filming => "filming",
            Self::BeginningToMeasure => "beginning to measure light",
            Self::Measuring => "measuring light",
        })
    }
}

#[cfg(test)]
mod tests {
    use ash::vk;
    use rustix::io::Errno;

    use super::{Error, Op};

    #[test]
    fn only_a_device_that_was_reset_is_lost() {
        let failed = |source| Op::Drawing.failed()(source);

        assert!(failed(vk::Result::ERROR_DEVICE_LOST).is_of_a_lost_device());
        assert!(!failed(vk::Result::ERROR_OUT_OF_HOST_MEMORY).is_of_a_lost_device());
        assert!(!Error::NoCommonLayout.is_of_a_lost_device());
    }

    #[test]
    fn only_memory_that_ran_out_is_wanted() {
        let failed = |source| Op::Allocating.failed()(source);

        assert!(failed(vk::Result::ERROR_OUT_OF_HOST_MEMORY).is_for_want_of_memory());
        assert!(failed(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY).is_for_want_of_memory());
        assert!(!failed(vk::Result::ERROR_DEVICE_LOST).is_for_want_of_memory());
        assert!(!Error::NoCommonLayout.is_for_want_of_memory());
        assert!(
            Error::Unmeasured {
                source: Errno::MFILE.into()
            }
            .is_for_want_of_memory()
        );
    }

    #[test]
    fn a_driver_that_cannot_say_what_failed_may_draw_the_next_frame() {
        let failed = |source| Op::Drawing.failed()(source);

        assert!(failed(vk::Result::ERROR_UNKNOWN).may_pass());
        assert!(failed(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY).may_pass());
        assert!(!failed(vk::Result::ERROR_DEVICE_LOST).may_pass());
        assert!(!Error::NoCommonLayout.may_pass());
    }

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}

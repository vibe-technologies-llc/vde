use std::{io, path::PathBuf};

use vde_core::Size;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is not a regular file", path.display())]
    NotAFile { path: PathBuf },
    #[error("{} is larger than {most} bytes", path.display())]
    TooBig { path: PathBuf, most: u64 },
    #[error("a picture of {} by {} is too large", size.width, size.height)]
    TooLarge { size: Size },
    #[error("this is no PNG, JPEG, GIF, WebP or SVG picture")]
    Unknown,
    #[error("a PNG picture is broken")]
    Png {
        #[source]
        source: Box<png::DecodingError>,
    },
    #[error("a JPEG picture is broken")]
    Jpeg {
        #[source]
        source: Box<zune_jpeg::errors::DecodeErrors>,
    },
    #[error("a GIF picture is broken")]
    Gif {
        #[source]
        source: Box<gif::DecodingError>,
    },
    #[error("a WebP picture is broken")]
    WebP {
        #[source]
        source: Box<image_webp::DecodingError>,
    },
    #[error("frame {number} of a moving WebP picture is broken")]
    WebPFrame { number: u32 },
    #[error("there is no picture in this moving picture")]
    NoFrame,
    #[error("an SVG picture is broken")]
    Svg {
        #[source]
        source: Box<resvg::usvg::Error>,
    },
    #[error("{} is a picture that cannot be turned", path.display())]
    CannotBeTurned { path: PathBuf },
    #[error("{} is a picture that cannot be cut", path.display())]
    CannotBeCut { path: PathBuf },
    #[error("could not encode a picture")]
    NotEncoded {
        #[source]
        source: io::Error,
    },
    #[error("could not write a JPEG picture")]
    JpegNotWritten {
        #[source]
        source: Box<jpeg_encoder::EncodingError>,
    },
    #[error("could not write a WebP picture")]
    WebPNotWritten {
        #[source]
        source: Box<image_webp::EncodingError>,
    },
    #[error("could not write a PNG picture")]
    PngNotWritten {
        #[source]
        source: Box<png::EncodingError>,
    },
    #[error("could not write {}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the program that makes pictures small did not run")]
    NoHelper {
        #[source]
        source: io::Error,
    },
    #[error("the program that makes pictures small could not be shut in")]
    NotBound {
        #[source]
        source: Box<vde_apart::Error>,
    },
    #[error("{} carries no picture that can be shown", path.display())]
    NoPictureCarried { path: PathBuf },
    #[error("{} has no small picture of its own", path.display())]
    NoSmallPicture { path: PathBuf },
    #[error("{} was not made small", path.display())]
    NotMadeSmall { path: PathBuf },
    #[error("{} could not be read by the program that reads pictures", path.display())]
    NotRead { path: PathBuf },
    #[error("{} is not wanted any more", path.display())]
    CalledOff { path: PathBuf },
    #[error("memory for a picture could not be shared")]
    NotShared {
        #[source]
        source: io::Error,
    },
    #[error("{} was changed by another program", path.display())]
    Changed { path: PathBuf },
    #[error("{} is only half written, the whole picture is in {}", path.display(), kept.display())]
    HalfWritten {
        path: PathBuf,
        kept: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}

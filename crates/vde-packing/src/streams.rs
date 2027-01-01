use std::io::{self, BufRead, BufReader, Read};

use ruzstd::decoding::{
    BlockDecodingStrategy, FrameDecoder,
    errors::{FrameDecoderError, ReadFrameHeaderError},
};

use crate::{kind::Kind, tree::MOST_MEMORY};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Squeeze {
    Gzip,
    Xz,
    Zstd,
    Bzip2,
}

struct Zstd<R> {
    source: R,
    decoder: FrameDecoder,
    is_in_a_frame: bool,
}

#[derive(Debug, thiserror::Error)]
enum ZstdFault {
    #[error("a zstd frame is damaged")]
    Damaged(#[source] FrameDecoderError),
    #[error("a skipped zstd frame ends too early")]
    CutShort,
    #[error("what came out of a zstd frame is not what went in")]
    Changed,
}

impl Squeeze {
    pub(crate) fn told_by(start: &[u8]) -> Option<Self> {
        match start {
            [0x1f, 0x8b, ..] => Some(Self::Gzip),
            [0xfd, b'7', b'z', b'X', b'Z', 0, ..] => Some(Self::Xz),
            [0x28, 0xb5, 0x2f, 0xfd, ..] => Some(Self::Zstd),
            [b'B', b'Z', b'h', b'1'..=b'9', ..] => Some(Self::Bzip2),
            _ => None,
        }
    }

    pub(crate) const fn kind(self, holds_a_tar: bool) -> Kind {
        match (self, holds_a_tar) {
            (Self::Gzip, true) => Kind::TarGzip,
            (Self::Gzip, false) => Kind::Gzip,
            (Self::Xz, true) => Kind::TarXz,
            (Self::Xz, false) => Kind::Xz,
            (Self::Zstd, true) => Kind::TarZstd,
            (Self::Zstd, false) => Kind::Zstd,
            (Self::Bzip2, true) => Kind::TarBzip2,
            (Self::Bzip2, false) => Kind::Bzip2,
        }
    }
}

impl<R: BufRead> Zstd<R> {
    fn new(source: R) -> Self {
        Self {
            source,
            decoder: FrameDecoder::new(),
            is_in_a_frame: false,
        }
    }

    fn begin_the_next(&mut self) -> io::Result<()> {
        match self.decoder.init(&mut self.source) {
            Ok(()) => self.is_in_a_frame = true,

            Err(FrameDecoderError::ReadFrameHeaderError(ReadFrameHeaderError::SkipFrame {
                length,
                ..
            })) => {
                let length = u64::from(length);
                let skipped = io::copy(&mut (&mut self.source).take(length), &mut io::sink())?;

                if skipped < length {
                    return Err(io::Error::other(ZstdFault::CutShort));
                }
            }

            Err(error) => return Err(io::Error::other(ZstdFault::Damaged(error))),
        }

        Ok(())
    }

    fn read_from_the_frame(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        while self.decoder.can_collect() == 0 && !self.decoder.is_finished() {
            self.decoder
                .decode_blocks(&mut self.source, BlockDecodingStrategy::UptoBlocks(1))
                .map_err(|error| io::Error::other(ZstdFault::Damaged(error)))?;
        }

        let read = self.decoder.read(buffer)?;

        if read == 0 {
            let wanted = self.decoder.get_checksum_from_data();

            if wanted.is_some() && wanted != self.decoder.get_calculated_checksum() {
                return Err(io::Error::other(ZstdFault::Changed));
            }

            self.is_in_a_frame = false;
        }

        Ok(read)
    }
}

impl<R: BufRead> Read for Zstd<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }

        loop {
            if self.is_in_a_frame {
                let read = self.read_from_the_frame(buffer)?;

                if read > 0 {
                    return Ok(read);
                }
            } else if self.source.fill_buf()?.is_empty() {
                return Ok(0);
            } else {
                self.begin_the_next()?;
            }
        }
    }
}

pub fn unzipped(source: impl Read) -> impl Read {
    flate2::read::MultiGzDecoder::new(source)
}

pub(crate) fn squeezed<'a>(
    squeeze: Squeeze,
    source: impl Read + 'a,
) -> io::Result<Box<dyn Read + 'a>> {
    let memory = u32::try_from(MOST_MEMORY / 1024).unwrap_or(u32::MAX);

    Ok(match squeeze {
        Squeeze::Gzip => Box::new(flate2::read::MultiGzDecoder::new(source)),
        Squeeze::Xz => Box::new(lzma_rust2::XzReader::new_mem_limit(source, true, memory)),
        Squeeze::Zstd => Box::new(Zstd::new(BufReader::new(source))),
        Squeeze::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(source)),
    })
}

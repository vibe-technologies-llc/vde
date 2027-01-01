use std::{
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    error::{Error, Result},
    streams::{Squeeze, squeezed},
    tar,
    whole::{Whole, is_a_first_part, name_without_a_number},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Kind {
    Zip,
    SevenZip,
    Tar,
    TarGzip,
    TarXz,
    TarZstd,
    TarBzip2,
    Gzip,
    Xz,
    Zstd,
    Bzip2,
    Rar,
}

impl Kind {
    pub fn of(path: &Path) -> Result<Option<Self>> {
        let mut file = Whole::at(path)?;

        Self::of_the_file(&mut file).map_err(|source| Error::read(path, source))
    }

    pub fn told_by(name: &str) -> Option<Self> {
        const ENDINGS: [(&str, Kind); 16] = [
            (".zip", Kind::Zip),
            (".7z", Kind::SevenZip),
            (".tar", Kind::Tar),
            (".tar.gz", Kind::TarGzip),
            (".tgz", Kind::TarGzip),
            (".tar.xz", Kind::TarXz),
            (".txz", Kind::TarXz),
            (".tar.zst", Kind::TarZstd),
            (".tzst", Kind::TarZstd),
            (".tar.bz2", Kind::TarBzip2),
            (".tbz2", Kind::TarBzip2),
            (".gz", Kind::Gzip),
            (".xz", Kind::Xz),
            (".zst", Kind::Zstd),
            (".bz2", Kind::Bzip2),
            (".rar", Kind::Rar),
        ];

        let name = if is_a_first_part(name.as_ref()) {
            name_without_a_number(name.as_ref())
                .to_string_lossy()
                .into_owned()
        } else {
            name.to_owned()
        }
        .to_lowercase();

        ENDINGS
            .into_iter()
            .filter(|(ending, _)| name.ends_with(ending))
            .max_by_key(|(ending, _)| ending.len())
            .map(|(_, kind)| kind)
    }

    pub fn of_the_file(file: &mut (impl Read + Seek)) -> io::Result<Option<Self>> {
        let start = first_block(&mut *file)?;
        let squeeze = Squeeze::told_by(&start);

        let kind = match squeeze {
            Some(squeeze) => {
                file.seek(SeekFrom::Start(0))?;

                let holds_a_tar = squeezed(squeeze, &mut *file)
                    .and_then(first_block)
                    .is_ok_and(|inside| tar::is_start_of_one(&inside));

                Some(squeeze.kind(holds_a_tar))
            }

            None if start.starts_with(b"7z\xbc\xaf\x27\x1c") => Some(Self::SevenZip),
            None if start.starts_with(b"Rar!\x1a\x07") => Some(Self::Rar),

            None if start.starts_with(b"PK\x03\x04") || start.starts_with(b"PK\x05\x06") => {
                Some(Self::Zip)
            }

            None if tar::is_start_of_one(&start) => Some(Self::Tar),
            None => ends_as_a_zip(file)?.then_some(Self::Zip),
        };

        file.seek(SeekFrom::Start(0))?;
        Ok(kind)
    }

    pub(crate) const fn squeeze(self) -> Option<Squeeze> {
        match self {
            Self::TarGzip | Self::Gzip => Some(Squeeze::Gzip),
            Self::TarXz | Self::Xz => Some(Squeeze::Xz),
            Self::TarZstd | Self::Zstd => Some(Squeeze::Zstd),
            Self::TarBzip2 | Self::Bzip2 => Some(Squeeze::Bzip2),
            Self::Zip | Self::SevenZip | Self::Tar | Self::Rar => None,
        }
    }

    pub const fn can_edit(self) -> bool {
        matches!(
            self,
            Self::Zip
                | Self::SevenZip
                | Self::Tar
                | Self::TarGzip
                | Self::TarXz
                | Self::TarZstd
                | Self::TarBzip2
        )
    }

    pub const fn supports_password(self) -> bool {
        matches!(self, Self::Zip | Self::SevenZip)
    }
}

fn first_block(source: impl Read) -> io::Result<Vec<u8>> {
    let mut block = Vec::with_capacity(tar::BLOCK);

    source.take(tar::BLOCK as u64).read_to_end(&mut block)?;
    Ok(block)
}

fn ends_as_a_zip(file: &mut (impl Read + Seek)) -> io::Result<bool> {
    Ok(crate::zipped::end_of_the_directory(file)?.is_some())
}

use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::unix::{
        ffi::OsStrExt,
        fs::{FileExt, MetadataExt},
    },
    path::{Path, PathBuf},
};

use crate::{
    error::{Error, Result},
    unpacking::opened,
};

pub const MOST_PARTS: usize = 500;

#[derive(Debug)]
pub struct Whole {
    parts: Vec<Part>,
    at: u64,
    stands: Option<(usize, u64)>,
}

#[derive(Debug)]
struct Part {
    file: File,
    begins: u64,
    ends: u64,
}

impl Whole {
    pub(crate) fn at(path: &Path) -> Result<Self> {
        let paths = parts_of(path);

        if paths.len() > MOST_PARTS {
            return Err(Error::TooManyParts {
                path: path.to_path_buf(),
                most: MOST_PARTS,
            });
        }

        let files = paths
            .iter()
            .map(|part| opened(part))
            .collect::<Result<Vec<_>>>()?;

        Self::of(files).map_err(|source| Error::read(path, source))
    }

    pub(crate) fn of(files: Vec<File>) -> io::Result<Self> {
        let mut begins = 0;

        let parts = files
            .into_iter()
            .map(|file| {
                let ends = file.metadata()?.len() + begins;
                let part = Part { file, begins, ends };

                begins = ends;
                Ok(part)
            })
            .collect::<io::Result<_>>()?;

        Ok(Self {
            parts,
            at: 0,
            stands: None,
        })
    }

    pub(crate) fn again(&mut self) -> io::Result<Self> {
        self.stands = None;
        Self::of(self.files()?)
    }

    pub(crate) fn files(&self) -> io::Result<Vec<File>> {
        self.parts
            .iter()
            .map(|part| part.file.try_clone())
            .collect()
    }

    pub(crate) fn length(&self) -> u64 {
        self.parts.last().map_or(0, |part| part.ends)
    }

    pub(crate) fn changed(&self) -> Option<i64> {
        let about = self.parts.first()?.file.metadata().ok()?;

        Some(about.mtime())
    }

    pub(crate) fn only_file(&self) -> Option<&File> {
        match self.parts.as_slice() {
            [part] => Some(&part.file),
            _ => None,
        }
    }

    fn read_at(&self, buffer: &mut [u8], at: u64) -> io::Result<usize> {
        let Some(part) = self
            .parts
            .iter()
            .find(|part| (part.begins..part.ends).contains(&at))
        else {
            return Ok(0);
        };
        let left = usize::try_from(part.ends - at).unwrap_or(usize::MAX);
        let wanted = left.min(buffer.len());

        part.file.read_at(&mut buffer[..wanted], at - part.begins)
    }

    pub(crate) fn read_exact_at(&self, mut buffer: &mut [u8], mut at: u64) -> io::Result<()> {
        while !buffer.is_empty() {
            match self.read_at(buffer, at) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),

                Ok(read) => {
                    buffer = &mut buffer[read..];
                    at += read as u64;
                }

                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }

        Ok(())
    }
}

impl Read for Whole {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let Some((place, part)) = self
            .parts
            .iter()
            .enumerate()
            .find(|(_, part)| (part.begins..part.ends).contains(&self.at))
        else {
            return Ok(0);
        };
        let left = usize::try_from(part.ends - self.at).unwrap_or(usize::MAX);
        let wanted = left.min(buffer.len());
        let mut file = &part.file;

        if self.stands != Some((place, self.at)) {
            file.seek(SeekFrom::Start(self.at - part.begins))?;
        }

        let read = file.read(&mut buffer[..wanted])?;

        self.at += read as u64;
        self.stands = Some((place, self.at));
        Ok(read)
    }
}

impl Seek for Whole {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let sought = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.length().checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };

        self.at = sought.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

pub(crate) fn numbered(path: &Path, number: usize) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();

    name.push(format!(".{number:03}"));
    PathBuf::from(name)
}

pub(crate) fn without_its_number(name: &OsStr) -> Option<&OsStr> {
    match name.as_bytes() {
        [rest @ .., b'.', one, two, three]
            if !rest.is_empty() && [one, two, three].iter().all(|sign| sign.is_ascii_digit()) =>
        {
            Some(OsStr::from_bytes(rest))
        }

        _ => None,
    }
}

pub fn is_a_first_part(name: &OsStr) -> bool {
    without_its_number(name).is_some() && name.as_bytes().ends_with(b".001")
}

pub fn parts_of(path: &Path) -> Vec<PathBuf> {
    let alone = || vec![path.to_path_buf()];
    let Some(whole) = path
        .file_name()
        .and_then(without_its_number)
        .map(|name| path.with_file_name(name))
    else {
        return alone();
    };
    let parts: Vec<PathBuf> = (1..=MOST_PARTS + 1)
        .map(|number| numbered(&whole, number))
        .take_while(|part| fs::metadata(part).is_ok_and(|about| about.is_file()))
        .collect();

    if parts.iter().any(|part| part == path) {
        parts
    } else {
        alone()
    }
}

pub fn name_without_a_number(name: &OsStr) -> OsString {
    without_its_number(name).unwrap_or(name).to_os_string()
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsStr,
        io::{Read, Seek, SeekFrom},
    };

    use super::{Whole, is_a_first_part, parts_of};
    use crate::scratch::Scratch;

    #[test]
    fn parts_are_read_as_the_one_file_they_were() {
        let scratch = Scratch::new("whole");
        let first = scratch.written("a.zip.001", b"abcd");

        scratch.written("a.zip.002", b"efgh");
        scratch.written("a.zip.003", b"ij");
        scratch.written("a.zip.005", b"not one of them");

        let mut whole = Whole::at(&first).unwrap();
        let mut all = String::new();

        whole.read_to_string(&mut all).unwrap();

        assert_eq!(all, "abcdefghij");
        assert_eq!(whole.seek(SeekFrom::End(-7)).unwrap(), 3);

        let mut across = [0; 6];

        whole.read_exact(&mut across).unwrap();

        assert_eq!(&across, b"defghi");

        let mut apart = [0; 3];

        whole.read_exact_at(&mut apart, 7).unwrap();

        assert_eq!(&apart, b"hij");
        assert!(whole.read_exact_at(&mut apart, 8).is_err());
    }

    #[test]
    fn a_number_at_the_end_that_belongs_to_nothing_is_a_file_of_its_own() {
        let scratch = Scratch::new("numbered");
        let later = scratch.written("b.7z.002", b"b");
        let alone = scratch.written("report.2024", b"r");

        assert_eq!(parts_of(&later), std::slice::from_ref(&later));
        assert_eq!(parts_of(&alone), std::slice::from_ref(&alone));

        let first = scratch.written("b.7z.001", b"a");

        assert_eq!(parts_of(&later), [first, later]);
        assert!(is_a_first_part(OsStr::new("b.7z.001")));
        assert!(!is_a_first_part(OsStr::new("b.7z.002")));
        assert!(!is_a_first_part(OsStr::new(".001")));
    }
}

use std::{
    fs::{self, File},
    io::{self, Seek, SeekFrom, Write},
    os::unix::fs::{FileExt, MetadataExt},
    path::{Path, PathBuf},
};

use rustix::fs::{CWD, Mode, OFlags, ResolveFlags, fchown, openat2};

use crate::{
    unpacking::Owner,
    whole::{MOST_PARTS, numbered},
};

#[derive(Debug)]
pub(crate) struct Made {
    to: PathBuf,
    owner: Option<Owner>,
    largest: Option<u64>,
    parts: Vec<File>,
    at: u64,
    length: u64,
}

#[derive(Debug, thiserror::Error)]
#[error("the archive would be in more than {MOST_PARTS} parts")]
pub(crate) struct TooManyParts;

impl Made {
    pub(crate) fn begun(to: &Path, owner: Option<Owner>, largest: Option<u64>) -> io::Result<Self> {
        let mut made = Self {
            to: to.to_path_buf(),
            owner,
            largest: largest.map(|largest| largest.max(1)),
            parts: Vec::new(),
            at: 0,
            length: 0,
        };

        made.begins_a_part()?;
        Ok(made)
    }

    pub(crate) fn identity(&self) -> io::Result<(u64, u64)> {
        let about = self.parts[0].metadata()?;

        Ok((about.dev(), about.ino()))
    }

    fn begins_a_part(&mut self) -> io::Result<()> {
        if self.parts.len() == MOST_PARTS {
            return Err(io::Error::other(TooManyParts));
        }

        let path = match self.largest {
            Some(_) => numbered(&self.to, self.parts.len() + 1),
            None => self.to.clone(),
        };
        let file = begun(&path, self.owner)?;

        if let Some((person, group)) = self.owner.map(Owner::ids)
            && let Err(errno) = fchown(&file, person, group)
        {
            let _ = fs::remove_file(path);

            return Err(errno.into());
        }

        self.parts.push(file);
        Ok(())
    }

    fn writes_within(&self, bytes: &[u8]) -> io::Result<usize> {
        let Some(largest) = self.largest else {
            return self.parts[0].write_at(bytes, self.at);
        };
        let (part, within) = (self.at / largest, self.at % largest);

        let room = usize::try_from(largest - within).unwrap_or(usize::MAX);

        self.parts[part as usize].write_at(&bytes[..bytes.len().min(room)], within)
    }
}

impl Write for Made {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        while self
            .largest
            .is_some_and(|largest| self.at / largest >= self.parts.len() as u64)
        {
            self.begins_a_part()?;
        }

        let written = self.writes_within(bytes)?;

        self.at += written as u64;
        self.length = self.length.max(self.at);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Made {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let sought = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.length.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };

        self.at = sought.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

pub fn made_at(to: &Path) -> Vec<PathBuf> {
    if fs::symlink_metadata(to).is_ok() {
        return vec![to.to_path_buf()];
    }

    (1..=MOST_PARTS)
        .map(|number| numbered(to, number))
        .take_while(|part| fs::symlink_metadata(part).is_ok())
        .collect()
}

pub(crate) fn settled(to: &Path) -> io::Result<()> {
    let first = numbered(to, 1);

    match made_at(to).as_slice() {
        [only] if *only == first => fs::rename(first, to),
        _ => Ok(()),
    }
}

pub(crate) fn thrown_away(to: &Path) {
    for part in made_at(to) {
        let _ = fs::remove_file(part);
    }
}

fn begun(to: &Path, owner: Option<Owner>) -> io::Result<File> {
    const PLAIN: Mode = Mode::from_raw_mode(0o666);

    if owner.is_none() {
        return File::create_new(to);
    }

    let made = openat2(
        CWD,
        to,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
        PLAIN,
        ResolveFlags::NO_SYMLINKS,
    )?;

    Ok(File::from(made))
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{Seek, SeekFrom, Write},
    };

    use super::{Made, made_at, settled, thrown_away};
    use crate::scratch::Scratch;

    #[test]
    fn what_is_written_goes_on_in_the_next_part_and_is_changed_where_it_lies() {
        let scratch = Scratch::new("made");
        let to = scratch.at("a.zip");
        let mut made = Made::begun(&to, None, Some(4)).unwrap();

        made.write_all(b"abcdefghij").unwrap();
        made.seek(SeekFrom::Start(2)).unwrap();
        made.write_all(b"CDEF").unwrap();
        made.seek(SeekFrom::End(0)).unwrap();
        made.write_all(b"k").unwrap();
        settled(&to).unwrap();

        let held: Vec<String> = made_at(&to)
            .iter()
            .map(|part| fs::read_to_string(part).unwrap())
            .collect();

        assert_eq!(held, ["abCD", "EFgh", "ijk"]);

        thrown_away(&to);

        assert!(made_at(&to).is_empty());
    }

    #[test]
    fn what_fits_into_one_part_is_a_file_without_a_number() {
        let scratch = Scratch::new("made-one");
        let to = scratch.at("a.zip");

        Made::begun(&to, None, Some(100))
            .unwrap()
            .write_all(b"small")
            .unwrap();
        settled(&to).unwrap();

        assert_eq!(made_at(&to), std::slice::from_ref(&to));
        assert_eq!(fs::read(to).unwrap(), b"small");
    }
}

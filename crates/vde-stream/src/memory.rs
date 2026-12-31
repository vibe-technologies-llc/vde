use std::{fs::File, os::unix::fs::FileExt, rc::Rc};

use crate::error::{Error, Result};

#[derive(Clone, Debug)]
pub struct Region {
    memory: Rc<File>,
    offset: u64,
    length: u64,
}

impl Region {
    pub const fn new(memory: Rc<File>, offset: u32, length: u32) -> Self {
        Self {
            memory,
            offset: offset as u64,
            length: length as u64,
        }
    }

    pub fn part(&self, from: u64) -> Self {
        Self {
            memory: Rc::clone(&self.memory),
            offset: self.offset + from,
            length: self.length.saturating_sub(from),
        }
    }

    pub const fn length(&self) -> u64 {
        self.length
    }

    pub fn word(&self, at: u64) -> Result<u32> {
        let mut word = [0; 4];

        self.memory
            .read_exact_at(&mut word, self.offset + at)
            .map_err(|source| Error::NoMemory { source })?;
        Ok(u32::from_ne_bytes(word))
    }

    pub fn long(&self, at: u64) -> Result<u64> {
        let mut long = [0; 8];

        self.memory
            .read_exact_at(&mut long, self.offset + at)
            .map_err(|source| Error::NoMemory { source })?;
        Ok(u64::from_ne_bytes(long))
    }

    pub fn take(&self, at: u64, into: &mut [u8]) -> Result<()> {
        self.memory
            .read_exact_at(into, self.offset + at)
            .map_err(|source| Error::NoMemory { source })
    }

    pub fn put(&self, at: u64, word: u32) -> Result<()> {
        self.put_all(at, &word.to_ne_bytes())
    }

    pub fn put_long(&self, at: u64, long: u64) -> Result<()> {
        self.put_all(at, &long.to_ne_bytes())
    }

    pub fn put_all(&self, at: u64, bytes: &[u8]) -> Result<()> {
        self.memory
            .write_all_at(bytes, self.offset + at)
            .map_err(|source| Error::NoMemory { source })
    }
}

#[cfg(test)]
impl Region {
    pub fn memory(&self) -> Rc<File> {
        Rc::clone(&self.memory)
    }
}

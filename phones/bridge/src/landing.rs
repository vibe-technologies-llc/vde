use std::{fs::File, io, os::unix::fs::FileExt as _, sync::Arc, time::SystemTime};

use parking_lot::Mutex;
use vde_tether::{Destination, Item, ItemKind, Landing, Reached, Reading, safe_name};

use crate::{
    basket::taken_from,
    errors::{FileError, HookError},
};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ArrivingFile {
    pub index: u32,
    pub path: Vec<String>,
    pub size: u64,
    pub is_folder: bool,
    pub modified_ms: Option<i64>,
}

#[derive(Debug, Default, uniffi::Object)]
pub struct Hand {
    holds: Mutex<Option<File>>,
}

#[uniffi::export]
impl Hand {
    pub fn put(&self, descriptor: i32) -> Result<(), FileError> {
        let file = taken_from(descriptor)?;

        if !file.metadata()?.is_file() {
            return Err(FileError::NotAFile);
        }

        *self.holds.lock() = Some(file);
        Ok(())
    }
}

#[uniffi::export(with_foreign)]
pub trait FileTaker: Send + Sync {
    fn begins(&self, file: ArrivingFile, hand: Arc<Hand>) -> Result<(), HookError>;

    fn is_whole(&self, file: ArrivingFile) -> Result<(), HookError>;

    fn abandoned(&self) -> Result<(), HookError>;
}

pub(crate) struct IntoHands {
    taker: Arc<dyn FileTaker>,
    now: Option<(u32, File)>,
    whole: u32,
    bytes: u64,
    names: Vec<String>,
}

struct Opened(File);

struct Nothing;

impl IntoHands {
    pub(crate) fn new(taker: Arc<dyn FileTaker>) -> Self {
        Self {
            taker,
            now: None,
            whole: 0,
            bytes: 0,
            names: Vec::new(),
        }
    }
}

impl Destination for IntoHands {
    fn reached(&mut self) -> io::Result<Reached> {
        let offset = match &self.now {
            Some((_, file)) => file.metadata()?.len(),
            None => 0,
        };

        Ok(Reached {
            index: self.whole,
            offset,
            bytes: self.bytes + offset,
        })
    }

    fn begin(&mut self, index: u32, item: &Item) -> io::Result<Box<dyn Landing>> {
        if let Some((begun, file)) = &self.now
            && *begun == index
        {
            return Ok(Box::new(Opened(file.try_clone()?)));
        }

        let hand = Arc::new(Hand::default());

        self.taker
            .begins(arriving(index, item), Arc::clone(&hand))?;

        if item.kind == ItemKind::Folder {
            return Ok(Box::new(Nothing));
        }

        let file = hand.holds.lock().take().ok_or(io::ErrorKind::NotFound)?;
        let landing = Opened(file.try_clone()?);

        file.set_len(0)?;
        self.now = Some((index, file));
        Ok(Box::new(landing))
    }

    fn ended(&mut self, index: u32, item: &Item, landing: Box<dyn Landing>) -> io::Result<()> {
        drop(landing);

        if let Some((_, file)) = self.now.take() {
            file.sync_data()?;
        }

        self.taker.is_whole(arriving(index, item))?;
        self.whole = index + 1;
        self.bytes += item.size();

        if let Some(name) = item.path.first().map(|name| safe_name(name))
            && self.names.last() != Some(&name)
        {
            self.names.push(name);
        }

        Ok(())
    }

    fn finish(&mut self) -> io::Result<Vec<String>> {
        Ok(std::mem::take(&mut self.names))
    }

    fn abandon(&mut self) -> io::Result<()> {
        self.now = None;
        Ok(self.taker.abandoned()?)
    }
}

impl Reading for Opened {
    fn read_at(&mut self, at: u64, into: &mut [u8]) -> io::Result<usize> {
        self.0.read_at(into, at)
    }
}

impl Landing for Opened {
    fn write_at(&mut self, at: u64, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all_at(bytes, at)
    }

    fn cut_to(&mut self, length: u64) -> io::Result<()> {
        self.0.set_len(length)
    }
}

impl Reading for Nothing {
    fn read_at(&mut self, _: u64, _: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl Landing for Nothing {
    fn write_at(&mut self, _: u64, _: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::IsADirectory.into())
    }

    fn cut_to(&mut self, _: u64) -> io::Result<()> {
        Ok(())
    }
}

fn arriving(index: u32, item: &Item) -> ArrivingFile {
    ArrivingFile {
        index,
        path: item.path.iter().map(|name| safe_name(name)).collect(),
        size: item.size(),
        is_folder: item.kind == ItemKind::Folder,
        modified_ms: item.modified.and_then(|modified| {
            let since = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;

            i64::try_from(since.as_millis()).ok()
        }),
    }
}

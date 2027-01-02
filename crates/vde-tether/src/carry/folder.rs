use std::{
    fs::{self, DirBuilder, File},
    io,
    os::unix::fs::DirBuilderExt as _,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use rustix::{
    fs::{CWD, RenameFlags, renameat_with, statvfs},
    io::Errno,
};

use super::{Destination, Item, ItemKind, Landing, Reached};
use crate::{
    TransferId,
    names::{numbered, safe_name},
};

const ENDING: &str = "vde-part";
const ALL: &str = "all";
const NOW: &str = "now.";

#[derive(Debug)]
pub struct IntoFolder {
    folder: PathBuf,
    hidden: PathBuf,
}

impl IntoFolder {
    pub fn new(folder: impl Into<PathBuf>, transfer: TransferId) -> Self {
        let folder = folder.into();
        let hidden = folder.join(format!(".{transfer}.{ENDING}"));

        Self { folder, hidden }
    }

    pub fn room(folder: &Path) -> io::Result<u64> {
        let about = statvfs(folder)?;

        Ok(about.f_bavail.saturating_mul(about.f_frsize))
    }

    pub fn has_begun(&self) -> bool {
        self.hidden.exists()
    }

    pub fn sweep(folder: &Path, older_than: Duration) -> io::Result<()> {
        let now = SystemTime::now();

        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name();
            let is_half_a_transfer = name.to_str().is_some_and(|name| {
                name.strip_prefix('.')
                    .and_then(|name| name.strip_suffix(ENDING)?.strip_suffix('.'))
                    .is_some_and(|id| id.bytes().all(|letter| letter.is_ascii_hexdigit()))
            });

            if !is_half_a_transfer {
                continue;
            }

            let about = entry.metadata()?;
            let is_old = now
                .duration_since(about.modified()?)
                .is_ok_and(|age| age > older_than);

            if is_old && about.is_dir() {
                fs::remove_dir_all(entry.path())?;
            }
        }

        Ok(())
    }

    fn all(&self) -> PathBuf {
        self.hidden.join(ALL)
    }

    fn now(&self, index: u32) -> PathBuf {
        self.hidden.join(format!("{NOW}{index}"))
    }

    fn begun(&self) -> io::Result<Option<u32>> {
        let mut first = None;

        for entry in fs::read_dir(&self.hidden)? {
            let index = entry?
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix(NOW)?.parse::<u32>().ok());

            first = match (first, index) {
                (Some(first), Some(index)) => Some(index.min(first)),
                (first, index) => first.or(index),
            };
        }

        Ok(first)
    }
}

impl Destination for IntoFolder {
    fn reached(&mut self) -> io::Result<Reached> {
        let mut make = DirBuilder::new();

        fs::create_dir_all(&self.folder)?;
        make.recursive(true).mode(0o700).create(&self.hidden)?;

        let Some(index) = self.begun()? else {
            if self.all().exists() {
                fs::remove_dir_all(self.all())?;
            }

            make.create(self.all())?;
            File::create(self.now(0))?;
            return Ok(Reached::default());
        };

        let offset = fs::metadata(self.now(index))?.len();

        Ok(Reached {
            index,
            offset,
            bytes: bytes_below(&self.all())? + offset,
        })
    }

    fn begin(&mut self, index: u32, _: &Item) -> io::Result<Box<dyn Landing>> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.now(index))?;

        Ok(Box::new(file))
    }

    fn ended(&mut self, index: u32, item: &Item, landing: Box<dyn Landing>) -> io::Result<()> {
        let Some((name, above)) = item.path.split_last() else {
            return Err(io::ErrorKind::InvalidFilename.into());
        };
        let now = self.now(index);
        let mut folder = self.all();

        drop(landing);

        for part in above {
            folder.push(safe_name(part));
        }

        fs::create_dir_all(&folder)?;
        File::create(self.now(index + 1))?;

        if item.kind == ItemKind::Folder {
            fs::create_dir_all(folder.join(safe_name(name)))?;
            return fs::remove_file(now);
        }

        if let Some(modified) = item.modified {
            let _ = File::options()
                .write(true)
                .open(&now)?
                .set_modified(modified);
        }

        moved(&now, &folder, &safe_name(name)).map(|_| ())
    }

    fn finish(&mut self) -> io::Result<Vec<String>> {
        let mut inside = fs::read_dir(self.all())?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<Vec<_>>>()?;
        let mut names = Vec::new();

        inside.sort();

        for name in inside {
            names.push(moved(&self.all().join(&name), &self.folder, &name)?);
        }

        fs::remove_dir_all(&self.hidden)?;
        Ok(names)
    }

    fn abandon(&mut self) -> io::Result<()> {
        match fs::remove_dir_all(&self.hidden) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        }
    }
}

fn moved(from: &Path, folder: &Path, name: &str) -> io::Result<String> {
    const MOST_OF_ONE_NAME: u32 = 10_000;

    let mut free = name.to_owned();

    for number in 2..MOST_OF_ONE_NAME {
        let to = folder.join(&free);

        match renameat_with(CWD, from, CWD, &to, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(free),
            Err(Errno::EXIST | Errno::NOTEMPTY) => {}

            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
                if fs::symlink_metadata(&to).is_err() {
                    return fs::rename(from, &to).map(|()| free);
                }
            }

            Err(error) => return Err(error.into()),
        }

        free = numbered(name, number);
    }

    Err(io::ErrorKind::AlreadyExists.into())
}

fn bytes_below(folder: &Path) -> io::Result<u64> {
    let mut bytes = 0;

    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let about = entry.metadata()?;

        bytes += if about.is_dir() {
            bytes_below(&entry.path())?
        } else {
            about.len()
        };
    }

    Ok(bytes)
}

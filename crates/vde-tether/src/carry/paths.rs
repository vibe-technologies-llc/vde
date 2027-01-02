use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use super::{DEEPEST, Item, ItemKind, Landing, MOST_ITEMS, Reading, Source, system};

#[derive(Debug)]
pub struct FromPaths {
    paths: Vec<PathBuf>,
}

impl FromPaths {
    pub fn into_paths(self) -> Vec<PathBuf> {
        self.paths
    }
}

pub fn gathered<P: AsRef<Path>>(paths: &[P]) -> io::Result<(Vec<Item>, FromPaths)> {
    let mut items = Vec::new();
    let mut from = Vec::new();

    for path in paths {
        let path = path.as_ref();
        let name = named(path)?;
        let root = system::canonical_root(path);

        gather(path, root.as_deref(), &[name], &mut items, &mut from)?;
    }

    Ok((items, FromPaths { paths: from }))
}

fn gather(
    path: &Path,
    chosen_root: Option<&Path>,
    below: &[String],
    items: &mut Vec<Item>,
    from: &mut Vec<PathBuf>,
) -> io::Result<()> {
    let about = fs::metadata(system::fs_path(path))?;

    if items.len() >= MOST_ITEMS || below.len() > DEEPEST {
        return Err(io::ErrorKind::FileTooLarge.into());
    }

    let kind = if about.is_dir() {
        ItemKind::Folder
    } else if about.is_file() {
        system::check_readable(path)?;
        ItemKind::File { size: about.len() }
    } else {
        return Ok(());
    };

    items.push(Item {
        path: below.to_vec(),
        kind,
        modified: about.modified().ok(),
    });
    from.push(path.to_owned());

    if kind != ItemKind::Folder {
        return Ok(());
    }

    let mut inside = fs::read_dir(system::fs_path(path))?.collect::<io::Result<Vec<_>>>()?;

    inside.sort_by_key(fs::DirEntry::file_name);

    for entry in inside {
        if system::is_link(&entry, chosen_root)? {
            continue;
        }

        let path = entry.path();
        let name = named(&path)?;

        gather(&path, chosen_root, &[below, &[name]].concat(), items, from)?;
    }

    Ok(())
}

fn named(path: &Path) -> io::Result<String> {
    let name = match path.file_name() {
        Some(name) => name.to_owned(),

        None => fs::canonicalize(path)?
            .file_name()
            .ok_or(io::ErrorKind::InvalidFilename)?
            .to_owned(),
    };

    Ok(name.to_string_lossy().into_owned())
}

impl Source for FromPaths {
    fn open(&mut self, index: u32, item: &Item) -> io::Result<Box<dyn Reading>> {
        let path = self
            .paths
            .get(index as usize)
            .ok_or(io::ErrorKind::NotFound)?;
        let file = system::open_for_reading(path)?;

        if file.metadata()?.len() != item.size() {
            return Err(io::ErrorKind::InvalidData.into());
        }

        Ok(Box::new(file))
    }
}

impl Reading for File {
    fn read_at(&mut self, at: u64, into: &mut [u8]) -> io::Result<usize> {
        system::read_at(self, at, into)
    }
}

impl Landing for File {
    fn write_at(&mut self, at: u64, bytes: &[u8]) -> io::Result<()> {
        system::write_all_at(self, at, bytes)
    }

    fn cut_to(&mut self, length: u64) -> io::Result<()> {
        self.set_len(length)
    }
}

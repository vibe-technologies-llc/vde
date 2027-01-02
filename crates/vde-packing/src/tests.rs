mod apart;
mod broken;
mod changing;
mod hostile;
mod made;
mod more;
mod outside;

use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::{Cursor, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

use sevenz_rust2::{ArchiveEntry, ArchiveWriter};

use crate::{
    Watching,
    tar::{Kept, TarEntry, TarSort, TarWriter},
};

#[derive(Default)]
pub struct Heard {
    pub expected: AtomicU64,
    pub done: AtomicU64,
    pub stops_after: Option<u64>,
    pub is_stopped: AtomicBool,
    pub written: RefCell<BTreeMap<PathBuf, u64>>,
}

#[derive(Clone)]
pub struct InZip {
    pub name: Vec<u8>,
    pub method: u16,
    pub packed: Vec<u8>,
    pub size: u32,
    pub crc: u32,
    pub mode: u32,
    pub flags: u16,
}

impl Heard {
    pub fn stopping_after(bytes: u64) -> Self {
        Self {
            stops_after: Some(bytes),
            ..Self::default()
        }
    }
}

impl Watching for Heard {
    fn expect(&self, bytes: u64) {
        self.expected.fetch_add(bytes, Ordering::Relaxed);
    }

    fn advance(&self, bytes: u64) {
        let done = self.done.fetch_add(bytes, Ordering::Relaxed) + bytes;

        if self.stops_after.is_some_and(|after| done >= after) {
            self.is_stopped.store(true, Ordering::Relaxed);
        }
    }

    fn at(&self, _: &OsStr) {}

    fn is_stopped(&self) -> bool {
        self.is_stopped.load(Ordering::Relaxed)
    }

    fn wrote(&self, place: &Path, bytes: u64) {
        *self
            .written
            .borrow_mut()
            .entry(place.to_path_buf())
            .or_default() += bytes;
    }
}

impl InZip {
    pub fn stored(name: &[u8], data: &[u8]) -> Self {
        Self {
            name: name.to_vec(),
            method: 0,
            packed: data.to_vec(),
            size: u32::try_from(data.len()).unwrap(),
            crc: crc32fast::hash(data),
            mode: 0o100_644,
            flags: 0,
        }
    }
}

pub fn zip_of(entries: &[InZip]) -> Vec<u8> {
    const MADE_ON_UNIX: u16 = 3 << 8 | 63;
    const NEEDED: u16 = 20;
    const FIRST_DAY: u16 = 0x0021;

    let mut bytes = Vec::new();
    let mut directory = Vec::new();

    let common = |entry: &InZip| {
        let mut shared = Vec::new();

        for value in [NEEDED, entry.flags, entry.method, 0, FIRST_DAY] {
            shared.extend(value.to_le_bytes());
        }

        shared.extend(entry.crc.to_le_bytes());
        shared.extend(u32::try_from(entry.packed.len()).unwrap().to_le_bytes());
        shared.extend(entry.size.to_le_bytes());
        shared.extend(u16::try_from(entry.name.len()).unwrap().to_le_bytes());
        shared.extend(0_u16.to_le_bytes());
        shared
    };

    for entry in entries {
        let at = u32::try_from(bytes.len()).unwrap();

        bytes.extend(b"PK\x03\x04");
        bytes.extend(common(entry));
        bytes.extend(&entry.name);
        bytes.extend(&entry.packed);

        directory.extend(b"PK\x01\x02");
        directory.extend(MADE_ON_UNIX.to_le_bytes());
        directory.extend(common(entry));

        for value in [0_u16, 0, 0] {
            directory.extend(value.to_le_bytes());
        }

        directory.extend((entry.mode << 16).to_le_bytes());
        directory.extend(at.to_le_bytes());
        directory.extend(&entry.name);
    }

    let at = u32::try_from(bytes.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();

    bytes.extend(&directory);
    bytes.extend(b"PK\x05\x06");

    for value in [0, 0, count, count] {
        bytes.extend(value.to_le_bytes());
    }

    bytes.extend(u32::try_from(directory.len()).unwrap().to_le_bytes());
    bytes.extend(at.to_le_bytes());
    bytes.extend(0_u16.to_le_bytes());
    bytes
}

pub fn in_tar(name: &[u8], sort: TarSort, link: &[u8], data: &[u8]) -> (TarEntry, Vec<u8>) {
    let entry = TarEntry {
        name: name.to_vec(),
        sort,
        link: link.to_vec(),
        size: data.len() as u64,
        stored_size: data.len() as u64,
        mode: 0o644,
        changed: 1_600_000_000,
        sparse: None,
        kept: Kept::default(),
    };

    (entry, data.to_vec())
}

pub fn file_in_tar(name: &str, data: &str) -> (TarEntry, Vec<u8>) {
    in_tar(name.as_bytes(), TarSort::File, b"", data.as_bytes())
}

pub fn link_in_tar(name: &str, target: &str) -> (TarEntry, Vec<u8>) {
    in_tar(name.as_bytes(), TarSort::Link, target.as_bytes(), b"")
}

pub fn folder_in_tar(name: &str) -> (TarEntry, Vec<u8>) {
    in_tar(name.as_bytes(), TarSort::Folder, b"", b"")
}

pub fn tar_of(entries: &[(TarEntry, Vec<u8>)]) -> Vec<u8> {
    let mut tar = TarWriter::new(Vec::new());

    for (entry, data) in entries {
        tar.begin(entry).unwrap();
        tar.write_all(data).unwrap();
        tar.pad(data.len() as u64).unwrap();
    }

    tar.finish().unwrap()
}

pub fn seven_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut seven = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();

    for (name, data) in entries {
        seven
            .push_archive_entry(ArchiveEntry::new_file(name), Some(*data))
            .unwrap();
    }

    seven.finish().unwrap().into_inner()
}

pub fn gzipped(data: &[u8]) -> Vec<u8> {
    let mut into = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());

    into.write_all(data).unwrap();
    into.finish().unwrap()
}

pub fn xzipped(data: &[u8]) -> Vec<u8> {
    let options = lzma_rust2::XzOptions::with_preset(1);
    let mut into = lzma_rust2::XzWriter::new(Vec::new(), options).unwrap();

    into.write_all(data).unwrap();
    into.finish().unwrap()
}

pub fn bzipped(data: &[u8]) -> Vec<u8> {
    let mut into = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());

    into.write_all(data).unwrap();
    into.finish().unwrap()
}

pub fn zstded(data: &[u8]) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(data, ruzstd::encoding::CompressionLevel::Fastest)
}

pub fn everything_below(folder: &Path) -> BTreeMap<PathBuf, String> {
    let mut found = BTreeMap::new();
    let mut left = vec![folder.to_path_buf()];

    while let Some(at) = left.pop() {
        for entry in fs::read_dir(&at).unwrap() {
            let path = entry.unwrap().path();
            let about = fs::symlink_metadata(&path).unwrap();
            let name = path.strip_prefix(folder).unwrap().to_path_buf();

            let said = if about.is_symlink() {
                format!("-> {}", fs::read_link(&path).unwrap().display())
            } else if about.is_dir() {
                left.push(path.clone());
                "folder".to_owned()
            } else {
                let runs = about.permissions().mode() & 0o111 != 0;
                let data = fs::read(&path).unwrap();

                format!(
                    "{}{} links:{}",
                    if runs { "runs " } else { "" },
                    String::from_utf8_lossy(&data),
                    about.nlink()
                )
            };

            found.insert(name, said);
        }
    }

    found
}

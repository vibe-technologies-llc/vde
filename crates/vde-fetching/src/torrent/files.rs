use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    ops::Range,
    os::unix::fs::{FileExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};

use parking_lot::Mutex;
use rustix::fs::OFlags;

use super::{
    bits::Bits,
    merkle::{Sum, sum_of},
    metainfo::{BLOCK, Metainfo},
    sums::{Sums, Verdict},
};
use crate::{
    Priority, Reason, SharedFile,
    disk::{disk_reason, write_whole},
};

const MOST_OPEN: usize = 64;

pub(crate) struct Files {
    metainfo: Arc<Metainfo>,
    root: Mutex<PathBuf>,
    open: Mutex<HashMap<usize, Arc<File>>>,
    touched: Mutex<Vec<usize>>,
}

impl Files {
    pub(crate) fn new(metainfo: Arc<Metainfo>, root: PathBuf) -> Self {
        Self {
            metainfo,
            root: Mutex::new(root),
            open: Mutex::default(),
            touched: Mutex::default(),
        }
    }

    pub(crate) fn write(&self, at: u64, bytes: &[u8]) -> Result<(), Reason> {
        self.each(at, bytes.len(), |place, in_file, range| {
            if self.metainfo.files[place].is_padding {
                return Ok(());
            }

            self.file(place, true)?
                .write_all_at(&bytes[range], in_file)
                .map_err(|trouble| disk_reason(&self.path(place), &trouble, bytes.len() as u64))?;

            let mut touched = self.touched.lock();

            if touched.last() != Some(&place) && !touched.contains(&place) {
                touched.push(place);
            }

            Ok(())
        })
    }

    pub(crate) fn read(&self, at: u64, room: &mut [u8]) -> Result<(), Reason> {
        self.each(at, room.len(), |place, in_file, range| {
            let part = &mut room[range];

            if self.metainfo.files[place].is_padding {
                part.fill(0);

                return Ok(());
            }

            self.file(place, false)?
                .read_exact_at(part, in_file)
                .map_err(|trouble| disk_reason(&self.path(place), &trouble, 0))
        })
    }

    pub(crate) fn judged(&self, piece: u32, sums: &Sums) -> Verdict {
        let mut room = vec![0; self.metainfo.piece_size(piece) as usize];

        if self.read(self.metainfo.start_of(piece), &mut room).is_ok() {
            sums.judge(piece, &room)
        } else {
            Verdict::Wrong
        }
    }

    pub(crate) fn sums_of_blocks(&self, piece: u32) -> Option<Vec<Sum>> {
        let start = self.metainfo.start_of(piece);
        let size = self.metainfo.piece_size(piece);
        let mut room = vec![0; BLOCK as usize];

        (0..size)
            .step_by(BLOCK as usize)
            .map(|begin| {
                let block = &mut room[..(size - begin).min(BLOCK) as usize];

                self.read(start + u64::from(begin), block).ok()?;

                Some(sum_of(block))
            })
            .collect()
    }

    pub(crate) fn settle(&self) -> Result<(), Reason> {
        let touched = std::mem::take(&mut *self.touched.lock());

        for place in touched {
            self.file(place, true)?
                .sync_data()
                .map_err(|trouble| disk_reason(&self.path(place), &trouble, 0))?;
        }

        Ok(())
    }

    pub(crate) fn moved_to(&self, root: PathBuf) {
        *self.root.lock() = root;
        self.open.lock().clear();
    }

    pub(crate) fn make_empty(&self, priorities: &[Priority]) -> Result<(), Reason> {
        for (place, file) in self.metainfo.files.iter().enumerate() {
            if file.size == 0 && self.is_wanted(place, priorities) {
                self.file(place, true)?;
            }
        }

        Ok(())
    }

    pub(crate) fn drop_skipped(&self, priorities: &[Priority]) {
        if !self.metainfo.in_a_folder {
            return;
        }

        let root = self.root.lock().clone();

        for place in 0..self.metainfo.files.len() {
            if priorities.get(place) != Some(&Priority::Skip) {
                continue;
            }

            let path = self.path(place);
            let _ = std::fs::remove_file(&path);
            let mut folder = path.parent();

            while let Some(empty) = folder.filter(|folder| *folder != root)
                && std::fs::remove_dir(empty).is_ok()
            {
                folder = empty.parent();
            }
        }
    }

    pub(crate) fn amounts(&self, have: &Bits, priorities: &[Priority]) -> (u64, u64) {
        (0..self.metainfo.starts.len())
            .filter(|place| self.is_wanted(*place, priorities))
            .fold((0, 0), |(done, size), place| {
                (
                    done + self.done_of(place, have),
                    size + self.metainfo.files[place].size,
                )
            })
    }

    pub(crate) fn shown(&self, have: &Bits, priorities: &[Priority]) -> Arc<[SharedFile]> {
        self.metainfo
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| !file.is_padding)
            .map(|(place, file)| SharedFile {
                path: file.path.clone(),
                size: file.size,
                done: self.done_of(place, have),
                priority: priorities.get(place).copied().unwrap_or_default(),
            })
            .collect()
    }

    fn is_wanted(&self, place: usize, priorities: &[Priority]) -> bool {
        !self.metainfo.files[place].is_padding
            && priorities.get(place).copied().unwrap_or_default() != Priority::Skip
    }

    fn done_of(&self, place: usize, have: &Bits) -> u64 {
        let length = u64::from(self.metainfo.piece_length);
        let start = self.metainfo.starts[place];
        let end = start + self.metainfo.files[place].size;

        if start == end {
            return 0;
        }

        (start / length..end.div_ceil(length))
            .filter(|piece| have.has(*piece as u32))
            .map(|piece| ((piece + 1) * length).min(end) - (piece * length).max(start))
            .sum()
    }

    fn path(&self, place: usize) -> PathBuf {
        let root = self.root.lock();

        if self.metainfo.in_a_folder {
            root.join(&self.metainfo.files[place].path)
        } else {
            root.clone()
        }
    }

    fn each(
        &self,
        at: u64,
        length: usize,
        mut act: impl FnMut(usize, u64, Range<usize>) -> Result<(), Reason>,
    ) -> Result<(), Reason> {
        let end = at + length as u64;
        let first = self.metainfo.starts.partition_point(|start| *start <= at) - 1;

        for (place, start) in self.metainfo.starts.iter().copied().enumerate().skip(first) {
            if start >= end {
                break;
            }

            let from = at.max(start);
            let until = end.min(start + self.metainfo.files[place].size);

            if from < until {
                act(
                    place,
                    from - start,
                    (from - at) as usize..(until - at) as usize,
                )?;
            }
        }

        Ok(())
    }

    fn file(&self, place: usize, writes: bool) -> Result<Arc<File>, Reason> {
        let path = self.path(place);
        let mut open = self.open.lock();

        if let Some(file) = open.get(&place) {
            return Ok(file.clone());
        }

        let refused = |trouble: std::io::Error| disk_reason(&path, &trouble, 0);

        if writes {
            std::fs::create_dir_all(path.parent().unwrap_or(Path::new("/"))).map_err(refused)?;
        }

        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(writes)
            .truncate(false)
            .custom_flags(OFlags::NOFOLLOW.bits() as i32)
            .open(&path)
            .map_err(refused)?;
        let size = self.metainfo.files[place].size;

        if writes && file.metadata().map_err(refused)?.len() < size {
            file.set_len(size).map_err(refused)?;
        }

        if open.len() >= MOST_OPEN
            && let Some(another) = open.keys().next().copied()
        {
            open.remove(&another);
        }

        let file = Arc::new(file);

        open.insert(place, file.clone());

        Ok(file)
    }
}

pub(crate) fn keep_bits(path: &Path, metainfo: &Metainfo, have: &Bits) -> std::io::Result<()> {
    let mut bytes = metainfo.identity.main().to_vec();

    bytes.extend_from_slice(have.bytes());
    bytes.extend_from_slice(&crc32fast::hash(&bytes).to_le_bytes());
    write_whole(path, &bytes)
}

pub(crate) fn kept_bits(path: &Path, metainfo: &Metainfo) -> Option<Bits> {
    let bytes = std::fs::read(path).ok()?;
    let (body, sum) = bytes.split_at_checked(bytes.len().checked_sub(4)?)?;

    if crc32fast::hash(body).to_le_bytes() != *sum {
        return None;
    }

    Bits::read(
        body.strip_prefix(&metainfo.identity.main())?,
        metainfo.piece_count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journal_written_before_trees_were_known_still_counts() {
        let metainfo = Metainfo::read(include_bytes!(
            "../../tests/torrents/v2_multipiece_file.torrent"
        ))
        .expect("a torrent");
        let older = include_bytes!("../../tests/lists/journal-before-trees");
        let path = std::env::temp_dir().join(format!("fetching-journal-{}", std::process::id()));

        std::fs::write(&path, older).expect("written");

        let have = kept_bits(&path, &metainfo).expect("the bits");

        assert_eq!(
            (0..16).filter(|piece| have.has(*piece)).collect::<Vec<_>>(),
            [0, 3]
        );

        keep_bits(&path, &metainfo, &have).expect("kept");

        assert_eq!(std::fs::read(&path).expect("read"), older);

        std::fs::remove_file(path).expect("removed");
    }
}

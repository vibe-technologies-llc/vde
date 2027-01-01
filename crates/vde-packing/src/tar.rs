use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use crate::plain::Stored;

pub(crate) const BLOCK: usize = 512;

const NAME: std::ops::Range<usize> = 0..100;
const MODE: std::ops::Range<usize> = 100..108;
const OWNER: std::ops::Range<usize> = 108..116;
const GROUP: std::ops::Range<usize> = 116..124;
const SIZE: std::ops::Range<usize> = 124..136;
const CHANGED: std::ops::Range<usize> = 136..148;
const CHECKSUM: std::ops::Range<usize> = 148..156;
const SORT: usize = 156;
const LINK: std::ops::Range<usize> = 157..257;
const MAGIC: std::ops::Range<usize> = 257..265;
const OWNER_NAME: std::ops::Range<usize> = 265..297;
const GROUP_NAME: std::ops::Range<usize> = 297..329;
const MAJOR: std::ops::Range<usize> = 329..337;
const MINOR: std::ops::Range<usize> = 337..345;
const PREFIX: std::ops::Range<usize> = 345..500;
const GNU_SPARSE_SLOTS: usize = 386;
const GNU_HEADER_SLOTS: usize = 4;
const GNU_EXT_SLOTS: usize = 21;
const GNU_SLOT_BYTES: usize = 24;
const GNU_HEADER_EXTENDED: usize = 482;
const GNU_REALSIZE: std::ops::Range<usize> = 483..495;
const GNU_EXT_EXTENDED: usize = 504;
const MOST_SPARSE_EXTENTS: usize = 65_536;
const MOST_SPARSE_BLOCKS: usize = 4_096;
const MOST_SPARSE_MAP_BYTES: u64 = 3 << 20;
const POSIX_MAGIC: &[u8; 8] = b"ustar\x0000";
const LARGEST_IN_DIGITS: u64 = 0o77_777_777_777;
const LARGEST_IN_FEW_DIGITS: u64 = 0o7_777_777;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TarSort {
    File,
    Folder,
    Link,
    HardLink,
    Device,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct SparseExtent {
    pub offset: u64,
    pub length: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Sparse {
    pub real_size: u64,
    pub extents: Vec<SparseExtent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Special {
    pub sort: u8,
    pub major: u64,
    pub minor: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    pub owner: u64,
    pub group: u64,
    pub owner_name: Vec<u8>,
    pub group_name: Vec<u8>,
    pub special: Option<Special>,
    pub records: Vec<(Vec<u8>, Vec<u8>)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TarEntry {
    pub name: Vec<u8>,
    pub sort: TarSort,
    pub link: Vec<u8>,
    pub size: u64,
    pub stored_size: u64,
    pub mode: u32,
    pub changed: i64,
    pub sparse: Option<Sparse>,
    pub kept: Kept,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Within {
    pub at: u64,
    pub length: u64,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum TarFault {
    #[error("the tar archive ends before its end")]
    CutShort,
    #[error("a tar header does not add up")]
    BadHeader,
    #[error("a number in a tar header is no number")]
    BadNumber,
    #[error("an extended tar header is too long")]
    LongExtension,
    #[error("too much is said before an entry of a tar archive")]
    LongPreface,
    #[error("a sparse tar format is not known")]
    UnsupportedSparse,
}

#[derive(Default)]
struct Extended {
    name: Option<Vec<u8>>,
    link: Option<Vec<u8>>,
    size: Option<u64>,
    changed: Option<i64>,
    owner: Option<u64>,
    group: Option<u64>,
    owner_name: Option<Vec<u8>>,
    group_name: Option<Vec<u8>>,
    records: Vec<(Vec<u8>, Vec<u8>)>,
    sparse_name: Option<Vec<u8>>,
    sparse_major: Option<u64>,
    sparse_minor: Option<u64>,
    sparse_size: Option<u64>,
    sparse_numblocks: Option<u64>,
    sparse_pending_offset: Option<u64>,
    sparse_extents: Vec<SparseExtent>,
    has_sparse_key: bool,
}

pub(crate) struct TarReader<R> {
    inner: R,
    unread: u64,
    padding: u64,
    for_all: Option<ForAll>,
}

#[derive(Default)]
struct ForAll {
    unwritten: Vec<Vec<u8>>,
    said: Extended,
}

pub(crate) struct TarWriter<W> {
    inner: W,
    for_all: Extended,
}

impl Extended {
    fn or_as_for_all(mut self, all: &Self) -> Self {
        self.changed = self.changed.or(all.changed);
        self.owner = self.owner.or(all.owner);
        self.group = self.group.or(all.group);
        self.owner_name = self.owner_name.or_else(|| all.owner_name.clone());
        self.group_name = self.group_name.or_else(|| all.group_name.clone());
        self
    }

    fn is_pax_sparse(&self) -> bool {
        self.sparse_major.is_some()
            || self.sparse_size.is_some()
            || self.sparse_numblocks.is_some()
            || !self.sparse_extents.is_empty()
            || self.has_sparse_key
    }

    fn take_records(&mut self, mut records: &[u8]) -> io::Result<()> {
        while !records.is_empty() {
            let space = records
                .iter()
                .position(|byte| *byte == b' ')
                .ok_or_else(|| fault(TarFault::BadHeader))?;
            let length =
                parsed::<usize>(&records[..space]).ok_or_else(|| fault(TarFault::BadHeader))?;

            if length <= space + 1 || length > records.len() {
                return Err(fault(TarFault::BadHeader));
            }

            let record = &records[space + 1..length];
            let record = record.strip_suffix(b"\n").unwrap_or(record);
            let equals = record.iter().position(|byte| *byte == b'=');

            let (key, value) = equals
                .map(|at| (&record[..at], &record[at + 1..]))
                .ok_or_else(|| fault(TarFault::BadHeader))?;

            match key {
                b"path" => self.name = Some(value.to_vec()),
                b"linkpath" => self.link = Some(value.to_vec()),

                b"size" => {
                    self.size = Some(parsed(value).ok_or_else(|| fault(TarFault::BadNumber))?);
                }

                b"mtime" => {
                    let whole = value.split(|byte| *byte == b'.').next().unwrap_or_default();

                    self.changed = parsed(whole);
                }

                b"GNU.sparse.name" => {
                    self.has_sparse_key = true;
                    self.sparse_name = Some(value.to_vec());
                }

                b"GNU.sparse.major" => {
                    self.has_sparse_key = true;
                    self.sparse_major =
                        Some(parsed(value).ok_or_else(|| fault(TarFault::BadNumber))?);
                }

                b"GNU.sparse.minor" => {
                    self.has_sparse_key = true;
                    self.sparse_minor =
                        Some(parsed(value).ok_or_else(|| fault(TarFault::BadNumber))?);
                }

                b"GNU.sparse.realsize" | b"GNU.sparse.size" => {
                    self.has_sparse_key = true;
                    self.sparse_size =
                        Some(parsed(value).ok_or_else(|| fault(TarFault::BadNumber))?);
                }

                b"GNU.sparse.numblocks" => {
                    self.has_sparse_key = true;
                    self.sparse_numblocks =
                        Some(parsed(value).ok_or_else(|| fault(TarFault::BadNumber))?);
                }

                b"GNU.sparse.offset" => {
                    self.has_sparse_key = true;

                    if self.sparse_pending_offset.is_some()
                        || self.sparse_extents.len() >= MOST_SPARSE_EXTENTS
                    {
                        return Err(fault(TarFault::BadHeader));
                    }

                    self.sparse_pending_offset =
                        Some(parsed(value).ok_or_else(|| fault(TarFault::BadNumber))?);
                }

                b"GNU.sparse.numbytes" => {
                    self.has_sparse_key = true;

                    let offset = self
                        .sparse_pending_offset
                        .take()
                        .ok_or_else(|| fault(TarFault::BadHeader))?;
                    let length = parsed(value).ok_or_else(|| fault(TarFault::BadNumber))?;

                    self.sparse_extents.push(SparseExtent { offset, length });
                }

                b"GNU.sparse.map" => {
                    self.has_sparse_key = true;
                    self.take_sparse_map(value)?;
                }

                key if key.starts_with(b"GNU.sparse.") => self.has_sparse_key = true,

                b"uid" => {
                    self.owner = Some(parsed(value).ok_or_else(|| fault(TarFault::BadNumber))?);
                }

                b"gid" => {
                    self.group = Some(parsed(value).ok_or_else(|| fault(TarFault::BadNumber))?);
                }

                b"uname" => self.owner_name = Some(value.to_vec()),
                b"gname" => self.group_name = Some(value.to_vec()),
                key => self.records.push((key.to_vec(), value.to_vec())),
            }

            records = &records[length..];
        }

        Ok(())
    }

    fn take_sparse_map(&mut self, value: &[u8]) -> io::Result<()> {
        if value.is_empty() {
            return Ok(());
        }

        let mut parts = value.split(|byte| *byte == b',');

        while let Some(raw_offset) = parts.next() {
            if self.sparse_extents.len() >= MOST_SPARSE_EXTENTS {
                return Err(fault(TarFault::BadHeader));
            }

            let raw_length = parts.next().ok_or_else(|| fault(TarFault::BadHeader))?;
            let offset = parsed(raw_offset).ok_or_else(|| fault(TarFault::BadNumber))?;
            let length = parsed(raw_length).ok_or_else(|| fault(TarFault::BadNumber))?;

            self.sparse_extents.push(SparseExtent { offset, length });
        }

        Ok(())
    }
}

impl<R: Read> TarReader<R> {
    pub(crate) fn new(inner: R) -> Self {
        Self {
            inner,
            unread: 0,
            padding: 0,
            for_all: None,
        }
    }

    pub(crate) fn keeping_what_is_said_for_all(inner: R) -> Self {
        Self {
            for_all: Some(ForAll::default()),
            ..Self::new(inner)
        }
    }

    pub(crate) fn said_for_all(&mut self) -> Vec<Vec<u8>> {
        self.for_all
            .as_mut()
            .map(|all| std::mem::take(&mut all.unwritten))
            .unwrap_or_default()
    }

    pub(crate) fn next_entry(&mut self) -> io::Result<Option<TarEntry>> {
        const LONGEST_PREFACE: u64 = 1 << 20;

        let mut extended = Extended::default();
        let mut said = 0_u64;

        self.pass_over(self.unread.saturating_add(self.padding))?;
        self.unread = 0;
        self.padding = 0;

        loop {
            let mut header = [0; BLOCK];

            self.inner
                .read_exact(&mut header)
                .map_err(cut_short_at_the_end)?;

            if header.iter().all(|byte| *byte == 0) {
                return Ok(None);
            }

            if !adds_up(&header) {
                return Err(fault(TarFault::BadHeader));
            }

            let size = number(&header[SIZE])?;

            if matches!(header[SORT], b'L' | b'K' | b'x' | b'g' | b'V') {
                said = said.saturating_add(size).saturating_add(BLOCK as u64);

                if said > LONGEST_PREFACE {
                    return Err(fault(TarFault::LongPreface));
                }
            }

            match header[SORT] {
                b'L' => extended.name = Some(up_to_a_nul(&self.extension(size)?).to_vec()),
                b'K' => extended.link = Some(up_to_a_nul(&self.extension(size)?).to_vec()),

                b'x' => {
                    let records = self.extension(size)?;

                    extended.take_records(&records)?;
                }

                b'g' if self.for_all.is_some() => {
                    let records = self.held(size)?;

                    if let Some(all) = &mut self.for_all {
                        let _ = all.said.take_records(&records);

                        all.unwritten.push(records);
                    }
                }

                b'g' | b'V' => self.pass_over(size.saturating_add(padding_after(size)))?,

                _ => {
                    let extended = match &self.for_all {
                        Some(all) => extended.or_as_for_all(&all.said),
                        None => extended,
                    };

                    return self.entry_of(&header, extended, size).map(Some);
                }
            }
        }
    }

    pub(crate) fn drain(&mut self) -> io::Result<()> {
        io::copy(&mut self.inner, &mut io::sink())?;
        Ok(())
    }

    fn entry_of(
        &mut self,
        header: &[u8; BLOCK],
        extended: Extended,
        size: u64,
    ) -> io::Result<TarEntry> {
        let name = extended
            .sparse_name
            .clone()
            .or_else(|| extended.name.clone())
            .unwrap_or_else(|| name_in(header));
        let link = extended
            .link
            .clone()
            .unwrap_or_else(|| up_to_a_nul(&header[LINK]).to_vec());
        let stored_size = extended.size.unwrap_or(size);
        let changed = match extended.changed {
            Some(changed) => changed,
            None => signed(&header[CHANGED])?,
        };
        let mode = u32::try_from(number(&header[MODE])? & 0o7777).unwrap_or_default();
        let (kept, extended) = kept_of(header, extended);

        if header[SORT] == b'S' {
            let sparse = self.read_gnu_sparse(header, extended.sparse_size, stored_size)?;

            self.unread = stored_size;
            self.padding = padding_after(stored_size);

            return Ok(TarEntry {
                name,
                sort: TarSort::File,
                link,
                size: sparse.real_size,
                stored_size,
                mode,
                changed,
                sparse: Some(sparse),
                kept,
            });
        }

        if extended.is_pax_sparse() {
            let sparse = self.read_pax_sparse(extended, stored_size)?;

            return Ok(TarEntry {
                name,
                sort: TarSort::File,
                link,
                size: sparse.real_size,
                stored_size,
                mode,
                changed,
                sparse: Some(sparse),
                kept,
            });
        }

        let sort = match header[SORT] {
            b'\0' if name.ends_with(b"/") => TarSort::Folder,
            b'1' => TarSort::HardLink,
            b'2' => TarSort::Link,
            b'3' | b'4' | b'6' => TarSort::Device,
            b'5' | b'D' => TarSort::Folder,
            _ => TarSort::File,
        };

        self.unread = stored_size;
        self.padding = padding_after(stored_size);

        Ok(TarEntry {
            name,
            sort,
            link,
            size: stored_size,
            stored_size,
            mode,
            changed,
            sparse: None,
            kept,
        })
    }

    fn read_gnu_sparse(
        &mut self,
        header: &[u8; BLOCK],
        pax_real_size: Option<u64>,
        stored_size: u64,
    ) -> io::Result<Sparse> {
        let real_size = match pax_real_size {
            Some(real_size) => real_size,
            None => number(&header[GNU_REALSIZE])?,
        };
        let mut extents = Vec::new();

        parse_gnu_slots(&header[GNU_SPARSE_SLOTS..], GNU_HEADER_SLOTS, &mut extents)?;

        let mut is_extended = header[GNU_HEADER_EXTENDED] != 0;
        let mut blocks = 0;

        while is_extended {
            blocks += 1;

            if blocks > MOST_SPARSE_BLOCKS {
                return Err(fault(TarFault::BadHeader));
            }

            let mut block = [0; BLOCK];

            self.inner
                .read_exact(&mut block)
                .map_err(cut_short_at_the_end)?;
            parse_gnu_slots(&block, GNU_EXT_SLOTS, &mut extents)?;
            is_extended = block[GNU_EXT_EXTENDED] != 0;
        }

        validate_sparse(real_size, stored_size, extents)
    }

    fn read_pax_sparse(&mut self, extended: Extended, stored_size: u64) -> io::Result<Sparse> {
        if let Some(major) = extended.sparse_major {
            if (major, extended.sparse_minor) != (1, Some(0)) {
                return Err(fault(TarFault::UnsupportedSparse));
            }

            let real_size = extended
                .sparse_size
                .ok_or_else(|| fault(TarFault::BadHeader))?;

            self.unread = stored_size;
            self.padding = padding_after(stored_size);

            let extents = self.read_pax_inline_map()?;
            let data_size = self.unread;

            return validate_sparse(real_size, data_size, extents);
        }

        if extended.sparse_pending_offset.is_some() {
            return Err(fault(TarFault::BadHeader));
        }

        let real_size = extended
            .sparse_size
            .ok_or_else(|| fault(TarFault::BadHeader))?;

        if let Some(expected) = extended.sparse_numblocks
            && extended.sparse_extents.len() as u64 != expected
        {
            return Err(fault(TarFault::BadHeader));
        }

        self.unread = stored_size;
        self.padding = padding_after(stored_size);
        validate_sparse(real_size, stored_size, extended.sparse_extents)
    }

    fn read_pax_inline_map(&mut self) -> io::Result<Vec<SparseExtent>> {
        let mut consumed = 0_u64;
        let mut block = [0; BLOCK];
        let mut at = BLOCK;
        let mut line = Vec::with_capacity(32);

        let mut next_number = |reader: &mut Self| -> io::Result<u64> {
            line.clear();

            loop {
                if at == BLOCK {
                    if reader.unread < BLOCK as u64 || consumed >= MOST_SPARSE_MAP_BYTES {
                        return Err(fault(TarFault::BadHeader));
                    }

                    reader
                        .inner
                        .read_exact(&mut block)
                        .map_err(cut_short_at_the_end)?;
                    reader.unread -= BLOCK as u64;
                    consumed += BLOCK as u64;
                    at = 0;
                }

                let byte = block[at];

                at += 1;

                if byte == b'\n' {
                    return parsed(&line).ok_or_else(|| fault(TarFault::BadNumber));
                }

                if line.len() >= 32 {
                    return Err(fault(TarFault::BadNumber));
                }

                line.push(byte);
            }
        };

        let count = usize::try_from(next_number(self)?).map_err(|_| fault(TarFault::BadHeader))?;

        if count > MOST_SPARSE_EXTENTS {
            return Err(fault(TarFault::BadHeader));
        }

        let mut extents = Vec::with_capacity(count);

        for _ in 0..count {
            let offset = next_number(self)?;
            let length = next_number(self)?;

            extents.push(SparseExtent { offset, length });
        }

        Ok(extents)
    }

    fn extension(&mut self, size: u64) -> io::Result<Vec<u8>> {
        const LONGEST: u64 = 256 * 1024;

        if size > LONGEST {
            return Err(fault(TarFault::LongExtension));
        }

        self.held(size)
    }

    fn held(&mut self, size: u64) -> io::Result<Vec<u8>> {
        let mut held = vec![0; usize::try_from(size).unwrap_or_default()];

        self.inner
            .read_exact(&mut held)
            .map_err(cut_short_at_the_end)?;
        self.pass_over(padding_after(size))?;
        Ok(held)
    }

    fn pass_over(&mut self, bytes: u64) -> io::Result<()> {
        let passed = io::copy(&mut (&mut self.inner).take(bytes), &mut io::sink())?;

        if passed < bytes {
            return Err(fault(TarFault::CutShort));
        }

        Ok(())
    }
}

impl<R: Stored> TarReader<R> {
    pub(crate) fn lends(&mut self) -> io::Result<Option<Within>> {
        let length = self.unread;
        let at = self.inner.lends(length)?;

        if at.is_some() {
            self.unread = 0;
        }

        Ok(at.map(|at| Within { at, length }))
    }
}

impl<R: Read> Read for TarReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let wanted = usize::try_from(self.unread)
            .unwrap_or(usize::MAX)
            .min(buffer.len());

        if wanted == 0 {
            return Ok(0);
        }

        let read = self.inner.read(&mut buffer[..wanted])?;

        if read == 0 {
            return Err(fault(TarFault::CutShort));
        }

        self.unread -= read as u64;
        Ok(read)
    }
}

impl<W: Write> TarWriter<W> {
    pub(crate) fn new(inner: W) -> Self {
        Self {
            inner,
            for_all: Extended::default(),
        }
    }

    pub(crate) fn says_for_all(&mut self, records: &[u8]) -> io::Result<()> {
        let size = records.len() as u64;
        let _ = self.for_all.take_records(records);

        self.header(&before_others(b"pax_global_header", size), b'g', size, 0)?;
        self.inner.write_all(records)?;
        self.pad(size)
    }

    pub(crate) fn begin(&mut self, entry: &TarEntry) -> io::Result<()> {
        self.begin_with(Vec::new(), entry)
    }

    pub(crate) fn begin_sparse(&mut self, entry: &TarEntry, sparse: &Sparse) -> io::Result<()> {
        const STANDS_FOR_IT: &[u8] = b"GNUSparseFile.0/sparse";

        let mut map = format!("{}\n", sparse.extents.len()).into_bytes();
        let mut stored = 0;

        for extent in &sparse.extents {
            map.extend(format!("{}\n{}\n", extent.offset, extent.length).into_bytes());
            stored += extent.length;
        }

        map.resize(map.len().next_multiple_of(BLOCK), 0);

        let mut records = Vec::new();

        record(&mut records, "GNU.sparse.major", b"1");
        record(&mut records, "GNU.sparse.minor", b"0");
        record(&mut records, "GNU.sparse.name", &entry.name);
        record(
            &mut records,
            "GNU.sparse.realsize",
            sparse.real_size.to_string().as_bytes(),
        );

        let size = map.len() as u64 + stored;
        let stand_in = TarEntry {
            name: STANDS_FOR_IT.to_vec(),
            sort: TarSort::File,
            link: Vec::new(),
            size,
            stored_size: size,
            mode: entry.mode,
            changed: entry.changed,
            sparse: None,
            kept: entry.kept.clone(),
        };

        self.begin_with(records, &stand_in)?;
        self.inner.write_all(&map)
    }

    fn begin_with(&mut self, mut records: Vec<u8>, entry: &TarEntry) -> io::Result<()> {
        let is_long = |text: &[u8]| text.len() > NAME.len();
        let changed = u64::try_from(entry.changed)
            .ok()
            .filter(|changed| *changed <= LARGEST_IN_DIGITS);

        if is_long(&entry.name) {
            record(&mut records, "path", &entry.name);
        }

        if is_long(&entry.link) {
            record(&mut records, "linkpath", &entry.link);
        }

        if entry.size > LARGEST_IN_DIGITS {
            record(&mut records, "size", entry.size.to_string().as_bytes());
        }

        if changed.is_none() || self.for_all.changed.is_some() {
            record(&mut records, "mtime", entry.changed.to_string().as_bytes());
        }

        let kept = &entry.kept;

        for (key, id, is_said_for_all) in [
            ("uid", kept.owner, self.for_all.owner.is_some()),
            ("gid", kept.group, self.for_all.group.is_some()),
        ] {
            if id > LARGEST_IN_FEW_DIGITS || is_said_for_all {
                record(&mut records, key, id.to_string().as_bytes());
            }
        }

        for (key, name, field, for_all) in [
            (
                "uname",
                &kept.owner_name,
                OWNER_NAME,
                &self.for_all.owner_name,
            ),
            (
                "gname",
                &kept.group_name,
                GROUP_NAME,
                &self.for_all.group_name,
            ),
        ] {
            if name.len() > field.len() || for_all.is_some() {
                record(&mut records, key, name);
            }
        }

        for (key, value) in &kept.records {
            record(&mut records, key, value);
        }

        if !records.is_empty() {
            let size = records.len() as u64;

            self.header(&before_others(b"PaxHeader", size), b'x', size, 0)?;
            self.inner.write_all(&records)?;
            self.pad(size)?;
        }

        let sort = match entry.sort {
            TarSort::Folder => b'5',
            TarSort::Link => b'2',
            TarSort::HardLink => b'1',
            TarSort::Device => kept.special.map_or(b'3', |special| special.sort),
            TarSort::File => b'0',
        };
        let size = if entry.size > LARGEST_IN_DIGITS {
            0
        } else {
            entry.size
        };

        self.header(entry, sort, size, changed.unwrap_or_default())
    }

    pub(crate) fn pad(&mut self, size: u64) -> io::Result<()> {
        let padding = usize::try_from(padding_after(size)).unwrap_or_default();

        self.inner.write_all(&[0; BLOCK][..padding])
    }

    pub(crate) fn finish(mut self) -> io::Result<W> {
        self.inner.write_all(&[0; BLOCK * 2])?;
        Ok(self.inner)
    }

    fn header(&mut self, entry: &TarEntry, sort: u8, size: u64, changed: u64) -> io::Result<()> {
        let (name, link, kept) = (&entry.name, &entry.link, &entry.kept);
        let mut header = [0; BLOCK];
        let cut = |text: &[u8], most: usize| text.len().min(most);

        header[..cut(name, NAME.len())].copy_from_slice(&name[..cut(name, NAME.len())]);
        header[LINK][..cut(link, LINK.len())].copy_from_slice(&link[..cut(link, LINK.len())]);

        for (field, named) in [
            (OWNER_NAME, &kept.owner_name),
            (GROUP_NAME, &kept.group_name),
        ] {
            let length = cut(named, field.len());

            header[field][..length].copy_from_slice(&named[..length]);
        }

        in_digits(&mut header[MODE], u64::from(entry.mode));

        for (field, id) in [(OWNER, kept.owner), (GROUP, kept.group)] {
            let fits = id <= LARGEST_IN_FEW_DIGITS;

            in_digits(&mut header[field], if fits { id } else { 0 });
        }

        if let Some(special) = kept.special {
            in_digits(&mut header[MAJOR], special.major);
            in_digits(&mut header[MINOR], special.minor);
        }

        in_digits(&mut header[SIZE], size);
        in_digits(&mut header[CHANGED], changed);
        header[SORT] = sort;
        header[MAGIC].copy_from_slice(POSIX_MAGIC);
        header[CHECKSUM].fill(b' ');

        let sum: u64 = header.iter().map(|byte| u64::from(*byte)).sum();

        in_digits(&mut header[CHECKSUM.start..CHECKSUM.end - 1], sum);
        self.inner.write_all(&header)
    }
}

impl<W: Write> Write for TarWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.inner.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub(crate) fn is_start_of_one(block: &[u8]) -> bool {
    block
        .first_chunk::<BLOCK>()
        .is_some_and(|header| header[0] != 0 && adds_up(header))
}

pub(crate) fn is_unsupported_sparse(error: &io::Error) -> bool {
    error
        .get_ref()
        .and_then(|source| source.downcast_ref::<TarFault>())
        .is_some_and(|fault| matches!(fault, TarFault::UnsupportedSparse))
}

fn parse_gnu_slots(raw: &[u8], slots: usize, extents: &mut Vec<SparseExtent>) -> io::Result<()> {
    for at in 0..slots {
        let slot = &raw[at * GNU_SLOT_BYTES..(at + 1) * GNU_SLOT_BYTES];

        if slot.iter().all(|byte| *byte == 0) {
            break;
        }

        if extents.len() >= MOST_SPARSE_EXTENTS {
            return Err(fault(TarFault::BadHeader));
        }

        let offset = number(&slot[..12])?;
        let length = number(&slot[12..24])?;

        extents.push(SparseExtent { offset, length });
    }

    Ok(())
}

pub(crate) fn validate_sparse(
    real_size: u64,
    data_size: u64,
    extents: Vec<SparseExtent>,
) -> io::Result<Sparse> {
    if real_size > i64::MAX as u64 || extents.len() > MOST_SPARSE_EXTENTS {
        return Err(fault(TarFault::BadHeader));
    }

    let mut prev_end = 0_u64;
    let mut total_data = 0_u64;

    for extent in &extents {
        if extent.offset < prev_end {
            return Err(fault(TarFault::BadHeader));
        }

        let end = extent
            .offset
            .checked_add(extent.length)
            .ok_or_else(|| fault(TarFault::BadHeader))?;

        if end > real_size {
            return Err(fault(TarFault::BadHeader));
        }

        total_data = total_data
            .checked_add(extent.length)
            .ok_or_else(|| fault(TarFault::BadHeader))?;
        prev_end = end;
    }

    if total_data != data_size {
        return Err(fault(TarFault::BadHeader));
    }

    Ok(Sparse { real_size, extents })
}

pub(crate) fn cut_short() -> io::Error {
    fault(TarFault::CutShort)
}

fn before_others(name: &[u8], size: u64) -> TarEntry {
    TarEntry {
        name: name.to_vec(),
        sort: TarSort::File,
        link: Vec::new(),
        size,
        stored_size: size,
        mode: 0o644,
        changed: 0,
        sparse: None,
        kept: Kept::default(),
    }
}

fn fault(fault: TarFault) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, fault)
}

fn cut_short_at_the_end(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        fault(TarFault::CutShort)
    } else {
        error
    }
}

fn adds_up(header: &[u8; BLOCK]) -> bool {
    let Ok(wanted) = number(&header[CHECKSUM]) else {
        return false;
    };
    let sum: u64 = header
        .iter()
        .enumerate()
        .map(|(at, byte)| {
            if CHECKSUM.contains(&at) {
                u64::from(b' ')
            } else {
                u64::from(*byte)
            }
        })
        .sum();

    sum == wanted
}

fn number(field: &[u8]) -> io::Result<u64> {
    u64::try_from(signed(field)?).map_err(|_| fault(TarFault::BadNumber))
}

fn signed(field: &[u8]) -> io::Result<i64> {
    let bad = || fault(TarFault::BadNumber);

    match field.first() {
        Some(first @ (0x80 | 0xff)) => {
            let filled = if *first == 0xff { -1 } else { 0 };

            field[1..].iter().try_fold(filled, |number: i64, byte| {
                number
                    .checked_mul(256)
                    .map(|number| number | i64::from(*byte))
                    .ok_or_else(bad)
            })
        }

        _ => up_to_a_nul(field)
            .trim_ascii()
            .iter()
            .try_fold(0, |number: i64, byte| match byte {
                b'0'..=b'7' => number
                    .checked_mul(8)
                    .map(|number| number + i64::from(byte - b'0'))
                    .ok_or_else(bad),
                _ => Err(bad()),
            }),
    }
}

fn parsed<T: std::str::FromStr>(digits: &[u8]) -> Option<T> {
    std::str::from_utf8(digits).ok()?.parse().ok()
}

fn up_to_a_nul(field: &[u8]) -> &[u8] {
    field.split(|byte| *byte == 0).next().unwrap_or_default()
}

fn kept_of(header: &[u8; BLOCK], mut extended: Extended) -> (Kept, Extended) {
    let is_ustar = header[MAGIC].starts_with(b"ustar");
    let named = |field| {
        if is_ustar {
            up_to_a_nul(&header[field]).to_vec()
        } else {
            Vec::new()
        }
    };
    let counted = |field| number(&header[field]).unwrap_or_default();

    let kept = Kept {
        owner: extended.owner.unwrap_or_else(|| counted(OWNER)),
        group: extended.group.unwrap_or_else(|| counted(GROUP)),
        owner_name: extended
            .owner_name
            .take()
            .unwrap_or_else(|| named(OWNER_NAME)),
        group_name: extended
            .group_name
            .take()
            .unwrap_or_else(|| named(GROUP_NAME)),
        special: matches!(header[SORT], b'3' | b'4' | b'6').then(|| Special {
            sort: header[SORT],
            major: counted(MAJOR),
            minor: counted(MINOR),
        }),
        records: std::mem::take(&mut extended.records),
    };

    (kept, extended)
}

fn name_in(header: &[u8; BLOCK]) -> Vec<u8> {
    let name = up_to_a_nul(&header[NAME]);
    let prefix = up_to_a_nul(&header[PREFIX]);

    if header[MAGIC].starts_with(b"ustar\0") && !prefix.is_empty() {
        [prefix, b"/", name].concat()
    } else {
        name.to_vec()
    }
}

fn padding_after(size: u64) -> u64 {
    let over = size % BLOCK as u64;

    if over == 0 { 0 } else { BLOCK as u64 - over }
}

fn in_digits(field: &mut [u8], number: u64) {
    let room = field.len() - 1;
    let digits = format!("{number:0room$o}");

    field[..room].copy_from_slice(&digits.as_bytes()[digits.len() - room..]);
}

fn record(records: &mut Vec<u8>, key: impl AsRef<[u8]>, value: &[u8]) {
    let key = key.as_ref();
    let body = key.len() + value.len() + 3;
    let mut length = body + body.to_string().len();

    if body + length.to_string().len() != length {
        length = body + length.to_string().len();
    }

    records.extend_from_slice(format!("{length} ").as_bytes());
    records.extend_from_slice(key);
    records.push(b'=');
    records.extend_from_slice(value);
    records.push(b'\n');
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::{
        BLOCK, CHECKSUM, Kept, SIZE, SORT, TarEntry, TarFault, TarReader, TarSort, TarWriter,
        in_digits, padding_after, record,
    };

    fn file(name: &[u8], size: u64, changed: i64) -> TarEntry {
        TarEntry {
            kept: Kept::default(),
            name: name.to_vec(),
            sort: TarSort::File,
            link: Vec::new(),
            size,
            stored_size: size,
            mode: 0o644,
            changed,
            sparse: None,
        }
    }

    fn said_before(sort: u8, held: &[u8]) -> Vec<u8> {
        let mut block = vec![0; BLOCK];

        in_digits(&mut block[SIZE], held.len() as u64);
        block[CHECKSUM].fill(b' ');
        block[SORT] = sort;

        let sum = block.iter().map(|byte| u64::from(*byte)).sum();

        in_digits(&mut block[CHECKSUM], sum);
        block.extend(held);
        block.resize(block.len() + padding_after(held.len() as u64) as usize, 0);
        block
    }

    #[test]
    fn no_more_is_read_before_an_entry_than_an_honest_archive_says() {
        let mut remark = Vec::new();

        record(&mut remark, "comment", &[b'a'; 200_000]);

        let mut writer = TarWriter::new(Vec::new());

        writer.begin(&file(b"a", 0, 1)).unwrap();

        let entry = writer.finish().unwrap();
        let read = |sort, held: &[u8], times| {
            let mut bytes = said_before(sort, held).repeat(times);

            bytes.extend(&entry);
            TarReader::new(bytes.as_slice()).next_entry()
        };

        for (sort, held, few, many) in [
            (b'x', remark.as_slice(), 4, 6),
            (b'L', &[b'a'; 200_000], 4, 6),
            (b'g', &[], 3, 3000),
        ] {
            assert!(read(sort, held, few).unwrap().is_some());

            let error = read(sort, held, many).unwrap_err();
            let fault = error.get_ref().unwrap().downcast_ref();

            assert!(matches!(fault, Some(TarFault::LongPreface)), "{error}");
        }
    }

    #[test]
    fn long_names_and_old_times_come_back_as_they_were_written() {
        let entries = [
            file(&[b'n'; 300], 3, 1_700_000_000),
            file(b"old", 0, -5),
            file(&[b'm'; 101], 513, 1),
        ];
        let mut writer = TarWriter::new(Vec::new());

        for entry in &entries {
            writer.begin(entry).unwrap();

            writer
                .write_all(&vec![7; usize::try_from(entry.size).unwrap()])
                .unwrap();
            writer.pad(entry.size).unwrap();
        }

        let written = writer.finish().unwrap();
        let mut reader = TarReader::new(written.as_slice());

        for entry in &entries {
            assert_eq!(reader.next_entry().unwrap().as_ref(), Some(entry));

            let mut held = Vec::new();

            reader.read_to_end(&mut held).unwrap();

            assert_eq!(held.len() as u64, entry.size);
        }

        assert_eq!(reader.next_entry().unwrap(), None);
    }
}

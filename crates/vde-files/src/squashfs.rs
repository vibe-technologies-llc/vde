use std::{
    io::{Cursor, Read, Seek, SeekFrom},
    path::Path,
};

use flate2::read::ZlibDecoder;
use lzma_rust2::XzReader;
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};

const SUPERBLOCK_SIZE: u64 = 96;
const METADATA_BLOCK_SIZE: usize = 8192;
const MOST_OF_AN_ENTRY: usize = 64 << 10;
const MOST_NAMES_IN_A_FOLDER: usize = 4096;
const MOST_READ: u64 = 8 << 20;
const MOST_SECTIONS: u64 = 4096;
const MOST_LINK_STEPS: usize = 8;
const MOST_PATH_PARTS: usize = 32;
const MOST_LINK_TARGET: usize = 4096;
const XZ_MEMORY_KIB: u32 = 8 << 10;

const SHT_NOBITS: u32 = 8;
const NO_FRAGMENT: u32 = u32::MAX;
const UNCOMPRESSED_METADATA: u16 = 1 << 15;
const UNCOMPRESSED_BLOCK: u32 = 1 << 24;
const BLOCK_SIZE_MASK: u32 = (1 << 24) - 1;

const BASIC_DIRECTORY: u16 = 1;
const BASIC_FILE: u16 = 2;
const BASIC_SYMLINK: u16 = 3;
const EXTENDED_DIRECTORY: u16 = 8;
const EXTENDED_FILE: u16 = 9;
const EXTENDED_SYMLINK: u16 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub name: Option<String>,
    pub version: Option<String>,
}

#[derive(Clone, Copy)]
enum Endian {
    Little,
    Big,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Compression {
    Gzip,
    Xz,
    Lz4,
    Zstd,
    Unsupported,
}

struct Bounded<R> {
    source: R,
    size: u64,
    read: u64,
}

struct Superblock {
    block_size: u32,
    fragments: u32,
    compression: Compression,
    root_inode: u64,
    bytes_used: u64,
    inode_table_start: u64,
    directory_table_start: u64,
    fragment_table_start: u64,
}

struct Image<R> {
    reader: Bounded<R>,
    base: u64,
    superblock: Superblock,
}

struct MetadataStream {
    next_offset: u64,
    block: Vec<u8>,
    at: usize,
}

enum Inode {
    Directory {
        block_start: u32,
        block_offset: u16,
        size: usize,
    },
    File {
        blocks_start: u64,
        file_size: u64,
        fragment_index: u32,
        fragment_offset: u32,
        block_sizes: Vec<u32>,
    },
    Symlink {
        target: String,
    },
}

pub fn said_in(path: &Path) -> Option<Said> {
    let (file, size) = vde_picture::opened(path).ok()?;

    said_in_reader(file, size)
}

#[cfg(test)]
pub fn said_in_bytes(bytes: &[u8]) -> Option<Said> {
    said_in_reader(Cursor::new(bytes), bytes.len() as u64)
}

fn said_in_reader<R: Read + Seek>(source: R, size: u64) -> Option<Said> {
    let mut reader = Bounded {
        source,
        size,
        read: 0,
    };

    let base = elf_end(&mut reader)?;
    let superblock = read_superblock(&mut reader, base)?;

    let mut image = Image {
        reader,
        base,
        superblock,
    };

    let bytes = image.desktop_entry()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let said = vde_programs::said_in(text);
    let field = |key| {
        said.get(key)
            .copied()
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };

    Some(Said {
        name: field("Name"),
        version: field("X-AppImage-Version"),
    })
}

impl Endian {
    fn u16(self, bytes: &[u8]) -> u16 {
        let raw: [u8; 2] = bytes.try_into().unwrap_or([0; 2]);

        match self {
            Self::Little => u16::from_le_bytes(raw),
            Self::Big => u16::from_be_bytes(raw),
        }
    }

    fn u32(self, bytes: &[u8]) -> u32 {
        let raw: [u8; 4] = bytes.try_into().unwrap_or([0; 4]);

        match self {
            Self::Little => u32::from_le_bytes(raw),
            Self::Big => u32::from_be_bytes(raw),
        }
    }

    fn u64(self, bytes: &[u8]) -> u64 {
        let raw: [u8; 8] = bytes.try_into().unwrap_or([0; 8]);

        match self {
            Self::Little => u64::from_le_bytes(raw),
            Self::Big => u64::from_be_bytes(raw),
        }
    }
}

impl Compression {
    fn of(id: u16) -> Self {
        match id {
            1 => Self::Gzip,
            4 => Self::Xz,
            5 => Self::Lz4,
            6 => Self::Zstd,
            _ => Self::Unsupported,
        }
    }

    fn decompress(self, raw: &[u8], limit: usize) -> Option<Vec<u8>> {
        match self {
            Self::Gzip => read_bounded(ZlibDecoder::new(raw), limit),
            Self::Xz => read_bounded(XzReader::new_mem_limit(raw, false, XZ_MEMORY_KIB), limit),
            Self::Lz4 => lz4_flex::block::decompress(raw, limit).ok(),
            Self::Zstd => decompress_zstd(raw, limit),
            Self::Unsupported => None,
        }
    }
}

fn read_bounded(mut reader: impl Read, limit: usize) -> Option<Vec<u8>> {
    let most = u64::try_from(limit.checked_add(1)?).ok()?;
    let mut out = Vec::new();

    reader.by_ref().take(most).read_to_end(&mut out).ok()?;
    (out.len() <= limit).then_some(out)
}

fn decompress_zstd(raw: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut source = Cursor::new(raw);
    let mut decoder = FrameDecoder::new();

    decoder.init(&mut source).ok()?;

    if decoder.content_size() > limit as u64 {
        return None;
    }

    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];

    while !decoder.is_finished() || decoder.can_collect() > 0 {
        if decoder.can_collect() == 0 {
            decoder
                .decode_blocks(&mut source, BlockDecodingStrategy::UptoBlocks(1))
                .ok()?;
        }

        loop {
            let read = decoder.read(&mut chunk).ok()?;

            if read == 0 {
                break;
            }

            if out.len().checked_add(read)? > limit {
                return None;
            }

            out.extend_from_slice(&chunk[..read]);
        }
    }

    Some(out)
}

impl<R: Read + Seek> Bounded<R> {
    fn read_exact_at(&mut self, at: u64, buf: &mut [u8]) -> Option<()> {
        let len = u64::try_from(buf.len()).ok()?;

        if at.checked_add(len)? > self.size {
            return None;
        }

        let next_read = self.read.checked_add(len)?;

        if next_read > MOST_READ {
            return None;
        }

        self.source.seek(SeekFrom::Start(at)).ok()?;
        self.source.read_exact(buf).ok()?;
        self.read = next_read;
        Some(())
    }

    fn read_vec_at(&mut self, at: u64, len: usize) -> Option<Vec<u8>> {
        let count = u64::try_from(len).ok()?;

        if at.checked_add(count)? > self.size || self.read.checked_add(count)? > MOST_READ {
            return None;
        }

        let mut bytes = vec![0u8; len];

        self.read_exact_at(at, &mut bytes)?;
        Some(bytes)
    }
}

fn elf_end<R: Read + Seek>(reader: &mut Bounded<R>) -> Option<u64> {
    let mut ident = [0u8; 16];

    reader.read_exact_at(0, &mut ident)?;

    if &ident[0..4] != b"\x7fELF" || &ident[8..11] != b"AI\x02" {
        return None;
    }

    let endian = match ident[5] {
        1 => Endian::Little,
        2 => Endian::Big,
        _ => return None,
    };

    let end = match ident[4] {
        1 => elf32_end(reader, endian)?,
        2 => elf64_end(reader, endian)?,
        _ => return None,
    };

    (end <= reader.size).then_some(end)
}

fn elf64_end<R: Read + Seek>(reader: &mut Bounded<R>, endian: Endian) -> Option<u64> {
    let mut header = [0u8; 64];

    reader.read_exact_at(0, &mut header)?;

    let phoff = endian.u64(&header[32..40]);
    let shoff = endian.u64(&header[40..48]);
    let phentsize = u64::from(endian.u16(&header[54..56]));
    let phnum = u64::from(endian.u16(&header[56..58]));
    let shentsize = u64::from(endian.u16(&header[58..60]));
    let shnum = u64::from(endian.u16(&header[60..62]));

    let mut end = 64u64;

    if phoff > 0 && phnum > 0 {
        end = end.max(phoff.checked_add(phnum.checked_mul(phentsize)?)?);
    }

    if shoff > 0 && shnum > 0 {
        if shentsize < 64 || shnum > MOST_SECTIONS {
            return None;
        }

        end = end.max(shoff.checked_add(shnum.checked_mul(shentsize)?)?);

        let mut section = [0u8; 64];

        for index in 0..shnum {
            let at = shoff.checked_add(index.checked_mul(shentsize)?)?;

            reader.read_exact_at(at, &mut section)?;

            let kind = endian.u32(&section[4..8]);

            if kind != SHT_NOBITS {
                let offset = endian.u64(&section[24..32]);
                let size = endian.u64(&section[32..40]);

                end = end.max(offset.checked_add(size)?);
            }
        }
    }

    Some(end)
}

fn elf32_end<R: Read + Seek>(reader: &mut Bounded<R>, endian: Endian) -> Option<u64> {
    let mut header = [0u8; 52];

    reader.read_exact_at(0, &mut header)?;

    let phoff = u64::from(endian.u32(&header[28..32]));
    let shoff = u64::from(endian.u32(&header[32..36]));
    let phentsize = u64::from(endian.u16(&header[42..44]));
    let phnum = u64::from(endian.u16(&header[44..46]));
    let shentsize = u64::from(endian.u16(&header[46..48]));
    let shnum = u64::from(endian.u16(&header[48..50]));

    let mut end = 52u64;

    if phoff > 0 && phnum > 0 {
        end = end.max(phoff.checked_add(phnum.checked_mul(phentsize)?)?);
    }

    if shoff > 0 && shnum > 0 {
        if shentsize < 40 || shnum > MOST_SECTIONS {
            return None;
        }

        end = end.max(shoff.checked_add(shnum.checked_mul(shentsize)?)?);

        let mut section = [0u8; 40];

        for index in 0..shnum {
            let at = shoff.checked_add(index.checked_mul(shentsize)?)?;

            reader.read_exact_at(at, &mut section)?;

            let kind = endian.u32(&section[4..8]);

            if kind != SHT_NOBITS {
                let offset = u64::from(endian.u32(&section[16..20]));
                let size = u64::from(endian.u32(&section[20..24]));

                end = end.max(offset.checked_add(size)?);
            }
        }
    }

    Some(end)
}

fn read_superblock<R: Read + Seek>(reader: &mut Bounded<R>, base: u64) -> Option<Superblock> {
    let mut raw = [0u8; 96];

    reader.read_exact_at(base, &mut raw)?;

    if &raw[0..4] != b"hsqs" {
        return None;
    }

    let block_size = u32_le(&raw[12..16]);
    let fragments = u32_le(&raw[16..20]);
    let compression = Compression::of(u16_le(&raw[20..22]));
    let block_log = u16_le(&raw[22..24]);
    let major = u16_le(&raw[28..30]);
    let minor = u16_le(&raw[30..32]);
    let root_inode = u64_le(&raw[32..40]);
    let bytes_used = u64_le(&raw[40..48]);
    let inode_table_start = u64_le(&raw[64..72]);
    let directory_table_start = u64_le(&raw[72..80]);
    let fragment_table_start = u64_le(&raw[80..88]);

    if major != 4
        || minor != 0
        || !(12..=20).contains(&block_log)
        || 1u32.checked_shl(u32::from(block_log)) != Some(block_size)
        || bytes_used < SUPERBLOCK_SIZE
        || base.checked_add(bytes_used)? > reader.size
        || inode_table_start < SUPERBLOCK_SIZE
        || inode_table_start >= bytes_used
        || directory_table_start < SUPERBLOCK_SIZE
        || directory_table_start > bytes_used
    {
        return None;
    }

    Some(Superblock {
        block_size,
        fragments,
        compression,
        root_inode,
        bytes_used,
        inode_table_start,
        directory_table_start,
        fragment_table_start,
    })
}

impl<R: Read + Seek> Image<R> {
    fn read_metadata_block(&mut self, offset: u64) -> Option<(Vec<u8>, u64)> {
        if offset.checked_add(2)? > self.superblock.bytes_used {
            return None;
        }

        let mut head = [0u8; 2];

        self.reader
            .read_exact_at(self.base.checked_add(offset)?, &mut head)?;

        let header = u16_le(&head);
        let is_uncompressed = header & UNCOMPRESSED_METADATA != 0;
        let disk_size = usize::from(header & !UNCOMPRESSED_METADATA);

        if disk_size > METADATA_BLOCK_SIZE {
            return None;
        }

        let data_offset = offset.checked_add(2)?;
        let next_offset = data_offset.checked_add(disk_size as u64)?;

        if next_offset > self.superblock.bytes_used {
            return None;
        }

        let raw = self
            .reader
            .read_vec_at(self.base.checked_add(data_offset)?, disk_size)?;
        let decoded = if is_uncompressed {
            raw
        } else {
            self.superblock
                .compression
                .decompress(&raw, METADATA_BLOCK_SIZE)?
        };

        Some((decoded, next_offset))
    }

    fn open_metadata(
        &mut self,
        table_start: u64,
        block_offset: u64,
        inner: usize,
    ) -> Option<MetadataStream> {
        let (block, next_offset) =
            self.read_metadata_block(table_start.checked_add(block_offset)?)?;

        if inner > block.len() {
            return None;
        }

        Some(MetadataStream {
            next_offset,
            block,
            at: inner,
        })
    }

    fn read_inode(&mut self, inode_ref: u64) -> Option<Inode> {
        let block_offset = inode_ref >> 16;
        let inner = usize::try_from(inode_ref & 0xffff).ok()?;

        if inner >= METADATA_BLOCK_SIZE {
            return None;
        }

        let mut stream =
            self.open_metadata(self.superblock.inode_table_start, block_offset, inner)?;
        let mut common = [0u8; 16];

        stream.read_exact(self, &mut common)?;

        match u16_le(&common[0..2]) {
            BASIC_DIRECTORY => {
                let mut rest = [0u8; 16];

                stream.read_exact(self, &mut rest)?;

                let block_start = u32_le(&rest[0..4]);
                let file_size = usize::from(u16_le(&rest[8..10]));
                let block_offset = u16_le(&rest[10..12]);

                Some(Inode::Directory {
                    block_start,
                    block_offset,
                    size: file_size.checked_sub(3)?,
                })
            }

            EXTENDED_DIRECTORY => {
                let mut rest = [0u8; 24];

                stream.read_exact(self, &mut rest)?;

                let file_size = usize::try_from(u32_le(&rest[4..8])).ok()?;
                let block_start = u32_le(&rest[8..12]);
                let block_offset = u16_le(&rest[18..20]);

                Some(Inode::Directory {
                    block_start,
                    block_offset,
                    size: file_size.checked_sub(3)?,
                })
            }

            BASIC_FILE => {
                let mut rest = [0u8; 16];

                stream.read_exact(self, &mut rest)?;

                let blocks_start = u64::from(u32_le(&rest[0..4]));
                let fragment_index = u32_le(&rest[4..8]);
                let fragment_offset = u32_le(&rest[8..12]);
                let file_size = u64::from(u32_le(&rest[12..16]));

                let block_sizes = self.read_block_sizes(&mut stream, file_size, fragment_index)?;

                Some(Inode::File {
                    blocks_start,
                    file_size,
                    fragment_index,
                    fragment_offset,
                    block_sizes,
                })
            }

            EXTENDED_FILE => {
                let mut rest = [0u8; 40];

                stream.read_exact(self, &mut rest)?;

                let blocks_start = u64_le(&rest[0..8]);
                let file_size = u64_le(&rest[8..16]);
                let fragment_index = u32_le(&rest[28..32]);
                let fragment_offset = u32_le(&rest[32..36]);

                let block_sizes = self.read_block_sizes(&mut stream, file_size, fragment_index)?;

                Some(Inode::File {
                    blocks_start,
                    file_size,
                    fragment_index,
                    fragment_offset,
                    block_sizes,
                })
            }

            BASIC_SYMLINK | EXTENDED_SYMLINK => {
                let mut rest = [0u8; 8];

                stream.read_exact(self, &mut rest)?;

                let target_size = usize::try_from(u32_le(&rest[4..8])).ok()?;

                if target_size == 0 || target_size > MOST_LINK_TARGET {
                    return None;
                }

                let mut raw = vec![0u8; target_size];

                stream.read_exact(self, &mut raw)?;

                let target = String::from_utf8(raw).ok()?;

                Some(Inode::Symlink { target })
            }

            _ => None,
        }
    }

    fn read_block_sizes(
        &mut self,
        stream: &mut MetadataStream,
        file_size: u64,
        fragment_index: u32,
    ) -> Option<Vec<u32>> {
        let block_size = u64::from(self.superblock.block_size);
        let capped = file_size.min(MOST_OF_AN_ENTRY as u64);

        let count = if fragment_index == NO_FRAGMENT || file_size > MOST_OF_AN_ENTRY as u64 {
            capped.div_ceil(block_size)
        } else {
            capped / block_size
        };
        let count = usize::try_from(count).ok()?;
        let mut sizes = Vec::with_capacity(count);
        let mut raw = [0u8; 4];

        for _ in 0..count {
            stream.read_exact(self, &mut raw)?;
            sizes.push(u32_le(&raw));
        }

        Some(sizes)
    }

    fn find_in_directory(
        &mut self,
        dir_ref: u64,
        mut wanted: impl FnMut(&[u8]) -> bool,
    ) -> Option<u64> {
        let Inode::Directory {
            block_start,
            block_offset,
            size,
        } = self.read_inode(dir_ref)?
        else {
            return None;
        };

        if size == 0 {
            return None;
        }

        let mut stream = self.open_metadata(
            self.superblock.directory_table_start,
            u64::from(block_start),
            usize::from(block_offset),
        )?;
        let mut remaining = size;
        let mut seen = 0usize;
        let mut name = [0u8; 256];

        while remaining > 0 {
            if remaining < 12 {
                return None;
            }

            let mut header = [0u8; 12];

            stream.read_exact(self, &mut header)?;
            remaining -= 12;

            let entries = usize::try_from(u32_le(&header[0..4]))
                .ok()?
                .checked_add(1)?;
            let start_block = u32_le(&header[4..8]);

            if entries > 256 {
                return None;
            }

            for _ in 0..entries {
                seen = seen.checked_add(1)?;

                if seen > MOST_NAMES_IN_A_FOLDER || remaining < 8 {
                    return None;
                }

                let mut entry = [0u8; 8];

                stream.read_exact(self, &mut entry)?;
                remaining -= 8;

                let offset = u16_le(&entry[0..2]);
                let name_len = usize::from(u16_le(&entry[6..8])).checked_add(1)?;

                if name_len > name.len() || remaining < name_len {
                    return None;
                }

                stream.read_exact(self, &mut name[..name_len])?;
                remaining -= name_len;

                if wanted(&name[..name_len]) {
                    return Some((u64::from(start_block) << 16) | u64::from(offset));
                }
            }
        }

        None
    }

    fn desktop_entry(&mut self) -> Option<Vec<u8>> {
        let root = self.superblock.root_inode;
        let entry_ref = self.find_in_directory(root, is_a_desktop_name)?;

        self.read_target(entry_ref, &[], 0, &mut vec![root])
    }

    fn read_target(
        &mut self,
        inode_ref: u64,
        folder: &[String],
        steps: usize,
        visited: &mut Vec<u64>,
    ) -> Option<Vec<u8>> {
        if visited.contains(&inode_ref) {
            return None;
        }

        visited.push(inode_ref);

        match self.read_inode(inode_ref)? {
            Inode::File {
                blocks_start,
                file_size,
                fragment_index,
                fragment_offset,
                block_sizes,
            } => self.read_file(
                blocks_start,
                file_size,
                fragment_index,
                fragment_offset,
                &block_sizes,
            ),

            Inode::Symlink { target } => {
                if steps >= MOST_LINK_STEPS {
                    return None;
                }

                let parts = joined_within_image(folder, &target)?;

                self.follow_path(&parts, steps + 1, visited)
            }

            Inode::Directory { .. } => None,
        }
    }

    fn follow_path(
        &mut self,
        parts: &[String],
        steps: usize,
        visited: &mut Vec<u64>,
    ) -> Option<Vec<u8>> {
        let mut current = self.superblock.root_inode;
        let mut walked: Vec<String> = Vec::new();

        for (index, part) in parts.iter().enumerate() {
            let next = self.find_in_directory(current, |name| name == part.as_bytes())?;
            let is_last = index + 1 == parts.len();

            if is_last {
                return self.read_target(next, &walked, steps, visited);
            }

            match self.read_inode(next)? {
                Inode::Directory { .. } => {
                    walked.push(part.clone());
                    current = next;
                }

                Inode::Symlink { target } => {
                    if steps >= MOST_LINK_STEPS || visited.contains(&next) {
                        return None;
                    }

                    visited.push(next);

                    let mut resolved = joined_within_image(&walked, &target)?;

                    resolved.extend(parts[index + 1..].iter().cloned());

                    if resolved.len() > MOST_PATH_PARTS {
                        return None;
                    }

                    return self.follow_path(&resolved, steps + 1, visited);
                }

                Inode::File { .. } => return None,
            }
        }

        None
    }

    fn read_file(
        &mut self,
        blocks_start: u64,
        file_size: u64,
        fragment_index: u32,
        fragment_offset: u32,
        block_sizes: &[u32],
    ) -> Option<Vec<u8>> {
        let wanted = usize::try_from(file_size.min(MOST_OF_AN_ENTRY as u64)).ok()?;
        let block_size = usize::try_from(self.superblock.block_size).ok()?;
        let mut out = Vec::with_capacity(wanted);
        let mut offset = blocks_start;

        for &raw_size in block_sizes {
            if out.len() >= wanted {
                break;
            }

            let is_uncompressed = raw_size & UNCOMPRESSED_BLOCK != 0;
            let disk_size = usize::try_from(raw_size & BLOCK_SIZE_MASK).ok()?;
            let left = wanted - out.len();

            if disk_size == 0 {
                let zeros = left.min(block_size);

                out.resize(out.len().checked_add(zeros)?, 0);
                continue;
            }

            if disk_size > block_size
                || offset.checked_add(disk_size as u64)? > self.superblock.bytes_used
            {
                return None;
            }

            let raw = self
                .reader
                .read_vec_at(self.base.checked_add(offset)?, disk_size)?;
            let decoded = if is_uncompressed {
                raw
            } else {
                self.superblock.compression.decompress(&raw, block_size)?
            };
            let take = left.min(decoded.len());

            out.extend_from_slice(&decoded[..take]);
            offset = offset.checked_add(disk_size as u64)?;
        }

        if out.len() < wanted && fragment_index != NO_FRAGMENT {
            let fragment = self.read_fragment(fragment_index)?;
            let start = usize::try_from(fragment_offset).ok()?;
            let tail = wanted - out.len();

            let end = start.checked_add(tail)?;

            out.extend_from_slice(fragment.get(start..end)?);
        }

        (out.len() == wanted).then_some(out)
    }

    fn read_fragment(&mut self, index: u32) -> Option<Vec<u8>> {
        if index >= self.superblock.fragments || self.superblock.fragment_table_start == u64::MAX {
            return None;
        }

        let meta_index = u64::from(index / 512);
        let entry_in_block = usize::try_from(index % 512).ok()?;
        let pointer_at = self
            .superblock
            .fragment_table_start
            .checked_add(meta_index.checked_mul(8)?)?;

        if pointer_at.checked_add(8)? > self.superblock.bytes_used {
            return None;
        }

        let mut pointer = [0u8; 8];

        self.reader
            .read_exact_at(self.base.checked_add(pointer_at)?, &mut pointer)?;

        let (meta_block, _) = self.read_metadata_block(u64_le(&pointer))?;
        let entry_start = entry_in_block.checked_mul(16)?;

        let entry = meta_block.get(entry_start..entry_start.checked_add(16)?)?;
        let data_start = u64_le(&entry[0..8]);
        let raw_size = u32_le(&entry[8..12]);
        let is_uncompressed = raw_size & UNCOMPRESSED_BLOCK != 0;
        let disk_size = usize::try_from(raw_size & BLOCK_SIZE_MASK).ok()?;
        let block_size = usize::try_from(self.superblock.block_size).ok()?;

        if disk_size == 0
            || disk_size > block_size
            || data_start.checked_add(disk_size as u64)? > self.superblock.bytes_used
        {
            return None;
        }

        let raw = self
            .reader
            .read_vec_at(self.base.checked_add(data_start)?, disk_size)?;

        if is_uncompressed {
            Some(raw)
        } else {
            self.superblock.compression.decompress(&raw, block_size)
        }
    }
}

impl MetadataStream {
    fn read_exact<R: Read + Seek>(&mut self, image: &mut Image<R>, dst: &mut [u8]) -> Option<()> {
        let mut copied = 0;

        while copied < dst.len() {
            if self.at >= self.block.len() {
                let (block, next_offset) = image.read_metadata_block(self.next_offset)?;

                if block.is_empty() {
                    return None;
                }

                self.block = block;
                self.next_offset = next_offset;
                self.at = 0;
            }

            let available = self.block.len() - self.at;
            let take = (dst.len() - copied).min(available);

            dst[copied..copied + take].copy_from_slice(&self.block[self.at..self.at + take]);
            self.at += take;
            copied += take;
        }

        Some(())
    }
}

fn is_a_desktop_name(name: &[u8]) -> bool {
    name.len() > ".desktop".len() && name.ends_with(b".desktop")
}

fn joined_within_image(folder: &[String], target: &str) -> Option<Vec<String>> {
    if target.is_empty() || target.bytes().any(|byte| byte == 0) {
        return None;
    }

    let mut parts = if target.starts_with('/') {
        Vec::new()
    } else {
        folder.to_vec()
    };

    for part in target.split('/') {
        match part {
            "" | "." => {}

            ".." => {
                parts.pop()?;
            }

            name => {
                parts.push(name.to_owned());

                if parts.len() > MOST_PATH_PARTS {
                    return None;
                }
            }
        }
    }

    (!parts.is_empty()).then_some(parts)
}

fn u16_le(bytes: &[u8]) -> u16 {
    u16::from_le_bytes(bytes.try_into().unwrap_or([0; 2]))
}

fn u32_le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes.try_into().unwrap_or([0; 4]))
}

fn u64_le(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes.try_into().unwrap_or([0; 8]))
}

#[cfg(test)]
pub mod tests {
    use std::{
        io::Write,
        time::{Duration, Instant},
    };

    use flate2::{Compression as ZlibLevel, write::ZlibEncoder};
    use lzma_rust2::{XzOptions, XzWriter};
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};

    use super::{
        BASIC_DIRECTORY, BASIC_FILE, BASIC_SYMLINK, EXTENDED_FILE, NO_FRAGMENT, Said,
        UNCOMPRESSED_BLOCK, UNCOMPRESSED_METADATA, said_in_bytes,
    };

    #[derive(Clone, Copy)]
    pub enum Kind {
        Uncompressed,
        Gzip,
        Zstd,
        Xz,
        Lz4,
        Lzo,
        Lzma,
    }

    #[derive(Clone, Copy)]
    pub enum Bits {
        Elf64,
        Elf32,
    }

    #[derive(Clone)]
    enum Entry {
        File {
            name: String,
            data: Vec<u8>,
            in_fragment: bool,
            extended: bool,
        },
        Symlink {
            name: String,
            target: String,
        },
        Directory {
            name: String,
            children: Vec<Entry>,
        },
    }

    pub struct Builder {
        bits: Bits,
        kind: Kind,
        block_size: u32,
        root: Vec<Entry>,
    }

    impl Builder {
        pub fn new(kind: Kind) -> Self {
            Self {
                bits: Bits::Elf64,
                kind,
                block_size: 4096,
                root: Vec::new(),
            }
        }

        pub fn bits(mut self, bits: Bits) -> Self {
            self.bits = bits;
            self
        }

        pub fn file_in_fragment(mut self, name: &str, data: impl AsRef<[u8]>) -> Self {
            self.root.push(Entry::File {
                name: name.to_owned(),
                data: data.as_ref().to_vec(),
                in_fragment: true,
                extended: false,
            });
            self
        }

        pub fn file_in_blocks(mut self, name: &str, data: impl AsRef<[u8]>) -> Self {
            self.root.push(Entry::File {
                name: name.to_owned(),
                data: data.as_ref().to_vec(),
                in_fragment: false,
                extended: false,
            });
            self
        }

        pub fn extended_file_in_blocks(mut self, name: &str, data: impl AsRef<[u8]>) -> Self {
            self.root.push(Entry::File {
                name: name.to_owned(),
                data: data.as_ref().to_vec(),
                in_fragment: false,
                extended: true,
            });
            self
        }

        pub fn symlink(mut self, name: &str, target: &str) -> Self {
            self.root.push(Entry::Symlink {
                name: name.to_owned(),
                target: target.to_owned(),
            });
            self
        }

        fn folder(mut self, name: &str, children: Vec<Entry>) -> Self {
            self.root.push(Entry::Directory {
                name: name.to_owned(),
                children,
            });
            self
        }

        pub fn build(self) -> Vec<u8> {
            let mut image = match self.bits {
                Bits::Elf64 => minimal_elf64(b"AI\x02"),
                Bits::Elf32 => minimal_elf32(b"AI\x02"),
            };

            image.extend_from_slice(&build_squashfs(self.kind, self.block_size, &self.root));
            image
        }
    }

    pub fn minimal_elf64(magic: &[u8; 3]) -> Vec<u8> {
        let shoff: u64 = 64 + 16;
        let mut elf = vec![0u8; 64 + 16 + 2 * 64];

        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2;
        elf[5] = 1;
        elf[6] = 1;
        elf[8..11].copy_from_slice(magic);
        elf[40..48].copy_from_slice(&shoff.to_le_bytes());
        elf[52..54].copy_from_slice(&64u16.to_le_bytes());
        elf[58..60].copy_from_slice(&64u16.to_le_bytes());
        elf[60..62].copy_from_slice(&2u16.to_le_bytes());

        let section1 = (shoff as usize) + 64;

        elf[section1 + 4..section1 + 8].copy_from_slice(&1u32.to_le_bytes());
        elf[section1 + 24..section1 + 32].copy_from_slice(&64u64.to_le_bytes());
        elf[section1 + 32..section1 + 40].copy_from_slice(&16u64.to_le_bytes());
        elf
    }

    pub fn minimal_elf32(magic: &[u8; 3]) -> Vec<u8> {
        let shoff: u32 = 52 + 12;
        let mut elf = vec![0u8; 52 + 12 + 2 * 40];

        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 1;
        elf[5] = 1;
        elf[6] = 1;
        elf[8..11].copy_from_slice(magic);
        elf[32..36].copy_from_slice(&shoff.to_le_bytes());
        elf[40..42].copy_from_slice(&52u16.to_le_bytes());
        elf[46..48].copy_from_slice(&40u16.to_le_bytes());
        elf[48..50].copy_from_slice(&2u16.to_le_bytes());

        let section1 = (shoff as usize) + 40;

        elf[section1 + 4..section1 + 8].copy_from_slice(&1u32.to_le_bytes());
        elf[section1 + 16..section1 + 20].copy_from_slice(&52u32.to_le_bytes());
        elf[section1 + 20..section1 + 24].copy_from_slice(&12u32.to_le_bytes());
        elf
    }

    fn compress(kind: Kind, data: &[u8]) -> (Vec<u8>, bool) {
        match kind {
            Kind::Uncompressed => (data.to_vec(), true),

            Kind::Gzip => {
                let mut encoder = ZlibEncoder::new(Vec::new(), ZlibLevel::default());

                encoder.write_all(data).unwrap();
                (encoder.finish().unwrap(), false)
            }

            Kind::Zstd => (compress_to_vec(data, CompressionLevel::Fastest), false),

            Kind::Xz => {
                let mut encoder = XzWriter::new(Vec::new(), XzOptions::with_preset(1)).unwrap();

                encoder.write_all(data).unwrap();
                (encoder.finish().unwrap(), false)
            }

            Kind::Lz4 => (lz4_flex::block::compress(data), false),

            Kind::Lzo | Kind::Lzma => (data.to_vec(), false),
        }
    }

    fn compression_id(kind: Kind) -> u16 {
        match kind {
            Kind::Uncompressed | Kind::Gzip => 1,
            Kind::Lzma => 2,
            Kind::Lzo => 3,
            Kind::Xz => 4,
            Kind::Lz4 => 5,
            Kind::Zstd => 6,
        }
    }

    fn metadata_block(kind: Kind, data: &[u8]) -> Vec<u8> {
        let (payload, is_uncompressed) = compress(kind, data);
        let mut header = u16::try_from(payload.len()).unwrap();

        if is_uncompressed {
            header |= UNCOMPRESSED_METADATA;
        }

        let mut out = Vec::with_capacity(2 + payload.len());

        out.extend_from_slice(&header.to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    struct Built {
        kind: Kind,
        block_size: u32,
        data: Vec<u8>,
        inodes: Vec<u8>,
        dirs: Vec<u8>,
        fragment_buf: Vec<u8>,
        next_inode: u32,
    }

    impl Built {
        fn write_entry(&mut self, entry: &Entry) -> (u16, u16, u32) {
            match entry {
                Entry::File {
                    data,
                    in_fragment,
                    extended,
                    ..
                } => {
                    let inode_num = self.next_inode;

                    self.next_inode += 1;

                    let blocks_start = 96 + self.data.len() as u64;
                    let mut block_sizes = Vec::new();

                    let (fragment_index, fragment_offset) = if *in_fragment {
                        let offset = u32::try_from(self.fragment_buf.len()).unwrap();

                        self.fragment_buf.extend_from_slice(data);
                        (0u32, offset)
                    } else {
                        for chunk in data.chunks(self.block_size as usize) {
                            let (encoded, is_uncompressed) = compress(self.kind, chunk);
                            let mut size = u32::try_from(encoded.len()).unwrap();

                            if is_uncompressed {
                                size |= UNCOMPRESSED_BLOCK;
                            }

                            self.data.extend_from_slice(&encoded);
                            block_sizes.push(size);
                        }

                        (NO_FRAGMENT, 0)
                    };

                    let offset = u16::try_from(self.inodes.len()).unwrap();
                    let kind = if *extended { EXTENDED_FILE } else { BASIC_FILE };

                    push_common_inode(&mut self.inodes, kind, 0o644, inode_num);

                    if *extended {
                        self.inodes.extend_from_slice(&blocks_start.to_le_bytes());
                        self.inodes
                            .extend_from_slice(&(data.len() as u64).to_le_bytes());
                        self.inodes.extend_from_slice(&0u64.to_le_bytes());
                        self.inodes.extend_from_slice(&1u32.to_le_bytes());
                        self.inodes.extend_from_slice(&fragment_index.to_le_bytes());
                        self.inodes
                            .extend_from_slice(&fragment_offset.to_le_bytes());
                        self.inodes.extend_from_slice(&u32::MAX.to_le_bytes());
                    } else {
                        self.inodes
                            .extend_from_slice(&u32::try_from(blocks_start).unwrap().to_le_bytes());
                        self.inodes.extend_from_slice(&fragment_index.to_le_bytes());
                        self.inodes
                            .extend_from_slice(&fragment_offset.to_le_bytes());
                        self.inodes
                            .extend_from_slice(&u32::try_from(data.len()).unwrap().to_le_bytes());
                    }

                    for size in block_sizes {
                        self.inodes.extend_from_slice(&size.to_le_bytes());
                    }

                    (offset, BASIC_FILE, inode_num)
                }

                Entry::Symlink { target, .. } => {
                    let inode_num = self.next_inode;

                    self.next_inode += 1;

                    let offset = u16::try_from(self.inodes.len()).unwrap();

                    push_common_inode(&mut self.inodes, BASIC_SYMLINK, 0o777, inode_num);
                    self.inodes.extend_from_slice(&1u32.to_le_bytes());
                    self.inodes
                        .extend_from_slice(&u32::try_from(target.len()).unwrap().to_le_bytes());
                    self.inodes.extend_from_slice(target.as_bytes());
                    (offset, BASIC_SYMLINK, inode_num)
                }

                Entry::Directory { children, .. } => self.write_directory(children),
            }
        }

        fn write_directory(&mut self, children: &[Entry]) -> (u16, u16, u32) {
            let mut entries = Vec::new();

            for child in children {
                let name = match child {
                    Entry::File { name, .. }
                    | Entry::Symlink { name, .. }
                    | Entry::Directory { name, .. } => name.as_str(),
                };
                let (offset, kind, num) = self.write_entry(child);

                entries.push((name.as_bytes().to_vec(), offset, kind, num));
            }

            let dir_offset = u16::try_from(self.dirs.len()).unwrap();
            let dir_start = self.dirs.len();

            if !entries.is_empty() {
                let base_num = entries[0].3;

                self.dirs
                    .extend_from_slice(&u32::try_from(entries.len() - 1).unwrap().to_le_bytes());
                self.dirs.extend_from_slice(&0u32.to_le_bytes());
                self.dirs.extend_from_slice(&base_num.to_le_bytes());

                for (name, offset, kind, num) in entries {
                    let delta = i16::try_from(i64::from(num) - i64::from(base_num)).unwrap();

                    self.dirs.extend_from_slice(&offset.to_le_bytes());
                    self.dirs.extend_from_slice(&delta.to_le_bytes());
                    self.dirs.extend_from_slice(&kind.to_le_bytes());
                    self.dirs
                        .extend_from_slice(&u16::try_from(name.len() - 1).unwrap().to_le_bytes());
                    self.dirs.extend_from_slice(&name);
                }
            }

            let dir_size = u16::try_from(self.dirs.len() - dir_start + 3).unwrap();
            let inode_num = self.next_inode;

            self.next_inode += 1;

            let offset = u16::try_from(self.inodes.len()).unwrap();

            push_common_inode(&mut self.inodes, BASIC_DIRECTORY, 0o755, inode_num);
            self.inodes.extend_from_slice(&0u32.to_le_bytes());
            self.inodes.extend_from_slice(&2u32.to_le_bytes());
            self.inodes.extend_from_slice(&dir_size.to_le_bytes());
            self.inodes.extend_from_slice(&dir_offset.to_le_bytes());
            self.inodes.extend_from_slice(&inode_num.to_le_bytes());
            (offset, BASIC_DIRECTORY, inode_num)
        }
    }

    fn push_common_inode(out: &mut Vec<u8>, kind: u16, mode: u16, number: u32) {
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&mode.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&number.to_le_bytes());
    }

    fn build_squashfs(kind: Kind, block_size: u32, root: &[Entry]) -> Vec<u8> {
        let mut built = Built {
            kind,
            block_size,
            data: Vec::new(),
            inodes: Vec::new(),
            dirs: Vec::new(),
            fragment_buf: b"lead".to_vec(),
            next_inode: 1,
        };

        let (root_offset, _, _) = built.write_directory(root);
        let has_fragments = built.fragment_buf.len() > 4;

        let mut fragment_data_offset = 0u64;
        let mut fragment_data_size = 0u32;

        if has_fragments {
            fragment_data_offset = 96 + built.data.len() as u64;

            let (encoded, is_uncompressed) = compress(kind, &built.fragment_buf);

            fragment_data_size = u32::try_from(encoded.len()).unwrap();

            if is_uncompressed {
                fragment_data_size |= UNCOMPRESSED_BLOCK;
            }

            built.data.extend_from_slice(&encoded);
        }

        let inode_table = metadata_block(kind, &built.inodes);
        let dir_table = metadata_block(kind, &built.dirs);

        let mut out = vec![0u8; 96];

        out.extend_from_slice(&built.data);

        let inode_table_start = out.len() as u64;

        out.extend_from_slice(&inode_table);

        let directory_table_start = out.len() as u64;

        out.extend_from_slice(&dir_table);

        let (fragments, fragment_table_start) = if has_fragments {
            let mut frag_entry = Vec::with_capacity(16);

            frag_entry.extend_from_slice(&fragment_data_offset.to_le_bytes());
            frag_entry.extend_from_slice(&fragment_data_size.to_le_bytes());
            frag_entry.extend_from_slice(&0u32.to_le_bytes());

            let frag_meta_offset = out.len() as u64;
            let frag_meta = metadata_block(kind, &frag_entry);

            out.extend_from_slice(&frag_meta);

            let table_start = out.len() as u64;

            out.extend_from_slice(&frag_meta_offset.to_le_bytes());
            (1u32, table_start)
        } else {
            (0u32, u64::MAX)
        };

        let bytes_used = out.len() as u64;
        let block_log = u16::try_from(block_size.trailing_zeros()).unwrap();

        out[0..4].copy_from_slice(b"hsqs");
        out[4..8].copy_from_slice(&(built.next_inode - 1).to_le_bytes());
        out[12..16].copy_from_slice(&block_size.to_le_bytes());
        out[16..20].copy_from_slice(&fragments.to_le_bytes());
        out[20..22].copy_from_slice(&compression_id(kind).to_le_bytes());
        out[22..24].copy_from_slice(&block_log.to_le_bytes());
        out[28..30].copy_from_slice(&4u16.to_le_bytes());
        out[30..32].copy_from_slice(&0u16.to_le_bytes());
        out[32..40].copy_from_slice(&u64::from(root_offset).to_le_bytes());
        out[40..48].copy_from_slice(&bytes_used.to_le_bytes());
        out[48..56].copy_from_slice(&u64::MAX.to_le_bytes());
        out[56..64].copy_from_slice(&u64::MAX.to_le_bytes());
        out[64..72].copy_from_slice(&inode_table_start.to_le_bytes());
        out[72..80].copy_from_slice(&directory_table_start.to_le_bytes());
        out[80..88].copy_from_slice(&fragment_table_start.to_le_bytes());
        out[88..96].copy_from_slice(&u64::MAX.to_le_bytes());
        out
    }

    fn sample_desktop(name: &str, version: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nVersion=1.5\nName={name}\n\
             Exec=draw\nX-AppImage-Version={version}\n"
        )
    }

    #[test]
    fn version_and_name_are_read_for_every_supported_compression_and_elf_width() {
        let entry = sample_desktop("Draw", "4.2.1");
        let wanted = Some(Said {
            name: Some("Draw".to_owned()),
            version: Some("4.2.1".to_owned()),
        });

        for (label, kind, bits) in [
            ("uncompressed-64", Kind::Uncompressed, Bits::Elf64),
            ("gzip-64", Kind::Gzip, Bits::Elf64),
            ("zstd-64", Kind::Zstd, Bits::Elf64),
            ("xz-64", Kind::Xz, Bits::Elf64),
            ("lz4-64", Kind::Lz4, Bits::Elf64),
            ("gzip-32", Kind::Gzip, Bits::Elf32),
        ] {
            let image = Builder::new(kind)
                .bits(bits)
                .file_in_fragment("draw.desktop", &entry)
                .build();

            assert!(image.len() < 10_000, "{label} is {} bytes", image.len());
            assert_eq!(said_in_bytes(&image), wanted, "{label}");
        }

        for (label, kind) in [("lzo", Kind::Lzo), ("lzma", Kind::Lzma)] {
            let image = Builder::new(kind)
                .file_in_fragment("draw.desktop", &entry)
                .build();

            assert_eq!(said_in_bytes(&image), None, "{label}");
        }
    }

    #[test]
    fn a_desktop_entry_is_read_from_blocks_and_from_a_fragment() {
        let padding = "# ".to_owned() + &"a".repeat(4200) + "\n";
        let long_entry =
            format!("[Desktop Entry]\n{padding}Name=LongDraw\nX-AppImage-Version=9.0\n");
        let in_blocks = Builder::new(Kind::Gzip)
            .file_in_blocks("draw.desktop", &long_entry)
            .build();
        let extended = Builder::new(Kind::Zstd)
            .extended_file_in_blocks("draw.desktop", &long_entry)
            .build();
        let in_fragment = Builder::new(Kind::Lz4)
            .file_in_fragment("draw.desktop", sample_desktop("FragDraw", "1.3"))
            .build();

        assert_eq!(
            said_in_bytes(&in_blocks),
            Some(Said {
                name: Some("LongDraw".to_owned()),
                version: Some("9.0".to_owned()),
            })
        );
        assert_eq!(
            said_in_bytes(&extended),
            Some(Said {
                name: Some("LongDraw".to_owned()),
                version: Some("9.0".to_owned()),
            })
        );
        assert_eq!(
            said_in_bytes(&in_fragment),
            Some(Said {
                name: Some("FragDraw".to_owned()),
                version: Some("1.3".to_owned()),
            })
        );
    }

    #[test]
    fn a_desktop_entry_reached_by_links_inside_the_image_is_found_and_loops_or_escapes_stop() {
        let target_file = Entry::File {
            name: "draw.desktop".to_owned(),
            data: sample_desktop("LinkedDraw", "2.7").into_bytes(),
            in_fragment: true,
            extended: false,
        };
        let nested = Builder::new(Kind::Gzip)
            .symlink("draw.desktop", "usr/share/applications/draw.desktop")
            .folder(
                "usr",
                vec![Entry::Directory {
                    name: "share".to_owned(),
                    children: vec![Entry::Directory {
                        name: "applications".to_owned(),
                        children: vec![target_file.clone()],
                    }],
                }],
            )
            .build();
        let chained = Builder::new(Kind::Zstd)
            .symlink("draw.desktop", "./step.desktop")
            .symlink("step.desktop", "/real/draw.desktop")
            .folder("real", vec![target_file])
            .build();
        let loop_image = Builder::new(Kind::Gzip)
            .symlink("draw.desktop", "other.desktop")
            .symlink("other.desktop", "draw.desktop")
            .build();
        let escape_image = Builder::new(Kind::Gzip)
            .symlink("draw.desktop", "../../etc/passwd")
            .build();

        let wanted = Some(Said {
            name: Some("LinkedDraw".to_owned()),
            version: Some("2.7".to_owned()),
        });

        assert_eq!(said_in_bytes(&nested), wanted);
        assert_eq!(said_in_bytes(&chained), wanted);
        assert_eq!(said_in_bytes(&loop_image), None);
        assert_eq!(said_in_bytes(&escape_image), None);
    }

    #[test]
    fn missing_desktop_entry_or_missing_appimage_version_is_handled_without_using_format_version() {
        let without_desktop = Builder::new(Kind::Gzip)
            .file_in_fragment("readme.txt", "hello")
            .build();
        let without_version = Builder::new(Kind::Gzip)
            .file_in_fragment(
                "draw.desktop",
                "[Desktop Entry]\nVersion=1.5\nName=Draw\nExec=draw\n",
            )
            .build();

        assert_eq!(said_in_bytes(&without_desktop), None);
        assert_eq!(
            said_in_bytes(&without_version),
            Some(Said {
                name: Some("Draw".to_owned()),
                version: None,
            })
        );
    }

    #[test]
    fn every_cut_and_every_third_scribbled_byte_gives_no_panic_and_finishes_quickly() {
        let fixtures = [
            Builder::new(Kind::Gzip)
                .file_in_fragment("draw.desktop", sample_desktop("Draw", "1.0"))
                .build(),
            Builder::new(Kind::Zstd)
                .file_in_blocks("draw.desktop", sample_desktop("Draw", "2.0"))
                .build(),
            Builder::new(Kind::Xz)
                .file_in_fragment("draw.desktop", sample_desktop("Draw", "3.0"))
                .build(),
            Builder::new(Kind::Lz4)
                .symlink("draw.desktop", "dir/draw.desktop")
                .folder(
                    "dir",
                    vec![Entry::File {
                        name: "draw.desktop".to_owned(),
                        data: sample_desktop("Draw", "4.0").into_bytes(),
                        in_fragment: true,
                        extended: false,
                    }],
                )
                .build(),
        ];

        let started = Instant::now();

        for fixture in &fixtures {
            assert!(said_in_bytes(fixture).is_some());

            for long in 0..fixture.len() {
                let _ = said_in_bytes(&fixture[..long]);
            }

            for at in (0..fixture.len()).step_by(3) {
                let mut scribbled = fixture.clone();

                scribbled[at] = scribbled[at].wrapping_add(119);

                let _ = said_in_bytes(&scribbled);
            }
        }

        assert!(
            started.elapsed() < Duration::from_secs(15),
            "took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_decompression_bomb_larger_than_a_block_is_stopped() {
        let bomb = vec![0u8; 32_768];

        for kind in [Kind::Gzip, Kind::Zstd, Kind::Xz, Kind::Lz4] {
            let (compressed, _) = compress(kind, &bomb);
            let compression = super::Compression::of(compression_id(kind));

            assert_eq!(compression.decompress(&compressed, 8192), None);
        }
    }
}

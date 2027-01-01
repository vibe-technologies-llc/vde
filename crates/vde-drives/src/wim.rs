use std::{
    fs::File,
    io::{self, Read},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::error::{Error, Result};

const MAGIC: &[u8; 8] = b"MSWIM\0\0\0";
const HEADER: usize = 208;
const ENTRY: usize = 50;
const FLAGS_AT: usize = 16;
const PART_AT: usize = 40;
const PARTS_AT: usize = 42;
const TABLE_AT: usize = 48;
const XML_AT: usize = 72;
const BOOT_AT: usize = 96;
const CHECKS_AT: usize = 124;
const PLACE: usize = 24;
const IS_FREE: u8 = 0x01;
const IS_ABOUT_AN_IMAGE: u8 = 0x02;
const IS_IN_PARTS: u8 = 0x08;
const IS_SOLID: u8 = 0x10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placed {
    size: u64,
    flags: u8,
    at: u64,
    unpacked: u64,
}

#[derive(Clone, Debug)]
struct Blob {
    placed: Placed,
    rest: [u8; ENTRY - PLACE],
}

#[derive(Clone, Debug)]
enum Run {
    Written(Arc<[u8]>),
    Taken { at: u64, size: u64 },
}

#[derive(Debug)]
pub struct Wim {
    file: File,
    path: PathBuf,
    header: [u8; HEADER],
    xml: Placed,
    boot: Placed,
    blobs: Vec<Blob>,
}

#[derive(Debug)]
pub struct WimPart {
    runs: Vec<Run>,
    run: usize,
    gone: u64,
    file: File,
}

impl Placed {
    fn of(bytes: &[u8]) -> Self {
        let packed = number(&bytes[..8]);

        Self {
            size: packed & 0x00ff_ffff_ffff_ffff,
            flags: (packed >> 56) as u8,
            at: number(&bytes[8..16]),
            unpacked: number(&bytes[16..24]),
        }
    }

    fn ends_within(self, length: u64) -> bool {
        self.at
            .checked_add(self.size)
            .is_some_and(|end| end <= length)
    }

    fn written(self) -> [u8; PLACE] {
        let mut bytes = [0; PLACE];

        bytes[..8].copy_from_slice(&(self.size | u64::from(self.flags) << 56).to_le_bytes());
        bytes[8..16].copy_from_slice(&self.at.to_le_bytes());
        bytes[16..].copy_from_slice(&self.unpacked.to_le_bytes());
        bytes
    }
}

impl Wim {
    pub fn open(path: &Path) -> Result<Self> {
        const LARGEST_TABLE: u64 = 64 << 20;

        let unread = |source| Error::Read {
            path: path.to_path_buf(),
            source,
        };
        let cannot_be_split = || Error::CannotBeSplit {
            path: path.to_path_buf(),
        };

        let file = File::open(path).map_err(unread)?;
        let length = file.metadata().map_err(unread)?.len();
        let mut header = [0; HEADER];

        file.read_exact_at(&mut header, 0).map_err(unread)?;

        let table = Placed::of(&header[TABLE_AT..]);
        let xml = Placed::of(&header[XML_AT..]);
        let is_whole = u16::from_le_bytes([header[PARTS_AT], header[PARTS_AT + 1]]) == 1;
        let is_read_plainly =
            table.size == table.unpacked && table.size.is_multiple_of(ENTRY as u64);

        if &header[..8] != MAGIC
            || !is_whole
            || !is_read_plainly
            || table.size > length.min(LARGEST_TABLE)
            || !xml.ends_within(length)
        {
            return Err(cannot_be_split());
        }

        let mut listed = vec![0; table.size as usize];

        file.read_exact_at(&mut listed, table.at).map_err(unread)?;

        let mut blobs: Vec<Blob> = listed
            .as_chunks::<ENTRY>()
            .0
            .iter()
            .map(|entry| Blob {
                placed: Placed::of(entry),
                rest: entry[PLACE..].try_into().expect("an entry is that long"),
            })
            .filter(|blob| blob.placed.flags & IS_FREE == 0)
            .collect();

        if blobs
            .iter()
            .any(|blob| blob.placed.flags & IS_SOLID != 0 || !blob.placed.ends_within(length))
        {
            return Err(cannot_be_split());
        }

        blobs.sort_by_key(|blob| (blob.placed.flags & IS_ABOUT_AN_IMAGE == 0, blob.placed.at));

        Ok(Self {
            xml,
            boot: Placed::of(&header[BOOT_AT..]),
            path: path.to_path_buf(),
            file,
            header,
            blobs,
        })
    }

    pub fn split(&self, most: u64) -> Result<Vec<WimPart>> {
        let room = most.saturating_sub(HEADER as u64 + self.xml.size);
        let mut shares: Vec<Vec<&Blob>> = vec![Vec::new()];
        let mut taken = 0;

        for blob in &self.blobs {
            let takes = blob.placed.size + ENTRY as u64;

            if takes > room {
                return Err(Error::CannotBeSplit {
                    path: self.path.clone(),
                });
            }

            if taken + takes > room {
                shares.push(Vec::new());
                taken = 0;
            }

            shares.last_mut().expect("there is one part").push(blob);
            taken += takes;
        }

        let count = u16::try_from(shares.len()).map_err(|_| Error::CannotBeSplit {
            path: self.path.clone(),
        })?;

        shares
            .iter()
            .zip(1..)
            .map(|(share, number)| self.part(share, number, count))
            .collect()
    }

    fn part(&self, blobs: &[&Blob], number: u16, count: u16) -> Result<WimPart> {
        let mut runs = Vec::new();
        let mut table = Vec::with_capacity(blobs.len() * ENTRY);
        let mut at = HEADER as u64;
        let mut boot = Placed::of(&[0; PLACE]);

        for blob in blobs {
            let placed = Placed { at, ..blob.placed };

            if blob.placed.at == self.boot.at && self.boot.size > 0 {
                boot = placed;
            }

            table.extend(placed.written());
            table.extend(number.to_le_bytes());
            table.extend(&blob.rest[2..]);

            runs.push(Run::Taken {
                at: blob.placed.at,
                size: blob.placed.size,
            });
            at += blob.placed.size;
        }

        let listed = Placed {
            size: table.len() as u64,
            flags: IS_ABOUT_AN_IMAGE,
            unpacked: table.len() as u64,
            at,
        };
        let xml = Placed {
            at: at + listed.size,
            ..self.xml
        };
        let mut header = self.header;

        if count > 1 {
            header[FLAGS_AT] |= IS_IN_PARTS;
        }

        header[PART_AT..PARTS_AT].copy_from_slice(&number.to_le_bytes());
        header[PARTS_AT..PARTS_AT + 2].copy_from_slice(&count.to_le_bytes());
        header[TABLE_AT..TABLE_AT + PLACE].copy_from_slice(&listed.written());
        header[XML_AT..XML_AT + PLACE].copy_from_slice(&xml.written());
        header[BOOT_AT..BOOT_AT + PLACE].copy_from_slice(&boot.written());
        header[CHECKS_AT..CHECKS_AT + PLACE].fill(0);

        runs.insert(0, Run::Written(header.as_slice().into()));
        runs.push(Run::Written(table.into()));
        runs.push(Run::Taken {
            at: self.xml.at,
            size: self.xml.size,
        });

        Ok(WimPart {
            file: self.file.try_clone().map_err(|source| Error::Read {
                path: self.path.clone(),
                source,
            })?,
            runs,
            run: 0,
            gone: 0,
        })
    }
}

impl WimPart {
    #[cfg(test)]
    pub fn size(&self) -> u64 {
        self.runs.iter().map(Run::size).sum()
    }

    pub fn begins_again(&mut self) {
        self.run = 0;
        self.gone = 0;
    }
}

impl Run {
    fn size(&self) -> u64 {
        match self {
            Self::Written(bytes) => bytes.len() as u64,
            Self::Taken { size, .. } => *size,
        }
    }
}

impl Read for WimPart {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while let Some(run) = self.runs.get(self.run) {
            let left = run.size() - self.gone;

            if left == 0 {
                self.run += 1;
                self.gone = 0;
                continue;
            }

            let want = usize::try_from(left).unwrap_or(usize::MAX).min(into.len());
            let read = match run {
                Run::Written(bytes) => {
                    let from = self.gone as usize;

                    into[..want].copy_from_slice(&bytes[from..from + want]);
                    want
                }

                Run::Taken { at, .. } => self.file.read_at(&mut into[..want], at + self.gone)?,
            };

            if read == 0 && want > 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }

            self.gone += read as u64;
            return Ok(read);
        }

        Ok(0)
    }
}

fn number(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes[..8].try_into().expect("eight bytes are asked for"))
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, env, fs, io::Read, path::PathBuf, process};

    use super::{ENTRY, HEADER, IS_ABOUT_AN_IMAGE, MAGIC, PARTS_AT, Placed, TABLE_AT, Wim, XML_AT};
    use crate::error::Error;

    const XML: &[u8] = b"<WIM><IMAGE INDEX=\"1\"/></WIM>";

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn wim_of(blobs: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut bytes = vec![0; HEADER];
        let mut table = Vec::new();

        for (number, (flags, blob)) in blobs.iter().enumerate() {
            let placed = Placed {
                size: blob.len() as u64,
                flags: *flags,
                at: bytes.len() as u64,
                unpacked: blob.len() as u64 * 2,
            };

            table.extend(placed.written());
            table.extend(1_u16.to_le_bytes());
            table.extend(1_u32.to_le_bytes());
            table.extend([number as u8; 20]);
            bytes.extend(blob);
        }

        let listed = Placed {
            size: table.len() as u64,
            flags: IS_ABOUT_AN_IMAGE,
            at: bytes.len() as u64,
            unpacked: table.len() as u64,
        };

        bytes.extend(&table);

        let xml = Placed {
            size: XML.len() as u64,
            flags: IS_ABOUT_AN_IMAGE,
            at: bytes.len() as u64,
            unpacked: XML.len() as u64,
        };

        bytes.extend(XML);
        bytes[..8].copy_from_slice(MAGIC);
        bytes[PARTS_AT] = 1;
        bytes[TABLE_AT..TABLE_AT + 24].copy_from_slice(&listed.written());
        bytes[XML_AT..XML_AT + 24].copy_from_slice(&xml.written());
        bytes
    }

    fn kept(name: &str, bytes: &[u8]) -> Scratch {
        let path = env::temp_dir().join(format!("vde-wim-{}-{name}", process::id()));

        fs::write(&path, bytes).unwrap();
        Scratch(path)
    }

    fn blobs_in(part: &[u8], number: u16) -> BTreeMap<u8, Vec<u8>> {
        let table = Placed::of(&part[TABLE_AT..]);
        let listed = &part[table.at as usize..(table.at + table.size) as usize];

        listed
            .as_chunks::<ENTRY>()
            .0
            .iter()
            .map(|entry| {
                let placed = Placed::of(entry);
                let at = placed.at as usize;

                assert_eq!(entry[24..26], number.to_le_bytes());
                (entry[30], part[at..at + placed.size as usize].to_vec())
            })
            .collect()
    }

    #[test]
    fn every_file_is_in_one_of_the_parts_and_what_an_image_is_made_of_in_the_first() {
        let blobs: Vec<(u8, Vec<u8>)> = (0..12_u8)
            .map(|number| {
                let flags = if number == 11 { IS_ABOUT_AN_IMAGE } else { 4 };

                (flags, vec![number; 700 + usize::from(number)])
            })
            .collect();
        let scratch = kept("whole", &wim_of(&blobs));
        let parts = Wim::open(&scratch.0).unwrap().split(3000).unwrap();
        let count = parts.len() as u16;
        let mut found = BTreeMap::new();

        assert!(count > 3);

        for (mut part, number) in parts.into_iter().zip(1_u16..) {
            let mut bytes = Vec::new();
            let size = part.size();

            part.read_to_end(&mut bytes).unwrap();

            assert_eq!(bytes.len() as u64, size);
            assert!(size <= 3000);
            assert_eq!(bytes[40..42], number.to_le_bytes());
            assert_eq!(bytes[42..44], count.to_le_bytes());
            assert!(bytes.ends_with(XML));

            let blobs = blobs_in(&bytes, number);

            assert_eq!(blobs.contains_key(&11), number == 1);

            found.extend(blobs);
        }

        assert_eq!(found.len(), blobs.len());
        assert!(
            found
                .iter()
                .all(|(number, blob)| *blob == blobs[usize::from(*number)].1)
        );
    }

    #[test]
    fn a_wim_that_ends_before_what_is_said_of_its_images_is_refused_before_a_part_is_made() {
        let whole = wim_of(&[(4, vec![1; 90])]);
        let mut misled = whole.clone();

        misled[XML_AT + 8..XML_AT + 16].copy_from_slice(&u64::MAX.to_le_bytes());

        for (name, bytes) in [("cut", &whole[..whole.len() - 1]), ("misled", &misled)] {
            let scratch = kept(name, bytes);

            assert!(
                matches!(Wim::open(&scratch.0), Err(Error::CannotBeSplit { .. })),
                "{name}"
            );
        }
    }

    #[test]
    fn what_is_no_wim_or_packed_as_one_piece_is_refused() {
        let not_one = kept("not", &[7; 500]);
        let solid = kept("solid", &wim_of(&[(0x10, vec![1; 90])]));
        let huge = kept("huge", &wim_of(&[(4, vec![1; 9000])]));

        for scratch in [&not_one, &solid] {
            assert!(matches!(
                Wim::open(&scratch.0),
                Err(Error::CannotBeSplit { .. })
            ));
        }

        assert!(Wim::open(&huge.0).unwrap().split(3000).is_err());
    }
}

use std::{fs::File, io, os::unix::fs::FileExt};

const GPT_SAYS: &[u8; 8] = b"EFI PART";
const SECTORS: [u64; 2] = [512, 4096];
const LONGEST_LIST: u64 = 1 << 20;

pub struct Layout<'a> {
    device: &'a File,
    kind: Written,
}

#[derive(Debug, thiserror::Error)]
pub enum Fault {
    #[error("the partition table is damaged or of an unknown kind")]
    NotUnderstood,
    #[error("there is no partition {number} at byte {from}")]
    NotThere { number: u32, from: u64 },
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Clone, Debug)]
enum Written {
    Gpt { sector: u64, copies: [Header; 2] },
    Mbr,
}

#[derive(Clone, Debug)]
struct Header {
    at: u64,
    bytes: Vec<u8>,
}

impl Header {
    const LENGTH_AT: usize = 12;
    const CHECK_AT: usize = 16;
    const OTHER_AT: usize = 32;
    const LIST_AT: usize = 72;
    const COUNT_AT: usize = 80;
    const ENTRY_AT: usize = 84;
    const LIST_CHECK_AT: usize = 88;

    fn read(device: &File, at: u64, sector: u64) -> Result<Self, Fault> {
        let mut bytes = vec![0; sector as usize];

        device.read_exact_at(&mut bytes, at)?;

        let header = Self { at, bytes };
        let length = number(&header.bytes, Self::LENGTH_AT) as usize;

        let is_whole = header.bytes.starts_with(GPT_SAYS)
            && (92..=header.bytes.len()).contains(&length)
            && header.check(length) == number(&header.bytes, Self::CHECK_AT)
            && header.list_length() <= LONGEST_LIST
            && number(&header.bytes, Self::ENTRY_AT) >= 128;

        is_whole.then_some(header).ok_or(Fault::NotUnderstood)
    }

    fn check(&self, length: usize) -> u32 {
        let mut head = self.bytes[..length].to_vec();

        head[Self::CHECK_AT..Self::CHECK_AT + 4].fill(0);
        crc32fast::hash(&head)
    }

    fn list_length(&self) -> u64 {
        u64::from(number(&self.bytes, Self::COUNT_AT))
            * u64::from(number(&self.bytes, Self::ENTRY_AT))
    }

    fn list(&self, device: &File, sector: u64) -> Result<Vec<u8>, Fault> {
        let mut list = vec![0; self.list_length() as usize];

        device.read_exact_at(&mut list, long(&self.bytes, Self::LIST_AT) * sector)?;

        if crc32fast::hash(&list) == number(&self.bytes, Self::LIST_CHECK_AT) {
            Ok(list)
        } else {
            Err(Fault::NotUnderstood)
        }
    }

    fn is_written_with(&mut self, list: &[u8], device: &File, sector: u64) -> io::Result<()> {
        let length = number(&self.bytes, Self::LENGTH_AT) as usize;

        device.write_all_at(list, long(&self.bytes, Self::LIST_AT) * sector)?;
        device.sync_data()?;

        self.bytes[Self::LIST_CHECK_AT..Self::LIST_CHECK_AT + 4]
            .copy_from_slice(&crc32fast::hash(list).to_le_bytes());

        let check = self.check(length);

        self.bytes[Self::CHECK_AT..Self::CHECK_AT + 4].copy_from_slice(&check.to_le_bytes());
        device.write_all_at(&self.bytes, self.at)?;
        device.sync_data()
    }
}

impl<'a> Layout<'a> {
    pub fn of(device: &'a File) -> Result<Self, Fault> {
        const ENDS_WITH: [u8; 2] = [0x55, 0xaa];

        let mut said = [0; 8];

        for sector in SECTORS {
            device.read_exact_at(&mut said, sector)?;

            if said == *GPT_SAYS {
                let first = Header::read(device, sector, sector)?;
                let other = long(&first.bytes, Header::OTHER_AT)
                    .checked_mul(sector)
                    .ok_or(Fault::NotUnderstood)?;
                let second = Header::read(device, other, sector)?;

                return Ok(Self {
                    device,
                    kind: Written::Gpt {
                        sector,
                        copies: [second, first],
                    },
                });
            }
        }

        let mut first = [0; 512];

        device.read_exact_at(&mut first, 0)?;

        if first.ends_with(&ENDS_WITH) {
            Ok(Self {
                device,
                kind: Written::Mbr,
            })
        } else {
            Err(Fault::NotUnderstood)
        }
    }

    pub fn start_of(&self, part: u32) -> Result<u64, Fault> {
        let missing = Fault::NotThere {
            number: part,
            from: 0,
        };

        match &self.kind {
            Written::Gpt { sector, copies } => {
                let [_, first] = copies;
                let list = first.list(self.device, *sector)?;
                let entry = entry_of(first, part).ok_or(missing)?;

                Ok(list
                    .get(entry..)
                    .map(|entry| long(entry, 32))
                    .ok_or(Fault::NotUnderstood)?
                    * sector)
            }

            Written::Mbr => {
                let at = entry_in_mbr(part).ok_or(missing)?;
                let mut entry = [0; 16];

                self.device.read_exact_at(&mut entry, at)?;
                Ok(u64::from(number(&entry, 8)) * SECTORS[0])
            }
        }
    }

    pub fn puts(&mut self, part: u32, (from, to): (u64, u64)) -> Result<(), Fault> {
        let missing = || Fault::NotThere { number: part, from };
        let start = self.start_of(part)?;

        if start == to {
            return Ok(());
        }

        if start != from {
            return Err(missing());
        }

        match &mut self.kind {
            Written::Gpt { sector, copies } => {
                let sector = *sector;

                for header in copies {
                    let mut list = header.list(self.device, sector)?;

                    let entry = entry_of(header, part)
                        .and_then(|at| list.get_mut(at..at + 48))
                        .ok_or_else(missing)?;
                    let length = long(entry, 40)
                        .checked_sub(long(entry, 32))
                        .ok_or(Fault::NotUnderstood)?;
                    let first = to / sector;

                    entry[32..40].copy_from_slice(&first.to_le_bytes());
                    entry[40..48].copy_from_slice(&(first + length).to_le_bytes());
                    header.is_written_with(&list, self.device, sector)?;
                }
            }

            Written::Mbr => {
                const BEYOND_CYLINDERS: [u8; 3] = [0xfe, 0xff, 0xff];

                let at = entry_in_mbr(part).ok_or_else(missing)?;
                let first = u32::try_from(to / SECTORS[0]).map_err(|_| Fault::NotUnderstood)?;
                let mut entry = [0; 16];

                self.device.read_exact_at(&mut entry, at)?;
                entry[1..4].copy_from_slice(&BEYOND_CYLINDERS);
                entry[5..8].copy_from_slice(&BEYOND_CYLINDERS);
                entry[8..12].copy_from_slice(&first.to_le_bytes());
                self.device.write_all_at(&entry, at)?;
                self.device.sync_data()?;
            }
        }

        Ok(())
    }
}

fn entry_of(header: &Header, part: u32) -> Option<usize> {
    let (count, size) = (
        number(&header.bytes, Header::COUNT_AT),
        number(&header.bytes, Header::ENTRY_AT),
    );
    let place = part.checked_sub(1).filter(|place| *place < count)?;

    Some(place as usize * size as usize)
}

fn entry_in_mbr(part: u32) -> Option<u64> {
    const LIST_AT: u64 = 446;

    (1..=4)
        .contains(&part)
        .then(|| LIST_AT + u64::from(part - 1) * 16)
}

fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(
        bytes[at..at + 4]
            .try_into()
            .expect("four bytes are asked for"),
    )
}

fn long(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(
        bytes[at..at + 8]
            .try_into()
            .expect("eight bytes are asked for"),
    )
}

#[cfg(test)]
pub mod made_up {
    use std::{fs::File, os::unix::fs::FileExt};

    use super::{GPT_SAYS, Header};

    const SECTOR: u64 = 512;
    const ENTRIES: u32 = 128;
    const ENTRY: u32 = 128;

    pub fn gpt_on(device: &File, size: u64, parts: &[(u64, u64)]) {
        let mut list = vec![0; (ENTRIES * ENTRY) as usize];
        let last = size / SECTOR - 1;

        for (place, (start, size)) in parts.iter().enumerate() {
            let entry = &mut list[place * ENTRY as usize..];

            entry[..16].fill(7);
            entry[16..32].fill(place as u8 + 1);
            entry[32..40].copy_from_slice(&(start / SECTOR).to_le_bytes());
            entry[40..48].copy_from_slice(&((start + size) / SECTOR - 1).to_le_bytes());
        }

        for (at, other, list_at) in [(1, last, 2), (last, 1, last - 32)] {
            let mut bytes = vec![0; SECTOR as usize];

            bytes[..8].copy_from_slice(GPT_SAYS);
            bytes[Header::LENGTH_AT..16].copy_from_slice(&92_u32.to_le_bytes());
            bytes[24..32].copy_from_slice(&at.to_le_bytes());
            bytes[Header::OTHER_AT..40].copy_from_slice(&other.to_le_bytes());
            bytes[Header::LIST_AT..80].copy_from_slice(&list_at.to_le_bytes());
            bytes[Header::COUNT_AT..84].copy_from_slice(&ENTRIES.to_le_bytes());
            bytes[Header::ENTRY_AT..88].copy_from_slice(&ENTRY.to_le_bytes());

            let mut header = Header {
                at: at * SECTOR,
                bytes,
            };

            header.is_written_with(&list, device, SECTOR).unwrap();
        }
    }

    pub fn mbr_on(device: &File, parts: &[(u64, u64)]) {
        let mut first = [0; 512];

        first[510..].copy_from_slice(&[0x55, 0xaa]);

        for (place, (start, size)) in parts.iter().enumerate() {
            let entry = &mut first[446 + place * 16..];

            entry[4] = 0x83;
            entry[8..12].copy_from_slice(&((start / SECTOR) as u32).to_le_bytes());
            entry[12..16].copy_from_slice(&((size / SECTOR) as u32).to_le_bytes());
        }

        device.write_all_at(&first, 0).unwrap();
    }
}

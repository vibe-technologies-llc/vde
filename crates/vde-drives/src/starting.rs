use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use rustix::fs::{Advice, fadvise};
use vde_packing::Watching;
use zbus::{Connection, OwnedObjectPath, block_on};

use crate::{
    abilities::Abilities,
    deed::{Deed, Done, Fill, image_opened, mounted},
    disk::{Disk, Free, MEBIBYTE, Piece, Table},
    error::{Error, Result},
    objects::{FILESYSTEM, LOOP, Options, asked_of, read},
    wim::{Wim, WimPart},
};

const LONGEST_FILE: u64 = u32::MAX as u64;
const PIECE: usize = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Image {
    WholeDrive,
    Disc,
}

struct Disc<'a> {
    bus: &'a Connection,
    longest: u64,
    block: OwnedObjectPath,
    at: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Listed {
    name: PathBuf,
    size: u64,
}

struct Laid {
    name: &'static str,
    format: &'static str,
    room: Option<u64>,
    files: Vec<Listed>,
    splits: bool,
}

enum Source {
    File(File),
    Part(WimPart),
}

impl Image {
    pub fn of(path: &Path) -> Result<Self> {
        const FIRST_SECTOR: usize = 512;
        const DISC_SAYS: (u64, &[u8]) = (32_769, b"CD001");
        const STARTS_AT: usize = 510;
        const PARTS_AT: usize = 446;

        let unread = |source| Error::Read {
            path: path.to_path_buf(),
            source,
        };
        let file = File::open(path).map_err(unread)?;
        let mut first = [0; FIRST_SECTOR];
        let mut disc = [0; 5];

        if file.read_exact_at(&mut disc, DISC_SAYS.0).is_err() || disc != *DISC_SAYS.1 {
            return Ok(Self::WholeDrive);
        }

        file.read_exact_at(&mut first, 0).map_err(unread)?;

        let has_a_table = first[STARTS_AT..] == [0x55, 0xaa]
            && first[PARTS_AT..STARTS_AT].iter().any(|byte| *byte != 0);

        Ok(if has_a_table {
            Self::WholeDrive
        } else {
            Self::Disc
        })
    }
}

impl Disk {
    pub fn fill_from_a_disc(&self, from: &Path, watching: &dyn Watching) -> Result<()> {
        self.fill_from_a_disc_where(LONGEST_FILE, from, watching)
    }

    pub(crate) fn fill_from_a_disc_where(
        &self,
        longest: u64,
        from: &Path,
        watching: &dyn Watching,
    ) -> Result<()> {
        if self.is_of_the_machine() {
            return Err(Error::OfTheMachine {
                device: self.device.clone(),
            });
        }

        let bus = block_on(Connection::system())?;
        let disc = Disc::opened(&bus, from, longest)?;
        let listed = disc.listed()?;

        if !listed.iter().any(Listed::starts_a_computer) {
            return Err(Error::StartsNothing {
                path: from.to_path_buf(),
            });
        }

        let laid = disc.laid_out(listed)?;
        let sum: u64 = laid.iter().map(Laid::weighs).sum();

        if !fits(sum, self.size) {
            return Err(Error::TooLarge {
                path: from.to_path_buf(),
                drive: self.size,
            });
        }

        watching.expect(sum.saturating_mul(2));
        self.made_ready(&bus)?;

        let copied = laid.iter().try_for_each(|laid| {
            let into = self.made_for(laid, &bus)?;

            disc.copy(laid, &into, watching)
        });
        let closed = self.close_every_part(&bus);

        copied.and(closed)
    }

    pub(crate) fn now(&self, bus: &Connection) -> Result<Self> {
        Self::all_in(&block_on(read(bus))?)
            .into_iter()
            .find(|disk| disk.block == self.block)
            .ok_or_else(|| Error::Gone {
                device: self.device.clone(),
            })
    }

    fn made_ready(&self, bus: &Connection) -> Result<()> {
        let clears = Deed::Clear {
            disk: Box::new(self.clone()),
            table: Some(Table::Gpt),
            erases: false,
        };

        block_on(clears.done(bus))?;
        Ok(())
    }

    fn made_for(&self, laid: &Laid, bus: &Connection) -> Result<PathBuf> {
        let does = |deed: Deed| block_on(deed.done(bus));

        let (disk, free) = once(|| {
            let disk = self.now(bus)?;
            let free = disk.first_free();

            Ok(free.map(|free| (disk, free)))
        })?
        .ok_or_else(|| Error::Gone {
            device: self.device.clone(),
        })?;

        does(Deed::Make {
            size: laid.room.unwrap_or(free.size).min(free.size),
            disk: Box::new(disk),
            free,
            fill: Fill {
                format: laid.format.to_owned(),
                name: laid.name.to_owned(),
                passphrase: None,
                erases: false,
            },
        })?;

        let part = once(|| {
            let disk = self.now(bus)?;

            Ok(disk
                .parts()
                .into_iter()
                .find(|part| part.label == laid.name)
                .cloned())
        })?
        .ok_or_else(|| Error::Gone {
            device: self.device.clone(),
        })?;

        match does(Deed::Open(Box::new(part)))? {
            Done::Opened(at) => Ok(at),
            _ => Err(Error::Gone {
                device: self.device.clone(),
            }),
        }
    }

    fn first_free(&self) -> Option<Free> {
        self.pieces.iter().find_map(|piece| match piece {
            Piece::Free(free) => Some(*free),
            Piece::Part(_) => None,
        })
    }

    fn close_every_part(&self, bus: &Connection) -> Result<()> {
        for part in self.now(bus)?.parts() {
            block_on(Deed::Close(Box::new(part.clone())).done(bus))?;
        }

        Ok(())
    }
}

impl<'a> Disc<'a> {
    fn opened(bus: &'a Connection, image: &Path, longest: u64) -> Result<Self> {
        let block = block_on(image_opened(bus, image))?;
        let mut disc = Self {
            bus,
            longest,
            block,
            at: PathBuf::new(),
        };

        let at = once(|| match block_on(mounted(bus, &disc.block)) {
            Ok(Done::Opened(at)) => Ok(Some(at)),
            Ok(_) | Err(Error::Refused { .. } | Error::NotSupported { .. }) => Ok(None),
            Err(error) => Err(error),
        })?;

        disc.at = at.ok_or_else(|| Error::StartsNothing {
            path: image.to_path_buf(),
        })?;
        Ok(disc)
    }

    fn listed(&self) -> Result<Vec<Listed>> {
        let mut listed = Vec::new();
        let mut folders = vec![PathBuf::new()];

        while let Some(folder) = folders.pop() {
            let above = self.at.join(&folder);
            let unread = |source| Error::Read {
                path: above.clone(),
                source,
            };

            for entry in fs::read_dir(&above).map_err(unread)? {
                let entry = entry.map_err(unread)?;
                let about = entry.metadata().map_err(unread)?;
                let name = folder.join(entry.file_name());

                if about.is_dir() {
                    folders.push(name);
                } else if about.is_file() {
                    listed.push(Listed {
                        name,
                        size: about.len(),
                    });
                }
            }
        }

        listed.sort_by(|one, other| one.name.cmp(&other.name));
        Ok(listed)
    }

    fn laid_out(&self, listed: Vec<Listed>) -> Result<Vec<Laid>> {
        let solid = listed
            .iter()
            .filter(|file| file.size > self.longest)
            .map(|file| self.parts_of(file))
            .find_map(Result::err);

        match solid {
            None => Ok(vec![Laid::as_one(listed)]),

            Some(Error::CannotBeSplit { path }) => {
                let starts: Vec<Listed> = listed
                    .iter()
                    .filter(|file| file.is_needed_to_start())
                    .cloned()
                    .collect();

                if starts.iter().any(|file| file.size > self.longest) {
                    return Err(Error::CannotBeSplit { path });
                }

                let format = block_on(self.format_for_large_files())?
                    .ok_or(Error::CannotBeSplit { path })?;

                Ok(Laid::apart(starts, listed, format))
            }

            Some(error) => Err(error),
        }
    }

    async fn format_for_large_files(&self) -> Result<Option<&'static str>> {
        const READ_BY_SETUP: [&str; 2] = ["ntfs", "exfat"];

        let abilities = Abilities::read(self.bus).await?;

        Ok(READ_BY_SETUP.into_iter().find(|format| {
            abilities
                .of(format)
                .is_some_and(|format| format.is_missing.is_none())
        }))
    }

    fn copy(&self, laid: &Laid, into: &Path, watching: &dyn Watching) -> Result<()> {
        for file in &laid.files {
            let to = into.join(&file.name);

            if let Some(folder) = to.parent() {
                fs::create_dir_all(folder).map_err(|source| Error::Write {
                    path: folder.to_path_buf(),
                    source,
                })?;
            }

            for (mut source, to) in self.sources_of(file, &to, laid.splits)? {
                poured(&mut source, &to, watching)?;
                source.begins_again()?;
                is_the_same(&mut source, &to, watching)?;
            }
        }

        Ok(())
    }

    fn parts_of(&self, file: &Listed) -> Result<Vec<WimPart>> {
        const LARGEST_PART: u64 = 3_800 << 20;

        Wim::open(&self.at.join(&file.name))?.split(LARGEST_PART)
    }

    fn sources_of(&self, file: &Listed, to: &Path, splits: bool) -> Result<Vec<(Source, PathBuf)>> {
        if splits && file.size > self.longest {
            return Ok(self
                .parts_of(file)?
                .into_iter()
                .zip(1..)
                .map(|(part, number)| (Source::Part(part), named_as_a_part(to, number)))
                .collect());
        }

        let from = self.at.join(&file.name);
        let source = File::open(&from).map_err(|source| Error::Read { path: from, source })?;

        Ok(vec![(Source::File(source), to.to_path_buf())])
    }
}

impl Drop for Disc<'_> {
    fn drop(&mut self) {
        for (of, method) in [(FILESYSTEM, "Unmount"), (LOOP, "Delete")] {
            let _ = block_on(asked_of(
                self.bus,
                &self.block,
                (of, method),
                &(Options::new(),),
            ));
        }
    }
}

impl Listed {
    fn is_needed_to_start(&self) -> bool {
        const OF_SETUP: &str = "sources/";
        const WHAT_STARTS: &str = "sources/boot.wim";

        let name = self.name.to_string_lossy().to_lowercase();

        !name.starts_with(OF_SETUP) || name == WHAT_STARTS
    }

    fn starts_a_computer(&self) -> bool {
        let name = self.name.to_string_lossy().to_lowercase();

        name.starts_with("efi/boot/boot") && name.ends_with(".efi")
    }
}

impl Laid {
    const STARTS: &str = "START";

    fn as_one(files: Vec<Listed>) -> Self {
        Self {
            name: Self::STARTS,
            format: "vfat",
            room: None,
            splits: true,
            files,
        }
    }

    fn apart(starts: Vec<Listed>, all: Vec<Listed>, format: &'static str) -> Vec<Self> {
        const SPARE: u64 = 64 * MEBIBYTE;

        let mut first = Self::as_one(starts);

        let weighs = first.weighs();

        first.room = Some((weighs + weighs / 50 + SPARE).next_multiple_of(MEBIBYTE));

        vec![
            first,
            Self {
                name: "SETUP",
                room: None,
                splits: false,
                files: all,
                format,
            },
        ]
    }

    fn weighs(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

impl Source {
    fn begins_again(&mut self) -> Result<()> {
        match self {
            Self::Part(part) => {
                part.begins_again();
                Ok(())
            }

            Self::File(file) => io::Seek::rewind(file).map_err(|source| Error::Read {
                path: PathBuf::new(),
                source,
            }),
        }
    }
}

impl Read for Source {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::File(file) => file.read(into),
            Self::Part(part) => part.read(into),
        }
    }
}

fn named_as_a_part(to: &Path, number: u32) -> PathBuf {
    let stem = to.file_stem().unwrap_or_default().to_string_lossy();
    let number = if number == 1 {
        String::new()
    } else {
        number.to_string()
    };

    to.with_file_name(format!("{stem}{number}.swm"))
}

const fn fits(sum: u64, drive: u64) -> bool {
    const FOR_THE_TABLES: u64 = 32 << 20;

    sum + sum / 100 + FOR_THE_TABLES < drive
}

fn once<T>(mut found: impl FnMut() -> Result<Option<T>>) -> Result<Option<T>> {
    const PATIENCE: Duration = Duration::from_secs(6);
    const BETWEEN: Duration = Duration::from_millis(80);

    let until = Instant::now() + PATIENCE;

    loop {
        match found()? {
            None if Instant::now() < until => thread::sleep(BETWEEN),
            found => return Ok(found),
        }
    }
}

fn poured(source: &mut Source, to: &Path, watching: &dyn Watching) -> Result<()> {
    let unwritten = |source| Error::Write {
        path: to.to_path_buf(),
        source,
    };
    let mut into = File::create(to).map_err(unwritten)?;
    let mut held = vec![0; PIECE];

    loop {
        if watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let read = source.read(&mut held).map_err(|source| Error::Read {
            path: to.to_path_buf(),
            source,
        })?;

        if read == 0 {
            break;
        }

        into.write_all(&held[..read]).map_err(unwritten)?;
        watching.advance(read as u64);
    }

    into.sync_all().map_err(unwritten)?;

    let _ = fadvise(&into, 0, None, Advice::DontNeed);
    Ok(())
}

fn is_the_same(source: &mut Source, to: &Path, watching: &dyn Watching) -> Result<()> {
    let unread = |source| Error::Read {
        path: to.to_path_buf(),
        source,
    };
    let there = File::open(to).map_err(unread)?;
    let (mut wanted, mut held) = (vec![0; PIECE], vec![0; PIECE]);
    let mut at = 0;

    loop {
        if watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let read = source.read(&mut wanted).map_err(unread)?;

        if read == 0 {
            return Ok(());
        }

        there.read_exact_at(&mut held[..read], at).map_err(unread)?;

        if wanted[..read] != held[..read] {
            return Err(Error::Differs {
                device: to.to_path_buf(),
                at,
            });
        }

        at += read as u64;
        watching.advance(read as u64);
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Laid, Listed, fits, named_as_a_part};

    #[test]
    fn the_parts_of_a_large_file_are_named_as_setup_looks_for_them() {
        let to = Path::new("/run/START/sources/install.wim");

        assert_eq!(
            [1, 2, 3].map(|number| named_as_a_part(to, number)),
            ["install.swm", "install2.swm", "install3.swm"]
                .map(|name| Path::new("/run/START/sources").join(name))
        );
    }

    #[test]
    fn a_setup_that_cannot_be_split_lies_whole_beside_what_starts_it() {
        let listed = |name: &str, size| Listed {
            name: PathBuf::from(name),
            size,
        };
        let all = vec![
            listed("EFI/BOOT/bootx64.efi", 2_000_000),
            listed("setup.exe", 90_000),
            listed("sources/boot.wim", 500_000_000),
            listed("Sources/install.esd", 5_000_000_000),
            listed("sources/setup.exe", 300_000),
        ];
        let starts: Vec<Listed> = all
            .iter()
            .filter(|file| file.is_needed_to_start())
            .cloned()
            .collect();

        let [first, second] = Laid::apart(starts, all.clone(), "ntfs")
            .try_into()
            .unwrap_or_else(|laid: Vec<Laid>| panic!("{} parts", laid.len()));

        assert_eq!(first.files, all[..3]);
        assert_eq!((first.format, first.splits), ("vfat", true));
        assert!(first.room.unwrap() > first.weighs() + (60 << 20));
        assert_eq!(second.files, all);
        assert_eq!((second.format, second.room), ("ntfs", None));
        assert!(!second.splits);
    }

    #[test]
    fn a_disc_wants_a_little_more_room_than_its_files_take() {
        assert!(fits(6_000_000_000, 8_000_000_000));
        assert!(!fits(7_990_000_000, 8_000_000_000));
    }
}

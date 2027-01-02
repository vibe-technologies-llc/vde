use std::{
    fs::{self, File},
    io,
    num::NonZero,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use rustix::fs::{Advice, OFlags, fadvise, fdatasync};
use vde_packing::Watching;
use zbus::{Connection, block_on};

use crate::{
    deed::shut,
    disk::{Disk, Free, Holds, MEBIBYTE, Part, Piece},
    error::{Error, Result},
    image::{Source, read_around_what_is_broken},
    layout::{Fault, Layout},
    objects::{BLOCK, Options, asked_of, device_opened},
};

const PIECE: u64 = 32 * MEBIBYTE;

pub type Notes<'a> = &'a dyn Fn(Option<&Move>) -> io::Result<()>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub identity: String,
    pub drive: u64,
    pub number: u32,
    pub from: u64,
    pub to: u64,
    pub size: u64,
    pub done: u64,
}

struct Moving<'a> {
    device: &'a File,
    path: &'a Path,
    notes: Notes<'a>,
    watching: &'a dyn Watching,
}

impl Move {
    pub const fn keeps_the_old_place_whole(&self) -> bool {
        self.from.abs_diff(self.to) >= self.size
    }

    pub fn is_on(&self, disk: &Disk) -> bool {
        self.drive == disk.size
            && disk.parts().iter().any(|part| {
                part.identity == self.identity
                    && part.number == Some(self.number)
                    && part.size == self.size
                    && [self.from, self.to].contains(&part.start)
            })
    }

    pub fn written(&self) -> String {
        let Self {
            identity,
            drive,
            number,
            from,
            to,
            size,
            done,
        } = self;

        format!("{drive} {number} {from} {to} {size} {done} {identity}")
    }

    pub fn read(line: &str) -> Option<Self> {
        let mut words = line.split(' ');

        let mut next = || words.next()?.parse::<u64>().ok();

        let (drive, number, from, to, size, done) =
            (next()?, next()?, next()?, next()?, next()?, next()?);

        let identity = words.next().filter(|identity| !identity.is_empty())?;

        (words.next().is_none() && done <= size && from != to).then_some(Self {
            identity: identity.to_owned(),
            number: number.try_into().ok()?,
            drive,
            from,
            to,
            size,
            done,
        })
    }

    fn begun_again_while_the_old_place_is_whole(&self) -> Self {
        let (_, perhaps_written_already) = self.next();
        let is_whole = !self.goes_onwards()
            && self.done + perhaps_written_already <= self.from.abs_diff(self.to);

        Self {
            done: if is_whole { 0 } else { self.done },
            ..self.clone()
        }
    }

    const fn goes_onwards(&self) -> bool {
        self.to > self.from
    }

    fn next(&self) -> (u64, u64) {
        let size = (self.size - self.done)
            .min(PIECE)
            .min(self.from.abs_diff(self.to));
        let at = if self.goes_onwards() {
            self.size - self.done - size
        } else {
            self.done
        };

        (at, size)
    }
}

impl Disk {
    pub fn room_to_move(&self, part: &Part) -> Option<(u64, u64)> {
        let place = self
            .pieces
            .iter()
            .position(|piece| matches!(piece, Piece::Part(known) if known.device == part.device))?;
        let free = |place: Option<usize>| match self.pieces.get(place?) {
            Some(Piece::Free(free)) => Some(*free),
            _ => None,
        };
        let least = free(place.checked_sub(1)).map_or(part.start, |free: Free| free.start);
        let most = free(Some(place + 1)).map_or(part.start, |free| {
            (free.start + free.size).saturating_sub(part.size) / MEBIBYTE * MEBIBYTE
        });

        let can_be_moved = part.number.is_some()
            && !part.identity.is_empty()
            && self.table.is_some()
            && !self.is_of_the_machine()
            && !self.is_read_only
            && !matches!(part.holds, Holds::More(_));

        (can_be_moved && least < most.max(part.start)).then_some((least, most.max(part.start)))
    }

    pub fn move_of(&self, part: &Part, to: u64) -> Option<Move> {
        let (least, most) = self.room_to_move(part)?;

        ((least..=most).contains(&to) && to != part.start).then_some(Move {
            identity: part.identity.clone(),
            drive: self.size,
            number: part.number?,
            from: part.start,
            size: part.size,
            done: 0,
            to,
        })
    }

    pub fn moves(&self, moving: &Move, notes: Notes<'_>, watching: &dyn Watching) -> Result<u64> {
        let bus = block_on(Connection::system())?;
        let now = self.now(&bus)?;

        if now.is_of_the_machine() {
            return Err(Error::OfTheMachine {
                device: self.device.clone(),
            });
        }

        if !moving.is_on(&now) {
            return Err(Error::Gone {
                device: self.device.clone(),
            });
        }

        for part in now.parts() {
            block_on(shut(&bus, part))?;
        }

        let device = device_opened(&bus, &self.block, "rw", OFlags::EXCL)?;
        let unreadable = Moving {
            device: &device,
            path: &self.device,
            notes,
            watching,
        }
        .carries(moving)?;

        drop(device);
        self.is_known_to_lie_at_its_new_place(&bus, moving)?;
        Ok(unreadable)
    }

    fn is_known_to_lie_at_its_new_place(&self, bus: &Connection, moving: &Move) -> Result<()> {
        const TIMES: u32 = 15;
        const LOOKS: u32 = 10;
        const BETWEEN: Duration = Duration::from_millis(200);

        for _ in 0..TIMES {
            let _ = block_on(asked_of(
                bus,
                &self.block,
                (BLOCK, "Rescan"),
                &(Options::new(),),
            ));

            for _ in 0..LOOKS {
                thread::sleep(BETWEEN);

                let is_known_to_the_kernel =
                    start_in_the_kernel(&self.device, moving.number) == Some(moving.to);
                let is_known_to_udisks = self
                    .now(bus)?
                    .parts()
                    .iter()
                    .any(|part| part.identity == moving.identity && part.start == moving.to);

                if is_known_to_the_kernel && is_known_to_udisks {
                    return Ok(());
                }
            }
        }

        Err(Error::NewPlaceNotKnown {
            device: self.device.clone(),
        })
    }
}

impl Moving<'_> {
    fn carries(&self, moving: &Move) -> Result<u64> {
        let mut moving = moving.begun_again_while_the_old_place_is_whole();
        let mut layout = Layout::of(self.device).map_err(|fault| self.explained(fault))?;
        let is_whole_meanwhile = moving.keeps_the_old_place_whole();

        let is_named_first = moving.goes_onwards() && !is_whole_meanwhile;
        let places = (moving.from, moving.to);
        let mut unreadable = 0;

        if !is_whole_meanwhile {
            self.notes(Some(&moving))?;
        }

        if is_named_first {
            layout
                .puts(moving.number, places)
                .map_err(|fault| self.explained(fault))?;
        }

        self.watching.expect(moving.size - moving.done);

        while moving.done < moving.size {
            if is_whole_meanwhile && self.watching.is_stopped() {
                return Err(Error::Stopped);
            }

            let (at, size) = moving.next();

            unreadable += self.carries_a_piece((moving.from + at, moving.to + at), size)?;
            moving.done += size;

            if !is_whole_meanwhile {
                self.notes(Some(&moving))?;
            }

            self.watching.advance(size);
        }

        self.tells_the_files_where_they_are(&moving)?;

        if !is_named_first {
            layout
                .puts(moving.number, places)
                .map_err(|fault| self.explained(fault))?;
        }

        if !is_whole_meanwhile {
            self.notes(None)?;
        }

        Ok(unreadable)
    }

    fn carries_a_piece(&self, (from, to): (u64, u64), size: u64) -> Result<u64> {
        let unread = |source| Error::Read {
            path: self.path.to_path_buf(),
            source,
        };
        let unwritten = |source| Error::Write {
            path: self.path.to_path_buf(),
            source,
        };
        let mut held = vec![0; size as usize];
        let mut there = vec![0; size as usize];

        let unreadable = if self.device.read_whole(&mut held, from).is_ok() {
            0
        } else {
            read_around_what_is_broken(self.device, &mut held, from).map_err(unread)?
        };

        self.device.write_all_at(&held, to).map_err(unwritten)?;
        fdatasync(self.device).map_err(|errno| unwritten(errno.into()))?;

        let _ = fadvise(self.device, to, NonZero::new(size), Advice::DontNeed);

        self.device.read_exact_at(&mut there, to).map_err(unread)?;

        match held
            .iter()
            .zip(&there)
            .position(|(one, other)| one != other)
        {
            Some(differs) => Err(Error::Differs {
                device: self.path.to_path_buf(),
                at: to + differs as u64,
            }),
            None => Ok(unreadable),
        }
    }

    fn tells_the_files_where_they_are(&self, moving: &Move) -> Result<()> {
        const SECTOR: u64 = 512;
        const SAYS_WHAT_IT_IS: [(usize, &[u8]); 2] = [(3, b"NTFS    "), (82, b"FAT32   ")];
        const SAYS_WHERE: usize = 28;
        const SECOND_OF_FAT32: u64 = 6 * SECTOR;

        let (from, to) = (moving.from / SECTOR, moving.to / SECTOR);

        let (Ok(from), Ok(to)) = (u32::try_from(from), u32::try_from(to)) else {
            return Ok(());
        };
        let failed = |source| Error::Write {
            path: self.path.to_path_buf(),
            source,
        };

        for at in [0, SECOND_OF_FAT32, moving.size - SECTOR] {
            let mut first = [0; SECTOR as usize];

            self.device
                .read_exact_at(&mut first, moving.to + at)
                .map_err(failed)?;

            let is_known = SAYS_WHAT_IT_IS
                .iter()
                .any(|(at, said)| first[*at..].starts_with(said));
            let says_where = &mut first[SAYS_WHERE..SAYS_WHERE + 4];

            if is_known && *says_where == from.to_le_bytes() {
                says_where.copy_from_slice(&to.to_le_bytes());
                self.device
                    .write_all_at(&first, moving.to + at)
                    .map_err(failed)?;
            }
        }

        fdatasync(self.device).map_err(|errno| failed(errno.into()))
    }

    fn notes(&self, moving: Option<&Move>) -> Result<()> {
        (self.notes)(moving).map_err(|source| Error::NotNoted { source })
    }

    fn explained(&self, fault: Fault) -> Error {
        let device: PathBuf = self.path.to_path_buf();

        match fault {
            Fault::NotUnderstood => Error::TableNotUnderstood { device },
            Fault::NotThere { .. } => Error::Gone { device },
            Fault::Io(source) => Error::Write {
                path: device,
                source,
            },
        }
    }
}

fn start_in_the_kernel(device: &Path, number: u32) -> Option<u64> {
    const SECTOR: u64 = 512;

    let device = fs::canonicalize(device).ok()?;
    let parts = fs::read_dir(Path::new("/sys/class/block").join(device.file_name()?)).ok()?;
    let said = |folder: &Path, name: &str| -> Option<u64> {
        fs::read_to_string(folder.join(name))
            .ok()?
            .trim()
            .parse()
            .ok()
    };

    parts
        .flatten()
        .map(|part| part.path())
        .find(|part| said(part, "partition") == Some(number.into()))
        .and_then(|part| said(&part, "start"))
        .map(|start| start * SECTOR)
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        env, fs,
        fs::{File, OpenOptions},
        io,
        os::unix::fs::FileExt,
        path::{Path, PathBuf},
        process,
    };

    use vde_packing::Unwatched;

    use super::{Move, Moving};
    use crate::{
        disk::MEBIBYTE,
        error::Error,
        layout::{
            Layout,
            made_up::{gpt_on, mbr_on},
        },
    };

    const DRIVE: u64 = 96 * MEBIBYTE;
    const SIZE: u64 = 20 * MEBIBYTE;
    const BESIDE: (u64, u64) = (MEBIBYTE, 2 * MEBIBYTE);

    struct Drive {
        path: PathBuf,
        file: File,
    }

    impl Drive {
        fn with_a_part_at(name: &str, start: u64) -> Self {
            let path = env::temp_dir().join(format!("vde-moving-{}-{name}", process::id()));
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&path)
                .unwrap();

            file.set_len(DRIVE).unwrap();
            gpt_on(&file, DRIVE, &[BESIDE, (start, SIZE)]);
            file.write_all_at(&files(), start).unwrap();
            file.write_all_at(&[9; 64], BESIDE.0).unwrap();
            Self { path, file }
        }

        fn holds(&self, start: u64) -> bool {
            let mut there = vec![0; SIZE as usize];
            let mut beside = [0; 64];

            self.file.read_exact_at(&mut there, start).unwrap();
            self.file.read_exact_at(&mut beside, BESIDE.0).unwrap();

            there == files() && beside == [9; 64]
        }

        fn says(&self, part: u32) -> u64 {
            Layout::of(&self.file).unwrap().start_of(part).unwrap()
        }

        fn carries(
            &self,
            moving: &Move,
            notes: &dyn Fn(Option<&Move>) -> io::Result<()>,
        ) -> crate::Result<u64> {
            Moving {
                device: &self.file,
                path: Path::new("/dev/sdz"),
                watching: &Unwatched,
                notes,
            }
            .carries(moving)
        }
    }

    impl Drop for Drive {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    fn files() -> Vec<u8> {
        (0..SIZE as u32 / 4)
            .flat_map(|number| number.wrapping_mul(2_654_435_761).to_le_bytes())
            .collect()
    }

    fn moving(from: u64, to: u64) -> Move {
        Move {
            identity: "a-b".to_owned(),
            drive: DRIVE,
            number: 2,
            size: SIZE,
            done: 0,
            from,
            to,
        }
    }

    #[test]
    fn a_part_is_moved_either_way_over_itself_and_wholly_beside_itself() {
        for (name, from, to) in [
            ("back", 30, 27),
            ("on", 30, 37),
            ("far-back", 50, 4),
            ("far-on", 10, 70),
        ] {
            let (from, to) = (from * MEBIBYTE, to * MEBIBYTE);
            let drive = Drive::with_a_part_at(name, from);

            assert_eq!(drive.carries(&moving(from, to), &|_| Ok(())).unwrap(), 0);
            assert!(drive.holds(to), "{name}");
            assert_eq!(drive.says(2), to, "{name}");
            assert_eq!(drive.says(1), BESIDE.0, "{name}");
        }
    }

    #[test]
    fn a_move_that_was_cut_off_anywhere_goes_on_from_its_notes_and_loses_nothing() {
        for (name, from, to) in [("cut-back", 30, 27), ("cut-on", 30, 37)] {
            for cut in 1..10 {
                let (from, to) = (from * MEBIBYTE, to * MEBIBYTE);
                let drive = Drive::with_a_part_at(name, from);
                let noted = RefCell::new(None::<Move>);
                let left = Cell::new(cut);

                let cut_off = drive.carries(&moving(from, to), &|moving| {
                    if left.get() == 0 {
                        return Err(io::ErrorKind::BrokenPipe.into());
                    }

                    left.set(left.get() - 1);
                    *noted.borrow_mut() = moving.cloned();
                    Ok(())
                });

                let Some(noted) = noted.take() else {
                    assert!(cut_off.is_ok());
                    assert!(drive.holds(to));

                    continue;
                };

                assert!(matches!(cut_off, Err(Error::NotNoted { .. })), "{cut}");

                let read_again = Move::read(&noted.written()).unwrap();

                assert_eq!(read_again, noted);

                drive.carries(&read_again, &|_| Ok(())).unwrap();

                assert!(drive.holds(to), "{name} {cut}");
                assert_eq!(drive.says(2), to, "{name} {cut}");
            }
        }
    }

    #[test]
    fn a_move_begins_again_only_while_no_piece_can_have_reached_the_old_place() {
        let back = |done: u64| Move {
            size: 500 * MEBIBYTE,
            done: done * MEBIBYTE,
            ..moving(200 * MEBIBYTE, 100 * MEBIBYTE)
        };
        let on = Move {
            from: 100 * MEBIBYTE,
            to: 200 * MEBIBYTE,
            ..back(32)
        };
        let begins_at =
            |moving: Move| moving.begun_again_while_the_old_place_is_whole().done / MEBIBYTE;

        assert_eq!(
            [0, 32, 64, 96, 128].map(|done| begins_at(back(done))),
            [0, 0, 0, 96, 128]
        );
        assert_eq!(begins_at(on), 32);
    }

    #[test]
    fn nothing_is_noted_where_the_old_place_stays_whole_and_the_table_is_changed_last() {
        let (from, to) = (50 * MEBIBYTE, 4 * MEBIBYTE);
        let drive = Drive::with_a_part_at("whole", from);

        drive
            .carries(&moving(from, to), &|_| panic!("nothing is half done"))
            .unwrap();

        assert!(drive.holds(from));
        assert!(drive.holds(to));
    }

    #[test]
    fn an_older_table_is_changed_as_well_and_what_is_no_table_is_left_alone() {
        let (from, to) = (30 * MEBIBYTE, 27 * MEBIBYTE);
        let drive = Drive::with_a_part_at("older", from);

        drive.file.write_all_at(&[0; 4096 * 2], 0).unwrap();

        assert!(matches!(
            drive.carries(&moving(from, to), &|_| Ok(())),
            Err(Error::TableNotUnderstood { .. })
        ));

        mbr_on(&drive.file, &[BESIDE, (from, SIZE)]);
        drive.carries(&moving(from, to), &|_| Ok(())).unwrap();

        assert!(drive.holds(to));
        assert_eq!(drive.says(2), to);
        assert_eq!(drive.says(1), BESIDE.0);
    }

    #[test]
    fn files_of_windows_are_told_where_they_begin_now() {
        let (from, to) = (30 * MEBIBYTE, 27 * MEBIBYTE);
        let drive = Drive::with_a_part_at("windows", from);
        let says = |at: u64| {
            let mut said = [0; 4];

            drive.file.read_exact_at(&mut said, at + 28).unwrap();
            u64::from(u32::from_le_bytes(said)) * 512
        };

        for at in [from, from + SIZE - 512] {
            drive.file.write_all_at(b"NTFS    ", at + 3).unwrap();
            drive
                .file
                .write_all_at(&((from / 512) as u32).to_le_bytes(), at + 28)
                .unwrap();
        }

        drive.carries(&moving(from, to), &|_| Ok(())).unwrap();

        assert_eq!(says(to), to);
        assert_eq!(says(to + SIZE - 512), to);
    }

    #[test]
    fn a_note_that_is_cut_short_or_cannot_be_is_none() {
        for line in [
            "",
            "1 2 3",
            "9 2 5 5 10 0 x",
            "9 2 5 6 10 11 x",
            "9 2 5 6 10 1 ",
            "9 2 5 6 10 1 x y",
            "a b c d e f g",
        ] {
            assert_eq!(Move::read(line), None, "{line}");
        }
    }
}

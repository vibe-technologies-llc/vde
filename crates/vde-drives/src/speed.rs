use std::{
    env,
    fs::{self, File},
    io,
    os::unix::fs::{FileExt, MetadataExt},
    path::{Path, PathBuf},
    process,
    time::{Duration, Instant},
};

use rustix::{
    fs::{Access, Mode, OFlags, access, fdatasync, open, statvfs},
    io::Errno,
};
use zbus::{Connection, block_on};

use crate::{
    disk::Disk,
    error::{Error, Result},
    objects::device_opened,
};

const ALIGNED: usize = 4096;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Speed {
    pub reads: Vec<Spot>,
    pub answers_after: Option<Duration>,
    pub writes_at: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: f32,
    pub bytes_a_second: f64,
}

struct Aligned {
    bytes: Vec<u8>,
    start: usize,
}

impl Speed {
    pub fn reads_at(&self) -> Option<f64> {
        let sum: f64 = self.reads.iter().map(|read| read.bytes_a_second).sum();

        (!self.reads.is_empty()).then_some(sum / self.reads.len() as f64)
    }
}

impl Aligned {
    fn of(size: usize) -> Self {
        let bytes = vec![0; size + ALIGNED];

        Self {
            start: bytes.as_ptr().align_offset(ALIGNED),
            bytes,
        }
    }

    fn part(&mut self, size: usize) -> &mut [u8] {
        &mut self.bytes[self.start..self.start + size]
    }
}

impl Disk {
    pub fn measure(&self, told: &dyn Fn(&Speed) -> bool) -> Result<Speed> {
        let bus = block_on(Connection::system())?;
        let device = device_opened(&bus, &self.block, "r", OFlags::DIRECT)?;

        let speed = measured(&device, self.size, told).map_err(|source| Error::Read {
            path: self.device.clone(),
            source,
        })?;

        match self.room_to_write_in() {
            Some((folder, room)) if told(&speed) => {
                written_in(&folder, room, speed, told).map_err(|source| Error::Write {
                    path: folder,
                    source,
                })
            }

            _ => Ok(speed),
        }
    }

    pub fn can_be_written_to(&self) -> bool {
        self.room_to_write_in().is_some()
    }

    fn room_to_write_in(&self) -> Option<(PathBuf, u64)> {
        const LEAST: u64 = 16 << 20;
        const MOST: u64 = 1 << 30;
        const SHARE: u64 = 4;

        let home = env::home_dir();

        self.parts()
            .into_iter()
            .flat_map(|part| &part.at)
            .flat_map(|at| {
                let is_here = |home: &&PathBuf| is_on_the_same(home, at);

                home.as_ref().filter(is_here).into_iter().chain([at])
            })
            .filter(|folder| access(folder.as_path(), Access::WRITE_OK | Access::EXEC_OK).is_ok())
            .find_map(|folder| {
                let about = statvfs(folder).ok()?;
                let room = about.f_bavail.saturating_mul(about.f_frsize) / SHARE;

                (room >= LEAST).then(|| (folder.clone(), room.min(MOST)))
            })
    }
}

fn is_on_the_same(one: &Path, other: &Path) -> bool {
    let device = |path: &Path| fs::metadata(path).map(|about| about.dev()).ok();

    device(one).is_some_and(|one| device(other) == Some(one))
}

fn written_in(
    folder: &Path,
    room: u64,
    mut speed: Speed,
    told: &dyn Fn(&Speed) -> bool,
) -> io::Result<Speed> {
    const AT_ONCE: usize = 8 << 20;
    const LONGEST: Duration = Duration::from_secs(8);

    let file = nameless_file_in(folder)?;
    let mut held = Aligned::of(AT_ONCE);
    let begun = Instant::now();
    let mut written = 0;

    fills_with_what_cannot_be_squeezed(held.part(AT_ONCE));

    while written < room && begun.elapsed() < LONGEST {
        let bytes = held.part(AT_ONCE);

        for (block, number) in bytes.chunks_mut(ALIGNED).zip(written..) {
            block[..8].copy_from_slice(&number.to_le_bytes());
        }

        file.write_all_at(bytes, written)?;
        fdatasync(&file)?;
        written += AT_ONCE as u64;
        speed.writes_at = Some(written as f64 / begun.elapsed().as_secs_f64().max(1e-9));

        if !told(&speed) {
            break;
        }
    }

    Ok(speed)
}

fn nameless_file_in(folder: &Path) -> io::Result<File> {
    const FOR_THE_PERSON_ALONE: Mode = Mode::from_raw_mode(0o600);

    let wanted = OFlags::WRONLY | OFlags::CLOEXEC;

    for straight in [OFlags::DIRECT, OFlags::empty()] {
        let opened = open(
            folder,
            wanted | straight | OFlags::TMPFILE,
            FOR_THE_PERSON_ALONE,
        );

        if let Ok(file) = opened {
            return Ok(file.into());
        }
    }

    let named = folder.join(format!(".vde-speed-{}", process::id()));
    let made = |straight| {
        open(
            &named,
            wanted | straight | OFlags::CREATE | OFlags::EXCL,
            FOR_THE_PERSON_ALONE,
        )
    };
    let file = match made(OFlags::DIRECT) {
        Err(Errno::INVAL | Errno::OPNOTSUPP) => {
            let _ = fs::remove_file(&named);

            made(OFlags::empty())?
        }

        made => made?,
    };

    fs::remove_file(&named)?;
    Ok(file.into())
}

fn fills_with_what_cannot_be_squeezed(bytes: &mut [u8]) {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;

    for word in bytes.chunks_mut(8) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        word.copy_from_slice(&state.to_le_bytes()[..word.len()]);
    }
}

fn measured(device: &File, size: u64, told: &dyn Fn(&Speed) -> bool) -> std::io::Result<Speed> {
    const SPOTS: u64 = 100;
    const A_SPOT: usize = 8 << 20;
    const LONGEST: Duration = Duration::from_secs(12);

    let mut held = Aligned::of(A_SPOT);

    let mut speed = Speed {
        answers_after: Some(answers_after(device, size, &mut held)?),
        ..Speed::default()
    };

    let begun = Instant::now();
    let a_spot = aligned(size).min(A_SPOT as u64) as usize;
    let last = size.saturating_sub(a_spot as u64);
    let mut spot = 0;

    while spot < SPOTS && a_spot > 0 {
        let at = aligned(last / (SPOTS - 1) * spot);
        let reads = Instant::now();

        device.read_exact_at(held.part(a_spot), at)?;

        let took = reads.elapsed().max(Duration::from_nanos(1));

        speed.reads.push(Spot {
            at: spot as f32 / (SPOTS - 1) as f32,
            bytes_a_second: a_spot as f64 / took.as_secs_f64(),
        });

        if !told(&speed) {
            return Ok(speed);
        }

        spot += steps_for(begun.elapsed(), spot + 1, SPOTS, LONGEST);
    }

    Ok(speed)
}

fn steps_for(gone: Duration, done: u64, of: u64, longest: Duration) -> u64 {
    let left = longest.saturating_sub(gone).as_secs_f64();
    let takes = gone.as_secs_f64() / done as f64;

    let fits = (left / takes.max(f64::EPSILON)).max(1.0);

    (((of - done.min(of)) as f64 / fits).ceil() as u64).max(1)
}

fn answers_after(device: &File, size: u64, held: &mut Aligned) -> std::io::Result<Duration> {
    const TIMES: u32 = 100;
    const STEP: u64 = 0x9e37_79b9_7f4a_7c15;

    let spots = (size / ALIGNED as u64).max(1);
    let mut spot = 0_u64;
    let begun = Instant::now();

    for _ in 0..TIMES {
        spot = spot.wrapping_add(STEP);
        device.read_exact_at(held.part(ALIGNED), spot % spots * ALIGNED as u64)?;
    }

    Ok(begun.elapsed() / TIMES)
}

const fn aligned(at: u64) -> u64 {
    at / ALIGNED as u64 * ALIGNED as u64
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, env, fs, process};

    use super::{Speed, written_in};

    #[test]
    fn how_fast_is_written_is_told_as_it_goes_and_no_file_is_left_behind() {
        let folder = env::temp_dir().join(format!("vde-speed-{}", process::id()));
        let told = Cell::new(0);

        fs::create_dir_all(&folder).unwrap();

        let speed = written_in(&folder, 32 << 20, Speed::default(), &|speed| {
            assert!(speed.writes_at.unwrap() > 0.0);
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);

            told.set(told.get() + 1);
            true
        });

        assert!(speed.unwrap().writes_at.unwrap() > 0.0);
        assert_eq!(told.get(), 4);

        let stopped = written_in(&folder, 32 << 20, Speed::default(), &|_| {
            told.set(told.get() + 1);
            false
        });

        assert!(stopped.is_ok());
        assert_eq!(told.get(), 5);

        fs::remove_dir(&folder).unwrap();
    }
}

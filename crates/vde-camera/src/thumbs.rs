use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::Duration,
};

use vde_core::Picture;

use crate::takes::Sort;

const SIDE: u32 = 192;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Small {
    pub picture: Option<Picture>,
    pub lasts: Option<Duration>,
}

#[derive(Debug, Default)]
pub struct Thumbs {
    asked: RefCell<HashSet<PathBuf>>,
    known: RefCell<HashMap<PathBuf, Small>>,
    wants: RefCell<Option<Sender<PathBuf>>>,
}

impl Thumbs {
    pub fn begin(&self, told: impl Fn(PathBuf, Small) -> bool + Send + 'static) {
        let (wants, wanted) = channel();

        *self.wants.borrow_mut() = Some(wants);
        thread::spawn(move || works(&wanted, &told));
    }

    pub fn wanted(&self, path: &Path) -> Small {
        if let Some(small) = self.known.borrow().get(path) {
            return small.clone();
        }

        if let Some(wants) = self.wants.borrow().as_ref()
            && self.asked.borrow_mut().insert(path.to_path_buf())
        {
            let _ = wants.send(path.to_path_buf());
        }

        Small::default()
    }

    pub fn learns(&self, path: PathBuf, small: Small) {
        if self.asked.borrow().contains(&path) {
            self.known.borrow_mut().insert(path, small);
        }
    }

    #[cfg(test)]
    pub fn knows(&self, path: PathBuf, small: Small) {
        self.asked.borrow_mut().insert(path.clone());
        self.known.borrow_mut().insert(path, small);
    }

    pub fn forgets(&self) {
        self.asked.borrow_mut().clear();
        self.known.borrow_mut().clear();
    }
}

fn works(wanted: &Receiver<PathBuf>, told: &impl Fn(PathBuf, Small) -> bool) {
    while let Ok(first) = wanted.recv() {
        let mut waiting: Vec<PathBuf> = [first].into_iter().chain(wanted.try_iter()).collect();

        while let Some(path) = waiting.pop() {
            let small = small_of(&path);

            if !told(path, small) {
                return;
            }

            waiting.extend(wanted.try_iter());
        }
    }
}

fn small_of(path: &Path) -> Small {
    match Sort::of(path) {
        Some(Sort::Photo) => Small {
            picture: vde_picture::preview(path, SIDE, false)
                .ok()
                .map(Picture::from),
            lasts: None,
        },

        Some(Sort::Film) => Small {
            picture: still_of_a_film(path, SIDE),
            lasts: length_of_a_film(path),
        },

        None => Small::default(),
    }
}

pub fn still_of_a_film(path: &Path, side: u32) -> Option<Picture> {
    let changed = |path: &Path| fs::metadata(path).and_then(|about| about.modified()).ok();
    let filmed = changed(path)?;

    vde_work::pictures_kept_by_others(path, side)
        .iter()
        .filter(|kept| changed(kept).is_some_and(|kept| kept >= filmed))
        .find_map(|kept| vde_picture::preview(kept, side, false).ok())
        .map(Picture::from)
}

pub fn length_of_a_film(path: &Path) -> Option<Duration> {
    let mut file = File::open(path).ok()?;

    let ends = file.metadata().ok()?.len();

    let (from, to) = part_within(&mut file, (0, ends), *b"moov")?;

    let (from, to) = part_within(&mut file, (from, to), *b"mvhd")?;

    let mut head = [0; 32];

    let length = usize::try_from(to - from).ok()?.min(head.len());

    file.seek(SeekFrom::Start(from)).ok()?;
    file.read_exact(head.get_mut(..length)?).ok()?;

    let long = |at: usize| Some(u32::from_be_bytes(head.get(at..at + 4)?.try_into().ok()?));
    let (ticks, lasts) = if head[0] == 1 {
        (long(20)?, u64::from(long(24)?) << 32 | u64::from(long(28)?))
    } else {
        (long(12)?, u64::from(long(16)?))
    };

    (ticks > 0 && lasts > 0)
        .then(|| Duration::try_from_secs_f64(lasts as f64 / f64::from(ticks)).ok())
        .flatten()
}

fn part_within(file: &mut File, (from, to): (u64, u64), name: [u8; 4]) -> Option<(u64, u64)> {
    const MOST: usize = 4096;
    const HEAD: u64 = 8;
    const LONG_HEAD: u64 = 16;

    let mut at = from;

    for _ in 0..MOST {
        let mut head = [0; HEAD as usize];

        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut head).ok()?;

        let [a, b, c, d, named @ ..] = head;

        let (length, taken) = match u32::from_be_bytes([a, b, c, d]) {
            0 => (to.checked_sub(at)?, HEAD),

            1 => {
                let mut long = [0; HEAD as usize];

                file.read_exact(&mut long).ok()?;
                (u64::from_be_bytes(long), LONG_HEAD)
            }

            length => (u64::from(length), HEAD),
        };
        let ends = at.checked_add(length)?;

        if length < taken || ends > to {
            return None;
        }

        if named == name {
            return Some((at + taken, ends));
        }

        at = ends;
    }

    None
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        env, fs,
        path::{Path, PathBuf},
        process,
        sync::mpsc::channel,
        time::Duration,
    };

    use super::{Small, Thumbs, length_of_a_film};

    fn boxed(name: [u8; 4], inner: &[u8]) -> Vec<u8> {
        [&(inner.len() as u32 + 8).to_be_bytes(), &name[..], inner].concat()
    }

    fn film(head: &[u8]) -> Vec<u8> {
        [
            boxed(*b"ftyp", b"isom"),
            boxed(*b"moov", &boxed(*b"mvhd", head)),
        ]
        .concat()
    }

    #[test]
    fn how_long_a_film_lasts_is_read_from_its_head_in_both_ways_it_is_written() {
        let path = env::temp_dir().join(format!("vde-camera-lasts-{}", process::id()));
        let short = [
            [0; 12].as_slice(),
            &1000_u32.to_be_bytes(),
            &42_000_u32.to_be_bytes(),
        ]
        .concat();
        let long = [
            [1].as_slice(),
            &[0; 19],
            &600_u32.to_be_bytes(),
            &(600_u64 * 75).to_be_bytes(),
        ]
        .concat();

        for (head, seconds) in [(short, 42), (long, 75)] {
            fs::write(&path, film(&head)).unwrap();

            assert_eq!(length_of_a_film(&path), Some(Duration::from_secs(seconds)));
        }

        fs::write(&path, b"no film").unwrap();

        assert_eq!(length_of_a_film(&path), None);

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_small_picture_is_asked_for_once_and_told_when_it_is_there() {
        let thumbs = Thumbs::default();
        let (tells, told) = channel();
        let path = PathBuf::from("/nowhere/a.jpg");
        let has_come = Cell::new(0);

        thumbs.begin(move |path, small| tells.send((path, small)).is_ok());

        for _ in 0..3 {
            assert_eq!(thumbs.wanted(&path), Small::default());
        }

        let (read, small) = told.recv_timeout(Duration::from_secs(20)).unwrap();

        assert_eq!(read, path);

        thumbs.learns(read, small);
        has_come.set(has_come.get() + told.try_iter().count());

        assert_eq!(has_come.get(), 0);

        let lasting = Small {
            lasts: Some(Duration::from_secs(3)),
            ..Small::default()
        };

        thumbs.knows(Path::new("/nowhere/b.mp4").to_path_buf(), lasting.clone());

        assert_eq!(thumbs.wanted(Path::new("/nowhere/b.mp4")), lasting);
    }
}

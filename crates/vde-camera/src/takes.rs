use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    ops::Deref,
    path::{Path, PathBuf},
    time::SystemTime,
};

use jiff::ZonedDateTime;
use vde_core::{Picture, Pixels, Written};
use vde_picture::Format;
use vde_programs::own_folder;

use crate::{
    error::{Error, Result},
    words,
};

pub const THUMB_WIDE: i32 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Photo,
    Film,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Take {
    pub path: PathBuf,
    pub sort: Sort,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    pub photos: PathBuf,
    pub films: PathBuf,
}

impl Sort {
    pub const fn ending(self) -> &'static str {
        match self {
            Self::Photo => "jpg",
            Self::Film => "mp4",
        }
    }

    pub fn of(path: &Path) -> Option<Self> {
        let ending = path.extension()?.to_str()?.to_ascii_lowercase();

        match ending.as_str() {
            "jpg" | "jpeg" | "png" | "webp" => Some(Self::Photo),
            "mp4" => Some(Self::Film),
            _ => None,
        }
    }
}

impl Take {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }
}

impl Folders {
    pub fn of_the_person() -> Option<Self> {
        const OURS: &str = "Camera";

        Some(Self {
            photos: own_folder("XDG_PICTURES_DIR", "Pictures")?.join(OURS),
            films: own_folder("XDG_VIDEOS_DIR", "Videos")?.join(OURS),
        })
    }

    pub fn of(&self, sort: Sort) -> &Path {
        match sort {
            Sort::Photo => &self.photos,
            Sort::Film => &self.films,
        }
    }

    pub fn takes(&self) -> Vec<Take> {
        let mut found: Vec<(SystemTime, Take)> = [Sort::Photo, Sort::Film]
            .into_iter()
            .flat_map(|sort| {
                fs::read_dir(self.of(sort))
                    .into_iter()
                    .flatten()
                    .filter_map(move |entry| {
                        let entry = entry.ok()?;
                        let path = entry.path();
                        let is_hidden = entry.file_name().to_string_lossy().starts_with('.');
                        let told = entry.metadata().ok()?;

                        (!is_hidden && told.is_file() && Sort::of(&path) == Some(sort))
                            .then(|| Some((told.modified().ok()?, Take { path, sort })))?
                    })
            })
            .collect();

        found.sort_by(|(one_at, one), (other_at, other)| {
            one_at.cmp(other_at).then_with(|| one.path.cmp(&other.path))
        });
        found.into_iter().map(|(_, take)| take).collect()
    }

    pub fn free_path(&self, sort: Sort, when: &ZonedDateTime) -> Result<PathBuf> {
        const MOST_IN_A_MINUTE: u32 = 10_000;

        let folder = self.of(sort);

        fs::create_dir_all(folder).map_err(|source| Error::NotWritten {
            path: folder.to_path_buf(),
            source,
        })?;

        let date = when.strftime("%Y-%m-%d").to_string();
        let time = when.strftime("%H.%M").to_string();

        let name = match sort {
            Sort::Photo => words::photo_name(&date, &time),
            Sort::Film => words::film_name(&date, &time),
        };

        (1..MOST_IN_A_MINUTE)
            .map(|number| match number {
                1 => folder.join(format!("{name}.{}", sort.ending())),
                _ => folder.join(format!("{name} {number}.{}", sort.ending())),
            })
            .find(|path| !path.exists())
            .ok_or_else(|| Error::NoName {
                folder: folder.to_path_buf(),
            })
    }

    fn kept_free(&self, sort: Sort, when: &ZonedDateTime) -> Result<PathBuf> {
        loop {
            let path = self.free_path(sort, when)?;

            match fs::File::create_new(&path) {
                Ok(_) => return Ok(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(source) => return Err(Error::NotWritten { path, source }),
            }
        }
    }

    pub fn keep_photo(&self, pixels: &Pixels, when: &ZonedDateTime) -> Result<PathBuf> {
        let bytes = Format::Jpeg.encoded(pixels)?;
        let path = self.kept_free(Sort::Photo, when)?;
        let beside = being_taken(&path);

        let written = fs::File::create(&beside)
            .and_then(|mut file| file.write_all(&bytes).and_then(|()| file.sync_all()))
            .and_then(|()| fs::rename(&beside, &path));

        match written {
            Ok(()) => Ok(path),

            Err(source) => {
                let _ = fs::remove_file(&beside);
                let _ = fs::remove_file(&path);

                Err(Error::NotWritten { path, source })
            }
        }
    }
}

fn being_taken(path: &Path) -> PathBuf {
    let mut name = OsString::from(".");

    name.push(path.file_name().unwrap_or_default());
    name.push(".being-taken");
    path.with_file_name(name)
}

pub fn made_small<Held: Deref<Target = [u8]>>(pixels: &Pixels<Held>) -> Picture {
    no_wider_than(THUMB_WIDE, pixels)
}

pub fn no_wider_than<Held: Deref<Target = [u8]>>(wide: i32, pixels: &Pixels<Held>) -> Picture {
    let mut small = pixels.copied();

    while small.size.width > wide {
        small = small.halved();
    }

    Picture::written_in(
        Pixels {
            size: small.size,
            bytes: small.bytes.into(),
        },
        Written::default(),
    )
}

pub fn room_in(folder: &Path) -> Result<u64> {
    let there = folder
        .ancestors()
        .find(|folder| folder.is_dir())
        .unwrap_or(folder);
    let told = rustix::fs::statvfs(there).map_err(|errno| Error::NotRead {
        path: there.to_path_buf(),
        source: io::Error::from(errno),
    })?;

    Ok(told.f_bavail.saturating_mul(told.f_frsize))
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        env, fs,
        path::PathBuf,
        process, thread,
        time::{Duration, SystemTime},
    };

    use jiff::civil::date;
    use vde_core::{Pixels, Size};

    use super::{Folders, Sort, Take, room_in};

    fn scratch(name: &str) -> (PathBuf, Folders) {
        let folder = env::temp_dir().join(format!("vde-camera-{name}-{}", process::id()));
        let folders = Folders {
            photos: folder.join("Pictures/Camera"),
            films: folder.join("Videos/Camera"),
        };

        (folder, folders)
    }

    #[test]
    fn a_photo_is_named_by_when_it_was_taken_and_takes_nobody_s_place() {
        let (folder, folders) = scratch("named");
        let when = date(2026, 12, 31).at(14, 52, 30, 0).in_tz("UTC").unwrap();
        let pixels = Pixels {
            size: Size {
                width: 8,
                height: 8,
            },
            bytes: [10, 20, 30, 255].repeat(64),
        };

        let first = folders.keep_photo(&pixels, &when).unwrap();
        let second = folders.keep_photo(&pixels, &when).unwrap();

        assert_eq!(first, folders.photos.join("Photo 2026-12-31 14.52.jpg"));
        assert_eq!(second, folders.photos.join("Photo 2026-12-31 14.52 2.jpg"));
        assert!(fs::read(&first).unwrap().starts_with(b"\xff\xd8\xff"));
        assert_eq!(folders.takes().len(), 2);

        let at_once: HashSet<PathBuf> = thread::scope(|scope| {
            let taken: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| folders.keep_photo(&pixels, &when).unwrap()))
                .collect();

            taken
                .into_iter()
                .map(|taken| taken.join().unwrap())
                .collect()
        });

        assert_eq!(at_once.len(), 8);
        assert_eq!(folders.takes().len(), 10);
        assert_eq!(fs::read_dir(&folders.photos).unwrap().count(), 10);
        assert!(room_in(&folders.films).unwrap() > 0);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_was_taken_is_listed_oldest_first_and_what_is_something_else_is_left_out() {
        let (folder, folders) = scratch("listed");
        let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);

        for (sort, name, seconds) in [
            (Sort::Photo, "b.jpg", 30),
            (Sort::Film, "a.mp4", 20),
            (Sort::Photo, "c.PNG", 10),
            (Sort::Photo, ".being-taken.jpg", 5),
            (Sort::Photo, "notes.txt", 5),
            (Sort::Photo, "film.mp4", 5),
        ] {
            fs::create_dir_all(folders.of(sort)).unwrap();

            let file = fs::File::create(folders.of(sort).join(name)).unwrap();

            file.set_modified(at(seconds)).unwrap();
        }

        let found: Vec<String> = folders.takes().iter().map(Take::name).collect();

        assert_eq!(found, ["c.PNG", "a.mp4", "b.jpg"]);

        fs::remove_dir_all(folder).unwrap();
    }
}

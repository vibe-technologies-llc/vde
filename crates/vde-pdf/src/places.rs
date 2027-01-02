use std::{
    ffi::OsStr,
    fs::{self, OpenOptions, Permissions},
    io::{self, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

use jiff::{Timestamp, ZonedDateTime};
use parking_lot::Mutex;
use vde_core::Picture;
use vde_dates::Dates;
use vde_programs::{Dress, Mimes, Shelf};
use vde_toolkit::{
    config::{self, Settings},
    theme::Appearance,
};
use vde_work::{name_of, saved};

use crate::{
    covers::{self, CoverKey},
    error::{Error, Result},
    layout::Anchor,
    words,
};

const MOST_FILES: usize = 400;
const MOST_SHOWN: usize = 12;
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Left {
    pub at: i64,
    pub anchor: Anchor,
    pub zoom: Option<f64>,
    pub pages: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    files: Vec<(PathBuf, Left)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lately {
    pub path: PathBuf,
    pub name: String,
    pub title: String,
    pub folder: String,
    pub when: String,
    pub page: u32,
    pub pages: u32,
    pub cover: Option<Picture>,
    pub picture: Option<Picture>,
    pub left: Left,
}

impl Left {
    pub fn now(anchor: Anchor, zoom: Option<f64>, pages: u32) -> Self {
        Self {
            at: Timestamp::now().as_second(),
            anchor,
            zoom,
            pages,
        }
    }

    fn read(said: &str) -> Option<Self> {
        let mut parts = said.split(' ');

        let at = parts.next()?.parse().ok()?;
        let page = parts.next()?.parse().ok()?;

        let number = |token: Option<&str>| {
            token
                .and_then(|part| part.parse::<f64>().ok())
                .filter(|number| number.is_finite())
        };

        let across = number(parts.next())?;
        let down = number(parts.next())?;

        let fifth = parts.next();
        let sixth = parts.next();

        let zoom = match fifth {
            Some("-") | None => None,
            token => number(token).filter(|zoom| *zoom > 0.0),
        };
        let pages = sixth.and_then(|part| part.parse().ok()).unwrap_or(0);

        Some(Self {
            at,
            anchor: Anchor { page, across, down },
            zoom,
            pages,
        })
    }

    fn written(&self) -> String {
        let Self {
            at,
            anchor: Anchor { page, across, down },
            zoom,
            pages,
        } = self;
        let zoom = zoom.map_or_else(|| "-".to_owned(), |zoom| format!("{zoom:.4}"));

        format!("{at} {page} {across:.5} {down:.5} {zoom} {pages}")
    }
}

impl Places {
    pub fn place() -> Option<PathBuf> {
        config::state_file("vde/pdf-places")
    }

    pub fn load_from(place: &Path) -> Self {
        let written = fs::read(place).unwrap_or_default();
        let files = written
            .split(|byte| *byte == b'\n')
            .filter_map(|line| {
                let tab = line.iter().position(|byte| *byte == b'\t')?;
                let left = Left::read(str::from_utf8(&line[..tab]).ok()?)?;
                let path = PathBuf::from(OsStr::from_bytes(&line[tab + 1..]));

                path.is_absolute().then_some((path, left))
            })
            .take(MOST_FILES)
            .collect();

        Self { files }
    }

    pub fn of(&self, path: &Path) -> Option<Left> {
        self.files
            .iter()
            .find(|(known, _)| known == path)
            .map(|(_, left)| *left)
    }

    pub fn remember(&mut self, path: &Path, left: Left) {
        if path.as_os_str().as_bytes().contains(&b'\n') {
            return;
        }

        self.files.retain(|(known, _)| known != path);
        self.files.insert(0, (path.to_path_buf(), left));
        self.files.truncate(MOST_FILES);
    }

    pub fn forget(&mut self, path: &Path) {
        self.files.retain(|(known, _)| known != path);
    }

    fn save_to(&self, place: &Path) -> Result<()> {
        if let Some(folder) = place.parent() {
            fs::create_dir_all(folder).map_err(|source| Error::PlaceNotKept { source })?;
        }

        kept_to_oneself(place).map_err(|source| Error::PlaceNotKept { source })?;
        saved(place, None, |into: &mut dyn Write| {
            for (path, left) in &self.files {
                write!(into, "{}\t", left.written())?;
                into.write_all(path.as_os_str().as_bytes())?;
                into.write_all(b"\n")?;
            }

            Ok(())
        })
        .map_err(|source| Error::PlaceNotWritten { source })?;
        Ok(())
    }
}

pub fn keep(place: &Path, left: &[(PathBuf, Left)]) -> Result<()> {
    let _alone = ONE_AT_A_TIME.lock();
    let mut places = Places::load_from(place);

    for (path, left) in left {
        places.remember(path, *left);
    }

    places.save_to(place)
}

pub fn remove(place: &Path, path: &Path) -> Result<()> {
    let _alone = ONE_AT_A_TIME.lock();
    let mut places = Places::load_from(place);

    places.forget(path);
    places.save_to(place)
}

pub fn title_of(name: &str) -> String {
    let trimmed = name
        .strip_suffix(".pdf")
        .or_else(|| name.strip_suffix(".PDF"))
        .unwrap_or(name);

    if trimmed.is_empty() {
        name.to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub fn lately(place: &Path, covers_at: Option<&Path>) -> Vec<Lately> {
    const SIDE: u32 = 48;
    const PDF: &str = "application/pdf";

    let settings = Settings::load().unwrap_or_default();
    let dates = Dates::of_the_person(settings.time.hours);
    let now = ZonedDateTime::now();
    let mut shelf = Shelf::default();

    let icons = shelf.icons(&Dress {
        theme: settings.icons.theme.clone(),
        folders: None,
        is_on_dark: settings.appearance == Appearance::Dark,
        accent: Some(settings.accent_on_dark()),
    });
    let picture = Mimes::load()
        .icons_of(PDF)
        .iter()
        .find_map(|name| icons.drawn(name, SIDE));
    let mut files = Places::load_from(place).files;

    files.sort_by_key(|(_, left)| -left.at);
    files
        .into_iter()
        .filter_map(|(path, left)| {
            let key = CoverKey::of_path(&path)?;
            let cover = covers_at.and_then(|folder| covers::load(folder, &key));
            let name = name_of(&path);
            let title = title_of(&name);

            Some(Lately {
                folder: folder_told(&path, std::env::home_dir().as_deref()),
                when: when(left.at, &now, &dates),
                page: left.anchor.page,
                pages: left.pages,
                cover,
                picture: picture.clone(),
                name,
                title,
                path,
                left,
            })
        })
        .take(MOST_SHOWN)
        .collect()
}

fn kept_to_oneself(place: &Path) -> io::Result<()> {
    const ONLY_THE_OWNER: u32 = 0o600;

    let file = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(ONLY_THE_OWNER)
        .open(place)?;

    file.set_permissions(Permissions::from_mode(ONLY_THE_OWNER))
}

fn folder_told(path: &Path, home: Option<&Path>) -> String {
    let folder = path.parent().unwrap_or(path);

    match home.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(below) if below.as_os_str().is_empty() => "~".to_owned(),
        Some(below) => format!("~/{}", below.display()),
        None => folder.display().to_string(),
    }
}

fn when(at: i64, now: &ZonedDateTime, dates: &Dates) -> String {
    let Ok(at) = Timestamp::from_second(at) else {
        return String::new();
    };
    let at = at.to_zoned_datetime(now.time_zone().clone());
    let time = dates.time(at.time());

    if at.date() == now.date() {
        words::today_at(time)
    } else if Some(at.date()) == now.date().yesterday().ok() {
        words::yesterday_at(time)
    } else if at.date().year() == now.year() {
        dates.day_in_short(at.date())
    } else {
        dates.date_in_short(at.date())
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use super::{Left, Places, keep, remove};
    use crate::layout::Anchor;

    fn left(at: i64, page: u32, zoom: Option<f64>, pages: u32) -> Left {
        Left {
            at,
            anchor: Anchor {
                page,
                across: 0.5,
                down: 0.25,
            },
            zoom,
            pages,
        }
    }

    #[test]
    fn the_place_a_file_was_left_at_is_found_again() {
        let folder = env::temp_dir().join(format!("vde-pdf-places-{}", process::id()));
        let place = folder.join("vde/pdf-places");
        let odd = PathBuf::from("/lake/a\ttab and space.pdf");
        let plain = PathBuf::from("/lake/map.pdf");

        keep(&place, &[(odd.clone(), left(5, 7, Some(1.25), 340))]).unwrap();
        keep(&place, &[(plain.clone(), left(6, 2, None, 12))]).unwrap();
        keep(&place, &[(PathBuf::from("/a\nb"), left(6, 2, None, 1))]).unwrap();

        let places = Places::load_from(&place);

        assert_eq!(places.of(&odd), Some(left(5, 7, Some(1.25), 340)));
        assert_eq!(places.of(&plain), Some(left(6, 2, None, 12)));
        assert_eq!(places.files.len(), 2);

        remove(&place, &plain).unwrap();

        let after = Places::load_from(&place);

        assert_eq!(after.of(&plain), None);
        assert_eq!(after.files.len(), 1);

        fs::write(
            &place,
            "10 3 0.25 0.5\t/lake/old.pdf\n11 4 0.5 0.25 1.5\t/lake/oldz.pdf\n",
        )
        .unwrap();

        let legacy = Places::load_from(&place);

        assert_eq!(
            legacy.of(PathBuf::from("/lake/old.pdf").as_path()),
            Some(Left {
                at: 10,
                anchor: Anchor {
                    page: 3,
                    across: 0.25,
                    down: 0.5,
                },
                zoom: None,
                pages: 0,
            })
        );
        assert_eq!(
            legacy.of(PathBuf::from("/lake/oldz.pdf").as_path()),
            Some(left(11, 4, Some(1.5), 0))
        );

        fs::write(&place, "no number\t/a\n1 NaN 0 0\t/b\n1 2 inf 0\t/c\n").unwrap();

        assert_eq!(Places::load_from(&place), Places::default());

        fs::remove_dir_all(&folder).unwrap();
    }
}

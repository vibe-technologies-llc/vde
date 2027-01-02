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
    error::{Error, Result},
    layout::Anchor,
    words,
};

const MOST_FILES: usize = 400;
const MOST_SHOWN: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Left {
    pub at: i64,
    pub anchor: Anchor,
    pub zoom: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    files: Vec<(PathBuf, Left)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lately {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub when: String,
    pub picture: Option<Picture>,
}

impl Left {
    pub fn now(anchor: Anchor, zoom: Option<f64>) -> Self {
        Self {
            at: Timestamp::now().as_second(),
            anchor,
            zoom,
        }
    }

    fn read(said: &str) -> Option<Self> {
        let mut parts = said.split(' ');

        let at = parts.next()?.parse().ok()?;
        let page = parts.next()?.parse().ok()?;

        let mut number = || {
            parts
                .next()
                .and_then(|part| part.parse::<f64>().ok())
                .filter(|number| number.is_finite())
        };

        let (across, down) = (number()?, number()?);

        Some(Self {
            at,
            anchor: Anchor { page, across, down },
            zoom: number().filter(|zoom| *zoom > 0.0),
        })
    }

    fn written(&self) -> String {
        let Self {
            at,
            anchor: Anchor { page, across, down },
            zoom,
        } = self;
        let zoom = zoom.map(|zoom| format!(" {zoom:.4}")).unwrap_or_default();

        format!("{at} {page} {across:.5} {down:.5}{zoom}")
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
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    let _alone = ONE_AT_A_TIME.lock();
    let mut places = Places::load_from(place);

    for (path, left) in left {
        places.remember(path, *left);
    }

    places.save_to(place)
}

pub fn lately(place: &Path) -> Vec<Lately> {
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
        .filter(|(path, _)| path.is_file())
        .take(MOST_SHOWN)
        .map(|(path, left)| Lately {
            name: name_of(&path),
            folder: folder_told(&path, std::env::home_dir().as_deref()),
            when: when(left.at, &now, &dates),
            picture: picture.clone(),
            path,
        })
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

    use super::{Left, Places, keep};
    use crate::layout::Anchor;

    fn left(at: i64, page: u32, zoom: Option<f64>) -> Left {
        Left {
            at,
            anchor: Anchor {
                page,
                across: 0.5,
                down: 0.25,
            },
            zoom,
        }
    }

    #[test]
    fn the_place_a_file_was_left_at_is_found_again() {
        let folder = env::temp_dir().join(format!("vde-pdf-places-{}", process::id()));
        let place = folder.join("vde/pdf-places");
        let odd = PathBuf::from("/lake/a\ttab and space.pdf");
        let plain = PathBuf::from("/lake/map.pdf");

        keep(&place, &[(odd.clone(), left(5, 7, Some(1.25)))]).unwrap();
        keep(&place, &[(plain.clone(), left(6, 2, None))]).unwrap();
        keep(&place, &[(PathBuf::from("/a\nb"), left(6, 2, None))]).unwrap();

        let places = Places::load_from(&place);

        assert_eq!(places.of(&odd), Some(left(5, 7, Some(1.25))));
        assert_eq!(places.of(&plain), Some(left(6, 2, None)));
        assert_eq!(places.files.len(), 2);

        fs::write(&place, "no number\t/a\n1 NaN 0 0\t/b\n1 2 inf 0\t/c\n").unwrap();

        assert_eq!(Places::load_from(&place), Places::default());

        fs::remove_dir_all(&folder).unwrap();
    }
}

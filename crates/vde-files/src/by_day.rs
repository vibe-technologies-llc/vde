use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use jiff::{
    Timestamp,
    civil::{Date, DateTime},
    tz::TimeZone,
};
use parking_lot::Mutex;
use vde_dates::Dates;
use vde_toolkit::{
    Day,
    config::{self, Arranged, Sorted},
};
use vde_work::{Entry, Folder};

use crate::words;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fact {
    taken: Option<DateTime>,
    shape: f32,
}

#[derive(Debug, Default)]
pub struct Shots {
    known: Mutex<HashMap<PathBuf, (i64, Fact)>>,
    looked_through: Mutex<HashSet<PathBuf>>,
}

#[derive(Clone, Debug)]
pub struct ByDay {
    pub shots: Arc<Shots>,
    pub dates: Dates,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Days {
    pub days: Vec<Day>,
    pub shapes: Arc<[f32]>,
    pub moments: Arc<[DateTime]>,
}

impl PartialEq for ByDay {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shots, &other.shots)
    }
}

impl Days {
    #[must_use]
    pub fn keeping(&self, kept: &[bool]) -> Self {
        let mut before = 0;

        let days = self
            .days
            .iter()
            .filter_map(|day| {
                let of_the_day = &kept[before..before + day.count];

                before += day.count;

                let count = of_the_day.iter().filter(|stays| **stays).count();

                (count > 0).then(|| Day {
                    name: day.name.clone(),
                    count,
                })
            })
            .collect();

        Self {
            days,
            shapes: only(&self.shapes, kept),
            moments: only(&self.moments, kept),
        }
    }
}

impl Fact {
    const USUAL_SHAPE: f32 = 1.5;
    const SHAPE_OF_A_SIGN: f32 = 1.0;

    fn read(path: &Path) -> Self {
        let Ok(shot) = vde_picture::shot(path) else {
            return Self {
                taken: None,
                shape: Self::SHAPE_OF_A_SIGN,
            };
        };
        let taken = shot.taken.as_ref().and_then(|taken| {
            DateTime::new(
                i16::try_from(taken.year).ok()?,
                i8::try_from(taken.month).ok()?,
                i8::try_from(taken.day).ok()?,
                i8::try_from(taken.hour).ok()?,
                i8::try_from(taken.minute).ok()?,
                0,
                0,
            )
            .ok()
        });
        let shape = shot
            .size
            .filter(|(wide, tall)| *wide > 0 && *tall > 0)
            .map_or(Self::SHAPE_OF_A_SIGN, |(wide, tall)| {
                wide as f32 / tall as f32
            });

        Self { taken, shape }
    }
}

impl Shots {
    fn of(&self, path: &Path, changed: i64) -> Option<Fact> {
        self.known
            .lock()
            .get(path)
            .filter(|(when, _)| *when == changed)
            .map(|(_, fact)| *fact)
    }

    pub fn begins_with(&self, folder: &Path) -> bool {
        self.looked_through.lock().insert(folder.to_path_buf())
    }

    pub fn is_done_with(&self, folder: &Path) {
        self.looked_through.lock().remove(folder);
    }

    pub fn unknown_of(&self, folder: &Folder, order: &[usize]) -> Vec<(PathBuf, i64)> {
        order
            .iter()
            .map(|at| &folder.entries[*at])
            .filter(|entry| is_a_picture(entry))
            .map(|entry| (folder.path.join(&entry.name), entry.changed))
            .filter(|(path, changed)| self.of(path, *changed).is_none())
            .collect()
    }

    pub fn learn(&self, (path, changed): (PathBuf, i64)) {
        let fact = Fact::read(&path);

        self.known.lock().insert(path, (changed, fact));
    }
}

impl ByDay {
    pub fn is_wanted(by: &config::Files) -> bool {
        by.groups_photos_by_day
            && by.arranged == Arranged::Grid
            && matches!(by.sorted, Sorted::Name | Sorted::Changed | Sorted::Created)
    }

    pub fn order(
        &self,
        folder: &Folder,
        by: &config::Files,
        order: &[usize],
    ) -> Option<(Vec<usize>, Days)> {
        if !holds_mostly_pictures(folder, order) {
            return None;
        }

        let zone = TimeZone::system();
        let this_year = zone.to_datetime(Timestamp::now()).year();
        let mut placed: Vec<(usize, Option<DateTime>, f32)> = order
            .iter()
            .map(|at| {
                let entry = &folder.entries[*at];

                if entry.is_folder {
                    return (*at, None, Fact::SHAPE_OF_A_SIGN);
                }

                let fact = is_a_picture(entry)
                    .then(|| self.shots.of(&folder.path.join(&entry.name), entry.changed));
                let shape = fact.map_or(Fact::SHAPE_OF_A_SIGN, |fact| {
                    fact.map_or(Fact::USUAL_SHAPE, |fact| fact.shape)
                });
                let taken = fact
                    .flatten()
                    .and_then(|fact| fact.taken)
                    .unwrap_or_else(|| changed_at(entry, &zone));

                (*at, Some(taken), shape)
            })
            .collect();

        let day = |moment: &Option<DateTime>| moment.map(DateTime::date);

        if by.is_falling {
            placed.sort_by_key(|(_, moment, _)| (moment.is_some(), Reverse(*moment)));
        } else {
            placed.sort_by_key(|(_, moment, _)| *moment);
        }

        let days = placed
            .chunk_by(|(_, one, _), (_, other, _)| day(one) == day(other))
            .map(|chunk| Day {
                name: day(&chunk[0].1).map_or_else(
                    || words::group_folders().to_owned(),
                    |date| self.name_of(date, this_year),
                ),
                count: chunk.len(),
            })
            .collect();

        Some((
            placed.iter().map(|(at, ..)| *at).collect(),
            Days {
                days,
                shapes: placed.iter().map(|(.., shape)| *shape).collect(),
                moments: placed
                    .iter()
                    .map(|(_, moment, _)| moment.unwrap_or_default())
                    .collect(),
            },
        ))
    }

    fn name_of(&self, date: Date, this_year: i16) -> String {
        if date.year() == this_year {
            self.dates.day(date)
        } else {
            self.dates.date(date)
        }
    }
}

fn only<T: Copy>(all: &[T], kept: &[bool]) -> Arc<[T]> {
    all.iter()
        .zip(kept)
        .filter(|(_, stays)| **stays)
        .map(|(one, _)| *one)
        .collect()
}

fn changed_at(entry: &Entry, zone: &TimeZone) -> DateTime {
    Timestamp::from_second(entry.changed)
        .map(|moment| zone.to_datetime(moment))
        .unwrap_or_default()
}

fn is_a_picture(entry: &Entry) -> bool {
    !entry.is_folder && entry.kind.starts_with("image/") && entry.kind != "image/svg+xml"
}

fn holds_mostly_pictures(folder: &Folder, order: &[usize]) -> bool {
    const LEAST: usize = 3;

    let files = order
        .iter()
        .map(|at| &folder.entries[*at])
        .filter(|entry| !entry.is_folder);
    let (pictures, whole) = files.fold((0, 0), |(pictures, whole), entry| {
        (pictures + usize::from(is_a_picture(entry)), whole + 1)
    });

    pictures >= LEAST && pictures * 10 >= whole * 7
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, sync::Arc};

    use jiff::{civil::date, tz::TimeZone};
    use vde_dates::Dates;
    use vde_programs::Mimes;
    use vde_toolkit::config::{Arranged, Files, Sorted};
    use vde_work::{Entry, Folder};

    use super::{ByDay, Fact, Shots};

    const DAY: i64 = 86_400;

    fn by_day() -> ByDay {
        ByDay {
            shots: Arc::new(Shots::default()),
            dates: Dates::default(),
        }
    }

    fn noon(day: i64) -> i64 {
        date(2001, 5, 1)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(TimeZone::system())
            .unwrap()
            .timestamp()
            .as_second()
            + day * DAY
    }

    fn album(entries: &[(&str, &str, i64)]) -> Folder {
        Folder {
            path: PathBuf::from("/photos"),
            entries: entries
                .iter()
                .map(|(name, kind, changed)| {
                    let mut entry = Entry::new(name.into(), None, false, &Mimes::default());

                    entry.kind = (*kind).to_owned();
                    entry.is_folder = kind.is_empty();
                    entry.changed = *changed;
                    entry
                })
                .collect(),
            ..Folder::default()
        }
    }

    const JPEG: &str = "image/jpeg";

    #[test]
    fn pictures_lie_by_the_day_they_were_taken_and_folders_before_them() {
        let folder = album(&[
            ("c.jpg", JPEG, noon(2)),
            ("old", "", noon(9)),
            ("a.jpg", JPEG, noon(1)),
            ("b.jpg", JPEG, noon(2) - 60),
            ("copied.jpg", JPEG, noon(7)),
        ]);
        let by_day = by_day();

        by_day.shots.known.lock().insert(
            PathBuf::from("/photos/copied.jpg"),
            (
                noon(7),
                Fact {
                    taken: Some(date(2001, 5, 2).at(8, 0, 0, 0)),
                    shape: 0.75,
                },
            ),
        );

        let (order, days) = by_day
            .order(&folder, &Files::default(), &[0, 1, 2, 3, 4])
            .unwrap();
        let counts: Vec<usize> = days.days.iter().map(|day| day.count).collect();

        assert_eq!(order, [1, 4, 2, 3, 0]);
        assert_eq!(counts, [1, 2, 2]);
        assert!((days.shapes[1] - 0.75).abs() < f32::EPSILON);

        let falling = Files {
            is_falling: true,
            ..Files::default()
        };
        let (order, _) = by_day.order(&folder, &falling, &[0, 1, 2, 3, 4]).unwrap();

        assert_eq!(order, [1, 0, 3, 2, 4]);
    }

    #[test]
    fn a_folder_of_other_files_is_no_album() {
        let folder = album(&[
            ("a.jpg", JPEG, 0),
            ("b.jpg", JPEG, 0),
            ("c.jpg", JPEG, 0),
            ("d.txt", "text/plain", 0),
            ("e.txt", "text/plain", 0),
        ]);

        assert!(
            by_day()
                .order(&folder, &Files::default(), &[0, 1, 2, 3, 4])
                .is_none()
        );
    }

    #[test]
    fn photos_lie_by_day_among_icons_that_are_sorted_by_name_or_date() {
        let usual = Files::default();

        assert!(ByDay::is_wanted(&usual));
        assert!(!ByDay::is_wanted(&Files {
            arranged: Arranged::List,
            ..usual.clone()
        }));
        assert!(!ByDay::is_wanted(&Files {
            sorted: Sorted::Size,
            ..usual.clone()
        }));
        assert!(!ByDay::is_wanted(&Files {
            groups_photos_by_day: false,
            ..usual
        }));
    }
}

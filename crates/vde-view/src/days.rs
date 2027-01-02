use std::{
    cmp::Reverse,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use jiff::{
    Timestamp,
    civil::{Date, DateTime},
    tz::TimeZone,
};
use parking_lot::Mutex;
use vde_core::Size;
use vde_dates::Dates;
use vde_toolkit::{
    Day,
    config::{self, Sorted},
};

use crate::{folder::Listed, words};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Known {
    pub taken: Option<DateTime>,
    pub size: Option<Size>,
}

#[derive(Debug, Default)]
pub struct Shots(Mutex<HashMap<PathBuf, (i64, Known)>>);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Days {
    pub days: Vec<Day>,
    pub shapes: Arc<[f32]>,
    pub moments: Arc<[DateTime]>,
}

impl Known {
    const USUAL_SHAPE: f32 = 1.5;

    fn read(path: &Path) -> Self {
        let Ok(shot) = vde_picture::shot(path) else {
            return Self::default();
        };
        let length = |side: u32| i32::try_from(side).ok().filter(|side| *side > 0);

        Self {
            taken: shot.taken.as_ref().and_then(|taken| {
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
            }),
            size: shot.size.and_then(|(wide, tall)| {
                Some(Size {
                    width: length(wide)?,
                    height: length(tall)?,
                })
            }),
        }
    }

    fn shape(&self) -> f32 {
        self.size.map_or(Self::USUAL_SHAPE, |size| {
            size.width as f32 / size.height as f32
        })
    }
}

impl Shots {
    pub fn of(&self, path: &Path) -> Option<Known> {
        self.0.lock().get(path).map(|(_, known)| *known)
    }

    fn knows(&self, listed: &Listed) -> bool {
        self.0
            .lock()
            .get(&listed.path)
            .is_some_and(|(changed, _)| *changed == listed.changed)
    }

    pub fn read_all(&self, all: &[Listed], until: Option<Duration>) -> bool {
        let begun = Instant::now();

        for listed in all {
            if self.knows(listed) {
                continue;
            }

            if until.is_some_and(|until| begun.elapsed() > until) {
                return false;
            }

            let known = Known::read(&listed.path);

            self.0
                .lock()
                .insert(listed.path.clone(), (listed.changed, known));
        }

        true
    }
}

impl Days {
    pub fn span(&self, dates: &Dates) -> Option<String> {
        let (first, last) = (
            self.moments.iter().min()?.date(),
            self.moments.iter().max()?.date(),
        );
        let this_year = TimeZone::system().to_datetime(Timestamp::now()).year();
        let name = |date| name_of(date, this_year, dates);

        Some(if first == last {
            name(first)
        } else {
            words::from_to(name(first), name(last))
        })
    }
}

pub fn laid_by_day(
    all: Vec<Listed>,
    shots: &Shots,
    by: &config::Files,
    dates: &Dates,
) -> (Vec<Listed>, Days) {
    let zone = TimeZone::system();
    let this_year = zone.to_datetime(Timestamp::now()).year();
    let goes_by_day = by.groups_photos_by_day
        && matches!(by.sorted, Sorted::Name | Sorted::Changed | Sorted::Created);

    let mut placed: Vec<(Listed, DateTime, f32)> = all
        .into_iter()
        .map(|listed| {
            let known = shots.of(&listed.path).unwrap_or_default();
            let moment = known.taken.unwrap_or_else(|| {
                Timestamp::from_second(listed.changed)
                    .map(|moment| zone.to_datetime(moment))
                    .unwrap_or_default()
            });

            (listed, moment, known.shape())
        })
        .collect();

    if goes_by_day && by.is_falling {
        placed.sort_by_key(|(_, moment, _)| Reverse(*moment));
    } else if goes_by_day {
        placed.sort_by_key(|(_, moment, _)| *moment);
    }

    let days = if goes_by_day {
        placed
            .chunk_by(|(_, one, _), (_, other, _)| one.date() == other.date())
            .map(|chunk| Day {
                name: name_of(chunk[0].1.date(), this_year, dates),
                count: chunk.len(),
            })
            .collect()
    } else {
        vec![Day {
            name: words::all_images().to_owned(),
            count: placed.len(),
        }]
    };

    let days = Days {
        days,
        shapes: placed.iter().map(|(.., shape)| *shape).collect(),
        moments: placed.iter().map(|(_, moment, _)| *moment).collect(),
    };

    (
        placed.into_iter().map(|(listed, ..)| listed).collect(),
        days,
    )
}

fn name_of(date: Date, this_year: i16, dates: &Dates) -> String {
    if date.year() == this_year {
        dates.day(date)
    } else {
        dates.date(date)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use jiff::{civil::date, tz::TimeZone};
    use vde_dates::Dates;
    use vde_toolkit::config::{Files, Sorted};

    use super::{Known, Shots, laid_by_day};
    use crate::folder::Listed;

    fn noon(day: i8) -> i64 {
        date(2001, 5, day)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(TimeZone::system())
            .unwrap()
            .timestamp()
            .as_second()
    }

    fn listed(all: &[(&str, i8)]) -> Vec<Listed> {
        all.iter()
            .map(|(name, day)| Listed {
                path: PathBuf::from(name),
                changed: noon(*day),
            })
            .collect()
    }

    fn names(all: &[Listed]) -> Vec<String> {
        all.iter()
            .map(|listed| listed.path.display().to_string())
            .collect()
    }

    #[test]
    fn pictures_lie_by_the_day_they_were_taken_or_else_changed() {
        let shots = Shots::default();

        shots.0.lock().insert(
            PathBuf::from("copied"),
            (
                noon(7),
                Known {
                    taken: Some(date(2001, 5, 1).at(8, 0, 0, 0)),
                    size: Some(vde_core::Size {
                        width: 300,
                        height: 400,
                    }),
                },
            ),
        );

        let all = || listed(&[("a", 2), ("b", 1), ("copied", 7)]);
        let (rising, days) = laid_by_day(all(), &shots, &Files::default(), &Dates::default());

        assert_eq!(names(&rising), ["copied", "b", "a"]);
        assert_eq!(
            days.days.iter().map(|day| day.count).collect::<Vec<_>>(),
            [2, 1]
        );
        assert!((days.shapes[0] - 0.75).abs() < f32::EPSILON);

        let falling = Files {
            is_falling: true,
            ..Files::default()
        };

        assert_eq!(
            names(&laid_by_day(all(), &shots, &falling, &Dates::default()).0),
            ["a", "b", "copied"]
        );
    }

    #[test]
    fn what_is_sorted_by_size_keeps_its_order_and_lies_together() {
        let by = Files {
            sorted: Sorted::Size,
            ..Files::default()
        };
        let all = listed(&[("a", 2), ("b", 1)]);

        let (kept, days) = laid_by_day(all, &Shots::default(), &by, &Dates::default());

        assert_eq!(names(&kept), ["a", "b"]);
        assert_eq!(days.days.len(), 1);
    }
}

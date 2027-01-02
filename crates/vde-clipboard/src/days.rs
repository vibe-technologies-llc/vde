use std::time::SystemTime;

use jiff::{Timestamp, ZonedDateTime, civil::Date};

use crate::{kept::Kept, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Pinned,
    Today,
    Yesterday,
    Earlier,
}

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pinned => words::pinned(),
            Self::Today => words::today(),
            Self::Yesterday => words::yesterday(),
            Self::Earlier => words::earlier(),
        }
    }

    fn of_the_day(day: Date, today: Date) -> Self {
        if day >= today {
            Self::Today
        } else if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
            Self::Yesterday
        } else {
            Self::Earlier
        }
    }
}

pub fn by_day<'a>(latest_first: impl Iterator<Item = &'a Kept>, now: &ZonedDateTime) -> Vec<Group> {
    let today = now.date();
    let day_of = |since: SystemTime| {
        Timestamp::try_from(since).map_or(today, |since| {
            since.to_zoned_datetime(now.time_zone().clone()).date()
        })
    };

    latest_first
        .scan(Group::Today, |last, kept| {
            if let Some(since) = kept.copied_at {
                *last = Group::of_the_day(day_of(since), today).max(*last);
            }

            Some(*last)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use jiff::{SignedDuration, ZonedDateTime, civil::date, tz::TimeZone};

    use super::{Group, by_day};
    use crate::kept::{Kept, tests::text};

    fn now() -> ZonedDateTime {
        date(2027, 1, 2)
            .at(0, 30, 0, 0)
            .to_zoned_datetime(TimeZone::fixed(jiff::tz::offset(2)))
            .unwrap()
    }

    fn copied_hours_ago(hours: Option<i64>) -> Kept {
        Kept {
            copied_at: hours.map(|hours| {
                let since = now()
                    .checked_sub(SignedDuration::from_hours(hours))
                    .unwrap()
                    .timestamp();

                SystemTime::UNIX_EPOCH + Duration::from_secs(since.as_second() as u64)
            }),
            ..Kept::of(text("one"))
        }
    }

    fn grouped(hours: &[Option<i64>]) -> Vec<Group> {
        let kept: Vec<Kept> = hours.iter().copied().map(copied_hours_ago).collect();

        by_day(kept.iter(), &now())
    }

    #[test]
    fn a_day_ends_at_midnight_where_the_person_is_and_not_after_a_day_of_hours() {
        assert_eq!(
            grouped(&[Some(0), Some(1), Some(24), Some(25), Some(400)]),
            [
                Group::Today,
                Group::Yesterday,
                Group::Yesterday,
                Group::Earlier,
                Group::Earlier,
            ]
        );
    }

    #[test]
    fn each_day_is_one_group_also_where_it_is_not_known_when_something_was_copied() {
        assert_eq!(
            grouped(&[None, Some(1), None, Some(0), Some(-3)]),
            [
                Group::Today,
                Group::Yesterday,
                Group::Yesterday,
                Group::Yesterday,
                Group::Yesterday,
            ]
        );
    }
}

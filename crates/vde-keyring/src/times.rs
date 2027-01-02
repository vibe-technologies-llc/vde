use jiff::{
    Timestamp, ToSpan, ZonedDateTime,
    civil::{Date, Time},
    tz::TimeZone,
};
use vde_dates::Dates;
use vde_vault::Day as Counted;
use vde_words::common;

use crate::words;

#[derive(Clone, Debug)]
pub struct Times {
    pub dates: Dates,
    pub now: ZonedDateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Day {
    Today,
    Yesterday,
    Other(Date),
}

impl Default for Times {
    fn default() -> Self {
        Self {
            dates: Dates::default(),
            now: Timestamp::UNIX_EPOCH.to_zoned_datetime(TimeZone::UTC),
        }
    }
}

impl Times {
    fn zoned(&self, at: u64) -> ZonedDateTime {
        let second = i64::try_from(at).unwrap_or(i64::MAX);

        Timestamp::from_second(second)
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .to_zoned_datetime(self.now.time_zone().clone())
    }

    fn day_of(&self, date: Date) -> Day {
        let today = self.now.date();

        if date == today {
            Day::Today
        } else if Some(date) == today.yesterday().ok() {
            Day::Yesterday
        } else {
            Day::Other(date)
        }
    }

    pub fn short(&self, date: Date) -> String {
        const HALF_A_YEAR: i64 = 183 * 24;

        let ago = self.now.date().duration_since(date).as_hours();

        if date.year() == self.now.year() || (0..=HALF_A_YEAR).contains(&ago) {
            self.dates.day_and_month_in_short(date)
        } else {
            self.dates.date_in_short(date)
        }
    }

    pub fn date(&self, at: u64) -> Date {
        self.zoned(at).date()
    }

    pub fn clock(&self, at: u64) -> String {
        self.dates.time(self.zoned(at).time())
    }

    pub fn widest_clock(&self) -> f32 {
        const A_LETTER: f32 = 7.6;
        const LATE: Time = Time::constant(22, 58, 0, 0);

        self.dates.time(LATE).chars().count() as f32 * A_LETTER
    }

    pub fn today(&self) -> Counted {
        const HOURS_OF_A_DAY: i64 = 24;

        let since = self.now.date().duration_since(date_of(Counted(0)));

        Counted(u32::try_from(since.as_hours() / HOURS_OF_A_DAY).unwrap_or_default())
    }

    pub fn read_line(&self, at: Option<u64>) -> String {
        let Some(at) = at else {
            return words::not_read_yet().to_owned();
        };
        let time = self.clock(at);

        match self.day_of(self.date(at)) {
            Day::Today => words::read_today(time),
            Day::Yesterday => words::read_yesterday(time),
            Day::Other(date) => words::read_at(self.short(date), time),
        }
    }

    pub fn day(&self, at: u64) -> String {
        self.short(self.date(at))
    }

    pub fn heading(&self, date: Date) -> String {
        match self.day_of(date) {
            Day::Today => common::today().to_owned(),
            Day::Yesterday => common::yesterday().to_owned(),
            Day::Other(date) if date.year() == self.now.year() => self.dates.day(date),
            Day::Other(date) => self.dates.date(date),
        }
    }
}

pub fn date_of(day: Counted) -> Date {
    Date::constant(1970, 1, 1).saturating_add(i64::from(day.0).days())
}

#[cfg(test)]
mod tests {
    use jiff::{Timestamp, tz::TimeZone};

    use super::{Times, date_of};

    #[test]
    fn what_happened_today_yesterday_and_longer_ago_is_told_apart() {
        let now: Timestamp = "2026-08-14T12:00:00Z".parse().unwrap();
        let times = Times {
            now: now.to_zoned_datetime(TimeZone::UTC),
            ..Times::default()
        };
        let at = |time: &str| time.parse::<Timestamp>().unwrap().as_second() as u64;

        assert_eq!(
            times.read_line(Some(at("2026-08-14T09:14:00Z"))),
            "Read today, 09:14"
        );
        assert_eq!(
            times.read_line(Some(at("2026-07-06T16:30:00Z"))),
            "Read 6 Jul, 16:30"
        );
        assert_eq!(date_of(times.today()), times.now.date());
        assert_eq!(times.day(at("2026-07-06T16:30:00Z")), "6 Jul");
        assert_eq!(times.day(at("2025-01-03T16:30:00Z")), "3 Jan 2025");
        assert_eq!(times.day(at("2026-02-16T16:30:00Z")), "16 Feb");
        assert_eq!(times.read_line(None), "Never read");
    }
}

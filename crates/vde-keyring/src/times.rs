use jiff::{Timestamp, ZonedDateTime, civil::Date, tz::TimeZone};
use vde_dates::Dates;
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

    fn short(&self, date: Date) -> String {
        if date.year() == self.now.year() {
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

    pub fn when(&self, at: u64) -> String {
        let time = self.clock(at);
        let date = self.date(at);

        match self.day_of(date) {
            Day::Today => words::today_at(time),
            Day::Yesterday => words::yesterday_at(time),
            Day::Other(date) => words::day_at(self.short(date), time),
        }
    }

    pub fn read_line(&self, at: Option<u64>) -> String {
        let Some(at) = at else {
            return words::not_read_yet().to_owned();
        };
        let time = self.clock(at);

        match self.day_of(self.date(at)) {
            Day::Today => words::read_today(time),
            Day::Yesterday => words::read_yesterday(time),
            Day::Other(date) => words::read_at(words::day_at(self.short(date), time)),
        }
    }

    pub fn with_a_comma(&self, at: u64) -> String {
        let time = self.clock(at);

        match self.day_of(self.date(at)) {
            Day::Today => words::today_comma(time),
            Day::Yesterday => words::yesterday_comma(time),
            Day::Other(date) => words::day_comma(self.short(date), time),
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

#[cfg(test)]
mod tests {
    use jiff::{Timestamp, tz::TimeZone};

    use super::Times;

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
            "Last read today at 09:14"
        );
        assert_eq!(times.when(at("2026-08-13T16:30:00Z")), "yesterday at 16:30");
        assert_eq!(times.day(at("2026-07-06T16:30:00Z")), "6 Jul");
        assert_eq!(times.day(at("2025-01-03T16:30:00Z")), "3 Jan 2025");
        assert_eq!(times.read_line(None), "Never read");
    }
}

use jiff::{Timestamp, ZonedDateTime};
use vde_dates::Dates;
use vde_words::common;

use crate::words;

pub fn counted(items: usize) -> String {
    match items {
        0 => common::empty().to_owned(),
        items => common::items(items as u64),
    }
}

pub fn dated(second: i64, now: &ZonedDateTime, dates: &Dates) -> String {
    let Ok(then) = Timestamp::from_second(second) else {
        return String::new();
    };
    let then = then.to_zoned_datetime(now.time_zone().clone());
    let (day, time) = (then.date(), dates.time(then.time()));

    if day == now.date() {
        words::today_at(time)
    } else if Some(day) == now.date().yesterday().ok() {
        words::yesterday_at(time)
    } else {
        words::date_at(dates.date_in_full(day), time)
    }
}

pub fn when(second: i64, now: &ZonedDateTime, dates: &Dates) -> String {
    let Ok(then) = Timestamp::from_second(second) else {
        return String::new();
    };
    let then = then.to_zoned_datetime(now.time_zone().clone());
    let (day, time) = (then.date(), dates.time(then.time()));

    if day == now.date() {
        words::today_at(time)
    } else if Some(day) == now.date().yesterday().ok() {
        words::yesterday_at(time)
    } else if day.year() == now.year() {
        words::short_date_at(dates.day_and_month_in_short(day), time)
    } else {
        dates.date_in_short(day)
    }
}

pub fn briefly(second: i64, now: &ZonedDateTime, dates: &Dates) -> String {
    let Ok(then) = Timestamp::from_second(second) else {
        return String::new();
    };
    let then = then.to_zoned_datetime(now.time_zone().clone());
    let day = then.date();

    if day == now.date() {
        dates.time(then.time())
    } else if Some(day) == now.date().yesterday().ok() {
        words::yesterday().to_owned()
    } else if day.year() == now.year() {
        dates.day_and_month_in_short(day)
    } else {
        dates.date_in_short(day)
    }
}

#[cfg(test)]
mod tests {
    use jiff::{civil::date, tz::TimeZone};
    use vde_dates::Dates;

    use super::{dated, when};

    #[test]
    fn a_day_that_is_not_near_is_told_in_full() {
        let at = |month, day| {
            date(2026, month, day)
                .at(9, 12, 0, 0)
                .to_zoned_datetime(TimeZone::UTC)
                .unwrap()
        };
        let now = at(3, 5);
        let told = |then: jiff::ZonedDateTime| {
            dated(then.timestamp().as_second(), &now, &Dates::default())
        };

        assert_eq!(told(at(3, 5)), "Today, 09:12");
        assert_eq!(told(at(3, 4)), "Yesterday, 09:12");
        assert_eq!(told(at(1, 3)), "3 January 2026, 09:12");
    }

    #[test]
    fn a_time_is_told_as_near_as_it_is() {
        let at = |year, month, day| {
            date(year, month, day)
                .at(14, 3, 0, 0)
                .to_zoned_datetime(TimeZone::UTC)
                .unwrap()
        };
        let now = at(2026, 3, 5);
        let told =
            |then: jiff::ZonedDateTime| when(then.timestamp().as_second(), &now, &Dates::default());

        assert_eq!(told(at(2026, 3, 5)), "Today, 14:03");
        assert_eq!(told(at(2026, 3, 4)), "Yesterday, 14:03");
        assert_eq!(told(at(2026, 1, 9)), "9 Jan 14:03");
        assert_eq!(told(at(2024, 12, 9)), "9 Dec 2024");
    }
}

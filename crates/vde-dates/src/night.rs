use std::{f64::consts::TAU, fs};

use jiff::{Timestamp, ZonedDateTime, civil::Weekday as CivilWeekday, tz::TimeZone};
use vde_config::{Day, NightLight, Notifications, OfDay, QuietHours, Turns, Weekday, When};

use crate::of_day_at;

const LOOKS_AHEAD: i64 = 2 * 24 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub city: String,
    latitude: f64,
    longitude: f64,
}

impl Place {
    pub fn of_the_time_zone() -> Option<Self> {
        Self::of_the_zone(TimeZone::system().iana_name()?)
    }

    pub fn of_the_zone(zone: &str) -> Option<Self> {
        const TABLES: [&str; 2] = [
            "/usr/share/zoneinfo/zone.tab",
            "/usr/share/zoneinfo/zone1970.tab",
        ];

        TABLES
            .iter()
            .find_map(|table| Self::named(zone, &fs::read_to_string(table).ok()?))
    }

    fn named(zone: &str, table: &str) -> Option<Self> {
        let coordinates = table
            .lines()
            .filter(|line| !line.starts_with('#'))
            .find_map(|line| {
                let mut columns = line.split('\t').skip(1);

                let coordinates = columns.next()?;

                (columns.next()? == zone).then_some(coordinates)
            })?;
        let longitude_at = coordinates.rfind(['+', '-'])?;

        let (latitude, longitude) = coordinates.split_at_checked(longitude_at)?;

        Some(Self {
            city: zone.rsplit('/').next()?.replace('_', " "),
            latitude: degrees(latitude, 2)?,
            longitude: degrees(longitude, 3)?,
        })
    }

    pub fn is_dark_at(&self, at: Timestamp) -> bool {
        const SUN_HAS_SET_BELOW: f64 = -0.833;
        const MINUTES_OF_A_DAY: f64 = 1440.0;

        let utc = at.to_zoned_datetime(TimeZone::UTC);
        let minutes = f64::from(utc.hour()) * 60.0 + f64::from(utc.minute());

        let days = f64::from(utc.day_of_year() - 1) + minutes / MINUTES_OF_A_DAY - 0.5;
        let year = TAU * days / 365.0;

        let ahead_of_the_clock = 229.18
            * (0.000_075 + 0.001_868 * year.cos()
                - 0.032_077 * year.sin()
                - 0.014_615 * (2.0 * year).cos()
                - 0.040_849 * (2.0 * year).sin());
        let declination = 0.006_918 - 0.399_912 * year.cos() + 0.070_257 * year.sin()
            - 0.006_758 * (2.0 * year).cos()
            + 0.000_907 * (2.0 * year).sin()
            - 0.002_697 * (3.0 * year).cos()
            + 0.001_48 * (3.0 * year).sin();

        let by_the_sun = minutes + ahead_of_the_clock + 4.0 * self.longitude;
        let from_noon = (by_the_sun / 4.0 - 180.0).to_radians();
        let latitude = self.latitude.to_radians();

        let height = latitude.sin() * declination.sin()
            + latitude.cos() * declination.cos() * from_noon.cos();

        height < SUN_HAS_SET_BELOW.to_radians().sin()
    }
}

pub fn is_warm_at(night_light: &NightLight, place: Option<&Place>, at: &ZonedDateTime) -> bool {
    night_light.is_on
        && match (night_light.when, place) {
            (When::Always, _) => true,
            (When::Sunset, Some(place)) => place.is_dark_at(at.timestamp()),

            (When::Sunset, None) | (When::Hours, _) => {
                of_day_at(at.time()).is_between(night_light.from, night_light.to)
            }
        }
}

pub fn warmth_changes_after(
    night_light: &NightLight,
    place: Option<&Place>,
    at: &ZonedDateTime,
) -> Option<Timestamp> {
    if !night_light.is_on || night_light.when == When::Always {
        return None;
    }

    changes_after(at, |at| is_warm_at(night_light, place, at))
        .or_else(|| minutes_after(at, LOOKS_AHEAD))
}

pub fn is_light_at(day: &Day, place: Option<&Place>, at: &ZonedDateTime) -> bool {
    match (day.when, place) {
        (Turns::Sun, Some(place)) => !place.is_dark_at(at.timestamp()),

        (Turns::Sun, None) | (Turns::Times, _) => {
            of_day_at(at.time()).is_between(day.light_from, day.dark_from)
        }
    }
}

pub fn light_changes_after(
    day: &Day,
    place: Option<&Place>,
    at: &ZonedDateTime,
) -> Option<Timestamp> {
    changes_after(at, |at| is_light_at(day, place, at))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuietSchedule {
    suppressed_until: Option<Timestamp>,
}

impl QuietSchedule {
    pub fn is_quiet(&self, notifications: &Notifications, at: &ZonedDateTime) -> bool {
        notifications.is_quiet
            || (is_quiet_at(&notifications.quiet_hours, at)
                && self
                    .suppressed_until
                    .is_none_or(|until| at.timestamp() >= until))
    }

    pub fn quiet_until(
        &self,
        notifications: &Notifications,
        at: &ZonedDateTime,
    ) -> Option<Timestamp> {
        (!notifications.is_quiet && self.is_quiet(notifications, at))
            .then(|| quiet_hours_change_after(&notifications.quiet_hours, at))
            .flatten()
    }

    pub fn set_by_hand(
        &mut self,
        is_on: bool,
        notifications: &mut Notifications,
        at: &ZonedDateTime,
    ) {
        if is_on {
            notifications.is_quiet = true;
            self.suppressed_until = None;
        } else {
            notifications.is_quiet = false;
            self.suppressed_until = is_quiet_at(&notifications.quiet_hours, at)
                .then(|| quiet_hours_change_after(&notifications.quiet_hours, at))
                .flatten();
        }
    }

    pub fn next_change(
        &self,
        notifications: &Notifications,
        at: &ZonedDateTime,
    ) -> Option<Timestamp> {
        quiet_hours_change_after(&notifications.quiet_hours, at)
    }

    pub fn clear_expired(&mut self, at: Timestamp) {
        if self.suppressed_until.is_some_and(|until| at >= until) {
            self.suppressed_until = None;
        }
    }

    pub fn settings_changed(&mut self, before: &QuietHours, after: &QuietHours) {
        if before != after {
            self.suppressed_until = None;
        }
    }

    pub const fn suppressed_until(&self) -> Option<Timestamp> {
        self.suppressed_until
    }

    pub const fn set_suppressed_until(&mut self, until: Option<Timestamp>) {
        self.suppressed_until = until;
    }
}

pub fn is_quiet_at(hours: &QuietHours, at: &ZonedDateTime) -> bool {
    if !hours.is_on || hours.days.is_empty() || hours.from == hours.until {
        return false;
    }

    let now = of_day_at(at.time());

    if hours.from < hours.until {
        has_day(hours, at.date().weekday()) && now >= hours.from && now < hours.until
    } else if now >= hours.from {
        has_day(hours, at.date().weekday())
    } else if now < hours.until {
        at.date()
            .yesterday()
            .ok()
            .is_some_and(|yesterday| has_day(hours, yesterday.weekday()))
    } else {
        false
    }
}

pub fn quiet_hours_change_after(hours: &QuietHours, at: &ZonedDateTime) -> Option<Timestamp> {
    if !hours.is_on || hours.days.is_empty() || hours.from == hours.until {
        return None;
    }

    let zone = at.time_zone();
    let now = at.timestamp();
    let does_now = is_quiet_at(hours, at);
    let mut candidates = Vec::new();
    let mut date = at.date();

    for _ in 0..=8 {
        for time in [hours.from, hours.until] {
            push_local_candidates(zone, date, time, &mut candidates);
        }

        let Ok(next) = date.tomorrow() else {
            break;
        };

        date = next;
    }

    if let Some(limit) = candidates.iter().copied().max() {
        for transition in zone.following(now) {
            let at = transition.timestamp();

            if at > limit {
                break;
            }

            candidates.push(at);
        }
    }

    candidates.retain(|candidate| *candidate > now);
    candidates.sort_unstable();
    candidates.dedup();

    candidates.into_iter().find(|candidate| {
        is_quiet_at(hours, &candidate.to_zoned_datetime(zone.clone())) != does_now
    })
}

fn push_local_candidates(
    zone: &TimeZone,
    date: jiff::civil::Date,
    time: OfDay,
    candidates: &mut Vec<Timestamp>,
) {
    let dt = date.at(time.hour() as i8, time.minute() as i8, 0, 0);
    let ambiguous = zone.to_ambiguous_timestamp(dt);

    if let Ok(earlier) = ambiguous.earlier() {
        candidates.push(earlier);
    }

    if let Ok(later) = ambiguous.later() {
        candidates.push(later);
    }
}

fn has_day(hours: &QuietHours, weekday: CivilWeekday) -> bool {
    let day = match weekday {
        CivilWeekday::Monday => Weekday::Monday,
        CivilWeekday::Tuesday => Weekday::Tuesday,
        CivilWeekday::Wednesday => Weekday::Wednesday,
        CivilWeekday::Thursday => Weekday::Thursday,
        CivilWeekday::Friday => Weekday::Friday,
        CivilWeekday::Saturday => Weekday::Saturday,
        CivilWeekday::Sunday => Weekday::Sunday,
    };

    hours.days.contains(&day)
}

fn changes_after(at: &ZonedDateTime, holds: impl Fn(&ZonedDateTime) -> bool) -> Option<Timestamp> {
    let does_now = holds(at);

    (1..=LOOKS_AHEAD)
        .filter_map(|ahead| minutes_after(at, ahead))
        .find(|later| holds(&later.to_zoned_datetime(at.time_zone().clone())) != does_now)
}

fn minutes_after(at: &ZonedDateTime, ahead: i64) -> Option<Timestamp> {
    const MINUTE: i64 = 60;

    let this_minute = at.timestamp().as_second().div_euclid(MINUTE) * MINUTE;

    Timestamp::from_second(this_minute + ahead * MINUTE).ok()
}

fn degrees(written: &str, whole_digits: usize) -> Option<f64> {
    let (sign, digits) = written.split_at_checked(1)?;
    let (whole, parts) = digits.split_at_checked(whole_digits)?;
    let part = |from: usize, of: f64| {
        parts
            .get(from..from + 2)
            .map_or(Some(0.0), |part| part.parse::<f64>().ok())
            .map(|part| part / of)
    };

    let degrees = whole.parse::<f64>().ok()? + part(0, 60.0)? + part(2, 3600.0)?;

    Some(if sign == "-" { -degrees } else { degrees })
}

#[cfg(test)]
mod tests {
    use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
    use vde_config::{Day, NightLight, Notifications, OfDay, QuietHours, Turns, Weekday, When};

    use super::{
        Place, QuietSchedule, is_light_at, is_quiet_at, is_warm_at, light_changes_after,
        quiet_hours_change_after, warmth_changes_after,
    };

    const TABLE: &str = "# a table\n\
        IT\t+4154+01229\tEurope/Rome\n\
        SJ\t+7800+01600\tArctic/Longyearbyen\n\
        US\t+404251-0740023\tAmerica/New_York\tEastern\n";

    fn at(written: &str) -> Timestamp {
        written.parse().unwrap()
    }

    fn in_utc(written: &str) -> ZonedDateTime {
        at(written).to_zoned_datetime(TimeZone::UTC)
    }

    fn rome() -> Place {
        Place::named("Europe/Rome", TABLE).unwrap()
    }

    #[test]
    fn the_city_of_a_time_zone_and_where_it_lies_are_read_from_the_table() {
        let new_york = Place::named("America/New_York", TABLE).unwrap();

        assert_eq!(new_york.city, "New York");
        assert!((new_york.latitude - 40.714).abs() < 1e-3);
        assert!((new_york.longitude + 74.006).abs() < 1e-3);
        assert!((rome().latitude - 41.9).abs() < 1e-9);
        assert_eq!(Place::named("Etc/UTC", TABLE), None);
    }

    #[test]
    fn the_sun_sets_over_rome_when_the_almanac_says() {
        for (moment, is_dark) in [
            ("2026-06-21T03:20:00Z", true),
            ("2026-06-21T03:50:00Z", false),
            ("2026-06-21T18:35:00Z", false),
            ("2026-06-21T19:05:00Z", true),
            ("2026-12-21T06:20:00Z", true),
            ("2026-12-21T06:50:00Z", false),
            ("2026-12-21T15:25:00Z", false),
            ("2026-12-21T15:55:00Z", true),
        ] {
            assert_eq!(rome().is_dark_at(at(moment)), is_dark, "{moment}");
        }
    }

    #[test]
    fn a_summer_night_never_comes_far_up_north() {
        let north = Place::named("Arctic/Longyearbyen", TABLE).unwrap();

        for hour in 0..24 {
            assert!(!north.is_dark_at(at(&format!("2026-06-21T{hour:02}:00:00Z"))));
            assert!(north.is_dark_at(at(&format!("2026-12-21T{hour:02}:00:00Z"))));
        }
    }

    #[test]
    fn a_night_light_is_warm_only_while_it_is_on_and_its_time_has_come() {
        let off = NightLight::default();
        let hours = NightLight { is_on: true, ..off };
        let always = NightLight {
            when: When::Always,
            ..hours
        };
        let sunset = NightLight {
            when: When::Sunset,
            ..hours
        };
        let noon = in_utc("2026-12-21T12:00:00Z");
        let dusk = in_utc("2026-12-21T17:00:00Z");

        assert!(!is_warm_at(&off, None, &in_utc("2026-12-21T23:00:00Z")));
        assert!(is_warm_at(&always, None, &noon));
        assert!(!is_warm_at(&hours, None, &dusk));
        assert!(is_warm_at(&sunset, Some(&rome()), &dusk));
        assert!(!is_warm_at(&sunset, Some(&rome()), &noon));
        assert!(!is_warm_at(&sunset, None, &dusk));
    }

    #[test]
    fn the_next_change_is_found_over_midnight_and_at_sunset() {
        let hours = NightLight {
            is_on: true,
            ..NightLight::default()
        };
        let sunset = NightLight {
            when: When::Sunset,
            ..hours
        };
        let changes = |night_light, moment| {
            warmth_changes_after(&night_light, Some(&rome()), &in_utc(moment))
        };

        assert_eq!(
            changes(hours, "2026-12-21T12:34:56Z"),
            Some(at("2026-12-21T20:00:00Z"))
        );
        assert_eq!(
            changes(hours, "2026-12-21T23:00:00Z"),
            Some(at("2026-12-22T07:00:00Z"))
        );

        let sets = changes(sunset, "2026-12-21T12:00:00Z").unwrap();

        assert!(at("2026-12-21T15:25:00Z") < sets && sets < at("2026-12-21T15:55:00Z"));
        assert_eq!(changes(NightLight::default(), "2026-12-21T12:00:00Z"), None);
    }

    #[test]
    fn a_day_is_light_between_its_two_times_or_as_long_as_the_sun_is_up() {
        let times = Day {
            follows: true,
            light_from: OfDay::at(7, 30),
            dark_from: OfDay::at(18, 45),
            ..Day::default()
        };
        let turned = Day {
            light_from: OfDay::at(20, 0),
            dark_from: OfDay::at(4, 0),
            ..times
        };
        let sun = Day {
            when: Turns::Sun,
            ..times
        };
        let is_light = |day: &Day, moment| is_light_at(day, Some(&rome()), &in_utc(moment));

        assert!(!is_light(&times, "2026-06-21T07:29:59Z"));
        assert!(is_light(&times, "2026-06-21T07:30:00Z"));
        assert!(!is_light(&times, "2026-06-21T18:45:00Z"));
        assert!(is_light(&turned, "2026-06-21T23:00:00Z"));
        assert!(!is_light(&turned, "2026-06-21T12:00:00Z"));
        assert!(is_light(&sun, "2026-06-21T05:00:00Z"));
        assert!(!is_light(&sun, "2026-12-21T17:00:00Z"));
        assert!(is_light_at(&sun, None, &in_utc("2026-12-21T17:00:00Z")));
    }

    #[test]
    fn it_is_known_when_the_light_changes_next_unless_the_sun_does_not_move_it() {
        let day = Day {
            dark_from: OfDay::at(18, 45),
            ..Day::default()
        };
        let sun = Day {
            when: Turns::Sun,
            ..day
        };
        let north = Place::named("Arctic/Longyearbyen", TABLE).unwrap();
        let noon = in_utc("2026-06-21T12:00:00Z");

        assert_eq!(
            light_changes_after(&day, None, &noon),
            Some(at("2026-06-21T18:45:00Z"))
        );
        assert_eq!(light_changes_after(&sun, Some(&north), &noon), None);
    }

    #[test]
    fn quiet_hours_cross_midnight_and_follow_the_day_they_begin_on() {
        let friday_night = QuietHours {
            is_on: true,
            from: OfDay::at(22, 0),
            until: OfDay::at(7, 0),
            days: vec![Weekday::Friday],
        };

        assert!(!is_quiet_at(&friday_night, &in_utc("2026-05-01T21:59:00Z")));
        assert!(is_quiet_at(&friday_night, &in_utc("2026-05-01T22:00:00Z")));
        assert!(is_quiet_at(&friday_night, &in_utc("2026-05-02T03:00:00Z")));
        assert!(!is_quiet_at(&friday_night, &in_utc("2026-05-02T07:00:00Z")));
        assert!(!is_quiet_at(&friday_night, &in_utc("2026-05-02T23:00:00Z")));

        assert_eq!(
            quiet_hours_change_after(&friday_night, &in_utc("2026-05-01T12:00:00Z")),
            Some(at("2026-05-01T22:00:00Z"))
        );
        assert_eq!(
            quiet_hours_change_after(&friday_night, &in_utc("2026-05-01T23:00:00Z")),
            Some(at("2026-05-02T07:00:00Z"))
        );
        assert_eq!(
            quiet_hours_change_after(&friday_night, &in_utc("2026-05-02T07:00:00Z")),
            Some(at("2026-05-08T22:00:00Z"))
        );
    }

    #[test]
    fn quiet_hours_handle_summer_time_jumps() {
        let berlin = TimeZone::get("Europe/Berlin").unwrap();
        let hours = QuietHours {
            is_on: true,
            from: OfDay::at(2, 30),
            until: OfDay::at(7, 0),
            days: Weekday::ALL.to_vec(),
        };
        let before_spring = at("2026-03-29T00:30:00Z").to_zoned_datetime(berlin.clone());

        assert!(!is_quiet_at(&hours, &before_spring));
        assert_eq!(
            quiet_hours_change_after(&hours, &before_spring),
            Some(at("2026-03-29T01:00:00Z"))
        );
        assert!(is_quiet_at(
            &hours,
            &at("2026-03-29T01:00:00Z").to_zoned_datetime(berlin)
        ));
    }

    #[test]
    fn turning_do_not_disturb_off_holds_until_quiet_hours_end_and_turning_on_outlives_them() {
        let mut notifications = Notifications {
            quiet_hours: QuietHours {
                is_on: true,
                from: OfDay::at(22, 0),
                until: OfDay::at(7, 0),
                days: Weekday::ALL.to_vec(),
            },
            ..Notifications::default()
        };
        let mut schedule = QuietSchedule::default();

        assert!(schedule.is_quiet(&notifications, &in_utc("2026-05-01T23:00:00Z")));
        assert_eq!(
            schedule.quiet_until(&notifications, &in_utc("2026-05-01T23:00:00Z")),
            Some(at("2026-05-02T07:00:00Z"))
        );

        schedule.set_by_hand(false, &mut notifications, &in_utc("2026-05-01T23:00:00Z"));

        assert!(!notifications.is_quiet);
        assert!(!schedule.is_quiet(&notifications, &in_utc("2026-05-01T23:30:00Z")));
        assert!(!schedule.is_quiet(&notifications, &in_utc("2026-05-02T06:59:00Z")));

        schedule.clear_expired(at("2026-05-02T07:00:00Z"));

        assert!(!schedule.is_quiet(&notifications, &in_utc("2026-05-02T07:00:00Z")));
        assert!(schedule.is_quiet(&notifications, &in_utc("2026-05-02T22:00:00Z")));

        schedule.set_by_hand(true, &mut notifications, &in_utc("2026-05-02T23:00:00Z"));

        assert!(notifications.is_quiet);
        assert_eq!(
            schedule.quiet_until(&notifications, &in_utc("2026-05-02T23:00:00Z")),
            None
        );
        assert!(schedule.is_quiet(&notifications, &in_utc("2026-05-03T08:00:00Z")));
    }

    #[test]
    fn waking_after_a_sleep_reflects_the_new_time_at_once() {
        let notifications = Notifications {
            quiet_hours: QuietHours {
                is_on: true,
                from: OfDay::at(22, 0),
                until: OfDay::at(7, 0),
                days: Weekday::ALL.to_vec(),
            },
            ..Notifications::default()
        };
        let mut schedule = QuietSchedule::default();

        assert!(!schedule.is_quiet(&notifications, &in_utc("2026-05-01T21:00:00Z")));
        assert_eq!(
            schedule.next_change(&notifications, &in_utc("2026-05-01T21:00:00Z")),
            Some(at("2026-05-01T22:00:00Z"))
        );

        let after_sleep = in_utc("2026-05-02T01:30:00Z");

        schedule.clear_expired(after_sleep.timestamp());

        assert!(schedule.is_quiet(&notifications, &after_sleep));
        assert_eq!(
            schedule.next_change(&notifications, &after_sleep),
            Some(at("2026-05-02T07:00:00Z"))
        );

        let woke_in_morning = in_utc("2026-05-02T09:00:00Z");

        schedule.clear_expired(woke_in_morning.timestamp());

        assert!(!schedule.is_quiet(&notifications, &woke_in_morning));
        assert_eq!(
            schedule.next_change(&notifications, &woke_in_morning),
            Some(at("2026-05-02T22:00:00Z"))
        );
    }
}

use jiff::{ZonedDateTime, tz::TimeZone};
use vde_config::{
    Panel,
    taskbar::{ClockShows, DateLook, LetterSize},
};
use vde_dates::Dates;
use vde_toolkit::{Lines, Tone, widgets::Size};

use crate::{is_upright, words};

pub fn clock(taskbar: &Panel, dates: &Dates, now: &ZonedDateTime) -> Lines {
    let look = &taskbar.clock;
    let shows = taskbar.clock_shows();
    let (today, told) = (now.date(), dates.date(now.date()));
    let size = match look.size {
        LetterSize::Small => Size::Small,
        LetterSize::Usual => Size::Plain,
        LetterSize::Large => Size::Large,
    };
    let has_the_time = shows != ClockShows::Date;
    let has_the_date = shows != ClockShows::Time;

    if is_upright(taskbar) {
        return Lines {
            all: upright(dates, now, (has_the_time, has_the_date)),
            are_in_a_row: false,
            size,
            told,
        };
    }

    let date = has_the_date.then(|| match look.date {
        DateLook::Short => dates.day_in_short(today),
        DateLook::WithoutTheWeekday => dates.day_and_month_in_short(today),
        DateLook::Numbers => dates.date_in_numbers(today),
    });
    let week = look
        .has_the_week
        .then(|| words::week_number(today.iso_week_date().week()));
    let elsewhere = look
        .second_zone
        .as_deref()
        .and_then(|zone| time_elsewhere(dates, now, zone));
    let time = has_the_time.then(|| {
        if look.has_seconds {
            dates.time_with_its_seconds(now.time())
        } else {
            dates.time(now.time())
        }
    });
    let tone = if has_the_time {
        Tone::Faint
    } else {
        Tone::Plain
    };

    let all = if look.is_in_two_lines {
        let below: Vec<String> = [week, date].into_iter().flatten().collect();
        let below = (!below.is_empty()).then(|| below.join("  "));

        time.map(|time| (time, Tone::Plain))
            .into_iter()
            .chain(below.map(|below| (below, tone)))
            .chain(elsewhere.map(|time| (time, Tone::Faint)))
            .collect()
    } else {
        [elsewhere, week]
            .into_iter()
            .flatten()
            .map(|text| (text, Tone::Faint))
            .chain(date.map(|date| (date, tone)))
            .chain(time.map(|time| (time, Tone::Plain)))
            .collect()
    };

    Lines {
        all,
        are_in_a_row: !look.is_in_two_lines,
        size,
        told,
    }
}

fn time_elsewhere(dates: &Dates, now: &ZonedDateTime, zone: &str) -> Option<String> {
    let there = now.with_time_zone(TimeZone::get(zone).ok()?);
    let place = zone.rsplit('/').next().unwrap_or(zone).replace('_', " ");

    Some(format!("{place} {}", dates.time(there.time())))
}

fn upright(
    dates: &Dates,
    now: &ZonedDateTime,
    (has_the_time, has_the_date): (bool, bool),
) -> Vec<(String, Tone)> {
    let (hours, minutes, half) = dates.time_in_parts(now.time());

    let time = [hours, minutes]
        .map(|figures| (figures, Tone::Plain))
        .into_iter()
        .chain(half.map(|half| (half.to_owned(), Tone::Faint)))
        .filter(|_| has_the_time);
    let date = dates
        .day_in_two_lines(now.date())
        .map(|line| (line, Tone::Faint))
        .into_iter()
        .filter(|_| has_the_date);

    time.chain(date).collect()
}

#[cfg(test)]
mod tests {
    use jiff::ZonedDateTime;
    use vde_config::{
        Hours, Panel,
        taskbar::{ClockShows, DateLook},
    };
    use vde_core::Edge;
    use vde_dates::Dates;

    use super::clock;

    fn written(taskbar: &Panel) -> Vec<String> {
        let dates = Dates::in_the_region("en_GB.UTF-8", Hours::TwentyFour);
        let now: ZonedDateTime = "2027-01-02T14:32:05[UTC]".parse().unwrap();

        clock(taskbar, &dates, &now)
            .all
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }

    #[test]
    fn a_clock_shows_what_was_chosen_for_it_in_its_order() {
        let mut taskbar = Panel::default();

        assert_eq!(written(&taskbar), ["Sat 2 Jan", "14:32"]);

        taskbar.clock.has_seconds = true;
        taskbar.clock.has_the_week = true;
        taskbar.clock.date = DateLook::WithoutTheWeekday;
        taskbar.clock.second_zone = Some("Asia/Tokyo".to_owned());

        assert_eq!(
            written(&taskbar),
            ["Tokyo 23:32", "Week 53", "2 Jan", "14:32:05"]
        );

        taskbar.clock.shows = Some(ClockShows::Time);
        taskbar.clock.second_zone = None;
        taskbar.clock.has_the_week = false;

        assert_eq!(written(&taskbar), ["14:32:05"]);
    }

    #[test]
    fn a_clock_in_two_lines_has_the_time_first_and_an_upright_one_a_line_for_each() {
        let mut taskbar = Panel::default();

        taskbar.clock.is_in_two_lines = true;

        assert_eq!(written(&taskbar), ["14:32", "Sat 2 Jan"]);

        taskbar.edge = Edge::Left;

        assert_eq!(written(&taskbar)[..2], ["14", "32"]);
    }
}

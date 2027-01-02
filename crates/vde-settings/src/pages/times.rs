use std::rc::Rc;

use jiff::ZonedDateTime;
use vde_config::{OfDay, Settings, Turns};
use vde_dates::Dates;
use vde_toolkit::{Element, Leaf, Stepper, Tone, Typing};

use crate::{
    Message, SettingsApp,
    pages::appearance::{goes_with_the_sun, sun_of_the_day, told_with_the_sun},
    sheet::{Change, Lens, Row, Sheet, field, ticked},
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    LightFrom,
    DarkFrom,
    WarmFrom,
    WarmUntil,
    QuietFrom,
    QuietUntil,
}

impl Moment {
    pub const OF_THE_DAY: [Self; 2] = [Self::LightFrom, Self::DarkFrom];
    const ALL: [Self; 6] = [
        Self::LightFrom,
        Self::DarkFrom,
        Self::WarmFrom,
        Self::WarmUntil,
        Self::QuietFrom,
        Self::QuietUntil,
    ];

    pub fn of_the_leaf(leaf: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|moment| moment.leaf() == leaf)
    }

    pub fn row(self, sheet: &mut Sheet, settings: &Settings) -> Row {
        sheet.stepped(self.name(), self.stepper(settings), self.lens())
    }

    pub fn stepper(self, settings: &Settings) -> Stepper<Message> {
        let lens = self.lens();
        let dates = Dates::of_the_person(settings.time.hours);
        let now = *lens(&mut settings.clone());
        let other = *self.other().lens()(&mut settings.clone());

        Stepper {
            name: self.name().to_owned(),
            text: dates.time_of_day(now),
            leaf: self.leaf(),
            wheeled: Rc::new(move |down| {
                Message::Change(Change::to(lens, stepped(now, -down, other)))
            }),
        }
    }

    pub fn now(self, settings: &Settings) -> OfDay {
        *self.lens()(&mut settings.clone())
    }

    const fn other(self) -> Self {
        match self {
            Self::LightFrom => Self::DarkFrom,
            Self::DarkFrom => Self::LightFrom,
            Self::WarmFrom => Self::WarmUntil,
            Self::WarmUntil => Self::WarmFrom,
            Self::QuietFrom => Self::QuietUntil,
            Self::QuietUntil => Self::QuietFrom,
        }
    }

    pub fn choices(self, app: &SettingsApp, sought: &str) -> Leaf<Message> {
        const WIDE: f32 = 200.0;
        const TALLEST: f32 = 380.0;

        let settings = &app.settings;
        let dates = Dates::of_the_person(settings.time.hours);
        let now = self.now(settings);
        let with_the_sun = self.with_the_sun(app).filter(|_| sought.is_empty());
        let goes_with_the_sun =
            goes_with_the_sun(settings, app.place.as_ref()) && self.is_of_the_day();

        let offered = offered(&dates, now, sought);
        let take = |time| Message::Take(self.taken(app, time));
        let first = offered.first().copied().filter(|_| !sought.is_empty());

        let options = if offered.is_empty() {
            Element::prose(
                words::times_written_as(dates.time_of_day(OfDay::at(19, 30))),
                Tone::Faint,
            )
        } else {
            let options = with_the_sun
                .map(|told| {
                    ticked(
                        told,
                        goes_with_the_sun,
                        Message::Take(with_the_sun_from_now()),
                    )
                })
                .into_iter()
                .chain(offered.into_iter().map(|time| {
                    ticked(
                        dates.time_of_day(time),
                        time == now && !goes_with_the_sun,
                        take(time),
                    )
                }))
                .collect();

            Element::scrolled("options", Element::column(options))
        };
        let typed = Element::Typing(Typing {
            takes_the_keys: true,
            entered: first.map(take),
            ..field(
                "sought in the leaf",
                sought,
                words::times_typed(),
                Message::SeekInTheLeaf,
            )
        });

        Leaf {
            view: Element::column(vec![typed, options]),
            wide: WIDE,
            tallest: TALLEST,
        }
    }

    const fn is_of_the_day(self) -> bool {
        matches!(self, Self::LightFrom | Self::DarkFrom)
    }

    fn with_the_sun(self, app: &SettingsApp) -> Option<String> {
        let place = app.place.as_ref().filter(|_| self.is_of_the_day())?;

        Some(told_with_the_sun(
            self,
            place,
            &app.settings,
            &ZonedDateTime::now(),
        ))
    }

    fn taken(self, app: &SettingsApp, time: OfDay) -> Change {
        let lens = self.lens();
        let place = app
            .place
            .as_ref()
            .filter(|place| self.is_of_the_day() && goes_with_the_sun(&app.settings, Some(place)));
        let Some(place) = place else {
            return Change::to(lens, time);
        };

        let (rise, set) = sun_of_the_day(place, &ZonedDateTime::now());

        Change::by(move |settings| {
            settings.day.when = Turns::Times;
            settings.day.light_from = rise.unwrap_or(settings.day.light_from);
            settings.day.dark_from = set.unwrap_or(settings.day.dark_from);
            *lens(settings) = time;
        })
    }

    pub const fn leaf(self) -> &'static str {
        match self {
            Self::LightFrom => "light from",
            Self::DarkFrom => "dark from",
            Self::WarmFrom => "warm from",
            Self::WarmUntil => "warm until",
            Self::QuietFrom => "quiet from",
            Self::QuietUntil => "quiet until",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::LightFrom => words::appearance_light_from(),
            Self::DarkFrom => words::appearance_dark_from(),
            Self::WarmFrom | Self::QuietFrom => words::from(),
            Self::WarmUntil | Self::QuietUntil => words::until(),
        }
    }

    fn lens(self) -> impl Lens<OfDay> + Copy {
        move |settings: &mut Settings| match self {
            Self::LightFrom => &mut settings.day.light_from,
            Self::DarkFrom => &mut settings.day.dark_from,
            Self::WarmFrom => &mut settings.night_light.from,
            Self::WarmUntil => &mut settings.night_light.to,
            Self::QuietFrom => &mut settings.notifications.quiet_hours.from,
            Self::QuietUntil => &mut settings.notifications.quiet_hours.until,
        }
    }
}

fn with_the_sun_from_now() -> Change {
    Change::to(|settings: &mut Settings| &mut settings.day.when, Turns::Sun)
}

fn stepped(from: OfDay, quarters: i32, other: OfDay) -> OfDay {
    let is_later = quarters > 0;

    (0..quarters.unsigned_abs()).fold(from, |time, _| {
        let next = next_quarter(time, is_later);

        if next == other {
            next_quarter(next, is_later)
        } else {
            next
        }
    })
}

fn next_quarter(time: OfDay, is_later: bool) -> OfDay {
    const A_DAY: u16 = 24 * 60;
    const A_QUARTER: u16 = 15;

    let past = time.minute() % A_QUARTER;

    if is_later {
        time.later_by(A_QUARTER - past)
    } else {
        let back = if past == 0 { A_QUARTER } else { past };

        time.later_by(A_DAY - back)
    }
}

fn offered(dates: &Dates, now: OfDay, sought: &str) -> Vec<OfDay> {
    const A_DAY: u16 = 24 * 60;
    const APART: u16 = 30;
    const BEFORE: u16 = 2 * 60;
    const QUARTERS: [u16; 4] = [0, 15, 30, 45];

    if sought.trim().is_empty() {
        let first = now.later_by(A_DAY - BEFORE);

        return (0..A_DAY / APART)
            .map(|place| first.later_by(place * APART))
            .collect();
    }

    let read = dates.read_time_of_day(sought);
    let is_an_hour = sought.trim().len() < "7:0".len();

    if is_an_hour {
        read.iter()
            .flat_map(|hour| QUARTERS.map(|minutes| hour.later_by(minutes)))
            .collect()
    } else {
        read
    }
}

#[cfg(test)]
mod tests {
    use vde_config::{Hours, OfDay};
    use vde_dates::Dates;

    use super::{Moment, offered, stepped};

    fn shown(hours: Hours, now: OfDay, sought: &str) -> Vec<String> {
        let dates = Dates::in_the_region("en_GB", hours);

        offered(&dates, now, sought)
            .into_iter()
            .map(|time| dates.time_of_day(time))
            .collect()
    }

    #[test]
    fn the_list_begins_shortly_before_the_time_it_is_now_and_goes_once_around_the_day() {
        let all = shown(Hours::TwentyFour, OfDay::at(1, 10), "");

        assert_eq!(all.len(), 48);
        assert_eq!(
            all[..6],
            ["23:10", "23:40", "00:10", "00:40", "01:10", "01:40"]
        );
        assert_eq!(all[47], "22:40");
    }

    #[test]
    fn any_minute_can_be_typed_and_an_hour_offers_its_quarters() {
        let now = OfDay::at(7, 0);

        assert_eq!(shown(Hours::TwentyFour, now, "7:23"), ["07:23"]);
        assert_eq!(shown(Hours::TwentyFour, now, "1945"), ["19:45"]);
        assert_eq!(
            shown(Hours::TwentyFour, now, "19"),
            ["19:00", "19:15", "19:30", "19:45"]
        );
        assert!(shown(Hours::TwentyFour, now, "25").is_empty());
        assert!(shown(Hours::TwentyFour, now, "soon").is_empty());
    }

    #[test]
    fn a_clock_of_two_halves_offers_both_until_one_is_said() {
        let now = OfDay::at(7, 0);

        assert_eq!(shown(Hours::Twelve, now, "7:20").len(), 2);
        assert_eq!(shown(Hours::Twelve, now, "7:20 pm").len(), 1);
    }

    #[test]
    fn a_step_goes_to_the_next_quarter_of_an_hour_and_round_midnight() {
        let elsewhere = OfDay::at(12, 0);

        assert_eq!(stepped(OfDay::at(7, 23), 1, elsewhere), OfDay::at(7, 30));
        assert_eq!(stepped(OfDay::at(7, 23), -1, elsewhere), OfDay::at(7, 15));
        assert_eq!(stepped(OfDay::at(7, 30), 1, elsewhere), OfDay::at(7, 45));
        assert_eq!(stepped(OfDay::at(7, 30), -1, elsewhere), OfDay::at(7, 15));
        assert_eq!(stepped(OfDay::at(23, 50), 1, elsewhere), OfDay::at(0, 0));
        assert_eq!(stepped(OfDay::at(0, 0), -1, elsewhere), OfDay::at(23, 45));
        assert_eq!(stepped(OfDay::at(7, 0), 3, elsewhere), OfDay::at(7, 45));
        assert_eq!(stepped(OfDay::at(7, 0), 0, elsewhere), OfDay::at(7, 0));
    }

    #[test]
    fn a_step_goes_over_the_other_time_so_that_the_two_are_never_made_the_same() {
        let other = OfDay::at(19, 0);

        assert_eq!(stepped(OfDay::at(18, 45), 1, other), OfDay::at(19, 15));
        assert_eq!(stepped(OfDay::at(19, 15), -1, other), OfDay::at(18, 45));
        assert_eq!(stepped(OfDay::at(18, 30), 3, other), OfDay::at(19, 30));
    }

    #[test]
    fn every_moment_is_found_by_its_leaf() {
        for moment in Moment::ALL {
            assert_eq!(Moment::of_the_leaf(moment.leaf()), Some(moment));
        }

        assert_eq!(Moment::of_the_leaf("font"), None);
    }
}

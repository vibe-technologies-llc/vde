mod night;
mod zone;

use jiff::civil::{Date, Time, Weekday};
use pure_rust_locales::{Locale, locale_match};
use vde_config::{Hours, OfDay, WeekBegins};

pub use crate::{
    night::{
        Place, QuietSchedule, is_light_at, is_quiet_at, is_warm_at, light_changes_after,
        quiet_hours_change_after, warmth_changes_after,
    },
    zone::ZoneWatch,
};

type Names = &'static [&'static str];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    DayFirst {
        after_the_day: &'static str,
        between: &'static str,
    },
    MonthFirst,
    YearFirst {
        after_the_year: &'static str,
        after_the_day: &'static str,
    },
    AllOfIt {
        year: &'static str,
        month: &'static str,
        day: &'static str,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Dates {
    days: Names,
    short_days: Names,
    months: Names,
    short_months: Names,
    months_alone: Names,
    halves: Names,
    is_in_halves: bool,
    before_the_minutes: char,
    after_the_weekday: &'static str,
    order: Order,
    begins: Weekday,
}

impl Default for Dates {
    fn default() -> Self {
        Self {
            begins: Weekday::Monday,
            ..Self::in_the_words_of(Locale::en_GB)
        }
    }
}

impl Dates {
    pub fn of_the_person(hours: Hours) -> Self {
        Self::in_the_region(&vde_words::locale_for("LC_TIME"), hours)
    }

    pub fn in_the_region(locale: &str, hours: Hours) -> Self {
        let (whole, variant) = locale
            .split_once('@')
            .map_or((locale, None), |(whole, variant)| (whole, Some(variant)));
        let place = whole.split('.').next().unwrap_or_default();
        let known = variant
            .and_then(|variant| Locale::try_from(format!("{place}@{variant}").as_str()).ok())
            .or_else(|| Locale::try_from(place).ok())
            .filter(|locale| *locale != Locale::POSIX);
        let dates = known.map_or_else(Self::default, Self::in_the_words_of);

        match hours {
            Hours::Language => dates,
            Hours::TwentyFour => Self {
                is_in_halves: false,
                ..dates
            },
            Hours::Twelve => Self {
                is_in_halves: true,
                halves: if dates.halves.iter().any(|half| half.is_empty()) {
                    &["AM", "PM"]
                } else {
                    dates.halves
                },
                ..dates
            },
        }
    }

    fn in_the_words_of(locale: Locale) -> Self {
        const SUNDAY: i64 = 1;

        let months = locale_match!(locale => LC_TIME::MON);
        let time = locale_match!(locale => LC_TIME::T_FMT);
        let first = locale_match!(locale => LC_TIME::FIRST_WEEKDAY).unwrap_or(SUNDAY);
        let name = format!("{locale:?}");
        let language = name.split('_').next().unwrap_or_default();

        Self {
            days: locale_match!(locale => LC_TIME::DAY),
            short_days: locale_match!(locale => LC_TIME::ABDAY),
            months,
            short_months: locale_match!(locale => LC_TIME::ABMON),
            months_alone: locale_match!(locale => LC_TIME::ALT_MON).unwrap_or(months),
            halves: locale_match!(locale => LC_TIME::AM_PM),
            is_in_halves: ["%I", "%l", "%p", "%r"]
                .iter()
                .any(|half| time.contains(half)),
            before_the_minutes: if time.contains("%H.%M") { '.' } else { ':' },
            after_the_weekday: if matches!(language, "en" | "de") {
                ", "
            } else {
                " "
            },
            order: order_of(language, locale_match!(locale => LC_TIME::D_FMT)),
            begins: Weekday::from_sunday_one_offset(first as i8).unwrap_or(Weekday::Monday),
        }
    }

    pub fn time(&self, time: Time) -> String {
        let (hours, minutes, half) = self.time_in_parts(time);
        let between = self.before_the_minutes;

        match half {
            Some(half) => format!("{hours}{between}{minutes} {half}"),
            None => format!("{hours}{between}{minutes}"),
        }
    }

    pub fn time_of_day(&self, time: OfDay) -> String {
        self.time(clock_at(time))
    }

    pub fn read_time_of_day(&self, typed: &str) -> Vec<OfDay> {
        const NOON: u16 = 12;
        const HALF_A_DAY: u16 = NOON * 60;

        let typed = typed.trim();
        let (number, rest) = typed.split_at(
            typed
                .find(|letter: char| !letter.is_ascii_digit())
                .unwrap_or(typed.len()),
        );

        let read = if rest.starts_with([':', self.before_the_minutes]) {
            self.read_time(typed)
        } else {
            let (hour, minutes) = match number.len() {
                0..=2 => (number, "00"),
                digits => number.split_at(digits - 2),
            };

            self.read_time(&format!("{hour}:{minutes}{rest}"))
        };
        let Some(time) = read.map(of_day_at) else {
            return Vec::new();
        };
        let says_no_half = !rest.contains(char::is_alphabetic);

        if self.is_in_halves && says_no_half && (1..=NOON).contains(&time.hour()) {
            vec![time, time.later_by(HALF_A_DAY)]
        } else {
            vec![time]
        }
    }

    pub fn time_in_parts(&self, time: Time) -> (String, String, Option<&'static str>) {
        const NOON: i8 = 12;

        let (hour, minutes) = (time.hour(), format!("{:02}", time.minute()));

        if self.is_in_halves {
            let shown = if hour % NOON == 0 { NOON } else { hour % NOON };
            let half = self.halves[usize::from(hour >= NOON)];

            (shown.to_string(), minutes, Some(half))
        } else {
            (format!("{hour:02}"), minutes, None)
        }
    }

    pub fn read_time(&self, typed: &str) -> Option<Time> {
        const NOON: i8 = 12;

        let typed = typed.trim().to_lowercase();
        let halves = [
            [self.halves[0], "am", "a.m."],
            [self.halves[1], "pm", "p.m."],
        ];

        let (clock, half) = halves
            .iter()
            .enumerate()
            .find_map(|(half, names)| {
                names
                    .iter()
                    .filter(|name| !name.is_empty())
                    .find_map(|name| typed.strip_suffix(&name.to_lowercase()))
                    .map(|clock| (clock.trim_end(), Some(half)))
            })
            .unwrap_or((&typed, None));
        let (hour, minute) = clock.split_once([':', self.before_the_minutes])?;
        let number = |text: &str| {
            let is_written =
                matches!(text.len(), 1 | 2) && text.bytes().all(|b| b.is_ascii_digit());

            is_written.then(|| text.parse::<i8>().ok()).flatten()
        };

        let (hour, minute) = (number(hour)?, number(minute)?);
        let hour = match half {
            Some(half) if (1..=NOON).contains(&hour) => hour % NOON + half as i8 * NOON,
            Some(_) => return None,
            None => hour,
        };

        Time::new(hour, minute, 0, 0).ok()
    }

    pub fn day_in_short(&self, date: Date) -> String {
        format!(
            "{} {}",
            self.short_days[of_the_week(date)],
            self.day_and_month_in_short(date)
        )
    }

    pub fn date_in_numbers(&self, date: Date) -> String {
        let (day, month, year) = (date.day(), date.month(), date.year());

        match self.order {
            Order::DayFirst {
                after_the_day: ".", ..
            } => format!("{day}.{month}.{year}"),
            Order::DayFirst { .. } => format!("{day:02}/{month:02}/{year}"),
            Order::MonthFirst => format!("{month}/{day}/{year}"),

            Order::YearFirst { .. } | Order::AllOfIt { .. } => {
                format!("{year}-{month:02}-{day:02}")
            }
        }
    }

    pub fn time_with_its_seconds(&self, time: Time) -> String {
        let (hours, minutes, half) = self.time_in_parts(time);
        let between = self.before_the_minutes;
        let clock = format!("{hours}{between}{minutes}{between}{:02}", time.second());

        half.map_or_else(|| clock.clone(), |half| format!("{clock} {half}"))
    }

    pub fn day_in_two_lines(&self, date: Date) -> [String; 2] {
        [
            self.short_days[of_the_week(date)].to_owned(),
            date.day().to_string(),
        ]
    }

    pub fn day_and_month_in_short(&self, date: Date) -> String {
        self.day_and_month(date, self.short_months, " ")
    }

    pub fn date_in_full(&self, date: Date) -> String {
        self.with_the_year(date, self.months, self.between())
    }

    pub fn date_in_short(&self, date: Date) -> String {
        self.with_the_year(date, self.short_months, " ")
    }

    pub fn day(&self, date: Date) -> String {
        let between = self.between();
        let day = self.day_and_month(date, self.months, between);

        self.after_its_name(date, &day)
    }

    pub fn date(&self, date: Date) -> String {
        let whole = self.with_the_year(date, self.months, self.between());

        self.after_its_name(date, &whole)
    }

    pub fn month(&self, date: Date) -> String {
        let (month, year) = (self.months_alone[of_the_year(date)], date.year());

        match self.order {
            Order::YearFirst { after_the_year, .. } => format!("{year}{after_the_year} {month}"),
            Order::AllOfIt {
                year: after, month, ..
            } => format!("{year}{after}{}{month}", date.month()),
            _ => format!("{month} {year}"),
        }
    }

    pub fn week(&self) -> [String; 7] {
        const LETTERS: usize = 2;

        let begins = self.begins;

        std::array::from_fn(|day| {
            let day = begins.wrapping_add(day as i8);
            let name = self.short_days[day.to_sunday_zero_offset() as usize];

            name.chars().take(LETTERS).collect()
        })
    }

    pub const fn beginning_on(self, week_begins: WeekBegins) -> Self {
        let Some(begins) = weekday_of(week_begins) else {
            return self;
        };

        Self { begins, ..self }
    }

    pub const fn begins_on(&self) -> Weekday {
        self.begins
    }

    pub fn name_of_the_day(&self, day: Weekday) -> &'static str {
        self.days[day.to_sunday_zero_offset() as usize]
    }

    pub fn short_name_of_the_day(&self, day: Weekday) -> &'static str {
        self.short_days[day.to_sunday_zero_offset() as usize]
    }

    pub fn days_since_the_week_began(&self, date: Date) -> i8 {
        date.weekday().since(self.begins)
    }

    const fn between(&self) -> &'static str {
        match self.order {
            Order::DayFirst { between, .. } => between,
            _ => " ",
        }
    }

    fn after_its_name(&self, date: Date, told: &str) -> String {
        let name = self.days[of_the_week(date)];

        match self.order {
            Order::YearFirst { .. } => format!("{told}, {name}"),
            Order::AllOfIt { .. } => format!("{told} {name}"),
            _ => format!("{name}{}{told}", self.after_the_weekday),
        }
    }

    fn day_and_month(&self, date: Date, months: Names, between: &str) -> String {
        let (day, name) = (date.day(), months[of_the_year(date)].trim());

        match self.order {
            Order::DayFirst { after_the_day, .. } => {
                format!("{day}{after_the_day}{between}{name}")
            }

            Order::MonthFirst => format!("{name} {day}"),
            Order::YearFirst { after_the_day, .. } => format!("{name} {day}{after_the_day}"),
            Order::AllOfIt {
                month, day: after, ..
            } => format!("{}{month}{day}{after}", date.month()),
        }
    }

    fn with_the_year(&self, date: Date, months: Names, between: &str) -> String {
        let (day, year) = (self.day_and_month(date, months, between), date.year());

        match self.order {
            Order::DayFirst { .. } => format!("{day}{between}{year}"),
            Order::MonthFirst => format!("{day}, {year}"),
            Order::YearFirst { after_the_year, .. } => format!("{year}{after_the_year} {day}"),
            Order::AllOfIt { year: after, .. } => format!("{year}{after}{day}"),
        }
    }
}

const fn weekday_of(week_begins: WeekBegins) -> Option<Weekday> {
    match week_begins {
        WeekBegins::Language => None,
        WeekBegins::Monday => Some(Weekday::Monday),
        WeekBegins::Tuesday => Some(Weekday::Tuesday),
        WeekBegins::Wednesday => Some(Weekday::Wednesday),
        WeekBegins::Thursday => Some(Weekday::Thursday),
        WeekBegins::Friday => Some(Weekday::Friday),
        WeekBegins::Saturday => Some(Weekday::Saturday),
        WeekBegins::Sunday => Some(Weekday::Sunday),
    }
}

fn of_the_week(date: Date) -> usize {
    date.weekday().to_sunday_zero_offset() as usize
}

fn of_the_year(date: Date) -> usize {
    (date.month() - 1) as usize
}

fn clock_at(time: OfDay) -> Time {
    Time::constant(time.hour() as i8, time.minute() as i8, 0, 0)
}

fn of_day_at(time: Time) -> OfDay {
    OfDay::at(
        time.hour().unsigned_abs().into(),
        time.minute().unsigned_abs().into(),
    )
}

fn order_of(language: &str, date: &str) -> Order {
    const WITH_A_DOT: [&str; 16] = [
        "de", "da", "nb", "nn", "fi", "et", "lv", "cs", "sk", "sl", "hr", "bs", "sr", "is", "fo",
        "dsb",
    ];
    const WITH_OF: [&str; 5] = ["es", "pt", "gl", "ast", "an"];

    match language {
        "ja" | "zh" | "yue" | "cmn" | "nan" | "lzh" | "hak" => Order::AllOfIt {
            year: "年",
            month: "月",
            day: "日",
        },
        "ko" => Order::AllOfIt {
            year: "년 ",
            month: "월 ",
            day: "일",
        },
        "hu" => Order::YearFirst {
            after_the_year: ".",
            after_the_day: ".",
        },
        "lt" => Order::YearFirst {
            after_the_year: " m.",
            after_the_day: " d.",
        },
        _ if date.starts_with("%m") || date.starts_with("%-m") => Order::MonthFirst,
        "en" if date.starts_with("%Y") => Order::MonthFirst,
        _ => Order::DayFirst {
            after_the_day: if WITH_A_DOT.contains(&language) {
                "."
            } else {
                ""
            },
            between: if WITH_OF.contains(&language) {
                " de "
            } else {
                " "
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Weekday, date, time};
    use vde_config::{Hours, WeekBegins};

    use super::Dates;

    fn of(locale: &str) -> Dates {
        Dates::in_the_region(locale, Hours::Language)
    }

    #[test]
    fn a_date_in_numbers_and_a_time_with_seconds_follow_the_region() {
        let (day, now) = (date(2027, 1, 2), time(14, 5, 9, 0));

        for (locale, numbers, clock) in [
            ("en_GB", "02/01/2027", "14:05:09"),
            ("en_US", "1/2/2027", "2:05:09 PM"),
            ("de_DE", "2.1.2027", "14:05:09"),
            ("ja_JP", "2027-01-02", "14:05:09"),
        ] {
            let dates = of(locale);

            assert_eq!(dates.date_in_numbers(day), numbers, "{locale}");
            assert_eq!(dates.time_with_its_seconds(now), clock, "{locale}");
        }
    }

    #[test]
    fn only_hours_from_one_to_twelve_are_meant_for_both_halves_of_a_day() {
        let dates = of("en_US");
        let read = |typed: &str| {
            dates
                .read_time_of_day(typed)
                .into_iter()
                .map(|time| dates.time_of_day(time))
                .collect::<Vec<_>>()
        };

        assert_eq!(read("0:30"), ["12:30 AM"]);
        assert_eq!(read("7:20"), ["7:20 AM", "7:20 PM"]);
        assert_eq!(read("12:30").len(), 2);
        assert_eq!(read("19:20"), ["7:20 PM"]);
    }

    #[test]
    fn a_day_is_told_as_the_language_writes_it() {
        let day = date(2026, 12, 3);

        for (locale, short, long, month) in [
            (
                "en_GB.UTF-8",
                "Thu 3 Dec",
                "Thursday, 3 December 2026",
                "December 2026",
            ),
            (
                "en_US.UTF-8",
                "Thu Dec 3",
                "Thursday, December 3, 2026",
                "December 2026",
            ),
            (
                "it_IT.UTF-8",
                "gio 3 dic",
                "giovedì 3 dicembre 2026",
                "dicembre 2026",
            ),
            (
                "de_DE@euro",
                "Do 3. Dez",
                "Donnerstag, 3. Dezember 2026",
                "Dezember 2026",
            ),
            (
                "es_ES",
                "jue 3 dic",
                "jueves 3 de diciembre de 2026",
                "diciembre 2026",
            ),
            (
                "pl_PL.UTF-8",
                "czw 3 gru",
                "czwartek 3 grudnia 2026",
                "grudzień 2026",
            ),
            (
                "ja_JP.UTF-8",
                "木 12月3日",
                "2026年12月3日 木曜日",
                "2026年12月",
            ),
            (
                "hu_HU.UTF-8",
                "cs dec 3.",
                "2026. december 3., csütörtök",
                "2026. december",
            ),
            (
                "lt_LT.UTF-8",
                "Kt gruod. 3 d.",
                "2026 m. gruodžio 3 d., Ketvirtadienis",
                "2026 m. gruodis",
            ),
            (
                "sv_SE.UTF-8",
                "tor 3 dec",
                "torsdag 3 december 2026",
                "december 2026",
            ),
        ] {
            let dates = of(locale);

            assert_eq!(dates.day_in_short(day), short);
            assert_eq!(dates.date(day), long);
            assert_eq!(dates.month(day), month);
        }

        let hungarian = of("hu_HU.UTF-8");

        assert_eq!(hungarian.day(day), "december 3., csütörtök");
        assert_eq!(hungarian.date_in_short(day), "2026. dec 3.");

        let lithuanian = of("lt_LT.UTF-8");

        assert_eq!(lithuanian.day(day), "gruodžio 3 d., Ketvirtadienis");
        assert_eq!(lithuanian.date_in_short(day), "2026 m. gruod. 3 d.");
    }

    #[test]
    fn hours_are_counted_as_the_language_or_the_person_does() {
        let (night, noon) = (time(0, 5, 0, 0), time(12, 30, 0, 0));

        assert_eq!(of("it_IT").time(night), "00:05");
        assert_eq!(of("en_US").time(night), "12:05 AM");
        assert_eq!(of("en_US").time(noon), "12:30 PM");
        assert_eq!(of("fi_FI").time(noon), "12.30");

        assert_eq!(
            Dates::in_the_region("it_IT", Hours::Twelve).time(night),
            "12:05 AM"
        );
        assert_eq!(
            Dates::in_the_region("en_US", Hours::TwentyFour).time(night),
            "00:05"
        );
    }

    #[test]
    fn a_time_that_was_typed_is_read_in_either_way_of_counting() {
        let (italian, american) = (of("it_IT"), of("en_US"));

        for (dates, typed, read) in [
            (italian, "14:05", Some(time(14, 5, 0, 0))),
            (italian, " 7:30 ", Some(time(7, 30, 0, 0))),
            (of("fi_FI"), "12.30", Some(time(12, 30, 0, 0))),
            (american, "12:05 AM", Some(time(0, 5, 0, 0))),
            (american, "12:05 pm", Some(time(12, 5, 0, 0))),
            (american, "2:05p.m.", Some(time(14, 5, 0, 0))),
            (american, "14:05", Some(time(14, 5, 0, 0))),
            (american, "13:05 PM", None),
            (italian, "24:00", None),
            (italian, "14", None),
            (italian, "14:5x", None),
            (italian, "", None),
        ] {
            assert_eq!(dates.read_time(typed), read, "{typed}");
        }

        let written = american.time(time(23, 59, 0, 0));

        assert_eq!(american.read_time(&written), Some(time(23, 59, 0, 0)));
    }

    #[test]
    fn a_week_begins_where_the_language_begins_it() {
        let day = date(2026, 12, 3);

        let (italian, american) = (of("it_IT"), of("en_US"));

        assert_eq!(american.name_of_the_day(italian.begins_on()), "Monday");
        assert_eq!(american.name_of_the_day(american.begins_on()), "Sunday");

        for (locale, begins, since) in [
            ("", "Mo", 3),
            ("C.UTF-8", "Mo", 3),
            ("it_IT", "lu", 3),
            ("en_US", "Su", 4),
        ] {
            let dates = of(locale);

            assert_eq!(dates.week()[0], begins);
            assert_eq!(dates.days_since_the_week_began(day), since);
        }
    }

    #[test]
    fn a_week_can_begin_on_any_day_the_person_chooses() {
        let thursday = date(2026, 12, 3);
        let region = of("en_GB");

        assert_eq!(
            region.beginning_on(WeekBegins::Language).begins_on(),
            Weekday::Monday
        );
        assert_eq!(
            of("en_US").beginning_on(WeekBegins::Language).begins_on(),
            Weekday::Sunday
        );

        for (chosen, day, first, since) in [
            (WeekBegins::Monday, Weekday::Monday, "Mo", 3),
            (WeekBegins::Tuesday, Weekday::Tuesday, "Tu", 2),
            (WeekBegins::Wednesday, Weekday::Wednesday, "We", 1),
            (WeekBegins::Thursday, Weekday::Thursday, "Th", 0),
            (WeekBegins::Friday, Weekday::Friday, "Fr", 6),
            (WeekBegins::Saturday, Weekday::Saturday, "Sa", 5),
            (WeekBegins::Sunday, Weekday::Sunday, "Su", 4),
        ] {
            let dates = region.beginning_on(chosen);

            assert_eq!(dates.begins_on(), day);
            assert_eq!(dates.week()[0], first);
            assert_eq!(dates.days_since_the_week_began(thursday), since);
        }
    }

    #[test]
    fn every_language_has_a_name_for_every_day_and_month() {
        for month in 1..=12 {
            for day in 1..=7 {
                for locale in [
                    "ar_SA", "fa_IR", "th_TH", "hu_HU", "lt_LT", "ko_KR", "nonsense",
                ] {
                    let told = of(locale).date(date(2026, month, day));

                    assert!(told.contains("2026"), "{told}");
                }
            }
        }
    }
}

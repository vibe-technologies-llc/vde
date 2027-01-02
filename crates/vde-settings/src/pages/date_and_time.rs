use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use jiff::{Timestamp, ZonedDateTime, civil, tz::TimeZone};
use vde_config::{Hours, Page};
use vde_dates::Dates;
use vde_status::{Asks, Clock, ClockDeed, Served, TimeAndDate, timedate};
use vde_toolkit::{
    Awaited, Desk, Drawn, Drops, Element, Item, Leaf, Post, Setting, Tone, Typing, in_a_card,
    widgets::{Ink, Rect, Size},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    places::{Cities, city_of},
    sheet::{Row, Sheet, search},
    words,
};

pub const ZONES: &str = "zones";

#[derive(Clone, Debug)]
pub enum Asked {
    Heard(Served<TimeAndDate, ClockDeed>),
    Minute(Timestamp),
    Cities(Arc<Cities>),
    Follow(bool),
    Move(String),
    TypedDate(String),
    TypedTime(String),
    Set,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Typed {
    date: String,
    time: String,
}

#[derive(Default)]
pub struct DateAndTime {
    service: Option<Option<TimeAndDate>>,
    asks: Option<Asks<ClockDeed>>,
    now: Timestamp,
    cities: Arc<Cities>,
    read_for: Option<Vec<String>>,
    typed: Option<Typed>,
    ticks: Option<Arc<AtomicBool>>,
    follows: Awaited,
}

impl DateAndTime {
    pub fn turn_to(&mut self, is_shown: bool, post: &Post<Message>) {
        if let Some(ticks) = self.ticks.take() {
            ticks.store(false, Ordering::Relaxed);
        }

        if !is_shown {
            return;
        }

        self.look(post);
        self.typed = None;

        let ticks = Arc::new(AtomicBool::new(true));

        self.ticks = Some(ticks.clone());
        tick(post.clone(), ticks);
    }

    pub fn look(&mut self, post: &Post<Message>) {
        self.now = Timestamp::now();

        match &self.asks {
            Some(asks) => asks.looks(),

            None => {
                let post = post.clone();

                self.asks = Some(timedate(move |heard| {
                    post.send(Message::DateAndTime(Asked::Heard(heard)))
                }));
            }
        }
    }

    pub fn take(&mut self, asked: Asked, hours: Hours, desk: &mut Desk<Message>) -> Option<String> {
        match asked {
            Asked::Heard(Served::Now(service)) => {
                if let Some(service) = &service {
                    self.follows.hear(service.follows_the_network);
                }

                self.read_the_cities(service.as_ref(), &desk.post());
                self.service = Some(service);
            }

            Asked::Heard(Served::Answered(deed, Ok(()))) => match deed {
                ClockDeed::Move(zone) => return Some(zone),

                ClockDeed::Follow(follows) => {
                    if let Some(known) = self.known_mut() {
                        known.follows_the_network = follows;
                    }

                    self.follows.hear(follows);
                }

                ClockDeed::SetTo(_) => {}
            },

            Asked::Heard(Served::Answered(deed, Err(why))) => {
                if matches!(deed, ClockDeed::Follow(_)) {
                    self.follows.fail_now(why.to_string());
                }

                desk.say(why.to_string());
            }

            asked => {
                if matches!(asked, Asked::Move(_)) {
                    desk.leave_the_leaf();
                }

                if let Some(deed) = self.deed_of(asked, hours)
                    && let Some(asks) = &self.asks
                {
                    asks.does(deed);
                }
            }
        }

        None
    }

    fn deed_of(&mut self, asked: Asked, hours: Hours) -> Option<ClockDeed> {
        match asked {
            Asked::Minute(now) => self.now = now,
            Asked::Cities(cities) => self.cities = cities,

            Asked::Follow(follows) => {
                let is_so = self.known()?.follows_the_network;

                self.follows.begin(follows, is_so);
                self.typed = None;

                return Some(ClockDeed::Follow(follows));
            }

            Asked::Move(zone) => {
                self.known_mut()?.zone.clone_from(&zone);
                self.typed = None;

                return Some(ClockDeed::Move(zone));
            }

            Asked::TypedDate(date) => {
                self.typed = Some(Typed {
                    date,
                    ..self.fields(hours)
                })
            }

            Asked::TypedTime(time) => {
                self.typed = Some(Typed {
                    time,
                    ..self.fields(hours)
                })
            }

            Asked::Set => {
                let time = self.meant(hours)?;

                self.typed = None;

                return Some(ClockDeed::SetTo(time));
            }

            Asked::Heard(_) => {}
        }

        None
    }

    pub fn leaf(&self, sought: &str, hours: Hours) -> Leaf<Message> {
        const WIDE: f32 = 320.0;
        const TALLEST: f32 = 420.0;

        let dates = Dates::of_the_person(hours);
        let chosen = self.zone_name();

        let found = self
            .cities
            .found(sought)
            .map(|city| {
                let there = self.now.to_zoned_datetime(city.time_zone.clone());
                let time = dates.time(there.time());
                let about = if city.country.is_empty() {
                    time
                } else {
                    words::clock_now(&city.country, time)
                };

                Element::Item(Item {
                    icon: None,
                    picture: None,
                    text: city.name.clone(),
                    tone: Tone::Plain,
                    about,
                    is_chosen: chosen.as_deref() == Some(city.zone.as_str()),
                    means: Some(Message::DateAndTime(Asked::Move(city.zone.clone()))),
                    menu: None,
                })
            })
            .collect();
        let sought = search(
            "sought in the leaf",
            sought,
            common::search(),
            Message::SeekInTheLeaf,
        );

        Leaf {
            view: Element::column(vec![
                sought,
                Element::scrolled("options", Element::column(found)),
            ]),
            wide: WIDE,
            tallest: TALLEST,
        }
    }

    fn known(&self) -> Option<&TimeAndDate> {
        self.service.as_ref()?.as_ref()
    }

    fn known_mut(&mut self) -> Option<&mut TimeAndDate> {
        self.service.as_mut()?.as_mut()
    }

    fn zone_name(&self) -> Option<String> {
        match self.known() {
            Some(known) => Some(known.zone.clone()),
            None => TimeZone::system().iana_name().map(str::to_owned),
        }
    }

    fn zone(&self) -> TimeZone {
        self.known()
            .and_then(|known| self.cities.of_the_zone(&known.zone))
            .map_or_else(TimeZone::system, |city| city.time_zone.clone())
    }

    fn here(&self) -> ZonedDateTime {
        self.now.to_zoned_datetime(self.zone())
    }

    fn fields(&self, hours: Hours) -> Typed {
        self.typed.clone().unwrap_or_else(|| {
            let now = self.here();

            Typed {
                date: now.date().to_string(),
                time: Dates::of_the_person(hours).time(now.time()),
            }
        })
    }

    fn meant(&self, hours: Hours) -> Option<Timestamp> {
        let Typed { date, time } = self.typed.as_ref()?;
        let date: civil::Date = date.trim().parse().ok()?;
        let time = Dates::of_the_person(hours).read_time(time)?;

        date.to_datetime(time)
            .to_zoned_datetime(self.zone())
            .ok()
            .map(|meant| meant.timestamp())
    }

    fn read_the_cities(&mut self, service: Option<&TimeAndDate>, post: &Post<Message>) {
        let zones = service
            .map(|service| service.zones.clone())
            .unwrap_or_default();

        if self.read_for.as_ref() == Some(&zones) {
            return;
        }

        self.read_for = Some(zones.clone());

        let post = post.clone();

        thread::spawn(move || {
            let cities = Arc::new(Cities::read(&zones));

            post.send(Message::DateAndTime(Asked::Cities(cities)));
        });
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let page = &app.date_and_time;
    let hours = sheet.now(|settings| &mut settings.time.hours);
    let dates = Dates::of_the_person(hours);
    let now = page.here();
    let is_heard = page.service.is_some();

    let told = if is_heard || page.ticks.is_some() {
        words::clock_now(dates.date(now.date()), dates.time(now.time()))
    } else {
        String::new()
    };
    let now_row = row(words::clock_time_now(), "", Setting::Told(told.clone()));
    let mut clock = Vec::new();

    sheet.picture("", 8.0, clock_shown(&dates, &now, !told.is_empty()));
    sheet.found("", vec![now_row]);

    match page.known() {
        Some(known) => {
            let follows = page.follows.is_on(known.follows_the_network);

            if known.can_follow_the_network {
                let control = page.follows.switch(known.follows_the_network, |follows| {
                    Message::DateAndTime(Asked::Follow(follows))
                });

                clock.push(Row::of(
                    words::clock_by_the_network(),
                    words::clock_by_the_network_about(),
                    Element::setting(
                        words::clock_by_the_network(),
                        page.follows.word().unwrap_or_default(),
                        control,
                        None,
                    ),
                ));
            }

            if !(known.can_follow_the_network && follows) {
                clock.extend(by_hand(page, hours));
            }
        }

        None if is_heard => {}

        None => clock.push(row(
            words::clock_by_the_network(),
            words::clock_by_the_network_about(),
            Setting::Told(String::new()),
        )),
    }

    let place = clock.len().min(1);

    clock.insert(place, zone_row(page));
    sheet.group("", clock);

    let counted = [
        (words::clock_hours_language(), Hours::Language),
        (words::clock_hours_twelve(), Hours::Twelve),
        (words::clock_hours_twenty_four(), Hours::TwentyFour),
    ]
    .map(|(name, hours)| (name.to_owned(), hours))
    .to_vec();
    let format = Row::of(
        words::clock_date_format(),
        "",
        in_a_card::leading(
            "date format",
            (None, words::clock_date_format(), ""),
            &dates.date(now.date()),
            Message::ShowOnPage(Page::Language, words::region_dates().to_owned()),
        ),
    );

    let written = vec![
        sheet.drops(words::clock_hours(), "", counted, |settings| {
            &mut settings.time.hours
        }),
        format,
    ];

    sheet.group(words::clock_how_written(), written);

    if is_heard && page.known().is_none() {
        sheet.note(words::clock_no_service());
    }
}

fn clock_shown(dates: &Dates, now: &ZonedDateTime, is_known: bool) -> Element<Message> {
    const TALL: f32 = 84.0;
    const BESIDE: f32 = 18.0;
    const AFTER_THE_TIME: f32 = 16.0;

    let (time, date) = if is_known {
        (dates.time(now.time()), dates.date(now.date()))
    } else {
        (String::new(), String::new())
    };

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |within, on| {
            let wear = *on.wear;
            let inner = Rect {
                x: within.x + on.of(BESIDE),
                width: within.width - 2.0 * on.of(BESIDE),
                ..within
            };
            let large = Ink::of(wear.text, wear.raised).sized(Size::Clock).bold();

            on.fill(within, wear.raised, on.of(10.0));

            let wide = on.left(inner, &time, large) + on.of(AFTER_THE_TIME);
            let line = on.measure.plain.height;
            let level = on.measure.letters(Size::Clock).height;

            let beside = Rect::new(
                inner.x + wide,
                within.y + (within.height + level * 0.62) / 2.0 - line,
                inner.width - wide,
                line,
            );

            on.left(beside, &date, Ink::of(wear.faint, wear.raised));
        }),
    })
}

fn row(name: &str, about: &str, control: Setting<Message>) -> Row {
    Row::of(name, about, Element::setting(name, about, control, None))
}

fn by_hand(page: &DateAndTime, hours: Hours) -> [Row; 3] {
    let Typed { date, time } = page.fields(hours);
    let now = page.here();
    let example = format!(
        "{} {}",
        now.date(),
        Dates::of_the_person(hours).time(now.time())
    );
    let typing = |key: &str, text: String, typed: fn(String) -> Asked| {
        Setting::Typed(Typing {
            key: key.to_owned(),
            text,
            unless_typed: String::new(),
            icon: None,
            takes_the_keys: false,
            is_wide: false,
            selects: None,
            typed: Rc::new(move |text| Message::DateAndTime(typed(text))),
            entered: Some(Message::DateAndTime(Asked::Set)),
        })
    };
    let shown = if page.typed.is_some() && page.meant(hours).is_none() {
        words::clock_written_as(example)
    } else {
        String::new()
    };
    let means = page
        .meant(hours)
        .is_some()
        .then_some(Message::DateAndTime(Asked::Set));

    [
        row(
            words::clock_date(),
            "",
            typing("clock date", date, Asked::TypedDate),
        ),
        row(
            words::clock_time(),
            "",
            typing("clock time", time, Asked::TypedTime),
        ),
        row(
            words::clock_set(),
            &shown,
            Setting::Press {
                text: words::clock_set_by_hand().to_owned(),
                means,
            },
        ),
    ]
}

fn zone_row(page: &DateAndTime) -> Row {
    let name = words::clock_zone();
    let zone = page.zone_name().unwrap_or_default();
    let city = page.cities.of_the_zone(&zone);
    let city_shown = city.map_or_else(|| city_of(&zone), |city| city.name.clone());
    let is_shown = page.service.is_some() || page.ticks.is_some();
    let offset = offset_of(page);

    let text = [city_shown.as_str(), &offset]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");

    let about = match city.map(|city| city.country.as_str()) {
        Some(country) if !country.is_empty() => format!("{country} \u{b7} {offset}"),
        _ if is_shown => offset.clone(),
        _ => String::new(),
    };
    let control = match page.known() {
        Some(_) => Setting::Drops {
            text,
            drops: Drops::Leaf(ZONES),
        },
        None => Setting::Told(if is_shown { text } else { String::new() }),
    };
    let sought = format!("{about} {}", words::clock_zone_search());

    Row::of(name, &sought, Element::setting(name, "", control, None))
}

fn offset_of(page: &DateAndTime) -> String {
    const HOUR: i32 = 3600;
    const MINUTE: i32 = 60;

    let seconds = page.zone().to_offset(page.now).seconds();
    let sign = if seconds < 0 { '-' } else { '+' };
    let (hours, minutes) = (seconds.abs() / HOUR, seconds.abs() % HOUR / MINUTE);

    format!("UTC{sign}{hours:02}:{minutes:02}")
}

fn tick(post: Post<Message>, is_shown: Arc<AtomicBool>) {
    match Clock::new() {
        Ok(clock) => clock.tell_every_minute(move |now| {
            is_shown.load(Ordering::Relaxed)
                && post.send(Message::DateAndTime(Asked::Minute(now.timestamp())))
        }),

        Err(error) => eprintln!("vde-settings: the time shown does not go on: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use jiff::{Timestamp, civil};
    use vde_config::{Hours, Settings};
    use vde_dates::Dates;
    use vde_status::{ClockDeed, Served, TimeAndDate};
    use vde_toolkit::{Desk, Element, Setting};

    use super::{Asked, DateAndTime, fill};
    use crate::{
        Message, SettingsApp,
        places::{Cities, Tables},
        sheet::{Body, Sheet},
    };

    fn warsaw(follows_the_network: bool) -> TimeAndDate {
        TimeAndDate {
            zone: "Europe/Warsaw".to_owned(),
            zones: vec!["Europe/Warsaw".to_owned()],
            follows_the_network,
            can_follow_the_network: true,
        }
    }

    fn app_with(service: Option<TimeAndDate>) -> SettingsApp {
        let tables = Tables {
            zones: "PL\t+5215+02100\tEurope/Warsaw\n".to_owned(),
            countries: "PL\tPoland\n".to_owned(),
            ..Tables::default()
        };
        let mut app = SettingsApp {
            settings: Settings::default(),
            ..SettingsApp::default()
        };

        app.date_and_time = DateAndTime {
            service: Some(service),
            now: Timestamp::from_second(1_798_722_300).unwrap(),
            cities: Arc::new(Cities::of(&["Europe/Warsaw".to_owned()], &tables)),
            ..DateAndTime::default()
        };
        app.settings.time.hours = Hours::TwentyFour;
        app
    }

    fn controls(app: &SettingsApp) -> Vec<(String, Setting<Message>)> {
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, app);

        sheet
            .groups
            .into_iter()
            .flat_map(|group| match group.body {
                Body::Rows(rows) => rows,
                Body::Free(_) => Vec::new(),
            })
            .filter_map(|row| match row.element {
                Element::Setting { control, .. } => Some((row.name, control)),
                _ => None,
            })
            .collect()
    }

    fn names(app: &SettingsApp) -> Vec<String> {
        controls(app).into_iter().map(|(name, _)| name).collect()
    }

    fn control(app: &SettingsApp, sought: &str) -> Setting<Message> {
        controls(app)
            .into_iter()
            .find(|(name, _)| name == sought)
            .map(|(_, control)| control)
            .unwrap()
    }

    #[test]
    fn the_time_is_typed_only_while_the_network_does_not_set_it() {
        assert_eq!(
            names(&app_with(Some(warsaw(true)))),
            [
                "Current time",
                "Set time automatically",
                "Time zone",
                "Time format"
            ]
        );
        assert_eq!(
            names(&app_with(Some(warsaw(false)))),
            [
                "Current time",
                "Set time automatically",
                "Time zone",
                "Date",
                "Time",
                "Set date and time",
                "Time format"
            ]
        );
    }

    #[test]
    fn the_clock_shows_what_it_shows_in_the_zone_of_the_service() {
        let app = app_with(Some(warsaw(true)));
        let day = Dates::of_the_person(Hours::TwentyFour).date(civil::date(2026, 12, 31));
        let shown = format!("{day}, 14:05");

        assert!(matches!(
            control(&app, "Current time"),
            Setting::Told(told) if told.replace('.', ":") == shown.replace('.', ":")
        ));
        assert!(matches!(
            control(&app, "Time zone"),
            Setting::Drops { text, .. } if text == "Warsaw, UTC+01:00"
        ));
    }

    #[test]
    fn without_a_service_nothing_that_cannot_work_is_offered() {
        let app = app_with(None);

        assert_eq!(names(&app), ["Current time", "Time zone", "Time format"]);
        assert!(matches!(control(&app, "Time zone"), Setting::Told(_)));
    }

    #[test]
    fn what_is_typed_is_the_time_in_the_chosen_zone() {
        let mut app = app_with(Some(warsaw(false)));

        let page = &mut app.date_and_time;
        let typed = |page: &mut DateAndTime, asked| page.deed_of(asked, Hours::TwentyFour);

        typed(page, Asked::TypedDate("2027-07-01".to_owned()));
        typed(page, Asked::TypedTime("09:30".to_owned()));

        let meant = Timestamp::from_second(1_814_427_000).unwrap();

        assert_eq!(typed(page, Asked::Set), Some(ClockDeed::SetTo(meant)));
        assert_eq!(typed(page, Asked::Set), None);

        typed(page, Asked::TypedDate("tomorrow".to_owned()));

        assert!(matches!(
            control(&app, "Set date and time"),
            Setting::Press { means: None, .. }
        ));
    }

    #[test]
    fn a_zone_or_the_network_is_shown_as_chosen_before_the_service_answers() {
        let mut app = app_with(Some(warsaw(true)));

        let page = &mut app.date_and_time;

        assert_eq!(
            page.deed_of(Asked::Move("Africa/Cairo".to_owned()), Hours::TwentyFour),
            Some(ClockDeed::Move("Africa/Cairo".to_owned()))
        );
        assert_eq!(
            page.deed_of(Asked::Follow(false), Hours::TwentyFour),
            Some(ClockDeed::Follow(false))
        );
        assert_eq!(page.zone_name().as_deref(), Some("Africa/Cairo"));
        assert!(page.follows.is_working() && !page.follows.is_on(true));
    }

    #[test]
    fn what_the_service_would_not_do_is_said() {
        let mut app = app_with(Some(warsaw(true)));
        let mut desk = Desk::default();
        let refused = Served::Answered(
            ClockDeed::Follow(false),
            Err(vde_status::NotDone::NotAllowed),
        );

        let moved = app
            .date_and_time
            .take(Asked::Heard(refused), Hours::TwentyFour, &mut desk);

        assert_eq!(moved, None);
    }
}

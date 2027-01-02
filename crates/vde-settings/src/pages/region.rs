use std::{collections::BTreeMap, sync::Arc, thread};

use jiff::{ZonedDateTime, civil::Weekday};
use vde_config::{Hours, WeekBegins};
use vde_dates::Dates;
use vde_status::{Asks, Region, RegionDeed, Served, region};
use vde_toolkit::{Area, Desk, Drops, Element, Ground, Leaf, Post, Setting, in_a_card};
use vde_words::{Language, Money, Numbers, own_names};

use crate::{
    Message, SettingsApp, installed,
    places::Tables,
    sheet::{Row, Sheet, ticked, to_choose_from},
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    Dates,
    Numbers,
    Money,
    Paper,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Heard(Served<Region, RegionDeed>),
    Offered(Arc<Offered>),
    Choose(Written, Option<String>),
}

#[derive(Debug, Default)]
pub struct Offered {
    locales: Vec<String>,
    countries: BTreeMap<String, String>,
}

#[derive(Default)]
pub struct Regions {
    service: Option<Option<Region>>,
    asks: Option<Asks<RegionDeed>>,
    offered: Arc<Offered>,
}

impl Written {
    pub const ALL: [Self; 4] = [Self::Dates, Self::Numbers, Self::Money, Self::Paper];

    pub const fn variable(self) -> &'static str {
        match self {
            Self::Dates => "LC_TIME",
            Self::Numbers => "LC_NUMERIC",
            Self::Money => "LC_MONETARY",
            Self::Paper => "LC_PAPER",
        }
    }

    pub const fn leaf(self) -> &'static str {
        match self {
            Self::Dates => "region of dates",
            Self::Numbers => "region of numbers",
            Self::Money => "region of money",
            Self::Paper => "region of paper",
        }
    }

    pub fn of_the_leaf(leaf: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|written| written.leaf() == leaf)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Dates => words::region_dates(),
            Self::Numbers => words::region_numbers(),
            Self::Money => words::region_money(),
            Self::Paper => words::region_paper(),
        }
    }

    fn example(self, locale: &str, hours: Hours, now: &ZonedDateTime) -> String {
        const AMOUNT: f64 = 1_234_567.89;

        match self {
            Self::Dates => {
                let dates = Dates::in_the_region(locale, hours);

                words::clock_now(dates.date(now.date()), dates.time(now.time()))
            }

            Self::Numbers => Numbers::named(locale).decimal(AMOUNT, 2),
            Self::Money => Money::named(locale).told(AMOUNT),
            Self::Paper => paper_of(locale).to_owned(),
        }
    }
}

impl Offered {
    fn here() -> Self {
        Self {
            locales: installed::locales(),
            countries: Tables::here(vde_words::spoken()).countries_by_code(),
        }
    }

    fn named(&self, locale: &str) -> String {
        let (place, variant) = locale
            .split_once('@')
            .map_or((locale, ""), |(place, variant)| (place, variant));
        let place = place.split('.').next().unwrap_or_default();
        let territory = place.split_once('_').map_or("", |(_, territory)| territory);
        let Some((language, own_country)) = own_names(place) else {
            return locale.to_owned();
        };

        let country = self
            .countries
            .get(territory)
            .map_or(own_country, String::as_str);
        let named = if country.is_empty() {
            language.to_owned()
        } else {
            format!("{country} \u{b7} {language}")
        };

        if variant.is_empty() {
            named
        } else {
            format!("{named} ({variant})")
        }
    }

    fn options(&self, written: Written) -> Vec<(String, Message)> {
        let choose = |locale: Option<String>| Message::Region(Asked::Choose(written, locale));
        let mut installed: Vec<(String, Message)> = self
            .locales
            .iter()
            .map(|locale| (self.named(locale), choose(Some(locale.clone()))))
            .collect();

        installed.sort_by_cached_key(|(name, _)| name.to_lowercase());

        std::iter::once((words::region_as_the_language().to_owned(), choose(None)))
            .chain(installed)
            .collect()
    }
}

impl Regions {
    #[cfg(test)]
    pub fn showing(said: &[&str], locales: &[&str]) -> Self {
        Self {
            service: Some(Some(Region {
                said: said.iter().map(|one| (*one).to_owned()).collect(),
            })),
            asks: None,
            offered: Arc::new(Offered {
                locales: locales.iter().map(|one| (*one).to_owned()).collect(),
                countries: BTreeMap::from([("NO".to_owned(), "Norway".to_owned())]),
            }),
        }
    }

    pub fn look(&mut self, post: &Post<Message>) {
        if let Some(asks) = &self.asks {
            asks.looks();
            return;
        }

        let of_the_service = post.clone();

        self.asks = Some(region(move |heard| {
            of_the_service.send(Message::Region(Asked::Heard(heard)))
        }));

        let post = post.clone();

        thread::spawn(move || {
            post.send(Message::Region(Asked::Offered(Arc::new(Offered::here()))));
        });
    }

    pub fn take(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Heard(Served::Now(service)) => self.service = Some(service),
            Asked::Heard(Served::Answered(_, Ok(()))) => {}
            Asked::Heard(Served::Answered(_, Err(why))) => desk.say(why.to_string()),
            Asked::Offered(offered) => self.offered = offered,

            Asked::Choose(written, locale) => {
                desk.leave_the_leaf();

                if let Some(deed) = self.choose(written, locale)
                    && let Some(asks) = &self.asks
                {
                    asks.does(deed);
                }
            }
        }
    }

    fn choose(&mut self, written: Written, locale: Option<String>) -> Option<RegionDeed> {
        let known = self.service.as_mut()?.as_mut()?;
        let deed = RegionDeed {
            variable: written.variable(),
            locale,
        };

        *known = known.with(&deed);

        Some(deed)
    }

    fn known(&self) -> Option<&Region> {
        self.service.as_ref()?.as_ref()
    }

    fn written_as(&self, written: Written) -> String {
        match self.known() {
            Some(known) => known
                .of(written.variable())
                .or_else(|| known.of("LANG"))
                .unwrap_or_default()
                .to_owned(),

            None => vde_words::locale_for(written.variable()),
        }
    }

    fn chosen(&self, written: Written) -> String {
        self.known()
            .and_then(|known| known.of(written.variable()))
            .map_or_else(
                || words::region_as_the_language().to_owned(),
                |locale| self.offered.named(locale),
            )
    }

    pub fn leaf(&self, written: Written, sought: &str) -> Leaf<Message> {
        let chosen = self.chosen(written);

        to_choose_from(
            self.offered.options(written),
            sought,
            Some(Message::SeekInTheLeaf),
            |text, means| {
                let is_chosen = chosen == text;

                ticked(text, is_chosen, means)
            },
        )
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    fill_at(sheet, app, &ZonedDateTime::now());
}

fn fill_at(sheet: &mut Sheet, app: &SettingsApp, now: &ZonedDateTime) {
    let page = &app.regions;
    let hours = sheet.now(|settings| &mut settings.time.hours);
    let is_heard = page.service.is_some();

    if is_heard {
        sheet.headed(
            words::region(),
            None,
            facts((page, app.grown()), hours, now),
        );
    }

    let mut rows: Vec<Row> = Written::ALL
        .into_iter()
        .map(|written| {
            let name = written.name();
            let about = if is_heard {
                written.example(&page.written_as(written), hours, now)
            } else {
                String::new()
            };
            let shown = if written == Written::Paper {
                about.clone()
            } else {
                String::new()
            };
            let control = match page.known() {
                Some(_) => Setting::Drops {
                    text: page.chosen(written),
                    drops: Drops::Leaf(written.leaf()),
                },
                None if is_heard => Setting::Told(page.offered.named(&page.written_as(written))),
                None => Setting::Told(String::new()),
            };

            row(name, (about, shown), control)
        })
        .collect();

    let region = Dates::in_the_region(&page.written_as(Written::Dates), hours);
    let dates = Dates::of_the_person(hours);

    let default_day = if is_heard {
        words::region_first_day_default(dates.name_of_the_day(region.begins_on()))
    } else {
        words::region_as_the_language().to_owned()
    };
    let days = [
        (Weekday::Monday, WeekBegins::Monday),
        (Weekday::Tuesday, WeekBegins::Tuesday),
        (Weekday::Wednesday, WeekBegins::Wednesday),
        (Weekday::Thursday, WeekBegins::Thursday),
        (Weekday::Friday, WeekBegins::Friday),
        (Weekday::Saturday, WeekBegins::Saturday),
        (Weekday::Sunday, WeekBegins::Sunday),
    ];

    let first_day_options: Vec<(String, WeekBegins)> =
        std::iter::once((default_day, WeekBegins::Language))
            .chain(
                days.into_iter()
                    .map(|(day, chosen)| (dates.name_of_the_day(day).to_owned(), chosen)),
            )
            .collect();
    let mut first_day = sheet.drops(
        words::region_first_day(),
        words::region_first_day_about(),
        first_day_options,
        |settings| &mut settings.time.week_begins,
    );

    first_day.about = format!("{} {}", first_day.about, words::region_search());
    rows.insert(3, first_day);
    sheet.group(if is_heard { "" } else { words::region() }, rows);

    let spoken_apart = app.settings.language.filter(|language| {
        Language::CAN_BE_CHOSEN
            && is_heard
            && [Written::Dates, Written::Numbers]
                .into_iter()
                .any(|written| {
                    page.written_as(written).split(['_', '.']).next() != Some(language.code())
                })
    });
    let notes = spoken_apart
        .map(|language| words::region_vde_speaks(language.own_name()))
        .into_iter()
        .chain([if is_heard && page.known().is_none() {
            words::region_no_service().to_owned()
        } else {
            words::region_after_logging_in().to_owned()
        }]);

    for note in notes {
        sheet.note(note);
    }
}

fn facts((page, grown): (&Regions, f32), hours: Hours, now: &ZonedDateTime) -> Element<Message> {
    const AMOUNT: f64 = 12_345.67;
    const PRICE: f64 = 1_299.0;
    const BESIDE: f32 = 16.0;
    const ABOVE: f32 = 14.0;
    const LEAST: f32 = 150.0;

    let dates = Dates::in_the_region(&page.written_as(Written::Dates), hours);
    let all = vec![
        in_a_card::fact(words::clock_date(), None, dates.date(now.date())),
        in_a_card::fact(words::clock_time(), None, dates.time(now.time())),
        in_a_card::fact(
            words::region_number(),
            None,
            Numbers::named(&page.written_as(Written::Numbers)).decimal(AMOUNT, 2),
        ),
        in_a_card::fact(
            words::region_money(),
            None,
            Money::named(&page.written_as(Written::Money)).told(PRICE),
        ),
    ];

    let facts = Element::Wrapped(all.len(), LEAST * grown, all);

    Area {
        ground: Ground::Card,
        around: (BESIDE, ABOVE),
        ..Area::of("how things are written", facts)
    }
    .into()
}

fn row(name: &str, (about, shown): (String, String), control: Setting<Message>) -> Row {
    let sought = format!("{about} {}", words::region_search());

    Row::of(name, &sought, Element::setting(name, shown, control, None))
}

fn paper_of(locale: &str) -> &'static str {
    const OF_LETTERS: [&str; 14] = [
        "BO", "CA", "CL", "CO", "CR", "GT", "MX", "NI", "PA", "PH", "PR", "SV", "US", "VE",
    ];

    let place = locale.split(['.', '@']).next().unwrap_or_default();
    let is_letters = place
        .split_once('_')
        .is_some_and(|(_, territory)| OF_LETTERS.contains(&territory));

    if is_letters {
        words::paper_letter()
    } else {
        words::paper_a4()
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, sync::Arc};

    use jiff::{
        ZonedDateTime,
        civil::{self, Weekday},
        tz::TimeZone,
    };
    use vde_config::{Hours, Settings, WeekBegins};
    use vde_dates::Dates;
    use vde_status::{Region, RegionDeed};
    use vde_toolkit::{Drops, Element, Setting};
    use vde_words::Language;

    use super::{Offered, Regions, Written, fill_at};
    use crate::{
        SettingsApp,
        sheet::{Body, Sheet},
        words,
    };

    fn app(said: Option<&[&str]>) -> SettingsApp {
        let mut app = SettingsApp::default();

        app.settings.time.hours = Hours::TwentyFour;
        app.regions = Regions {
            service: Some(said.map(|said| Region {
                said: said.iter().map(|one| (*one).to_owned()).collect(),
            })),
            asks: None,
            offered: Arc::new(Offered {
                locales: vec!["en_US.UTF-8".to_owned(), "de_DE.UTF-8".to_owned()],
                countries: BTreeMap::from([("DE".to_owned(), "Germany".to_owned())]),
            }),
        };
        app
    }

    fn shown(app: &SettingsApp) -> (Vec<(String, String, String)>, Vec<String>) {
        let now = civil::date(2026, 12, 3)
            .at(14, 5, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap();
        let mut sheet = Sheet::of(&app.settings);
        let mut rows = Vec::new();
        let mut notes = Vec::new();

        fill_at(&mut sheet, app, &now);

        for group in sheet.groups {
            match group.body {
                Body::Rows(all) => {
                    for row in all {
                        let Element::Setting { control, .. } = row.element else {
                            continue;
                        };
                        let text = match control {
                            Setting::Told(text) | Setting::Drops { text, .. } => text,
                            _ => String::new(),
                        };

                        let about = row.about.strip_suffix(words::region_search()).unwrap();

                        rows.push((row.name, about.trim_end().to_owned(), text));
                    }
                }

                Body::Free(element) => {
                    if let Element::Prose(text) = *element {
                        notes.push(text.text);
                    }
                }
            }
        }

        (rows, notes)
    }

    #[test]
    fn each_way_of_writing_shows_an_example_of_its_region_or_of_the_language() {
        let app = app(Some(&["LANG=en_US.UTF-8", "LC_NUMERIC=de_DE.UTF-8"]));
        let (rows, notes) = shown(&app);
        let row = |name: &str| {
            rows.iter()
                .find(|(of, ..)| of == name)
                .map(|(_, about, text)| (about.as_str(), text.as_str()))
                .unwrap()
        };

        assert_eq!(
            row("Date and time format"),
            ("Thursday, December 3, 2026, 14:05", "System default")
        );
        assert_eq!(
            row("Number format"),
            ("1.234.567,89", "Germany \u{b7} Deutsch")
        );
        assert_eq!(row("Currency"), ("$1,234,567.89", "System default"));
        assert_eq!(
            row("Paper size"),
            ("Letter, 216 \u{d7} 279 mm", "System default")
        );
        assert_eq!(
            row("First day of the week"),
            (
                words::region_first_day_about(),
                words::region_first_day_default(
                    Dates::of_the_person(Hours::TwentyFour).name_of_the_day(Weekday::Sunday)
                )
                .as_str()
            )
        );
        assert_eq!(notes, ["Takes effect in apps after you log in again."]);
    }

    #[test]
    fn what_is_chosen_changes_its_example_at_once() {
        let mut app = app(Some(&["LANG=en_US.UTF-8"]));

        let deed = app
            .regions
            .choose(Written::Paper, Some("de_DE.UTF-8".to_owned()));

        assert_eq!(
            deed,
            Some(RegionDeed {
                variable: "LC_PAPER",
                locale: Some("de_DE.UTF-8".to_owned()),
            })
        );
        assert!(
            shown(&app)
                .0
                .iter()
                .any(|(name, about, _)| name == "Paper size" && about.starts_with("A4"))
        );
    }

    #[test]
    fn a_language_of_vde_that_cannot_be_chosen_is_not_told_apart_from_the_region() {
        let mut app = app(Some(&["LANG=en_US.UTF-8"]));

        app.settings = Settings {
            language: Some(Language::German),
            ..app.settings
        };

        assert_eq!(shown(&app).1.len(), 1);
    }

    #[test]
    fn without_a_service_nothing_can_be_chosen() {
        let app = app(None);
        let (rows, notes) = shown(&app);

        assert_eq!(rows.len(), 5);
        assert!(
            notes
                .last()
                .is_some_and(|note| note.contains("cannot be changed"))
        );

        let mut sheet = Sheet::of(&app.settings);

        fill_at(&mut sheet, &app, &ZonedDateTime::now());

        assert!(sheet.groups.iter().all(|group| match &group.body {
            Body::Rows(rows) => rows.iter().all(|row| {
                if row.name == words::region_first_day() {
                    matches!(
                        row.element,
                        Element::Setting {
                            control: Setting::Drops { .. },
                            ..
                        }
                    )
                } else {
                    matches!(
                        row.element,
                        Element::Setting {
                            control: Setting::Told(_),
                            ..
                        }
                    )
                }
            }),
            Body::Free(_) => true,
        }));
    }

    #[test]
    fn the_first_day_of_the_week_offers_the_region_and_all_seven_days_and_is_found_by_search() {
        let mut app = app(Some(&["LANG=en_US.UTF-8"]));
        let now = civil::date(2026, 12, 3)
            .at(14, 5, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap();
        let mut sheet = Sheet::of(&app.settings);

        fill_at(&mut sheet, &app, &now);

        let first_day = sheet
            .groups
            .into_iter()
            .flat_map(|group| match group.body {
                Body::Rows(rows) => rows,
                Body::Free(_) => Vec::new(),
            })
            .find(|row| row.name == words::region_first_day())
            .unwrap();

        assert!(first_day.about.contains("VDE apps"));
        assert!(first_day.about.contains("region"));

        let Element::Setting {
            about,
            control:
                Setting::Drops {
                    text,
                    drops: Drops::Menu(menu),
                },
            ..
        } = first_day.element
        else {
            panic!("first day of the week is a drop-down");
        };

        assert_eq!(about, words::region_first_day_about());
        assert_eq!(text, "System default: Sunday");

        let labels: Vec<String> = menu()
            .into_iter()
            .flatten()
            .map(|entry| entry.text)
            .collect();

        assert_eq!(
            labels,
            [
                "System default: Sunday",
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
                "Sunday",
            ]
        );

        app.settings.time.week_begins = WeekBegins::Monday;

        let (rows, _) = shown(&app);
        let chosen = rows
            .iter()
            .find(|(name, ..)| name == words::region_first_day())
            .map(|(_, _, text)| text.as_str())
            .unwrap();

        assert_eq!(chosen, "Monday");
    }
}

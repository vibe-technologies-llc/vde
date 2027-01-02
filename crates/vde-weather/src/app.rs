use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    sync::{Arc, mpsc::Sender},
    thread,
    time::{Duration, Instant},
};

use jiff::{Timestamp, tz::TimeZone};
use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture, Size, Stroke};
use vde_dates::Dates;
use vde_fetching::{Proxies, Stop, Trust};
use vde_programs::{Mimes, Openers, own_icons};
use vde_sky::{
    Coords, DayForecast, Forecast, ForecastCache, HourPoint, Place, PrecipitationUnit,
    RefreshPolicy, SearchDebounce, SkyClient, TemperatureUnit, Units, Warning, WindUnit,
    merge_warnings, resolve_timezone, sanitize_https_url, warning_source_for_country,
};
use vde_toolkit::{
    About, Alone, App, AskedAgain, Command, Desk, Element, Heeded, Input, Keys, Leaf, OwnAsked,
    OwnSettings, Post, Resting, Shuffle, Steer, Towards, Voiced,
    config::{Deep, Degrees, Fast, Settings, Tenths, WeatherPlace},
    own_name,
    sheet::Change,
    soft_graph,
    widgets::{Entry, Icon, Measure, Rect},
};
use vde_words::common;

use crate::{
    asking::{self, Failure, Job},
    told::{self, Telling},
    view, words,
};

pub const SEARCH: &str = "search";
pub const OPEN_METEO: &str = "https://open-meteo.com/";
const QUARTER: i64 = 15 * 60;
const WRITTEN_EVERY: Duration = Duration::from_millis(500);
const FOLDS_BELOW: f32 = 720.0;
const MIN_QUERY: usize = vde_sky::MIN_SEARCH_CHARS;

pub type Writer = Arc<dyn Fn(Vec<WeatherPlace>) -> bool + Send + Sync>;
pub type Opener = Arc<dyn Fn(&str) -> bool + Send + Sync>;
pub type Spot = (i16, i16);

#[derive(Clone, Debug)]
pub enum Message {
    AskedAgain(AskedAgain),
    Begins,
    OwnIcons(Option<Picture>, Option<Picture>),
    Read(Coords, Option<Box<Forecast>>),
    Answered(Coords, Result<Box<Forecast>, Failure>),
    Located(Coords, Option<String>),
    Typed(String),
    Entered,
    Previews(usize),
    Adds(usize),
    Found(u64, Result<Vec<Place>, Failure>),
    Opens(usize),
    PicksDay(usize),
    BackToNow,
    OpensAir,
    LeavesAir,
    Refreshes(Option<usize>),
    Removes(usize),
    Undoes,
    Shuffled(String, Shuffle),
    Moves(usize, isize),
    MovesBy(isize),
    Steps(Steer),
    Marks(usize),
    TriesAgain,
    Visits,
    VisitsUrl(String),
    TogglesWarning(String),
    NoBrowser,
    Kept(usize, bool),
    Seeks,
    Unfolds(bool),
    Own(OwnAsked),
}

#[derive(Clone, Debug, Default)]
pub struct Known {
    pub forecast: Option<Rc<Forecast>>,
    pub failure: Option<Failure>,
    pub policy: RefreshPolicy,
    is_read: bool,
}

#[derive(Default)]
pub struct Search {
    pub text: String,
    pub results: Vec<Place>,
    pub results_for: String,
    pub marked: usize,
    pub failure: Option<Failure>,
    debounce: SearchDebounce,
    serial: u64,
    stop: Option<Stop>,
}

pub struct Weather {
    pub places: Vec<WeatherPlace>,
    pub opened: usize,
    pub chosen_day: Option<usize>,
    pub is_air: bool,
    pub known: HashMap<Spot, Known>,
    pub search: Search,
    pub removed: Option<(usize, WeatherPlace)>,
    pub stepped: Option<usize>,
    pub pointed: Option<usize>,
    pub chart: Rc<Cell<Rect>>,
    pub sparklines: RefCell<HashMap<Spot, soft_graph::Kept>>,
    pub line_cache: view::LineCache,
    pub moon_cache: view::MoonCache,
    pub own: OwnSettings,
    pub width: f32,
    pub height: f32,
    pub text_share: f32,
    pub telling: Telling,
    pub here: TimeZone,
    pub frozen: Option<Timestamp>,
    pub is_unfolded: bool,
    pub unfolded_warnings: HashSet<String>,
    announced_warnings: HashSet<String>,
    located_spots: HashSet<Spot>,
    pub client: Option<Arc<SkyClient>>,
    pub writer: Writer,
    pub opener: Opener,
    icons: (Option<Picture>, Option<Picture>),
    waiting: VecDeque<Job>,
    in_flight: Option<Job>,
    jobs: Option<Sender<Job>>,
    keeper: Option<Resting<Vec<WeatherPlace>>>,
    unkept: usize,
    post: Option<Post<Message>>,
    drawn_quarter: i64,
    to_be_served: Option<Option<Alone>>,
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Own(OwnAsked::from(change))
    }
}

pub fn spot_of(place: &WeatherPlace) -> Spot {
    let tenths = |degrees: Tenths| (degrees.degrees() * 10.0).round() as i16;

    (tenths(place.latitude), tenths(place.longitude))
}

fn place_from_found(found: &Place) -> WeatherPlace {
    let coords = found.coords.rounded();

    WeatherPlace {
        name: found.name.clone(),
        region: found.subtitle().unwrap_or_default(),
        country_code: found.country_code.clone().unwrap_or_default(),
        latitude: Tenths::of(coords.latitude),
        longitude: Tenths::of(coords.longitude),
    }
}

fn spot_at(coords: Coords) -> Spot {
    let tenths = |degrees: f64| (degrees * 10.0).round() as i16;

    (tenths(coords.latitude), tenths(coords.longitude))
}

fn coords_of(place: &WeatherPlace) -> Option<Coords> {
    Coords::new(place.latitude.degrees(), place.longitude.degrees()).ok()
}

impl Job {
    fn coords(&self) -> Coords {
        match self {
            Self::Read(coords) | Self::Fetch { coords, .. } | Self::Locate { coords, .. } => {
                *coords
            }
        }
    }

    fn is_for(&self, spot: Spot) -> bool {
        spot_at(self.coords()) == spot
    }
}

fn ui_language() -> String {
    let language = vde_words::locale_for("LC_MESSAGES");

    language
        .split(['_', '.', '-', '@'])
        .next()
        .filter(|language| language.len() == 2)
        .unwrap_or("en")
        .to_owned()
}

fn units_of(settings: &Settings) -> Units {
    let usual = Units::of_the_person();
    let chosen = &settings.weather;

    Units {
        temperature: chosen
            .temperature
            .map_or(usual.temperature, |unit| match unit {
                Degrees::Celsius => TemperatureUnit::Celsius,
                Degrees::Fahrenheit => TemperatureUnit::Fahrenheit,
            }),
        wind: chosen.wind.map_or(usual.wind, |unit| match unit {
            Fast::KilometresAnHour => WindUnit::KilometresPerHour,
            Fast::MilesAnHour => WindUnit::MilesPerHour,
            Fast::MetresASecond => WindUnit::MetresPerSecond,
            Fast::Knots => WindUnit::Knots,
        }),
        precipitation: chosen
            .precipitation
            .map_or(usual.precipitation, |unit| match unit {
                Deep::Millimetres => PrecipitationUnit::Millimetres,
                Deep::Inches => PrecipitationUnit::Inches,
            }),
    }
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            places: Vec::new(),
            opened: 0,
            chosen_day: None,
            is_air: false,
            known: HashMap::new(),
            search: Search::default(),
            removed: None,
            stepped: None,
            pointed: None,
            chart: Rc::default(),
            sparklines: RefCell::new(HashMap::new()),
            line_cache: view::LineCache::default(),
            moon_cache: view::MoonCache::default(),
            own: OwnSettings::new(),
            width: 0.0,
            height: 0.0,
            text_share: 1.0,
            telling: Telling {
                dates: Dates::default(),
                units: Units::default(),
                zone: TimeZone::UTC,
            },
            here: TimeZone::system(),
            frozen: None,
            is_unfolded: false,
            unfolded_warnings: HashSet::new(),
            announced_warnings: HashSet::new(),
            located_spots: HashSet::new(),
            client: None,
            writer: Arc::new(|places| {
                Settings::change(|settings| settings.weather.places = places)
                    .inspect_err(|error| eprintln!("vde-weather: {error}"))
                    .is_ok()
            }),
            opener: Arc::new(|url| {
                let openers = Openers::load();
                let mimes = Mimes::load();

                openers
                    .of("x-scheme-handler/https", &mimes)
                    .first()
                    .copied()
                    .is_some_and(|browser| {
                        vde_programs::visit(browser, url, &vde_toolkit::said_to_a_new_program())
                            .inspect_err(|error| eprintln!("vde-weather: {error}"))
                            .is_ok()
                    })
            }),
            icons: (None, None),
            waiting: VecDeque::new(),
            in_flight: None,
            jobs: None,
            keeper: None,
            unkept: 0,
            post: None,
            drawn_quarter: 0,
            to_be_served: None,
        }
    }
}

impl Weather {
    pub fn to_be_served(alone: Option<Alone>) -> Self {
        Self {
            to_be_served: Some(alone),
            ..Self::default()
        }
    }

    pub fn now(&self) -> Timestamp {
        self.frozen.unwrap_or_else(Timestamp::now)
    }

    pub fn opened_place(&self) -> Option<&WeatherPlace> {
        self.places.get(self.opened)
    }

    pub fn preview_place(&self) -> Option<WeatherPlace> {
        let is_current = self.is_searching() && self.search.results_for == self.search.text.trim();

        is_current
            .then(|| self.search.results.get(self.search.marked))
            .flatten()
            .map(place_from_found)
    }

    pub fn shown_place(&self) -> Option<WeatherPlace> {
        self.preview_place()
            .or_else(|| self.opened_place().cloned())
    }

    pub fn is_previewing(&self) -> bool {
        self.preview_place().is_some()
    }

    pub fn known_of(&self, place: &WeatherPlace) -> Option<&Known> {
        self.known.get(&spot_of(place))
    }

    pub fn sparkline_of(&self, spot: Spot) -> soft_graph::Kept {
        self.sparklines
            .borrow_mut()
            .entry(spot)
            .or_default()
            .clone()
    }

    pub fn zone_of(&self, forecast: &Forecast) -> TimeZone {
        resolve_timezone(&forecast.timezone, forecast.utc_offset_seconds)
            .unwrap_or_else(|_| self.here.clone())
    }

    pub fn telling_for(&self, forecast: &Forecast) -> Telling {
        Telling {
            zone: self.zone_of(forecast),
            ..self.telling.clone()
        }
    }

    pub fn is_elsewhere(&self, forecast: &Forecast) -> bool {
        let now = self.now();

        self.zone_of(forecast).to_offset(now) != self.here.to_offset(now)
    }

    pub fn active_warnings_of<'a>(&'a self, forecast: &'a Forecast) -> Vec<&'a Warning> {
        forecast.active_warnings(self.now())
    }

    pub fn is_old(&self, known: &Known) -> bool {
        known.forecast.as_ref().is_some_and(|forecast| {
            self.now().as_second() - forecast.fetched_at.as_second()
                >= 2 * vde_sky::REFRESH_INTERVAL.as_secs().cast_signed()
        })
    }

    pub fn is_searching(&self) -> bool {
        self.search.text.trim().chars().count() >= MIN_QUERY
    }

    pub fn grown(&self, wide: f32) -> f32 {
        const GROWS_BY: f32 = 0.5;

        (wide * (1.0 + (self.text_share - 1.0).max(0.0) * GROWS_BY)).round()
    }

    pub fn is_narrow(&self) -> bool {
        self.width > 0.0 && self.width < self.grown(FOLDS_BELOW)
    }

    pub fn chosen_day_of<'a>(&self, forecast: &'a Forecast) -> Option<(usize, &'a DayForecast)> {
        if self.is_previewing() {
            return None;
        }

        let index = self.chosen_day.filter(|index| *index > 0)?;
        let today = self.telling_for(forecast).date(self.now());

        let day = told::days_from(forecast, today).nth(index)?;

        Some((index, day))
    }

    pub fn shown_hours<'a>(&self, forecast: &'a Forecast) -> (&'a [HourPoint], &'a [HourPoint]) {
        if let Some((_, day)) = self.chosen_day_of(forecast) {
            let zone = self.zone_of(forecast);

            told::hours_of_day(forecast, day.date, &zone)
        } else {
            (
                told::hours_from(forecast, self.now()),
                told::curve_hours_from(forecast, self.now()),
            )
        }
    }

    fn is_queued(&self, spot: Spot) -> bool {
        self.in_flight.as_ref().is_some_and(|job| job.is_for(spot))
            || self.waiting.iter().any(|job| job.is_for(spot))
    }

    fn fetch_job_for(&self, coords: Coords, spot: Spot) -> Job {
        let country_code = self
            .places
            .iter()
            .find(|place| spot_of(place) == spot && !place.country_code.is_empty())
            .map(|place| place.country_code.clone())
            .or_else(|| {
                self.preview_place()
                    .filter(|place| spot_of(place) == spot && !place.country_code.is_empty())
                    .map(|place| place.country_code)
            });

        Job::Fetch {
            coords,
            country_code,
            language: ui_language(),
        }
    }

    fn maybe_queue_locate(&mut self, coords: Coords, spot: Spot) {
        if !self.located_spots.contains(&spot)
            && let Some(place) = self
                .places
                .iter()
                .find(|place| spot_of(place) == spot && place.country_code.is_empty())
        {
            self.located_spots.insert(spot);
            self.waiting.push_back(Job::Locate {
                name: place.name.clone(),
                coords,
                language: ui_language(),
            });
        }
    }

    fn in_the_order_of_asking(&self) -> Vec<WeatherPlace> {
        let preview = self.preview_place();
        let opened = self.opened_place().cloned();
        let others = self
            .places
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != self.opened)
            .map(|(_, place)| place.clone());

        preview.into_iter().chain(opened).chain(others).collect()
    }

    pub fn wants(&mut self) {
        let now = self.now();

        for place in self.in_the_order_of_asking() {
            let Some(coords) = coords_of(&place) else {
                continue;
            };
            let spot = spot_of(&place);

            if self.is_queued(spot) {
                continue;
            }

            let known = self.known.entry(spot).or_default();

            if !known.is_read {
                self.waiting.push_back(Job::Read(coords));
            } else if known.policy.should_fetch(now, false) {
                let job = self.fetch_job_for(coords, spot);

                self.waiting.push_back(job);
            }
        }

        self.asks_next();
    }

    fn asks_next(&mut self) {
        if self.in_flight.is_some() {
            return;
        }

        let Some(jobs) = &self.jobs else {
            return;
        };

        if let Some(job) = self.waiting.pop_front()
            && jobs.send(job.clone()).is_ok()
        {
            self.in_flight = Some(job);
        }
    }

    fn puts_first(&mut self, spot: Spot) {
        let (mut first, others): (VecDeque<Job>, VecDeque<Job>) =
            self.waiting.drain(..).partition(|job| job.is_for(spot));

        first.extend(others);
        self.waiting = first;
    }

    fn opens(&mut self, at: usize) {
        if at >= self.places.len() {
            return;
        }

        self.own.leave();
        self.opened = at;
        self.chosen_day = None;
        self.is_air = false;
        self.stepped = None;
        self.pointed = None;
        self.is_unfolded = false;
        self.unfolded_warnings.clear();

        if let Some(spot) = self.opened_place().map(spot_of) {
            self.puts_first(spot);
        }

        self.wants();
    }

    fn keeps(&mut self) {
        if let Some(keeper) = &self.keeper {
            self.unkept += 1;
            keeper.keep(self.places.clone());
        }
    }

    fn starts(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();
        let client = self.client.get_or_insert_with(|| {
            let cache = ForecastCache::default_folder().map(ForecastCache::new);

            Arc::new(SkyClient::new(
                Proxies::FromEnvironment,
                Trust::System,
                cache,
            ))
        });

        self.jobs = Some(asking::forecasts(Arc::clone(client), post.clone()));

        let writer = Arc::clone(&self.writer);
        let heard = post.clone();

        self.keeper = Some(Resting::paced(WRITTEN_EVERY, move |mut all| {
            let count = all.len();

            if let Some(latest) = all.pop() {
                heard.send(Message::Kept(count, writer(latest)));
            }
        }));
        self.post = Some(post);
        self.wants();
    }

    fn types(&mut self, text: String) {
        let search = &mut self.search;

        search.text = text;
        search.debounce.typed(&search.text, Instant::now());
        search.serial += 1;
        search.failure = None;
        search.marked = 0;

        if let Some(stop) = search.stop.take() {
            stop.stop();
        }

        if search.text.trim().chars().count() < MIN_QUERY {
            search.results.clear();
            search.results_for.clear();
        } else {
            self.own.leave();
            self.is_air = false;
        }
    }

    pub fn searches(&mut self, at: Instant) -> bool {
        let Some(query) = self.search.debounce.ready_at(at) else {
            return false;
        };
        let (Some(client), Some(post)) = (&self.client, &self.post) else {
            return false;
        };

        let language = ui_language();

        self.search.stop = Some(asking::search(
            Arc::clone(client),
            post.clone(),
            (self.search.serial, query, language),
        ));

        true
    }

    fn previews(&mut self, at: usize) {
        if at >= self.search.results.len() {
            return;
        }

        self.search.marked = at;
        self.own.leave();
        self.is_air = false;
        self.chosen_day = None;
        self.stepped = None;
        self.pointed = None;

        if let Some(spot) = self.preview_place().map(|place| spot_of(&place)) {
            self.puts_first(spot);
        }

        self.wants();
    }

    fn adds(&mut self, at: usize, desk: &mut Desk<Message>) {
        let Some(found) = self.search.results.get(at) else {
            return;
        };
        let place = place_from_found(found);
        let here = self
            .places
            .iter()
            .position(|other| key_of_a_place(other) == key_of_a_place(&place));

        let at = here.unwrap_or_else(|| {
            self.places.push(place);
            self.places.len() - 1
        });

        self.types(String::new());
        self.removed = None;

        if here.is_none() {
            self.keeps();
        }

        self.opens(at);

        if let Some(key) = self.opened_place().map(key_of_a_place) {
            desk.give_the_keys_to_an_area(key);
        }
    }

    fn removes(&mut self, at: usize, desk: &mut Desk<Message>) {
        if at >= self.places.len() {
            return;
        }

        let place = self.places.remove(at);
        let kept: Vec<Spot> = self.places.iter().map(spot_of).collect();

        self.waiting
            .retain(|job| kept.iter().any(|spot| job.is_for(*spot)));

        if at < self.opened || self.opened >= self.places.len() {
            self.opened = self.opened.saturating_sub(1);
        }

        self.chosen_day = None;
        self.is_air = false;
        self.stepped = None;
        self.pointed = None;
        desk.announce(words::removed(place.name.clone()));
        self.removed = Some((at, place));
        self.keeps();
        self.wants();
        desk.renew_the_commands();
    }

    fn undoes(&mut self) {
        let Some((at, place)) = self.removed.take() else {
            return;
        };
        let at = at.min(self.places.len());

        self.places.insert(at, place);
        self.keeps();
        self.opens(at);
    }

    fn moves(&mut self, from: usize, to: usize) {
        if from >= self.places.len() || from == to {
            return;
        }

        let opened = self.opened_place().map(key_of_a_place);
        let place = self.places.remove(from);

        self.places.insert(to.min(self.places.len()), place);
        self.opened = self
            .places
            .iter()
            .position(|place| Some(key_of_a_place(place)) == opened)
            .unwrap_or_default();
    }

    fn steps(&mut self, steer: Steer) {
        let hours = self.hours_shown();

        if hours == 0 {
            return;
        }

        self.stepped = match steer {
            Steer::Moves(Towards::Right) | Steer::Sizes(Towards::Right) => {
                Some(self.stepped.map_or(0, |at| (at + 1).min(hours - 1)))
            }

            Steer::Moves(Towards::Left) | Steer::Sizes(Towards::Left) => {
                Some(self.stepped.map_or(0, |at| at.saturating_sub(1)))
            }

            Steer::Takes => self.stepped.map_or(Some(0), |_| None),
            Steer::Back => None,
            Steer::Moves(_) | Steer::Sizes(_) => self.stepped,
        };
    }

    pub fn hours_shown(&self) -> usize {
        self.shown_place()
            .and_then(|place| self.known_of(&place)?.forecast.as_ref())
            .map_or(0, |forecast| self.shown_hours(forecast).0.len())
    }

    pub fn can_try_again(&self) -> bool {
        let now = self.now();

        self.shown_place()
            .and_then(|place| self.known_of(&place))
            .is_some_and(|known| known.failure.is_some() && known.policy.held_until(now).is_none())
    }

    fn refreshes(&mut self, at: Option<usize>) {
        let now = self.now();
        let target = match at {
            Some(index) => self.places.get(index).cloned(),
            None => self.shown_place(),
        };

        let Some(place) = target else {
            return;
        };
        let (Some(coords), spot) = (coords_of(&place), spot_of(&place)) else {
            return;
        };
        let may = self
            .known
            .get(&spot)
            .is_none_or(|known| known.policy.should_fetch(now, true));

        if may && !self.is_queued(spot) {
            let job = self.fetch_job_for(coords, spot);

            self.waiting.push_front(job);
            self.asks_next();
        }
    }

    fn tries_again(&mut self) {
        let now = self.now();

        for place in self.in_the_order_of_asking() {
            let (Some(coords), spot) = (coords_of(&place), spot_of(&place)) else {
                continue;
            };
            let may = self.known.get(&spot).is_some_and(|known| {
                known.failure.is_some() && known.policy.should_fetch(now, true)
            });

            if may && !self.is_queued(spot) {
                let job = self.fetch_job_for(coords, spot);

                self.waiting.push_back(job);
            }
        }

        self.asks_next();
    }

    fn visits(&self, url: &str) {
        let Some(url) = sanitize_https_url(url) else {
            return;
        };
        let opener = Arc::clone(&self.opener);
        let post = self.post.clone();

        thread::spawn(move || {
            if !opener(&url)
                && let Some(post) = post
            {
                post.send(Message::NoBrowser);
            }
        });
    }

    fn hears_an_answer(
        &mut self,
        coords: Coords,
        answer: Result<Box<Forecast>, Failure>,
        desk: &mut Desk<Message>,
    ) {
        let now = self.now();
        let spot = spot_at(coords);
        let place_name = self
            .places
            .iter()
            .find(|place| spot_of(place) == spot)
            .map(|place| place.name.clone());

        let mut announcements = Vec::new();
        let mut should_locate = false;

        {
            let known = self.known.entry(spot).or_default();

            match answer {
                Ok(mut forecast) => {
                    if (forecast.warnings_incomplete || forecast.warnings_fetched_at.is_none())
                        && let Some(previous) = &known.forecast
                    {
                        let merged = merge_warnings(forecast.warnings, &previous.warnings, now);

                        forecast.warnings = merged;

                        if forecast.warnings_fetched_at.is_none() && !forecast.warnings.is_empty() {
                            forecast.warnings_fetched_at = previous.warnings_fetched_at;
                        }
                    }

                    let forecast: Rc<Forecast> = Rc::from(forecast);

                    if let Some(place_name) = place_name {
                        let telling = Telling {
                            zone: resolve_timezone(&forecast.timezone, forecast.utc_offset_seconds)
                                .unwrap_or_else(|_| self.here.clone()),
                            ..self.telling.clone()
                        };

                        for warning in forecast.active_warnings(now) {
                            if warning.severity.is_high()
                                && self.announced_warnings.insert(warning.id.clone())
                            {
                                announcements.push(words::warning_announced(
                                    warning.event.clone(),
                                    place_name.clone(),
                                    warning.severity.name(),
                                    telling.since(warning.expires, now),
                                ));
                            }
                        }
                    }

                    known.forecast = Some(forecast);
                    known.failure = None;
                    known.policy.record_success(now);
                    should_locate = known.policy.is_network_online();
                }

                Err(failure) => {
                    known.failure = Some(failure);
                    known.policy.record_failure(now, failure.retry_after());
                }
            }
        }

        for announcement in announcements {
            desk.announce(announcement);
        }

        self.in_flight = None;

        if should_locate {
            self.maybe_queue_locate(coords, spot);
        }

        self.asks_next();
    }

    fn hears_a_country(&mut self, coords: Coords, country_code: Option<String>) {
        self.in_flight = None;

        let spot = spot_at(coords);
        let mut updated = false;

        if let Some(code) = country_code
            .map(|text| text.trim().to_ascii_uppercase())
            .filter(|text| !text.is_empty())
        {
            for place in &mut self.places {
                if spot_of(place) == spot && place.country_code.is_empty() {
                    place.country_code = code.clone();
                    updated = true;
                }
            }

            if updated {
                self.keeps();
            }

            if warning_source_for_country(&code).is_some() && !self.is_queued(spot) {
                let job = self.fetch_job_for(coords, spot);

                self.waiting.push_front(job);
            }
        }

        self.asks_next();
    }

    fn hears_what_was_kept(&mut self, coords: Coords, kept: Option<Box<Forecast>>) {
        let spot = spot_at(coords);
        let (should_fetch, is_online) = {
            let known = self.known.entry(spot).or_default();

            known.is_read = true;

            if let Some(forecast) = kept {
                known.policy.record_success(forecast.fetched_at);
                known.forecast = Some(Rc::from(forecast));
            }

            (
                known
                    .policy
                    .should_fetch(self.frozen.unwrap_or_else(Timestamp::now), false),
                known.policy.is_network_online(),
            )
        };

        self.in_flight = None;

        if should_fetch {
            let job = self.fetch_job_for(coords, spot);

            self.waiting.push_front(job);
        } else if is_online {
            self.maybe_queue_locate(coords, spot);
        }

        self.asks_next();
    }

    fn does(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::AskedAgain(AskedAgain { token, .. }) => {
                if let Some(token) = token {
                    desk.come_forward(token);
                }
            }

            Message::Begins => self.starts(desk),
            Message::OwnIcons(small, large) => self.icons = (small, large),
            Message::Read(coords, kept) => self.hears_what_was_kept(coords, kept),
            Message::Answered(coords, answer) => self.hears_an_answer(coords, answer, desk),
            Message::Located(coords, code) => self.hears_a_country(coords, code),
            Message::Typed(text) => self.types(text),

            Message::Entered => {
                let is_current = self.search.results_for == self.search.text.trim();

                if is_current && !self.search.results.is_empty() {
                    self.adds(self.search.marked, desk);
                }
            }

            Message::Previews(at) => self.previews(at),
            Message::Adds(at) => self.adds(at, desk),

            Message::Found(serial, found) => {
                if serial == self.search.serial {
                    let search = &mut self.search;

                    search.results_for = search.text.trim().to_owned();
                    search.marked = 0;

                    match found {
                        Ok(places) => {
                            search.results = places;
                            search.failure = None;
                        }

                        Err(failure) => {
                            search.results.clear();
                            search.failure = Some(failure);
                        }
                    }

                    if !self.search.results.is_empty() {
                        self.wants();
                    }
                }
            }

            Message::Opens(at) => {
                self.opens(at);
                desk.renew_the_commands();
            }

            Message::PicksDay(at) => {
                self.chosen_day = (at > 0).then_some(at);
                self.stepped = None;
                self.pointed = None;
            }

            Message::BackToNow => {
                self.chosen_day = None;
                self.stepped = None;
                self.pointed = None;
            }

            Message::OpensAir => {
                self.own.leave();
                self.is_air = true;
                self.stepped = None;
                self.pointed = None;
            }

            Message::LeavesAir => self.is_air = false,
            Message::Refreshes(at) => self.refreshes(at),
            Message::Removes(at) => self.removes(at, desk),
            Message::Undoes => self.undoes(),

            Message::Shuffled(key, Shuffle::To(to)) => {
                if let Some(from) = self
                    .places
                    .iter()
                    .position(|place| key_of_a_place(place) == key)
                {
                    self.moves(from, to);
                }
            }

            Message::Shuffled(_, Shuffle::Away | Shuffle::LetGo) => self.keeps(),

            Message::Moves(from, by) => {
                let to = from.checked_add_signed(by);

                if let Some(to) = to.filter(|to| *to < self.places.len()) {
                    self.moves(from, to);
                    self.keeps();
                }
            }

            Message::MovesBy(by) => {
                let to = self.opened.checked_add_signed(by);

                if let Some(to) = to.filter(|to| *to < self.places.len()) {
                    self.moves(self.opened, to);
                    self.keeps();
                }
            }

            Message::Steps(steer) => self.steps(steer),
            Message::Marks(at) => self.stepped = (at < self.hours_shown()).then_some(at),
            Message::TriesAgain => self.tries_again(),
            Message::Visits => self.visits(OPEN_METEO),
            Message::VisitsUrl(url) => self.visits(&url),

            Message::TogglesWarning(id) => {
                if !self.unfolded_warnings.remove(&id) {
                    self.unfolded_warnings.insert(id);
                }
            }

            Message::NoBrowser => desk.say(words::no_browser()),

            Message::Kept(writes, is_kept) => {
                self.unkept = self.unkept.saturating_sub(writes);

                if !is_kept {
                    desk.say(words::not_saved());
                }
            }

            Message::Seeks => {
                self.own.leave();
                self.is_unfolded = true;
                desk.give_the_keys_to_a_field(SEARCH);
            }

            Message::Unfolds(is_unfolded) => self.is_unfolded = is_unfolded,

            Message::Own(asked) => {
                self.own.update(asked, desk);
                self.telling.units = units_of(self.own.now());
            }
        }
    }

    fn takes_a_key(&mut self, event: &KeyEvent, desk: &Desk<Message>) -> Option<Message> {
        if event.stroke == Stroke::Release {
            return None;
        }

        let keys = desk.who_has_the_keys();
        let is_searching = matches!(keys, Keys::Field(field) if field == SEARCH);
        let is_writing = matches!(keys, Keys::Field(_));
        let plain = event.modifiers.is_empty();
        let control = event.modifiers == Modifiers::CONTROL;

        match event.key {
            Key::Up | Key::Down if plain && is_searching && !self.search.results.is_empty() => {
                let last = self.search.results.len() - 1;
                let next = if event.key == Key::Up {
                    self.search.marked.saturating_sub(1)
                } else {
                    (self.search.marked + 1).min(last)
                };

                Some(Message::Previews(next))
            }

            Key::Left if plain && !is_writing && !self.is_air && self.hours_shown() > 0 => {
                Some(Message::Steps(Steer::Moves(Towards::Left)))
            }

            Key::Right if plain && !is_writing && !self.is_air && self.hours_shown() > 0 => {
                Some(Message::Steps(Steer::Moves(Towards::Right)))
            }

            Key::Escape if plain && is_searching && !self.search.text.is_empty() => {
                Some(Message::Typed(String::new()))
            }

            Key::Escape if plain && self.is_unfolded => Some(Message::Unfolds(false)),
            Key::Escape if plain && self.is_air => Some(Message::LeavesAir),
            Key::Escape if plain && self.stepped.is_some() => Some(Message::Steps(Steer::Back)),
            Key::Escape if plain && self.chosen_day.is_some() => Some(Message::BackToNow),

            Key::Delete if plain && !is_writing && !self.places.is_empty() => {
                Some(Message::Removes(self.opened))
            }

            Key::Function(5) if plain && !is_writing => Some(Message::Refreshes(None)),
            Key::Letter('z') if control && !is_writing => Some(Message::Undoes),
            _ => None,
        }
    }

    fn hour_at(&self, at: Option<(f32, f32)>) -> Option<usize> {
        let chart = self.chart.get();
        let (x, y) = at?;
        let hours = self.hours_shown();

        if hours < 2 || !chart.holds(x, y) {
            return None;
        }

        let step = chart.width / 24.0;

        Some((((x - chart.x) / step).round().max(0.0) as usize).min(hours - 1))
    }
}

pub fn key_of_a_place(place: &WeatherPlace) -> String {
    let (latitude, longitude) = spot_of(place);

    format!("place:{latitude}:{longitude}:{}", place.name)
}

pub fn entry(icon: Icon, text: &str, chord: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: if chord.is_empty() {
            Vec::new()
        } else {
            vec![chord.to_owned()]
        },
        marked: None,
    }
}

impl App for Weather {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        words::weather().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icons.0.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::weather(),
            sentence: words::forecast_for_places(),
            picture: self.icons.1.clone(),
        })
    }

    fn size(&self) -> Size {
        Size {
            width: 1060,
            height: 760,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 360,
            height: 420,
        }
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let has_changed =
            (self.width.to_bits(), self.height.to_bits()) != (width.to_bits(), height.to_bits());

        self.width = width;
        self.height = height;
        has_changed
    }

    fn pointer(&self) -> &'static str {
        "default"
    }

    fn page(&self) -> String {
        if self.own.is_in_front() {
            return "settings".to_owned();
        }

        if self.is_air {
            return "air".to_owned();
        }

        self.shown_place()
            .map_or_else(String::new, |place| key_of_a_place(&place))
    }

    fn view(&self) -> Element<Message> {
        view::window(self)
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        self.does(message, desk);
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if self.own.is_in_front() || desk.has_a_dialog() {
            return Heeded::Not;
        }

        match input {
            Input::Key(event) => match self.takes_a_key(event, desk) {
                Some(message) => {
                    self.does(message, desk);
                    Heeded::Anew
                }

                None => Heeded::Not,
            },

            Input::Pointed(at) => {
                if self.is_air {
                    if self.pointed.is_some() {
                        self.pointed = None;
                        return Heeded::Anew;
                    }

                    return Heeded::Not;
                }

                let pointed = self.hour_at(at);

                if pointed == self.pointed {
                    return Heeded::Not;
                }

                self.pointed = pointed;
                Heeded::Anew
            }

            Input::Pressed(..) if self.stepped.is_some() => {
                self.stepped = None;
                Heeded::Anew
            }

            _ => Heeded::Not,
        }
    }

    fn voiced(&self, _whole: Rect, _measure: &Measure) -> Vec<Voiced<Message>> {
        if self.own.is_in_front() || self.is_air {
            return Vec::new();
        }

        view::hours_in_words(self)
    }

    fn catches_up_at(&self) -> Option<Instant> {
        let clock = Instant::now();
        let now = self.now();
        let search = self
            .search
            .debounce
            .remaining(clock)
            .map(|left| clock + left);

        if self.frozen.is_some() || self.jobs.is_none() || self.places.is_empty() {
            return search;
        }

        let next_quarter = QUARTER - now.as_second().rem_euclid(QUARTER);
        let next_ask = self
            .places
            .iter()
            .filter(|place| !self.is_queued(spot_of(place)))
            .filter_map(|place| self.known_of(place)?.policy.next_allowed())
            .map(|at| (at.as_second() - now.as_second()).max(1))
            .min();
        let next_expiry = self
            .places
            .iter()
            .filter_map(|place| self.known_of(place)?.forecast.as_ref())
            .flat_map(|forecast| forecast.warnings.iter())
            .filter(|warning| warning.expires > now)
            .map(|warning| (warning.expires.as_second() - now.as_second()).max(1))
            .min();

        let seconds = [Some(next_quarter), next_ask, next_expiry]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(next_quarter);

        let refresh = clock + Duration::from_secs(seconds.max(1).cast_unsigned());

        Some(search.map_or(refresh, |search| search.min(refresh)))
    }

    fn catches_up(&mut self) -> bool {
        let quarter = self.now().as_second().div_euclid(QUARTER);
        let has_searched = self.searches(Instant::now());

        let has_passed = self.drawn_quarter != quarter;

        self.drawn_quarter = quarter;
        self.wants();
        has_searched || has_passed
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let mut commands = self.own.commands();

        if self.own.is_in_front() {
            return commands;
        }

        let on = |icon, name: &str, means, modifiers, key| {
            Command::new(icon, name, means).on(Chord::new(modifiers, key))
        };

        commands.push(on(
            Icon::Plus,
            words::add_place(),
            Message::Seeks,
            Modifiers::CONTROL,
            Key::Letter('n'),
        ));
        commands.push(on(
            Icon::Restart,
            words::refresh(),
            Message::TriesAgain,
            Modifiers::CONTROL,
            Key::Letter('r'),
        ));

        if self.places.len() > 1 {
            commands.push(on(
                Icon::Above,
                common::move_up(),
                Message::MovesBy(-1),
                Modifiers::ALT,
                Key::Up,
            ));
            commands.push(on(
                Icon::Below,
                common::move_down(),
                Message::MovesBy(1),
                Modifiers::ALT,
                Key::Down,
            ));
        }

        if !self.places.is_empty() {
            commands.push(Command::new(
                Icon::Trash,
                words::remove(),
                Message::Removes(self.opened),
            ));
        }

        commands
    }

    fn has_settings(&self) -> bool {
        true
    }

    fn opens_its_settings(&self) -> Option<Message> {
        (!self.own.is_in_front()).then_some(Message::Own(OwnAsked::Open))
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        self.own.leaf(name)
    }

    fn leaf_turned(&mut self, _name: &'static str, _is_open: bool, _desk: &mut Desk<Message>) {
        self.own.leaf_turned();
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        self.own.settled(settings);
        self.text_share = settings.text_of(&own_name()).share() as f32;
        self.telling.dates = Dates::of_the_person(settings.time.hours);
        self.telling.units = units_of(self.own.now());

        let places = &self.own.now().weather.places;

        if self.unkept == 0 && *places != self.places {
            let opened = self.opened_place().map(key_of_a_place);

            self.places = places.clone();
            self.opened = self
                .places
                .iter()
                .position(|place| Some(key_of_a_place(place)) == opened)
                .unwrap_or_default();
            self.wants();
        }

        desk.renew_the_commands();
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        thread::spawn({
            let post = post.clone();

            move || {
                let drawn = |side| own_icons::drawn(own_icons::WEATHER, side, None);

                post.send(Message::OwnIcons(drawn(18), drawn(128)))
            }
        });

        if let Some(Some(alone)) = self.to_be_served.take() {
            let heard = post.clone();

            alone.hears(move |again| heard.send(Message::AskedAgain(again)));
        }

        self.does(Message::Begins, desk);
    }
}

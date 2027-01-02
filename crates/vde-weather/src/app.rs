use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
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
    Coords, Forecast, ForecastCache, Place, PrecipitationUnit, RefreshPolicy, SearchDebounce,
    SkyClient, TemperatureUnit, Units, WindUnit, resolve_timezone,
};
use vde_toolkit::{
    About, Alone, App, AskedAgain, Command, Desk, Element, Heeded, Input, Keys, Leaf, OwnAsked,
    OwnSettings, Post, Resting, Shuffle, Steer, TitleButton, Towards, Voiced,
    config::{Deep, Degrees, Fast, Settings, Tenths, WeatherPlace},
    own_name,
    sheet::Change,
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
pub type Spot = (i16, i16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Temperature(Option<Degrees>),
    Wind(Option<Fast>),
    Precipitation(Option<Deep>),
}

#[derive(Clone, Debug)]
pub enum Message {
    AskedAgain(AskedAgain),
    Begins,
    OwnIcons(Option<Picture>, Option<Picture>),
    Read(Coords, Option<Box<Forecast>>),
    Answered(Coords, Result<Box<Forecast>, Failure>),
    Typed(String),
    Entered,
    Adds(usize),
    Found(u64, Result<Vec<Place>, Failure>),
    Opens(usize),
    Removes(usize),
    Undoes,
    Shuffled(Spot, Shuffle),
    MovesBy(isize),
    Steps(Steer),
    Marks(usize),
    TriesAgain,
    Visits,
    NoBrowser,
    Kept(usize, bool),
    Seeks,
    Unfolds(bool),
    Chooses(Unit),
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
    pub known: HashMap<Spot, Known>,
    pub search: Search,
    pub removed: Option<(usize, WeatherPlace)>,
    pub stepped: Option<usize>,
    pub pointed: Option<usize>,
    pub chart: Rc<Cell<Rect>>,
    pub own: OwnSettings,
    pub width: f32,
    pub height: f32,
    pub text_share: f32,
    pub telling: Telling,
    pub here: TimeZone,
    pub frozen: Option<Timestamp>,
    pub is_unfolded: bool,
    pub client: Option<Arc<SkyClient>>,
    pub writer: Writer,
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

fn spot_at(coords: Coords) -> Spot {
    let tenths = |degrees: f64| (degrees * 10.0).round() as i16;

    (tenths(coords.latitude), tenths(coords.longitude))
}

fn coords_of(place: &WeatherPlace) -> Option<Coords> {
    Coords::new(place.latitude.degrees(), place.longitude.degrees()).ok()
}

impl Job {
    fn coords(self) -> Coords {
        match self {
            Self::Read(coords) | Self::Fetch(coords) => coords,
        }
    }

    fn is_for(self, spot: Spot) -> bool {
        spot_at(self.coords()) == spot
    }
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
            known: HashMap::new(),
            search: Search::default(),
            removed: None,
            stepped: None,
            pointed: None,
            chart: Rc::default(),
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
            client: None,
            writer: Arc::new(|places| {
                Settings::change(|settings| settings.weather.places = places)
                    .inspect_err(|error| eprintln!("vde-weather: {error}"))
                    .is_ok()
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

    pub fn known_of(&self, place: &WeatherPlace) -> Option<&Known> {
        self.known.get(&spot_of(place))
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

    fn is_queued(&self, spot: Spot) -> bool {
        self.in_flight.is_some_and(|job| job.is_for(spot))
            || self.waiting.iter().any(|job| job.is_for(spot))
    }

    fn in_the_order_of_asking(&self) -> Vec<WeatherPlace> {
        let opened = self.opened_place().cloned();
        let others = self
            .places
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != self.opened)
            .map(|(_, place)| place.clone());

        opened.into_iter().chain(others).collect()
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
                self.waiting.push_back(Job::Fetch(coords));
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
            && jobs.send(job).is_ok()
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

        self.opened = at;
        self.stepped = None;
        self.pointed = None;
        self.is_unfolded = false;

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
        }
    }

    pub fn searches(&mut self, at: Instant) -> bool {
        let Some(query) = self.search.debounce.ready_at(at) else {
            return false;
        };
        let (Some(client), Some(post)) = (&self.client, &self.post) else {
            return false;
        };

        let language = vde_words::locale_for("LC_MESSAGES");
        let language = language
            .split(['_', '.', '-', '@'])
            .next()
            .filter(|language| language.len() == 2)
            .unwrap_or("en")
            .to_owned();

        self.search.stop = Some(asking::search(
            Arc::clone(client),
            post.clone(),
            (self.search.serial, query, language),
        ));

        true
    }

    fn adds(&mut self, at: usize, desk: &mut Desk<Message>) {
        let Some(found) = self.search.results.get(at) else {
            return;
        };
        let coords = found.coords.rounded();

        let place = WeatherPlace {
            name: found.name.clone(),
            region: found.subtitle().unwrap_or_default(),
            latitude: Tenths::of(coords.latitude),
            longitude: Tenths::of(coords.longitude),
        };
        let here = self
            .places
            .iter()
            .position(|other| spot_of(other) == spot_of(&place) && other.name == place.name);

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

        if let Some(spot) = self.opened_place().map(spot_of) {
            desk.give_the_keys_to_an_area(key_of_a_place(spot));
        }
    }

    fn removes(&mut self, at: usize, desk: &mut Desk<Message>) {
        if at >= self.places.len() {
            return;
        }

        let place = self.places.remove(at);

        if at < self.opened || self.opened >= self.places.len() {
            self.opened = self.opened.saturating_sub(1);
        }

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

        let opened = self.opened_place().map(spot_of);
        let place = self.places.remove(from);

        self.places.insert(to.min(self.places.len()), place);
        self.opened = self
            .places
            .iter()
            .position(|place| Some(spot_of(place)) == opened)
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
        self.opened_place()
            .and_then(|place| self.known_of(place)?.forecast.as_ref())
            .map_or(0, |forecast| told::hours_from(forecast, self.now()).len())
    }

    pub fn can_try_again(&self) -> bool {
        let now = self.now();

        self.opened_place()
            .and_then(|place| self.known_of(place))
            .is_some_and(|known| known.failure.is_some() && known.policy.held_until(now).is_none())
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
                self.waiting.push_back(Job::Fetch(coords));
            }
        }

        self.asks_next();
    }

    fn visits(&self) {
        let post = self.post.clone();

        thread::spawn(move || {
            let openers = Openers::load();
            let mimes = Mimes::load();

            let opened = openers
                .of("x-scheme-handler/https", &mimes)
                .first()
                .copied()
                .is_some_and(|browser| {
                    vde_programs::visit(browser, OPEN_METEO, &vde_toolkit::said_to_a_new_program())
                        .inspect_err(|error| eprintln!("vde-weather: {error}"))
                        .is_ok()
                });

            if !opened && let Some(post) = post {
                post.send(Message::NoBrowser);
            }
        });
    }

    fn hears_an_answer(&mut self, coords: Coords, answer: Result<Box<Forecast>, Failure>) {
        let now = self.now();
        let known = self.known.entry(spot_at(coords)).or_default();

        match answer {
            Ok(forecast) => {
                known.forecast = Some(Rc::from(forecast));
                known.failure = None;
                known.policy.record_success(now);
            }

            Err(failure) => {
                known.failure = Some(failure);
                known.policy.record_failure(now, failure.retry_after());
            }
        }

        self.in_flight = None;
        self.asks_next();
    }

    fn hears_what_was_kept(&mut self, coords: Coords, kept: Option<Box<Forecast>>) {
        let known = self.known.entry(spot_at(coords)).or_default();

        known.is_read = true;

        if let Some(forecast) = kept {
            known.policy.record_success(forecast.fetched_at);
            known.forecast = Some(Rc::from(forecast));
        }

        self.in_flight = None;

        if known
            .policy
            .should_fetch(self.frozen.unwrap_or_else(Timestamp::now), false)
        {
            self.waiting.push_front(Job::Fetch(coords));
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
            Message::Answered(coords, answer) => self.hears_an_answer(coords, answer),
            Message::Typed(text) => self.types(text),

            Message::Entered => {
                let is_current = self.search.results_for == self.search.text.trim();

                if is_current && !self.search.results.is_empty() {
                    self.adds(self.search.marked, desk);
                }
            }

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
                }
            }

            Message::Opens(at) => {
                self.opens(at);
                desk.renew_the_commands();
            }

            Message::Removes(at) => self.removes(at, desk),
            Message::Undoes => self.undoes(),

            Message::Shuffled(spot, Shuffle::To(to)) => {
                if let Some(from) = self.places.iter().position(|place| spot_of(place) == spot) {
                    self.moves(from, to);
                }
            }

            Message::Shuffled(_, Shuffle::Away | Shuffle::LetGo) => self.keeps(),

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
            Message::Visits => self.visits(),
            Message::NoBrowser => desk.say(words::no_browser()),

            Message::Kept(writes, is_kept) => {
                self.unkept = self.unkept.saturating_sub(writes);

                if !is_kept {
                    desk.say(words::not_saved());
                }
            }

            Message::Seeks => {
                self.is_unfolded = true;
                desk.give_the_keys_to_a_field(SEARCH);
            }

            Message::Unfolds(is_unfolded) => self.is_unfolded = is_unfolded,

            Message::Chooses(unit) => {
                let change = Change::by(move |settings| match unit {
                    Unit::Temperature(unit) => settings.weather.temperature = unit,
                    Unit::Wind(unit) => settings.weather.wind = unit,
                    Unit::Precipitation(unit) => settings.weather.precipitation = unit,
                });

                self.own.update::<Message>(OwnAsked::Change(change), desk);
                self.telling.units = units_of(self.own.now());
            }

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

                self.search.marked = if event.key == Key::Up {
                    self.search.marked.saturating_sub(1)
                } else {
                    (self.search.marked + 1).min(last)
                };
                Some(Message::Unfolds(self.is_unfolded))
            }

            Key::Escape if plain && is_searching && !self.search.text.is_empty() => {
                Some(Message::Typed(String::new()))
            }

            Key::Escape if plain && self.is_unfolded => Some(Message::Unfolds(false)),

            Key::Escape if plain && self.stepped.is_some() => Some(Message::Steps(Steer::Back)),

            Key::Delete if plain && !is_writing && !self.places.is_empty() => {
                Some(Message::Removes(self.opened))
            }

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

        let step = chart.width / (hours - 1) as f32;

        Some((((x - chart.x) / step).round().max(0.0) as usize).min(hours - 1))
    }

    pub fn menu_of_the_window(&self) -> Vec<Vec<Entry<Message>>> {
        let mut entries = vec![entry(Icon::Plus, words::add_a_place(), Message::Seeks)];

        if self.removed.is_some() {
            entries.push(entry(Icon::Undo, common::undo(), Message::Undoes));
        }

        if self.opened > 0 {
            entries.push(entry(Icon::Above, common::move_up(), Message::MovesBy(-1)));
        }

        if self.opened + 1 < self.places.len() {
            entries.push(entry(Icon::Below, common::move_down(), Message::MovesBy(1)));
        }

        if !self.places.is_empty() {
            entries.push(entry(
                Icon::Trash,
                words::remove_place(),
                Message::Removes(self.opened),
            ));
        }

        vec![
            entries,
            vec![entry(
                Icon::Settings,
                common::settings(),
                Message::Own(OwnAsked::Open),
            )],
        ]
    }
}

pub fn key_of_a_place((latitude, longitude): Spot) -> String {
    format!("place:{latitude}:{longitude}")
}

pub fn entry(icon: Icon, text: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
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
            width: 980,
            height: 668,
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

        self.opened_place()
            .map_or_else(String::new, |place| key_of_a_place(spot_of(place)))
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
        if self.own.is_in_front() {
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

        let seconds = next_ask.map_or(next_quarter, |ask| ask.min(next_quarter));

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

    fn title_buttons(&self) -> Vec<TitleButton<Message>> {
        if self.own.is_in_front() {
            return Vec::new();
        }

        let entries = self.menu_of_the_window();

        vec![TitleButton {
            menu: Some(Rc::new(move || entries.clone())),
            ..TitleButton::of(Icon::More, words::weather())
        }]
    }

    fn menu(&self) -> Vec<Vec<Entry<Message>>> {
        if self.own.is_in_front() {
            Vec::new()
        } else {
            self.menu_of_the_window()
        }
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
            words::add_a_place(),
            Message::Seeks,
            Modifiers::CONTROL,
            Key::Letter('n'),
        ));
        commands.push(on(
            Icon::Restart,
            words::try_again(),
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
                words::remove_place(),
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
            let opened = self.opened_place().map(spot_of);

            self.places = places.clone();
            self.opened = self
                .places
                .iter()
                .position(|place| Some(spot_of(place)) == opened)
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

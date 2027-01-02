use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    thread,
    time::{Duration, Instant},
};

use jiff::Timestamp;
use parking_lot::Mutex;
use vde_core::{Key, KeyEvent, Modifiers, Stroke};
use vde_dates::Dates;
use vde_fetching::{Proxies, Trust};
use vde_sky::{
    Coords, Endpoints, SkyClient, Units, Warning, WarningCertainty, WarningSeverity, WarningSource,
    WarningUrgency, parse_forecast,
};
use vde_toolkit::{
    Offscreen, OwnAsked, Shuffle, Steer, Towards, Wish,
    config::{Deep, Degrees, Fast, Settings, WeatherPlace},
    widgets::{Measure, Shape},
};

use crate::{
    app::{Message, Weather, key_of_a_place},
    asking::Failure,
    fixtures::{self, place},
};

const LONG: Duration = Duration::from_secs(20);

#[derive(Clone)]
struct Reply {
    status: u16,
    body: String,
    retry_after: Option<u64>,
    delay: Duration,
}

type Answers = Arc<dyn Fn(&str) -> Reply + Send + Sync>;

struct Server {
    addr: SocketAddr,
    asked: Arc<Mutex<Vec<String>>>,
    answers: Arc<Mutex<Answers>>,
}

fn ok(body: impl Into<String>) -> Reply {
    Reply {
        status: 200,
        body: body.into(),
        retry_after: None,
        delay: Duration::ZERO,
    }
}

fn usual(path: &str) -> Reply {
    if path.starts_with("/forecast") {
        ok(fixtures::Weather::default().forecast())
    } else if path.starts_with("/air") {
        ok(fixtures::AIR)
    } else {
        ok(fixtures::FOUND)
    }
}

fn answer(mut stream: TcpStream, asked: &Mutex<Vec<String>>, answers: &Mutex<Answers>) {
    let mut head = Vec::new();
    let mut chunk = [0; 4096];

    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(read) => head.extend_from_slice(&chunk[..read]),
        }
    }

    let head = String::from_utf8_lossy(&head);
    let path = head.split(' ').nth(1).unwrap_or("/").to_owned();

    asked.lock().push(path.clone());

    let answers = Arc::clone(&answers.lock());
    let reply = answers(&path);
    let retry = reply
        .retry_after
        .map_or_else(String::new, |seconds| format!("retry-after: {seconds}\r\n"));

    thread::sleep(reply.delay);

    let _ = write!(
        stream,
        "HTTP/1.1 {} Reply\r\ncontent-length: {}\r\nconnection: close\r\n{retry}\r\n{}",
        reply.status,
        reply.body.len(),
        reply.body
    );
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let answers: Arc<Mutex<Answers>> = Arc::new(Mutex::new(Arc::new(usual)));

        let (heard, told) = (Arc::clone(&asked), Arc::clone(&answers));

        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (heard, told) = (Arc::clone(&heard), Arc::clone(&told));

                thread::spawn(move || answer(stream, &heard, &told));
            }
        });

        Self {
            addr,
            asked,
            answers,
        }
    }

    fn answers(&self, answers: impl Fn(&str) -> Reply + Send + Sync + 'static) {
        *self.answers.lock() = Arc::new(answers);
    }

    fn client(&self) -> SkyClient {
        SkyClient::new(Proxies::None, Trust::System, None).with_endpoints(Endpoints {
            forecast: format!("http://{}/forecast", self.addr),
            air_quality: format!("http://{}/air", self.addr),
            geocoding: format!("http://{}/search", self.addr),
            nws_alerts: format!("http://{}/nws", self.addr),
            meteoalarm_atom: format!("http://{}/meteoalarm-", self.addr),
            eccc_alerts: format!("http://{}/eccc", self.addr),
        })
    }

    fn asked_for(&self, what: &str) -> usize {
        self.asked
            .lock()
            .iter()
            .filter(|path| path.starts_with(what))
            .count()
    }
}

struct Window {
    face: Offscreen<Weather>,
    server: Server,
    written: Receiver<Vec<WeatherPlace>>,
}

impl Window {
    fn open(places: Vec<WeatherPlace>) -> Self {
        let mut window = Self::made(places, Server::start());

        window.says(Message::Begins);
        window
    }

    fn made(places: Vec<WeatherPlace>, server: Server) -> Self {
        let (writes, written) = channel();
        let writes = Mutex::new(writes);
        let mut app = Weather::default();

        app.client = Some(Arc::new(server.client()));
        app.writer = Arc::new(move |places| writes.lock().send(places).is_ok());
        app.opener = Arc::new(|_| true);
        app.frozen = Some(fixtures::now());
        app.here = fixtures::here();

        let mut settings = Settings::default();

        settings.weather.places = places;
        settings.weather.temperature = Some(Degrees::Celsius);
        settings.weather.wind = Some(Fast::KilometresAnHour);
        settings.weather.precipitation = Some(Deep::Millimetres);

        let mut face = Offscreen::of(app, &settings, Measure::like(1.0, 8.0, 17.0));

        face.is_sized(980, 668);
        face.app_mut().telling.dates = Dates::default();

        Self {
            face,
            server,
            written,
        }
    }

    fn app(&self) -> &Weather {
        self.face.app()
    }

    fn says(&mut self, message: Message) {
        self.face.says(message);
    }

    fn waits_for(&mut self, is_there: impl Fn(&Self) -> bool) {
        let until = Instant::now() + LONG;

        while !is_there(self) {
            assert!(Instant::now() < until, "nothing came of it");

            thread::sleep(Duration::from_millis(5));
            self.face.hears_what_is_posted();
        }
    }

    fn has_the_forecast_of(&self, at: usize) -> bool {
        self.app()
            .places
            .get(at)
            .and_then(|place| self.app().known_of(place))
            .is_some_and(|known| known.forecast.is_some())
    }

    fn has_failed(&self, at: usize) -> Option<Failure> {
        self.app()
            .places
            .get(at)
            .and_then(|place| self.app().known_of(place))
            .and_then(|known| known.failure)
    }

    fn reads(&self) -> String {
        self.face
            .shapes()
            .into_iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.as_str().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn shows(&self, text: &str) -> bool {
        self.reads().contains(text)
    }

    fn presses(&mut self, key: Key, modifiers: Modifiers) {
        self.face.types(&KeyEvent {
            key,
            on_a_latin_layout: None,
            modifiers,
            text: String::new(),
            shifted: None,
            stroke: Stroke::Press,
        });
    }

    fn names(&self) -> Vec<&str> {
        self.app()
            .places
            .iter()
            .map(|place| place.name.as_str())
            .collect()
    }

    fn written(&mut self) -> Vec<String> {
        let places = self.written.recv_timeout(LONG).unwrap();

        places.into_iter().map(|place| place.name).collect()
    }

    fn searches_for(&mut self, town: &str) {
        self.says(Message::Typed(town.to_owned()));
        self.face
            .app_mut()
            .searches(Instant::now() + Duration::from_secs(1));
    }
}

fn two() -> Vec<WeatherPlace> {
    vec![
        place("Port Callow", 56.4, -5.5),
        place("Nordhaven", 62.0, 6.1),
    ]
}

#[test]
fn opened_for_the_first_time_it_says_whom_it_asks_and_asks_nobody() {
    let mut window = Window::open(Vec::new());

    window.face.hears_what_is_posted();

    assert!(window.shows("No places yet"));
    assert!(window.shows("Open-Meteo"));
    assert!(window.shows("Search for a place"));
    assert_eq!(window.server.asked.lock().len(), 0);
}

#[test]
fn a_town_typed_is_searched_for_and_enter_adds_the_marked_one_at_a_tenth_of_a_degree() {
    let mut window = Window::open(Vec::new());

    window.searches_for("Elms");
    window.waits_for(|window| !window.app().search.results.is_empty());

    assert!(window.shows("tead Market"));

    window.says(Message::Entered);

    assert_eq!(window.names(), ["Elmsby"]);
    assert_eq!(window.written(), ["Elmsby"]);

    window.waits_for(|window| window.has_the_forecast_of(0));

    let asked = window.server.asked.lock().clone();

    assert!(
        asked
            .iter()
            .any(|path| path.contains("latitude=55.1&longitude=-2.0")),
        "{asked:?}"
    );
    assert!(window.app().search.text.is_empty());
    assert!(window.shows("Updated "));
}

#[test]
fn an_answer_to_a_search_the_next_letter_has_overtaken_is_not_shown() {
    let mut window = Window::open(Vec::new());

    window.searches_for("Elm");
    window.says(Message::Typed("Elmz".to_owned()));
    window.says(Message::Found(1, Ok(Vec::new())));

    assert!(window.app().search.results_for.is_empty());
    assert!(window.shows("Searching"));
}

#[test]
fn a_place_removed_by_delete_is_back_where_it_was_after_undo() {
    let mut window = Window::open(two());

    window.presses(Key::Delete, Modifiers::NONE);

    assert_eq!(window.names(), ["Nordhaven"]);
    assert_eq!(window.written(), ["Nordhaven"]);
    assert!(window.shows("Removed"), "{}", window.reads());

    window.presses(Key::Letter('z'), Modifiers::CONTROL);

    assert_eq!(window.names(), ["Port Callow", "Nordhaven"]);
    assert_eq!(window.written(), ["Port Callow", "Nordhaven"]);
    assert_eq!(window.app().opened, 0);
}

#[test]
fn places_change_their_order_by_keys_and_by_dragging_and_the_opened_one_stays_opened() {
    let mut window = Window::open(two());

    window.presses(Key::Down, Modifiers::ALT);

    assert_eq!(window.names(), ["Nordhaven", "Port Callow"]);
    assert_eq!(window.app().opened, 1);
    assert_eq!(window.written(), ["Nordhaven", "Port Callow"]);

    let moved = key_of_a_place(&window.app().places[1]);

    window.says(Message::Shuffled(moved.clone(), Shuffle::To(0)));
    window.says(Message::Shuffled(moved, Shuffle::LetGo));

    assert_eq!(window.names(), ["Port Callow", "Nordhaven"]);
    assert_eq!(window.app().opened, 0);
    assert_eq!(window.written(), ["Port Callow", "Nordhaven"]);
}

#[test]
fn two_neighbours_that_share_a_forecast_are_still_two_places() {
    let mut window = Window::open(vec![
        place("Nordhaven", 62.0, 6.1),
        place("Port Callow", 56.4, -5.5),
        place("Callow Bay", 56.4, -5.5),
    ]);

    window.says(Message::Opens(2));

    let moved = key_of_a_place(&window.app().places[2]);

    window.says(Message::Shuffled(moved.clone(), Shuffle::To(0)));
    window.says(Message::Shuffled(moved, Shuffle::LetGo));

    assert_eq!(window.names(), ["Callow Bay", "Nordhaven", "Port Callow"]);
    assert_eq!(window.app().opened, 0);

    window.waits_for(|window| window.has_the_forecast_of(0) && window.has_the_forecast_of(1));

    assert_eq!(window.server.asked_for("/forecast"), 2);
}

#[test]
fn the_opened_place_is_asked_about_first_and_the_others_one_after_another() {
    let mut window = Window::open(two());

    window.waits_for(|window| window.has_the_forecast_of(0) && window.has_the_forecast_of(1));

    let asked = window.server.asked.lock().clone();

    assert!(asked[0].contains("latitude=56.4"), "{asked:?}");
    assert_eq!(window.server.asked_for("/forecast"), 2);
}

#[test]
fn a_slow_answer_goes_to_its_own_place_even_when_another_was_opened_meanwhile() {
    let server = Server::start();

    server.answers(|path| {
        let is_the_first = path.contains("latitude=56.4") && path.starts_with("/forecast");
        let warmer = if path.contains("latitude=62.0") {
            -11
        } else {
            0
        };

        if path.starts_with("/forecast") {
            Reply {
                delay: Duration::from_millis(if is_the_first { 150 } else { 0 }),
                ..ok(fixtures::Weather {
                    warmer,
                    ..fixtures::Weather::default()
                }
                .forecast())
            }
        } else {
            ok(fixtures::AIR)
        }
    });

    let mut window = Window::made(two(), server);

    window.says(Message::Begins);
    window.says(Message::Opens(1));
    window.waits_for(|window| window.has_the_forecast_of(0) && window.has_the_forecast_of(1));

    let temperature = |at: usize| {
        let app = window.app();
        let known = app.known_of(&app.places[at]).unwrap();

        known.forecast.as_ref().unwrap().current.temperature_c
    };

    assert_eq!((temperature(0), temperature(1)), (9.0, -2.0));
    assert!(window.shows("\u{2212}2°"));
}

#[test]
fn without_a_network_the_old_forecast_stays_with_the_time_it_is_from() {
    let mut window = Window::open(two());

    window.waits_for(|window| window.has_the_forecast_of(0));

    let coords = Coords::new(56.4, -5.5).unwrap();

    window.says(Message::Answered(coords, Err(Failure::NoNetwork)));

    assert!(window.has_the_forecast_of(0));
    assert_eq!(window.has_failed(0), Some(Failure::NoNetwork));
    assert!(window.shows("You are offline"));
    assert!(window.shows("This forecast is from"));
    assert!(window.shows("Try again"));
    assert!(window.app().can_try_again());
}

#[test]
fn a_service_that_asks_for_patience_is_not_asked_again_by_try_again() {
    let server = Server::start();

    server.answers(|_| Reply {
        status: 429,
        retry_after: Some(3600),
        ..ok("")
    });

    let mut window = Window::made(vec![place("Port Callow", 56.4, -5.5)], server);

    window.says(Message::Begins);
    window.waits_for(|window| window.has_failed(0).is_some());

    assert_eq!(
        window.has_failed(0),
        Some(Failure::Patience(Some(Duration::from_secs(3600))))
    );
    assert!(window.shows("asks to wait until"));
    assert!(!window.app().can_try_again());

    window.says(Message::TriesAgain);
    window.says(Message::Opens(0));

    assert_eq!(window.server.asked_for("/forecast"), 1);
}

#[test]
fn a_service_that_answers_nonsense_is_said_to_and_can_be_asked_again() {
    let server = Server::start();

    server.answers(|_| ok("<html>"));

    let mut window = Window::made(vec![place("Port Callow", 56.4, -5.5)], server);

    window.says(Message::Begins);
    window.waits_for(|window| window.has_failed(0).is_some());

    assert!(window.shows("The answer could not be read"));
    assert!(window.shows("There is no forecast"));

    window.server.answers(usual);
    window.says(Message::TriesAgain);
    window.waits_for(|window| window.has_the_forecast_of(0));

    assert_eq!(window.has_failed(0), None);
    assert!(!window.shows("could not be read"));
}

fn given(weather: fixtures::Weather) -> Window {
    let mut window = Window::made(vec![place("Port Callow", 56.4, -5.5)], Server::start());
    let coords = Coords::new(56.4, -5.5).unwrap();
    let forecast = parse_forecast(weather.forecast().as_bytes(), fixtures::now()).unwrap();

    window.says(Message::Answered(coords, Ok(Box::new(forecast))));
    window
}

#[test]
fn a_place_in_another_zone_says_its_own_time() {
    let home = given(fixtures::Weather::default());

    assert!(home.shows("Cloudy, feels like 5°"), "{}", home.reads());

    assert!(!home.shows("Local time"));

    let away = given(fixtures::Weather {
        zone: "Asia/Tokyo",
        offset: 9 * 3600,
        ..fixtures::Weather::default()
    });

    assert!(away.shows("Local time"));
}

#[test]
fn a_day_without_a_sunrise_is_said_in_words() {
    let window = given(fixtures::Weather {
        has_a_sunrise: false,
        ..fixtures::Weather::default()
    });

    assert!(window.shows("Does not rise"), "{}", window.reads());
    assert!(!window.shows("08:14"), "{}", window.reads());
    assert!(!window.shows("Rises at"), "{}", window.reads());
}

#[test]
fn rain_within_two_hours_is_drawn_and_named_and_none_is_not() {
    let wet = given(fixtures::Weather {
        is_wet_soon: true,
        ..fixtures::Weather::default()
    });

    assert!(wet.shows("3.2 mm"), "{}", wet.reads());

    let mut dry_json = fixtures::Weather::default().forecast();
    let dry_hours: String = (0..168).map(|_| "0.0").collect::<Vec<_>>().join(",");
    let rain_key = "\"precipitation\":[";

    if let Some(start) = dry_json.rfind(rain_key)
        && let Some(end) = dry_json[start..].find(']')
    {
        dry_json.replace_range(start + rain_key.len()..start + end, &dry_hours);
    }

    let mut dry = Window::made(vec![place("Port Callow", 56.4, -5.5)], Server::start());
    let coords = Coords::new(56.4, -5.5).unwrap();
    let forecast = parse_forecast(dry_json.as_bytes(), fixtures::now()).unwrap();

    dry.says(Message::Answered(coords, Ok(Box::new(forecast))));

    assert!(!dry.shows("3.2 mm"), "{}", dry.reads());
}

#[test]
fn the_hours_are_walked_with_the_arrows_and_told_in_a_card() {
    let mut window = given(fixtures::Weather::default());

    assert!(!window.shows("Temperature"));

    for _ in 0..8 {
        window.says(Message::Steps(Steer::Moves(Towards::Right)));
    }

    assert_eq!(window.app().stepped, Some(7));
    assert!(window.shows("Temperature"));
    assert!(window.shows("Gusts"));
    assert!(
        window.shows("5°, feels like \u{2212}2°"),
        "{}",
        window.reads()
    );

    window.presses(Key::Escape, Modifiers::NONE);

    assert_eq!(window.app().stepped, None);
}

#[test]
fn a_screen_reader_is_given_every_hour_in_words() {
    let window = given(fixtures::Weather::default());
    let hours = crate::view::hours_in_words(window.app());

    assert_eq!(hours.len(), 24);
}

#[test]
fn a_narrow_window_keeps_the_places_as_signs_beside_the_page() {
    let mut window = given(fixtures::Weather::default());

    window.face.is_sized(420, 600);

    assert!(window.app().is_narrow());
    assert!(!window.shows("Search for a place"));

    window.says(Message::Seeks);

    assert!(window.shows("Search for a place"));
}

#[test]
fn the_search_goes_by_keys_alone() {
    let mut window = Window::open(Vec::new());

    for letter in "Elms".chars() {
        window.face.types(&KeyEvent {
            key: Key::Letter(letter),
            on_a_latin_layout: None,
            modifiers: Modifiers::NONE,
            text: letter.to_string(),
            shifted: None,
            stroke: Stroke::Press,
        });
    }

    assert_eq!(window.app().search.text, "Elms");

    window.presses(Key::Escape, Modifiers::NONE);

    assert_eq!(window.app().search.text, "");
    assert!(window.shows("Search for a place"), "{}", window.reads());

    window.searches_for("Elms");
    window.waits_for(|window| !window.app().search.results.is_empty());
    window.presses(Key::Down, Modifiers::NONE);
    window.presses(Key::Down, Modifiers::NONE);
    window.presses(Key::Up, Modifiers::NONE);
    window.presses(Key::Enter, Modifiers::NONE);

    assert_eq!(window.names(), ["Elmshaven"]);
}

#[test]
fn the_units_somebody_chose_are_the_ones_shown() {
    let mut settings = Settings::default();

    settings.weather.places = vec![place("Port Callow", 56.4, -5.5)];
    settings.weather.temperature = Some(Degrees::Fahrenheit);
    settings.weather.wind = Some(Fast::Knots);

    let mut app = Weather::default();

    app.frozen = Some(fixtures::now());
    app.here = fixtures::here();

    let mut face = Offscreen::of(app, &settings, Measure::like(1.0, 8.0, 17.0));
    let coords = Coords::new(56.4, -5.5).unwrap();
    let forecast = fixtures::Weather::default().forecast();
    let forecast = parse_forecast(forecast.as_bytes(), fixtures::now()).unwrap();

    face.is_sized(980, 668);
    face.says(Message::Answered(coords, Ok(Box::new(forecast))));

    let shown = face
        .shapes()
        .into_iter()
        .filter_map(|shape| match shape {
            Shape::Text { text, .. } => Some(text.as_str().to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();

    assert!(shown.iter().any(|text| text == "48°"), "{shown:?}");
    assert!(shown.iter().any(|text| text.contains(" kn")), "{shown:?}");
}

#[test]
fn each_unit_on_the_settings_page_is_named() {
    let mut face = Offscreen::of(
        Weather::default(),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.is_sized(980, 668);
    face.says(Message::Own(OwnAsked::Open));

    let shown = face
        .shapes()
        .into_iter()
        .filter_map(|shape| match shape {
            Shape::Text { text, .. } => Some(text.as_str().to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();

    for name in ["Temperature", "Wind speed", "Rain", "Font", "Font size"] {
        assert!(shown.iter().any(|text| text == name), "{shown:?}");
    }
}

#[test]
fn pressing_a_day_shows_that_day_and_escape_returns_to_now() {
    let mut window = given(fixtures::Weather::default());

    assert!(window.shows("Next 7 days"));
    assert!(window.shows("Now"));

    window.says(Message::PicksDay(3));

    assert_eq!(window.app().chosen_day, Some(3));
    assert!(window.shows("Tuesday, 5 January"), "{}", window.reads());
    assert!(window.shows("Back to now"), "{}", window.reads());
    assert!(window.shows("This day"), "{}", window.reads());

    window.presses(Key::Escape, Modifiers::NONE);

    assert_eq!(window.app().chosen_day, None);
    assert!(window.shows("Port Callow"), "{}", window.reads());
}

#[test]
fn air_and_pollen_is_shown_only_when_air_quality_is_known() {
    let mut without_air = given(fixtures::Weather::default());

    assert!(
        !without_air.shows("Air and pollen"),
        "{}",
        without_air.reads()
    );
    assert!(!without_air.shows("Air quality"), "{}", without_air.reads());

    let coords = Coords::new(56.4, -5.5).unwrap();
    let mut forecast = parse_forecast(
        fixtures::Weather::default().forecast().as_bytes(),
        fixtures::now(),
    )
    .unwrap();

    forecast.air = Some(vde_sky::parse_air_quality(fixtures::AIR.as_bytes()).unwrap());
    without_air.says(Message::Answered(coords, Ok(Box::new(forecast))));

    assert!(
        without_air.shows("Air and pollen"),
        "{}",
        without_air.reads()
    );
    assert!(without_air.shows("Air quality"), "{}", without_air.reads());

    without_air.says(Message::OpensAir);

    assert!(without_air.app().is_air);
    assert!(
        without_air.shows("Air quality is good"),
        "{}",
        without_air.reads()
    );

    without_air.presses(Key::Escape, Modifiers::NONE);

    assert!(!without_air.app().is_air);
}

#[test]
fn searching_previews_the_selected_place_with_add_place_before_adding() {
    let mut window = Window::open(Vec::new());

    window.searches_for("Elms");
    window.waits_for(|window| !window.app().search.results.is_empty());

    assert!(window.shows("Places found"), "{}", window.reads());
    assert!(window.shows("Add place"), "{}", window.reads());
    assert!(window.app().places.is_empty());

    window.says(Message::Previews(1));

    assert_eq!(window.app().search.marked, 1);
    assert!(window.shows("Elmshaven"), "{}", window.reads());
    assert!(window.app().places.is_empty());

    window.says(Message::Adds(1));

    assert_eq!(window.names(), ["Elmshaven"]);
}

#[test]
fn moving_the_pointer_inside_one_hour_does_not_change_pointed_hour() {
    let mut window = given(fixtures::Weather::default());

    window.face.waits(Duration::from_secs(1));

    let chart = window.app().chart.get();
    let step = chart.width / 24.0;

    let first = window
        .face
        .on_the_surface((chart.x + step * 4.0, chart.y + 80.0));
    let near = window
        .face
        .on_the_surface((chart.x + step * 4.1, chart.y + 82.0));

    window.face.points(vde_toolkit::wayland::Pointed::Moved {
        x: first.0 - 1.0,
        y: first.1,
    });
    window.face.points(vde_toolkit::wayland::Pointed::Moved {
        x: first.0,
        y: first.1,
    });

    assert_eq!(window.app().pointed, Some(4));

    window.face.points(vde_toolkit::wayland::Pointed::Moved {
        x: near.0,
        y: near.1,
    });

    assert_eq!(window.app().pointed, Some(4));
}

fn sample_warning(
    id: &str,
    event: &str,
    severity: WarningSeverity,
    onset: Timestamp,
    expires: Timestamp,
    description: &str,
) -> Warning {
    Warning {
        id: id.to_owned(),
        source: WarningSource::Nws,
        event: event.to_owned(),
        severity,
        certainty: WarningCertainty::Likely,
        urgency: WarningUrgency::Expected,
        area: "Coastal District".to_owned(),
        sent: onset,
        onset: Some(onset),
        expires,
        headline: Some(format!("{event} in effect")),
        description: description.to_owned(),
        instruction: Some("Stay indoors and avoid coastal roads.".to_owned()),
        sender: "NWS Coastal Office".to_owned(),
        link: Some("https://www.weather.gov/alerts/example".to_owned()),
        language: Some("en-US".to_owned()),
    }
}

fn ts(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn given_with_warnings(weather: fixtures::Weather, warnings: Vec<Warning>) -> Window {
    let mut window = Window::made(
        vec![fixtures::place_in("Port Callow", "US", 56.4, -5.5)],
        Server::start(),
    );
    let coords = Coords::new(56.4, -5.5).unwrap();
    let mut forecast = parse_forecast(weather.forecast().as_bytes(), fixtures::now()).unwrap();

    forecast.warnings = warnings;
    forecast.warnings_fetched_at = Some(fixtures::now());
    window.says(Message::Answered(coords, Ok(Box::new(forecast))));
    window
}

#[test]
fn no_warnings_shows_nothing_about_warnings() {
    let window = given_with_warnings(fixtures::Weather::default(), Vec::new());

    assert!(!window.shows("Until "));
    assert!(!window.shows("What to do"));
    assert!(!window.shows("Issued by"));
    assert!(!window.shows("Official warnings are not available"));
    assert!(!window.shows("Official warnings could not be checked"));
}

#[test]
fn window_distinguishes_no_warnings_from_unavailable_unchecked_and_incomplete() {
    let mut unsupported = Window::made(
        vec![fixtures::place_in("Tokyo", "JP", 35.7, 139.7)],
        Server::start(),
    );
    let coords = Coords::new(35.7, 139.7).unwrap();
    let forecast = parse_forecast(
        fixtures::Weather::default().forecast().as_bytes(),
        fixtures::now(),
    )
    .unwrap();

    unsupported.says(Message::Answered(coords, Ok(Box::new(forecast))));

    assert!(
        unsupported.shows("Official warnings are not available for this place"),
        "{}",
        unsupported.reads()
    );

    let mut unchecked = Window::made(
        vec![fixtures::place_in("Port Callow", "US", 56.4, -5.5)],
        Server::start(),
    );
    let us_coords = Coords::new(56.4, -5.5).unwrap();
    let unchecked_forecast = parse_forecast(
        fixtures::Weather::default().forecast().as_bytes(),
        fixtures::now(),
    )
    .unwrap();

    unchecked.says(Message::Answered(
        us_coords,
        Ok(Box::new(unchecked_forecast)),
    ));

    assert!(
        unchecked.shows("Official warnings could not be checked"),
        "{}",
        unchecked.reads()
    );

    let warning = sample_warning(
        "w-partial",
        "Gale Warning",
        WarningSeverity::Severe,
        ts("2027-01-02T12:00:00Z"),
        ts("2027-01-02T18:00:00Z"),
        "Gale winds.",
    );
    let mut partial = Window::made(
        vec![fixtures::place_in("Port Callow", "US", 56.4, -5.5)],
        Server::start(),
    );
    let mut partial_forecast = parse_forecast(
        fixtures::Weather::default().forecast().as_bytes(),
        fixtures::now(),
    )
    .unwrap();

    partial_forecast.warnings = vec![warning];
    partial_forecast.warnings_fetched_at = Some(fixtures::now());
    partial_forecast.warnings_incomplete = true;
    partial.says(Message::Answered(us_coords, Ok(Box::new(partial_forecast))));

    assert!(
        partial.shows("Severe · Gale Warning"),
        "{}",
        partial.reads()
    );
    assert!(
        partial.shows("Some official warnings could not be checked"),
        "{}",
        partial.reads()
    );
}

#[test]
fn old_settings_without_country_code_backfills_country_and_fetches_warnings() {
    let old_toml = r#"[weather]
temperature = "celsius"

[[weather.places]]
name = "Elmsby"
region = "Northshire"
latitude = 55.1
longitude = -2.0
"#;
    let temp_path = std::env::temp_dir().join(format!(
        "vde-weather-old-settings-{}.toml",
        std::process::id()
    ));

    std::fs::write(&temp_path, old_toml).unwrap();

    let settings = Settings::read(&temp_path).unwrap();
    let _ = std::fs::remove_file(&temp_path);

    assert_eq!(settings.weather.places.len(), 1);
    assert!(settings.weather.places[0].country_code.is_empty());

    let server = Server::start();

    server.answers(|path| {
        if path.starts_with("/forecast") {
            ok(fixtures::Weather::default().forecast())
        } else if path.starts_with("/air") {
            ok(fixtures::AIR)
        } else if path.starts_with("/search") {
            ok(r#"{"results":[{"id":1,"name":"Elmsby","latitude":55.12,"longitude":-2.04,"country_code":"US","admin1":"Northshire"}]}"#)
        } else if path.starts_with("/nws") {
            ok(r#"{
                "type": "FeatureCollection",
                "features": [{
                    "properties": {
                        "id": "backfill-1",
                        "status": "Actual",
                        "messageType": "Alert",
                        "severity": "Severe",
                        "event": "Gale Warning",
                        "sent": "2027-01-02T12:00:00Z",
                        "expires": "2035-01-02T18:00:00Z",
                        "senderName": "NWS Office",
                        "description": "Strong winds."
                    }
                }]
            }"#)
        } else {
            ok("{}")
        }
    });

    let mut window = Window::made(settings.weather.places, server);

    window.says(Message::Begins);
    window.waits_for(|window| {
        window.app().places[0].country_code == "US"
            && window
                .app()
                .known_of(&window.app().places[0])
                .and_then(|known| known.forecast.as_ref())
                .is_some_and(|forecast| !forecast.warnings.is_empty())
    });

    let written = window.written.recv_timeout(LONG).unwrap();

    assert_eq!(written[0].country_code, "US");
    assert!(window.shows("Severe · Gale Warning"), "{}", window.reads());
}

#[test]
fn locate_job_searches_with_the_persons_language() {
    let server = Server::start();

    server.answers(|path| {
        if path.starts_with("/search") && path.contains("language=de") {
            ok(r#"{"results":[{"id":1,"name":"München","latitude":48.14,"longitude":11.58,"country_code":"DE","admin1":"Bayern"}]}"#)
        } else {
            ok(r#"{"results":[]}"#)
        }
    });

    let client = server.client();
    let stop = vde_fetching::Stop::new();

    let code = crate::asking::locate_place(
        &client,
        "München",
        Coords::new(48.1, 11.6).unwrap(),
        "de",
        &stop,
    );

    assert_eq!(code.as_deref(), Some("DE"));

    let asked = server.asked.lock().clone();

    assert!(
        asked.iter().any(|path| path.contains("language=de")),
        "{asked:?}"
    );
}

#[test]
fn failed_warning_refresh_in_window_keeps_earlier_unexpired_warnings() {
    let warning = sample_warning(
        "w-keep",
        "Storm Warning",
        WarningSeverity::Severe,
        ts("2027-01-02T12:00:00Z"),
        ts("2027-01-02T18:00:00Z"),
        "High winds.",
    );
    let mut window = given_with_warnings(fixtures::Weather::default(), vec![warning.clone()]);
    let coords = Coords::new(56.4, -5.5).unwrap();
    let mut fresh_without_warnings = parse_forecast(
        fixtures::Weather::default().forecast().as_bytes(),
        fixtures::now(),
    )
    .unwrap();

    fresh_without_warnings.warnings_incomplete = true;
    window.says(Message::Answered(
        coords,
        Ok(Box::new(fresh_without_warnings)),
    ));

    assert!(window.shows("Severe · Storm Warning"), "{}", window.reads());
    assert!(
        window.shows("Some official warnings could not be checked"),
        "{}",
        window.reads()
    );
}

#[test]
fn one_warning_stands_above_the_day_and_unfolds_by_keys() {
    let warning = sample_warning(
        "w-1",
        "Gale Warning",
        WarningSeverity::Severe,
        ts("2027-01-02T12:00:00Z"),
        ts("2027-01-02T18:00:00Z"),
        "Strong southwest gales with gusts to 95 km/h along exposed coasts.",
    );
    let mut window = given_with_warnings(fixtures::Weather::default(), vec![warning.clone()]);

    assert!(window.shows("Severe · Gale Warning"), "{}", window.reads());
    assert!(window.shows("Until 19:00"), "{}", window.reads());
    assert!(!window.shows("What to do"));
    assert!(!window.shows("Issued by"));

    let mut unfolded = false;

    for tabs in 1..=16 {
        let mut attempt = given_with_warnings(fixtures::Weather::default(), vec![warning.clone()]);

        for _ in 0..tabs {
            attempt.presses(Key::Tab, Modifiers::NONE);
        }

        attempt.presses(Key::Enter, Modifiers::NONE);

        if attempt.app().unfolded_warnings.contains("w-1") {
            window = attempt;
            unfolded = true;
            break;
        }
    }

    assert!(unfolded, "warning should unfold via Tab and Enter");
    assert!(window.shows("Strong southwest gales"));
    assert!(window.shows("What to do"));
    assert!(window.shows("Stay indoors and avoid coastal roads."));
    assert!(window.shows("Issued by NWS Coastal Office"));
    assert!(window.shows("Open warning"));
}

#[test]
fn five_warnings_are_ordered_by_severity_then_time_and_sidebar_counts_extras() {
    let warnings = vec![
        sample_warning(
            "w-minor",
            "Frost Advisory",
            WarningSeverity::Minor,
            ts("2027-01-02T11:00:00Z"),
            ts("2027-01-02T19:00:00Z"),
            "Patchy frost.",
        ),
        sample_warning(
            "w-severe-late",
            "Heavy Rain Warning",
            WarningSeverity::Severe,
            ts("2027-01-02T15:00:00Z"),
            ts("2027-01-02T22:00:00Z"),
            "Heavy rain later.",
        ),
        sample_warning(
            "w-extreme",
            "Tornado Warning",
            WarningSeverity::Extreme,
            ts("2027-01-02T13:30:00Z"),
            ts("2027-01-02T16:00:00Z"),
            "Take shelter immediately.",
        ),
        sample_warning(
            "w-severe-early",
            "Gale Warning",
            WarningSeverity::Severe,
            ts("2027-01-02T12:00:00Z"),
            ts("2027-01-02T18:00:00Z"),
            "Gale force winds now.",
        ),
        sample_warning(
            "w-moderate",
            "High Surf Advisory",
            WarningSeverity::Moderate,
            ts("2027-01-02T12:00:00Z"),
            ts("2027-01-02T20:00:00Z"),
            "Large breaking waves.",
        ),
    ];

    let mut window = given_with_warnings(fixtures::Weather::default(), warnings);

    let forecast = window
        .app()
        .known_of(&window.app().places[0])
        .unwrap()
        .forecast
        .as_ref()
        .unwrap();
    let ordered: Vec<&str> = window
        .app()
        .active_warnings_of(forecast)
        .into_iter()
        .map(|warning| warning.id.as_str())
        .collect();

    assert_eq!(
        ordered,
        [
            "w-extreme",
            "w-severe-early",
            "w-severe-late",
            "w-moderate",
            "w-minor",
        ]
    );

    let shown = window.reads();

    assert!(shown.contains("Extreme · Tornado Warning"), "{shown}");
    assert!(shown.contains("Severe · Gale Warning"), "{shown}");
    assert!(shown.contains("Severe · Heavy Rain Warning"), "{shown}");
    assert!(shown.contains("Moderate · High Surf Advisory"), "{shown}");
    assert!(shown.contains("Minor · Frost Advisory"), "{shown}");

    let tree = format!("{:?}", window.face.heard());

    assert!(tree.contains("Extreme · Tornado Warning (+4)"), "{tree}");
}

#[test]
fn a_very_long_warning_text_renders_without_hiding_the_day() {
    let long_body =
        "Heavy rain and flooding expected across low-lying valleys and coastal roads. ".repeat(30);
    let warning = sample_warning(
        "w-long",
        "Flood Warning",
        WarningSeverity::Severe,
        ts("2027-01-02T12:00:00Z"),
        ts("2027-01-02T20:00:00Z"),
        &long_body,
    );
    let mut window = given_with_warnings(fixtures::Weather::default(), vec![warning.clone()]);

    window.face.is_sized(980, 1600);
    window.says(Message::TogglesWarning("w-long".to_owned()));

    assert!(window.shows("Flood Warning"));
    assert!(window.shows("Heavy rain and flooding"));
    assert!(window.shows("What to do"));
    assert!(window.shows("Issued by NWS Coastal Office"));
}

#[test]
fn a_new_severe_warning_is_read_aloud_once_and_exposed_to_screen_readers() {
    let minor = sample_warning(
        "w-minor",
        "Frost Advisory",
        WarningSeverity::Minor,
        ts("2027-01-02T12:00:00Z"),
        ts("2027-01-02T18:00:00Z"),
        "Light frost.",
    );
    let mut window = given_with_warnings(fixtures::Weather::default(), vec![minor]);

    let first_announcements: Vec<String> = window
        .face
        .wishes()
        .into_iter()
        .filter_map(|wish| match wish {
            Wish::Announce(text) => Some(text),
            _ => None,
        })
        .collect();

    assert!(first_announcements.is_empty());

    let severe = sample_warning(
        "w-severe",
        "Storm Warning",
        WarningSeverity::Severe,
        ts("2027-01-02T12:00:00Z"),
        ts("2027-01-02T18:00:00Z"),
        "Severe storm approaching.",
    );
    let coords = Coords::new(56.4, -5.5).unwrap();
    let mut forecast = parse_forecast(
        fixtures::Weather::default().forecast().as_bytes(),
        fixtures::now(),
    )
    .unwrap();

    forecast.warnings = vec![severe];
    forecast.warnings_fetched_at = Some(fixtures::now());

    window.says(Message::Answered(coords, Ok(Box::new(forecast.clone()))));

    let second_announcements: Vec<String> = window
        .face
        .wishes()
        .into_iter()
        .filter_map(|wish| match wish {
            Wish::Announce(text) => Some(text),
            _ => None,
        })
        .collect();

    assert_eq!(second_announcements.len(), 1);
    assert!(second_announcements[0].contains("Severe warning for Port Callow"));
    assert!(second_announcements[0].contains("Storm Warning"));

    window.says(Message::Answered(coords, Ok(Box::new(forecast))));

    let repeat_announcements: Vec<String> = window
        .face
        .wishes()
        .into_iter()
        .filter_map(|wish| match wish {
            Wish::Announce(text) => Some(text),
            _ => None,
        })
        .collect();

    assert!(repeat_announcements.is_empty());

    let tree = format!("{:?}", window.face.heard());

    assert!(tree.contains("Severe: Storm Warning"), "{tree}");
}

#[test]
fn an_expired_warning_disappears_while_the_window_is_open_without_asking_the_network() {
    let warning = sample_warning(
        "w-expire",
        "Gale Warning",
        WarningSeverity::Severe,
        ts("2027-01-02T12:00:00Z"),
        ts("2027-01-02T14:30:00Z"),
        "Gale winds.",
    );
    let mut window = given_with_warnings(fixtures::Weather::default(), vec![warning.clone()]);

    assert!(window.shows("Severe · Gale Warning"));
    assert_eq!(window.server.asked.lock().len(), 0);

    window.face.app_mut().frozen = Some(ts("2027-01-02T15:00:00Z"));
    window.says(Message::Unfolds(false));

    assert!(!window.shows("Gale Warning"));
    assert_eq!(window.server.asked.lock().len(), 0);
}

#[test]
fn warnings_in_two_time_zones_show_in_each_places_own_time() {
    let warning = sample_warning(
        "w-tz",
        "Winter Storm Warning",
        WarningSeverity::Severe,
        ts("2027-01-02T12:00:00Z"),
        ts("2027-01-02T18:00:00Z"),
        "Heavy snow.",
    );

    let warsaw = given_with_warnings(fixtures::Weather::default(), vec![warning.clone()]);

    assert!(warsaw.shows("Until 19:00"), "{}", warsaw.reads());

    let new_york = given_with_warnings(
        fixtures::Weather {
            zone: "America/New_York",
            offset: -5 * 3600,
            ..fixtures::Weather::default()
        },
        vec![warning],
    );

    assert!(new_york.shows("Until 13:00"), "{}", new_york.reads());
}

#[test]
fn without_a_network_kept_warnings_stay_with_their_time_until_they_expire() {
    let warning = sample_warning(
        "w-offline",
        "Coastal Flood Warning",
        WarningSeverity::Severe,
        ts("2027-01-02T12:00:00Z"),
        ts("2027-01-02T18:00:00Z"),
        "High water along the shore.",
    );
    let mut window = given_with_warnings(fixtures::Weather::default(), vec![warning.clone()]);
    let coords = Coords::new(56.4, -5.5).unwrap();

    window.says(Message::Answered(coords, Err(Failure::NoNetwork)));

    assert!(window.shows("Severe · Coastal Flood Warning"));
    assert!(window.shows("Warnings from 14:00"), "{}", window.reads());
}

#[test]
fn warnings_render_in_every_shipped_language_with_explicit_units_and_locale() {
    for language in vde_words::Language::OFFERED {
        vde_words::settle(Some(language));

        let warning = sample_warning(
            "w-lang",
            "Gale Warning",
            WarningSeverity::Severe,
            ts("2027-01-02T12:00:00Z"),
            ts("2027-01-02T18:00:00Z"),
            "Gale winds expected.",
        );
        let mut window = given_with_warnings(fixtures::Weather::default(), vec![warning.clone()]);

        window.face.app_mut().telling.dates = Dates::default();
        window.face.app_mut().telling.units = Units::default();
        window.says(Message::TogglesWarning("w-lang".to_owned()));

        assert!(window.shows("Gale Warning"));
        assert!(window.shows("Gale winds expected."));
    }

    vde_words::settle(None);
}

#[test]
fn weather_window_passes_the_window_check() {
    let mut window = Window::open(two());

    window.waits_for(|window| !window.app().places.is_empty());
    window.face.check().assert_clean();
}

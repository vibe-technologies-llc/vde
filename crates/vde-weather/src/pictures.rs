use std::{
    fs::{self, File},
    path::Path,
    time::{Duration, Instant},
};

use jiff::Timestamp;
use vde_dates::Dates;
use vde_picture::write_a_png;
use vde_sky::{Coords, Units, parse_air_quality, parse_forecast, parse_geocoding};
use vde_toolkit::{
    Offscreen, OwnAsked, Steer, Towards,
    config::{Settings, WeatherPlace},
    render::Renderer,
    theme::Appearance,
    wayland::Pointed,
};

use crate::{
    app::{Message, Weather, spot_of},
    asking::Failure,
    fixtures::{self, place},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/weather");
const USUAL: (u32, u32) = (980, 668);

#[derive(Clone, Copy)]
struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
}

struct Shown {
    place: WeatherPlace,
    weather: fixtures::Weather,
}

fn shown(name: &str, latitude: f64, warmer: i8, code: u8) -> Shown {
    Shown {
        place: place(name, latitude, 5.0),
        weather: fixtures::Weather {
            warmer,
            code,
            is_wet_soon: latitude < 57.0,
            ..fixtures::Weather::default()
        },
    }
}

fn three() -> Vec<Shown> {
    vec![
        shown("Port Callow", 56.4, 0, 3),
        shown("Nordhaven", 62.0, -11, 73),
        shown("San Aurelio", 24.0, 15, 0),
    ]
}

fn long_names() -> Vec<Shown> {
    let mut all = three();

    all[2].place.name = "San Aurelio de la Sierra Alta".to_owned();
    all.push(shown("夕凪", 35.0, 2, 2));
    all.push(shown("Llanfair-on-the-Water-by-Elmsby", 53.0, -6, 61));
    all
}

fn window(
    renderer: &Renderer,
    look: Look,
    (width, height): (u32, u32),
    all: &[Shown],
    at: Timestamp,
) -> Offscreen<Weather> {
    let mut settings = Settings {
        appearance: look.appearance,
        ..Settings::default()
    };

    settings.text.size = look.text;
    settings.weather.places = all.iter().map(|shown| shown.place.clone()).collect();

    let mut app = Weather::default();

    app.frozen = Some(fixtures::now());
    app.here = fixtures::here();

    let measure = Offscreen::<Weather>::measure_of(renderer, &settings);
    let mut window = Offscreen::of(app, &settings, measure);

    window.is_sized(width, height);
    window.app_mut().telling.dates = Dates::default();
    window.app_mut().telling.units = Units::default();

    for shown in all {
        let (latitude, longitude) = spot_of(&shown.place);

        let coords = Coords::new(f64::from(latitude) / 10.0, f64::from(longitude) / 10.0).unwrap();
        let mut forecast = parse_forecast(shown.weather.forecast().as_bytes(), at).unwrap();

        forecast.coords = coords;
        forecast.air = Some(parse_air_quality(fixtures::AIR.as_bytes()).unwrap());
        window.says(Message::Answered(coords, Ok(Box::new(forecast))));
    }

    window
}

fn takes(renderer: &Renderer, look: Look, name: &str, window: &mut Offscreen<Weather>) {
    window.waits(Duration::from_secs(1));

    let pixels = window.pictured(renderer).unwrap();
    let path = Path::new(INTO).join(format!("{}-{name}.png", look.name));

    write_a_png(&pixels, File::create(path).unwrap()).unwrap();
}

#[test]
#[ignore = "needs a GPU"]
fn the_window_in_all_its_states() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let now = fixtures::now();
    let eleven = Timestamp::from_second(now.as_second() - 3 * 3600).unwrap();

    for look in [
        Look {
            name: "dark",
            appearance: Appearance::Dark,
            text: 1.0,
        },
        Look {
            name: "light",
            appearance: Appearance::Light,
            text: 1.0,
        },
    ] {
        let mut rest = window(&renderer, look, USUAL, &three(), now);

        takes(&renderer, look, "1-rest", &mut rest);

        let chart = rest.app().chart.get();
        let (x, y) = rest.on_the_surface((chart.x + chart.width * 7.0 / 23.0, chart.y + 60.0));

        rest.points(Pointed::Moved { x: x - 1.0, y });
        rest.points(Pointed::Moved { x, y });

        assert_eq!(rest.app().pointed, Some(7));

        takes(&renderer, look, "2-hour", &mut rest);

        let mut add = window(&renderer, look, USUAL, &three(), now);

        add.says(Message::Seeks);
        add.says(Message::Typed("Elms".to_owned()));
        add.says(Message::Found(
            1,
            Ok(parse_geocoding(fixtures::FOUND.as_bytes()).unwrap()),
        ));
        takes(&renderer, look, "3-add", &mut add);

        let mut gone = window(&renderer, look, USUAL, &long_names(), eleven);
        let coords = Coords::new(56.4, 5.0).unwrap();

        gone.says(Message::Answered(coords, Err(Failure::NoNetwork)));
        takes(&renderer, look, "4-gone", &mut gone);

        let mut first = window(&renderer, look, USUAL, &[], now);

        takes(&renderer, look, "5-first", &mut first);

        let mut settings = window(&renderer, look, USUAL, &three(), now);

        settings.says(Message::Own(OwnAsked::Open));
        takes(&renderer, look, "8-settings", &mut settings);
    }

    let dark = Look {
        name: "dark",
        appearance: Appearance::Dark,
        text: 1.0,
    };

    for (name, size) in [("6-narrow", (420, 640)), ("7-least", (360, 420))] {
        let mut narrow = window(&renderer, dark, size, &long_names(), now);

        takes(&renderer, dark, name, &mut narrow);
    }

    let large = Look {
        name: "large",
        appearance: Appearance::Light,
        text: 2.0,
    };

    let mut rest = window(&renderer, large, USUAL, &long_names(), eleven);

    takes(&renderer, large, "1-rest", &mut rest);
    rest.says(Message::Answered(
        Coords::new(56.4, 5.0).unwrap(),
        Err(Failure::NoNetwork),
    ));
    takes(&renderer, large, "2-gone", &mut rest);

    let mut first = window(&renderer, large, (360, 420), &[], now);

    takes(&renderer, large, "3-first", &mut first);
}

#[test]
#[ignore = "measures time, run it optimised"]
fn the_full_page_is_laid_out_and_drawn_within_its_budget() {
    const FRAMES: usize = 90;
    const WARMING: usize = 10;
    const BUDGET: Duration = Duration::from_micros(if cfg!(debug_assertions) { 3000 } else { 300 });

    let renderer = Renderer::open_to_draw().unwrap();
    let look = Look {
        name: "dark",
        appearance: Appearance::Dark,
        text: 1.0,
    };

    let mut page = window(&renderer, look, USUAL, &long_names(), fixtures::now());

    page.says(Message::Steps(Steer::Moves(Towards::Right)));

    let mut took: Vec<Duration> = (0..FRAMES + WARMING)
        .map(|_| {
            let began = Instant::now();

            page.says(Message::Unfolds(false));
            began.elapsed()
        })
        .skip(WARMING)
        .collect();

    took.sort_unstable();

    let median = took[FRAMES / 2];

    eprintln!("median {median:?}, worst {:?}", took[FRAMES - 1]);

    assert!(median < BUDGET, "{median:?}");
}

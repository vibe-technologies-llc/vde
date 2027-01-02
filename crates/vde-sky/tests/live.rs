use vde_fetching::{Proxies, Stop, Trust};
use vde_sky::{ClockFormat, SkyClient, Units, describe_day, describe_now, resolve_timezone};

#[test]
#[ignore]
fn real_open_meteo_for_one_big_city() {
    let client = SkyClient::new(Proxies::FromEnvironment, Trust::System, None);
    let stop = Stop::new();

    let places = client
        .search_places("Berlin", "en", &stop)
        .expect("Berlin found");
    let berlin = &places[0];
    let forecast = client
        .fetch_forecast(berlin.coords, &stop)
        .expect("forecast fetched");
    let units = Units::default();
    let now = forecast.fetched_at;

    let sentence = describe_now(&forecast, now, ClockFormat::TwentyFour);
    let moon = forecast.moon_at(now);
    let tz = resolve_timezone(&forecast.timezone, forecast.utc_offset_seconds).expect("tz");

    println!(
        "{} ({:.1}, {:.1}) tz={} now={} feels={} wind={} summary={:?} moon={}",
        berlin.name,
        forecast.coords.latitude,
        forecast.coords.longitude,
        forecast.timezone,
        units.format_temperature(f64::from(forecast.current.temperature_c)),
        units.format_temperature(f64::from(forecast.current.apparent_temperature_c)),
        units.format_wind(f64::from(forecast.current.wind_speed_kmh)),
        sentence,
        moon.phase.name(),
    );

    println!("upcoming quarter hours:");

    for slot in forecast.upcoming_quarter_hours(now, 12) {
        let start = tz.to_datetime(slot.span.start).time();
        let end = tz.to_datetime(slot.span.end).time();

        println!(
            "  {:02}:{:02}-{:02}:{:02} precip={:.2}mm rain={:.2}mm snow={:.2}cm wind={:?} gust={:?} day={:?} sky={:?}",
            start.hour(),
            start.minute(),
            end.hour(),
            end.minute(),
            slot.precipitation_mm,
            slot.rain_mm,
            slot.snowfall_cm,
            slot.wind_speed_kmh,
            slot.wind_gusts_kmh,
            slot.is_day,
            slot.sky,
        );
    }

    if let Some(air) = &forecast.air {
        println!(
            "air={:?} euaqi={:?} usaqi={:?} pollen={:?}",
            air.rating(),
            air.european_aqi,
            air.us_aqi,
            air.dominant_pollen().map(|p| p.label())
        );
    }

    for day in forecast.daily.iter().take(3) {
        println!(
            "  {} {}..{} {}",
            day.date,
            units.format_temperature(f64::from(day.temp_min_c)),
            units.format_temperature(f64::from(day.temp_max_c)),
            describe_day(&forecast, day, ClockFormat::TwentyFour),
        );
    }

    assert!(!forecast.hourly.is_empty());
    assert!(!forecast.daily.is_empty());
}

#![no_main]

use jiff::Timestamp;
use libfuzzer_sys::fuzz_target;
use vde_sky::{
    ClockFormat, day_parts, decode_cached, describe_day, describe_now, encode_cached,
    parse_air_quality, parse_forecast, parse_geocoding,
};

fuzz_target!(|data: &[u8]| {
    let [kind, rest @ ..] = data else {
        return;
    };

    let now = Timestamp::from_second(1_767_360_000).expect("timestamp");

    match kind % 4 {
        0 => {
            if let Ok(forecast) = parse_forecast(rest, now) {
                let _ = describe_now(&forecast, now, ClockFormat::TwentyFour);
                let _ = day_parts(&forecast, now, ClockFormat::TwentyFour);

                for day in &forecast.daily {
                    let _ = describe_day(&forecast, day, ClockFormat::TwentyFour);
                }

                if let Ok(encoded) = encode_cached(&forecast) {
                    let decoded = decode_cached(&encoded).expect("round-trip cache");

                    assert_eq!(decoded.coords, forecast.coords);
                }
            }
        }
        1 => {
            if let Ok(air) = parse_air_quality(rest) {
                let _ = air.rating();
                let _ = air.dominant_pollen();
            }
        }
        2 => {
            if let Ok(places) = parse_geocoding(rest) {
                for place in places {
                    let _ = place.subtitle();
                    let _ = place.coords.rounded();
                }
            }
        }
        _ => {
            if let Ok(forecast) = decode_cached(rest) {
                let _ = describe_now(&forecast, now, ClockFormat::TwentyFour);
                let _ = day_parts(&forecast, now, ClockFormat::TwentyFour);
            }
        }
    }
});

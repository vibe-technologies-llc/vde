mod cache;
mod client;
mod error;
mod moon;
mod parse;
mod place;
mod refresh;
mod sentence;
mod units;
mod weather;

mod words {
    vde_words::catalogue!();
}

pub use crate::{
    cache::{
        CACHE_FORMAT_VERSION, CACHE_MAGIC, ForecastCache, MAX_CACHE_FILE_BYTES, MAX_CACHED_PLACES,
        decode_cached, encode_cached,
    },
    client::{
        DEFAULT_TIMEOUT, Endpoints, FORECAST_DAYS, FORECAST_QUARTER_HOURS, GEOCODING_COUNT,
        MAX_RESPONSE_BYTES, SkyClient, USER_AGENT,
    },
    error::{CacheFault, Error, Malformed},
    moon::{Moon, MoonPhase, moon_at},
    parse::{parse_air_quality, parse_forecast, parse_geocoding, resolve_timezone},
    place::{
        COORD_PRECISION_DEGREES, Coords, MIN_SEARCH_CHARS, Place, SEARCH_PAUSE, SearchDebounce,
    },
    refresh::{INITIAL_BACKOFF, MAX_BACKOFF, MAX_RETRY_AFTER, REFRESH_INTERVAL, RefreshPolicy},
    sentence::{
        AFTERNOON_START_HOUR, ClockFormat, DAY_PRECIP_MIN_MM, DAY_SNOW_MIN_CM, DayPartKind,
        DayPartSummary, EVENING_START_HOUR, FROST_TEMP_C, GALE_GUST_KMH, HOUR_WET_MIN_MM,
        HOUR_WET_PROBABILITY_PCT, MORNING_START_HOUR, NIGHT_START_HOUR, NOW_HORIZON_SECONDS,
        PRECIPITATION_TRACE_MM, RAIN_HEAVY_MM_H, RAIN_LIGHT_MM_H, SNOW_TRACE_CM, WINDY_SPEED_KMH,
        day_parts, describe_day, describe_now, describe_part,
    },
    units::{PrecipitationUnit, TemperatureUnit, Units, WindUnit},
    weather::{
        AirQuality, AirRating, Compass, Current, DayForecast, Forecast, HOUR_SECONDS, HourPoint,
        POLLEN_HIGH_GRAINS, POLLEN_LOW_GRAINS, POLLEN_MODERATE_GRAINS, POLLEN_VERY_HIGH_GRAINS,
        PollenKind, PollenLevel, PollenReading, QUARTER_HOUR_SECONDS, QuarterHour, Sky, Span,
    },
};

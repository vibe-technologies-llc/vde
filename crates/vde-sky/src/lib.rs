mod cache;
mod client;
mod emma;
mod error;
mod moon;
mod parse;
mod place;
mod refresh;
mod sentence;
mod units;
mod warnings;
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
    emma::{
        EMMA_BORDER_MARGIN_DEG, EMMA_SIMPLIFY_TOLERANCE_DEG, emma_has_country, emma_regions_for,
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
    warnings::{
        AtomWarningRef, MAX_AREA_LEN, MAX_ATOM_ENTRIES, MAX_CAP_FETCHES, MAX_DESCRIPTION_LEN,
        MAX_EVENT_LEN, MAX_FEATURES, MAX_HEADLINE_LEN, MAX_ID_LEN, MAX_INFO_BLOCKS,
        MAX_INSTRUCTION_LEN, MAX_JSON_DEPTH, MAX_POLYGON_POINTS, MAX_POLYGONS, MAX_REFERENCES,
        MAX_SENDER_LEN, MAX_URL_LEN, MAX_WARNINGS, MAX_WARNINGS_RESPONSE_BYTES,
        MAX_WARNINGS_TOTAL_BYTES, MAX_XML_DEPTH, MAX_XML_NODES, POLYGON_BORDER_MARGIN_DEG, Warning,
        WarningCertainty, WarningFetch, WarningMessageType, WarningSeverity, WarningSource,
        WarningTarget, WarningUrgency, active_warnings, merge_warnings, meteoalarm_countries,
        meteoalarm_slug_for_country, parse_cap_xml, parse_eccc_geojson, parse_meteoalarm_atom,
        parse_nws_geojson, point_in_circle, point_in_or_near_polygon, point_in_polygon,
        sanitize_https_url, select_atom_cap_urls, warning_source_for_country,
    },
    weather::{
        AirQuality, AirRating, Compass, Current, DayForecast, Forecast, HOUR_SECONDS, HourPoint,
        POLLEN_HIGH_GRAINS, POLLEN_LOW_GRAINS, POLLEN_MODERATE_GRAINS, POLLEN_VERY_HIGH_GRAINS,
        PollenKind, PollenLevel, PollenReading, QUARTER_HOUR_SECONDS, QuarterHour, Sky, Span,
    },
};

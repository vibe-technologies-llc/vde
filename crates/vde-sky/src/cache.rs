use std::{
    env,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

use jiff::Timestamp;
use serde::Deserialize;

use crate::{
    AirQuality, CacheFault, Coords, Current, DayForecast, Error, Forecast, HourPoint, QuarterHour,
    Warning,
    parse::validate_forecast,
    weather::{serde_opt_timestamp, serde_timestamp},
};

pub const CACHE_MAGIC: [u8; 8] = *b"VDESKY\0\0";
pub const CACHE_FORMAT_VERSION: u32 = 3;
const CACHE_FORMAT_VERSION_V2: u32 = 2;
const CACHE_FORMAT_VERSION_V1: u32 = 1;
pub const MAX_CACHE_FILE_BYTES: usize = 512 * 1024;
pub const MAX_CACHED_PLACES: usize = 64;

const HEADER_BYTES: usize = 16;

#[derive(Deserialize)]
struct ForecastV1 {
    coords: Coords,
    timezone: String,
    utc_offset_seconds: i32,
    elevation_m: Option<f32>,
    #[serde(with = "serde_timestamp")]
    fetched_at: Timestamp,
    current: Current,
    quarter_hours: Vec<QuarterHour>,
    hourly: Vec<HourPoint>,
    daily: Vec<DayForecast>,
    air: Option<AirQuality>,
}

#[derive(Deserialize)]
struct ForecastV2 {
    coords: Coords,
    timezone: String,
    utc_offset_seconds: i32,
    elevation_m: Option<f32>,
    #[serde(with = "serde_timestamp")]
    fetched_at: Timestamp,
    current: Current,
    quarter_hours: Vec<QuarterHour>,
    hourly: Vec<HourPoint>,
    daily: Vec<DayForecast>,
    air: Option<AirQuality>,
    warnings: Vec<Warning>,
    #[serde(with = "serde_opt_timestamp")]
    warnings_fetched_at: Option<Timestamp>,
}

impl From<ForecastV1> for Forecast {
    fn from(old: ForecastV1) -> Self {
        Self {
            coords: old.coords,
            timezone: old.timezone,
            utc_offset_seconds: old.utc_offset_seconds,
            elevation_m: old.elevation_m,
            fetched_at: old.fetched_at,
            current: old.current,
            quarter_hours: old.quarter_hours,
            hourly: old.hourly,
            daily: old.daily,
            air: old.air,
            warnings: Vec::new(),
            warnings_fetched_at: None,
            warnings_incomplete: false,
        }
    }
}

impl From<ForecastV2> for Forecast {
    fn from(old: ForecastV2) -> Self {
        Self {
            coords: old.coords,
            timezone: old.timezone,
            utc_offset_seconds: old.utc_offset_seconds,
            elevation_m: old.elevation_m,
            fetched_at: old.fetched_at,
            current: old.current,
            quarter_hours: old.quarter_hours,
            hourly: old.hourly,
            daily: old.daily,
            air: old.air,
            warnings: old.warnings,
            warnings_fetched_at: old.warnings_fetched_at,
            warnings_incomplete: false,
        }
    }
}

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct ForecastCache {
    folder: PathBuf,
}

impl ForecastCache {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    pub fn default_folder() -> Option<PathBuf> {
        if let Some(xdg) = env::var_os("XDG_CACHE_HOME").filter(|value| !value.is_empty()) {
            return Some(PathBuf::from(xdg).join("vde").join("sky"));
        }

        env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(|home| PathBuf::from(home).join(".cache").join("vde").join("sky"))
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn path_for(&self, coords: Coords) -> PathBuf {
        self.folder.join(format!("{}.sky", coords.cache_key()))
    }

    pub fn save(&self, forecast: &Forecast) -> Result<(), Error> {
        let target = self.path_for(forecast.coords);
        let bytes = encode_cached(forecast).map_err(|why| Error::CacheUnreadable {
            path: target.clone(),
            why,
        })?;

        fs::create_dir_all(&self.folder).map_err(|why| Error::CacheUnwritable {
            path: self.folder.clone(),
            why,
        })?;

        let temp = self.folder.join(format!(
            ".{}.tmp.{}.{}",
            forecast.coords.cache_key(),
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));

        let write_result = (|| -> std::io::Result<()> {
            let mut file = File::create(&temp)?;

            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&temp, &target)?;

            Ok(())
        })();

        if let Err(why) = write_result {
            let _ = fs::remove_file(&temp);

            return Err(Error::CacheUnwritable { path: target, why });
        }

        self.prune_excess();
        Ok(())
    }

    pub fn load(&self, coords: Coords) -> Result<Option<Forecast>, Error> {
        let path = self.path_for(coords);

        let metadata = match fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),

            Err(error) => {
                return Err(Error::CacheUnreadable {
                    path,
                    why: CacheFault::Io(error),
                });
            }
        };

        if metadata.len() > MAX_CACHE_FILE_BYTES as u64 {
            return Err(Error::CacheUnreadable {
                path,
                why: CacheFault::TooLarge {
                    limit: MAX_CACHE_FILE_BYTES,
                },
            });
        }

        let file = File::open(&path).map_err(|error| Error::CacheUnreadable {
            path: path.clone(),
            why: CacheFault::Io(error),
        })?;
        let mut bytes = Vec::with_capacity(metadata.len() as usize);

        file.take(MAX_CACHE_FILE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| Error::CacheUnreadable {
                path: path.clone(),
                why: CacheFault::Io(error),
            })?;

        if bytes.len() > MAX_CACHE_FILE_BYTES {
            return Err(Error::CacheUnreadable {
                path,
                why: CacheFault::TooLarge {
                    limit: MAX_CACHE_FILE_BYTES,
                },
            });
        }

        decode_cached(&bytes)
            .map(Some)
            .map_err(|why| Error::CacheUnreadable { path, why })
    }

    fn prune_excess(&self) {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return;
        };
        let mut files: Vec<(PathBuf, SystemTime)> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "sky"))
            .filter_map(|path| {
                let modified = fs::metadata(&path).ok()?.modified().ok()?;

                Some((path, modified))
            })
            .collect();

        if files.len() <= MAX_CACHED_PLACES {
            return;
        }

        files.sort_by_key(|(_, modified)| *modified);

        let remove_count = files.len() - MAX_CACHED_PLACES;

        for (path, _) in files.into_iter().take(remove_count) {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn encode_cached(forecast: &Forecast) -> Result<Vec<u8>, CacheFault> {
    let payload = postcard::to_stdvec(forecast).map_err(|_| CacheFault::CorruptPayload)?;

    if payload.len() + HEADER_BYTES > MAX_CACHE_FILE_BYTES {
        return Err(CacheFault::TooLarge {
            limit: MAX_CACHE_FILE_BYTES,
        });
    }

    let checksum = crc32fast::hash(&payload);
    let mut out = Vec::with_capacity(HEADER_BYTES + payload.len());

    out.extend_from_slice(&CACHE_MAGIC);
    out.extend_from_slice(&CACHE_FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&checksum.to_le_bytes());
    out.extend_from_slice(&payload);

    Ok(out)
}

pub fn decode_cached(bytes: &[u8]) -> Result<Forecast, CacheFault> {
    if bytes.len() > MAX_CACHE_FILE_BYTES {
        return Err(CacheFault::TooLarge {
            limit: MAX_CACHE_FILE_BYTES,
        });
    }

    if bytes.len() < HEADER_BYTES {
        return Err(CacheFault::Truncated);
    }

    if bytes[..8] != CACHE_MAGIC {
        return Err(CacheFault::BadMagic);
    }

    let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap_or_default());

    if version != CACHE_FORMAT_VERSION
        && version != CACHE_FORMAT_VERSION_V2
        && version != CACHE_FORMAT_VERSION_V1
    {
        return Err(CacheFault::UnsupportedVersion { found: version });
    }

    let expected_checksum = u32::from_le_bytes(bytes[12..16].try_into().unwrap_or_default());
    let payload = &bytes[HEADER_BYTES..];

    if crc32fast::hash(payload) != expected_checksum {
        return Err(CacheFault::BadChecksum);
    }

    let forecast: Forecast = if version == CACHE_FORMAT_VERSION_V1 {
        postcard::from_bytes::<ForecastV1>(payload)
            .map(Forecast::from)
            .map_err(|_| CacheFault::CorruptPayload)?
    } else if version == CACHE_FORMAT_VERSION_V2 {
        postcard::from_bytes::<ForecastV2>(payload)
            .map(Forecast::from)
            .map_err(|_| CacheFault::CorruptPayload)?
    } else {
        postcard::from_bytes(payload).map_err(|_| CacheFault::CorruptPayload)?
    };

    validate_forecast(&forecast).map_err(|_| CacheFault::InvalidData)?;
    Ok(forecast)
}

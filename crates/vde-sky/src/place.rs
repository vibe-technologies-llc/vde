use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::{Error, Malformed};

pub const COORD_PRECISION_DEGREES: f64 = 0.1;
pub const SEARCH_PAUSE: Duration = Duration::from_millis(300);
pub const MIN_SEARCH_CHARS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct Coords {
    pub latitude: f64,
    pub longitude: f64,
}

impl Coords {
    pub fn new(latitude: f64, longitude: f64) -> Result<Self, Error> {
        let valid = latitude.is_finite()
            && longitude.is_finite()
            && (-90.0..=90.0).contains(&latitude)
            && (-180.0..=180.0).contains(&longitude);

        if valid {
            Ok(Self {
                latitude,
                longitude,
            })
        } else {
            Err(Error::NotUnderstood {
                what: Malformed::Coordinate,
            })
        }
    }

    pub fn rounded(self) -> Self {
        let round = |value: f64, bound: f64| {
            let scaled = (value / COORD_PRECISION_DEGREES).round() * COORD_PRECISION_DEGREES;
            let clamped = scaled.clamp(-bound, bound);

            if clamped == 0.0 { 0.0 } else { clamped }
        };

        Self {
            latitude: round(self.latitude, 90.0),
            longitude: round(self.longitude, 180.0),
        }
    }

    pub fn cache_key(self) -> String {
        let rounded = self.rounded();
        let lat_tenths = (rounded.latitude * 10.0).round() as i32;
        let lon_tenths = (rounded.longitude * 10.0).round() as i32;

        format!("lat_{lat_tenths}_lon_{lon_tenths}")
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Place {
    pub id: Option<u64>,
    pub name: String,
    pub region: Option<String>,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub coords: Coords,
    pub elevation_m: Option<f32>,
    pub timezone: Option<String>,
    pub population: Option<u64>,
}

impl Place {
    pub fn subtitle(&self) -> Option<String> {
        match (&self.region, &self.country) {
            (Some(region), Some(country)) if region != country && region != &self.name => {
                Some(format!("{region}, {country}"))
            }

            (Some(region), _) if region != &self.name => Some(region.clone()),
            (_, Some(country)) => Some(country.clone()),
            (_, None) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SearchDebounce {
    pause: Duration,
    pending: String,
    last_sent: Option<String>,
    last_typed: Option<Instant>,
}

impl Default for SearchDebounce {
    fn default() -> Self {
        Self::new(SEARCH_PAUSE)
    }
}

impl SearchDebounce {
    pub const fn new(pause: Duration) -> Self {
        Self {
            pause,
            pending: String::new(),
            last_sent: None,
            last_typed: None,
        }
    }

    pub fn typed(&mut self, query: &str, now: Instant) {
        let trimmed = query.trim();

        if trimmed != self.pending {
            self.pending.clear();
            self.pending.push_str(trimmed);
            self.last_typed = Some(now);
        }
    }

    pub fn ready_at(&mut self, now: Instant) -> Option<String> {
        let typed = self.last_typed?;

        if self.pending.chars().count() < MIN_SEARCH_CHARS {
            return None;
        }

        if now.saturating_duration_since(typed) < self.pause {
            return None;
        }

        if self.last_sent.as_deref() == Some(self.pending.as_str()) {
            return None;
        }

        self.last_sent = Some(self.pending.clone());
        Some(self.pending.clone())
    }

    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        let typed = self.last_typed?;

        if self.pending.chars().count() < MIN_SEARCH_CHARS
            || self.last_sent.as_deref() == Some(self.pending.as_str())
        {
            return None;
        }

        Some(
            self.pause
                .saturating_sub(now.saturating_duration_since(typed)),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Coords, SEARCH_PAUSE, SearchDebounce};

    #[test]
    fn coordinates_are_rounded_to_a_tenth_of_a_degree() {
        let rounded = Coords::new(52.52437, 13.41053).expect("valid").rounded();

        assert!((rounded.latitude - 52.5).abs() < 1e-9);
        assert!((rounded.longitude - 13.4).abs() < 1e-9);

        let negative_zero = Coords::new(-0.04, -179.96).expect("valid").rounded();

        assert_eq!(negative_zero.latitude.to_bits(), 0.0_f64.to_bits());
        assert!((negative_zero.longitude - (-180.0)).abs() < 1e-9);
    }

    #[test]
    fn invalid_coordinates_are_refused() {
        assert!(Coords::new(90.1, 0.0).is_err());
        assert!(Coords::new(0.0, -180.1).is_err());
        assert!(Coords::new(f64::NAN, 0.0).is_err());
        assert!(Coords::new(0.0, f64::INFINITY).is_err());
    }

    #[test]
    fn search_waits_for_a_pause_in_typing() {
        let start = Instant::now();
        let mut debounce = SearchDebounce::default();

        debounce.typed("L", start);

        assert_eq!(debounce.ready_at(start + SEARCH_PAUSE), None);

        debounce.typed("Lo", start + Duration::from_millis(50));

        assert_eq!(debounce.ready_at(start + Duration::from_millis(200)), None);

        debounce.typed("Lon", start + Duration::from_millis(200));

        assert_eq!(debounce.ready_at(start + Duration::from_millis(450)), None);

        assert_eq!(
            debounce.ready_at(start + Duration::from_millis(500)),
            Some("Lon".to_owned())
        );
        assert_eq!(debounce.ready_at(start + Duration::from_secs(2)), None);
    }
}

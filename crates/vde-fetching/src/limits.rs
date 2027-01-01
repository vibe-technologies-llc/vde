use serde::{Deserialize, Serialize};

const HOURS_OF_A_DAY: usize = 24;
const DAYS_OF_A_WEEK: usize = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Hour {
    Unlimited,
    #[default]
    Limited,
    Paused,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Week {
    days: [[Hour; HOURS_OF_A_DAY]; DAYS_OF_A_WEEK],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct DownloadLimits {
    pub down: Option<u64>,
    pub up: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Limits {
    pub down: Option<u64>,
    pub up: Option<u64>,
    pub downloads_at_once: u32,
    pub connections_by_server: u32,
    pub connections_by_download: u32,
    pub people_by_torrent: u32,
    pub share_until_ratio: Option<f32>,
    pub schedule: Option<Week>,
}

impl Week {
    pub fn all(hour: Hour) -> Self {
        Self {
            days: [[hour; HOURS_OF_A_DAY]; DAYS_OF_A_WEEK],
        }
    }

    pub fn hour(&self, day_from_monday: usize, hour: usize) -> Hour {
        self.days
            .get(day_from_monday)
            .and_then(|day| day.get(hour))
            .copied()
            .unwrap_or_default()
    }

    pub fn set(&mut self, day_from_monday: usize, hour: usize, to: Hour) {
        if let Some(slot) = self
            .days
            .get_mut(day_from_monday)
            .and_then(|day| day.get_mut(hour))
        {
            *slot = to;
        }
    }
}

impl Default for Week {
    fn default() -> Self {
        Self::all(Hour::Limited)
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            down: None,
            up: None,
            downloads_at_once: 3,
            connections_by_server: 4,
            connections_by_download: 16,
            people_by_torrent: 60,
            share_until_ratio: None,
            schedule: None,
        }
    }
}

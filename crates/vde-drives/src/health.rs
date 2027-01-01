use std::time::Duration;

use zbus::{Connection, OwnedObjectPath};

use crate::objects::{ATA, About, NVME, Options, Said, asked_of, taken, written};

const FREEZES_AT: f64 = 273.15;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Good,
    Watch,
    Failing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Health {
    pub verdict: Verdict,
    pub warmth: Option<f64>,
    pub worked: Option<Duration>,
    pub bad_sectors: u64,
    pub test: Test,
    pub looked_at: u64,
    pub(crate) of: Of,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    Ata,
    Nvme,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Test {
    Never,
    Passed,
    Failed,
    Broken,
    Goes { left: u8 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Readings {
    pub life_used: Option<u8>,
    pub spare: Option<u8>,
    pub was_read: Option<u64>,
    pub was_written: Option<u64>,
    pub begun: Option<u64>,
    pub cut_off: Option<u64>,
    pub errors: Option<u64>,
    pub all: Vec<Reading>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub name: String,
    pub value: i64,
    pub unit: Unit,
    pub score: i32,
    pub worst: i32,
    pub threshold: i32,
    pub is_failing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Plain,
    Milliseconds,
    Sectors,
    Millikelvin,
    Bytes,
}

type Attribute = (u8, String, u16, i32, i32, i32, i64, i32, Said);

impl Health {
    pub(crate) fn of(drive: &About) -> Option<Self> {
        drive
            .get(ATA)
            .filter(|ata| {
                let says = |key| taken(ata, key).unwrap_or(false);

                says("SmartSupported") && says("SmartEnabled")
            })
            .map(Self::of_ata)
            .or_else(|| drive.get(NVME).map(Self::of_nvme))
    }

    fn of_ata(ata: &Said) -> Self {
        let count = |key| taken::<i32>(ata, key).unwrap_or_default();
        let bad_sectors = taken::<i64>(ata, "SmartNumBadSectors").unwrap_or_default();
        let bad_sectors = u64::try_from(bad_sectors).unwrap_or_default();

        let verdict = if taken(ata, "SmartFailing").unwrap_or(false) {
            Verdict::Failing
        } else if bad_sectors > 0 || count("SmartNumAttributesFailing") > 0 {
            Verdict::Watch
        } else {
            Verdict::Good
        };

        Self {
            verdict,
            warmth: warmth(taken(ata, "SmartTemperature")),
            worked: taken(ata, "SmartPowerOnSeconds").map(Duration::from_secs),
            bad_sectors,
            test: Test::of(ata),
            looked_at: taken(ata, "SmartUpdated").unwrap_or_default(),
            of: Of::Ata,
        }
    }

    fn of_nvme(nvme: &Said) -> Self {
        const HOUR: u64 = 60 * 60;

        let warnings: Vec<String> = taken(nvme, "SmartCriticalWarning").unwrap_or_default();
        let is_only_warm = warnings.iter().all(|warning| warning == "temperature");

        let verdict = if warnings.is_empty() {
            Verdict::Good
        } else if is_only_warm {
            Verdict::Watch
        } else {
            Verdict::Failing
        };

        Self {
            verdict,
            warmth: warmth(taken::<u16>(nvme, "SmartTemperature").map(f64::from)),
            worked: taken::<u64>(nvme, "SmartPowerOnHours")
                .map(|hours| Duration::from_secs(hours.saturating_mul(HOUR))),
            bad_sectors: 0,
            test: Test::of(nvme),
            looked_at: taken(nvme, "SmartUpdated").unwrap_or_default(),
            of: Of::Nvme,
        }
    }

    const fn interface(&self) -> &'static str {
        match self.of {
            Of::Ata => ATA,
            Of::Nvme => NVME,
        }
    }

    pub(crate) async fn look_again(
        &self,
        bus: &Connection,
        drive: &OwnedObjectPath,
    ) -> zbus::Result<()> {
        let nothing = (Options::new(),);

        asked_of(bus, drive, (self.interface(), "SmartUpdate"), &nothing)
            .await
            .map(drop)
    }

    pub(crate) async fn test(
        &self,
        bus: &Connection,
        drive: &OwnedObjectPath,
        is_thorough: bool,
    ) -> zbus::Result<()> {
        let about = (kind_of_a_test(is_thorough), Options::new());

        asked_of(bus, drive, (self.interface(), "SmartSelftestStart"), &about)
            .await
            .map(drop)
    }

    pub(crate) async fn stop_the_test(
        &self,
        bus: &Connection,
        drive: &OwnedObjectPath,
    ) -> zbus::Result<()> {
        let nothing = (Options::new(),);

        asked_of(
            bus,
            drive,
            (self.interface(), "SmartSelftestAbort"),
            &nothing,
        )
        .await
        .map(drop)
    }

    pub(crate) async fn readings(
        &self,
        bus: &Connection,
        drive: &OwnedObjectPath,
    ) -> zbus::Result<Readings> {
        let nothing = (Options::new(),);
        let answer = asked_of(
            bus,
            drive,
            (self.interface(), "SmartGetAttributes"),
            &nothing,
        )
        .await?;

        Ok(match self.of {
            Of::Ata => Readings::of_ata(answer.body().deserialize()?),
            Of::Nvme => Readings::of_nvme(&answer.body().deserialize()?),
        })
    }
}

impl Test {
    fn of(said: &Said) -> Self {
        let left = taken::<i32>(said, "SmartSelftestPercentRemaining").unwrap_or(-1);

        match written(said, "SmartSelftestStatus").as_str() {
            "success" => Self::Passed,
            "inprogress" => Self::Goes {
                left: left.clamp(0, 100) as u8,
            },
            "" => Self::Never,
            "aborted" | "interrupted" | "aborted_ctrl_reset" | "aborted_ns_removed"
            | "aborted_format" | "aborted_unknown" | "aborted_sanitize" => Self::Broken,
            _ => Self::Failed,
        }
    }
}

impl Readings {
    pub fn are_worth_watching(&self) -> bool {
        const WORN_OUT: u8 = 100;

        self.life_used.is_some_and(|used| used >= WORN_OUT)
            || self.errors.is_some_and(|errors| errors > 0)
            || self.all.iter().any(|reading| reading.is_failing)
    }

    fn of_nvme(said: &Said) -> Self {
        let count = |key| taken::<u64>(said, key);

        Self {
            life_used: taken(said, "percent_used"),
            spare: taken(said, "avail_spare"),
            was_read: count("total_data_read"),
            was_written: count("total_data_written"),
            begun: count("power_cycles"),
            cut_off: count("unsafe_shutdowns"),
            errors: count("media_errors"),
            all: Vec::new(),
        }
    }

    fn of_ata(attributes: Vec<Attribute>) -> Self {
        const LIFE_LEFT: [&str; 6] = [
            "wear-leveling-count",
            "media-wearout-indicator",
            "ssd-life-left",
            "percent-lifetime-remaining",
            "media-wearout-indicator-1",
            "remaining-life-percentage",
        ];

        let all: Vec<Reading> = attributes.into_iter().map(Reading::of).collect();
        let named = |name: &str| all.iter().find(|reading| reading.name == name);
        let count = |name: &str| named(name).and_then(|reading| u64::try_from(reading.value).ok());
        let bytes = |name: &str| {
            named(name)
                .filter(|reading| reading.unit == Unit::Bytes)
                .and_then(|reading| u64::try_from(reading.value).ok())
        };

        Self {
            life_used: LIFE_LEFT
                .iter()
                .find_map(|name| named(name))
                .map(|reading| 100 - reading.score.clamp(0, 100) as u8),
            spare: None,
            was_read: bytes("total-lbas-read"),
            was_written: bytes("total-lbas-written"),
            begun: count("power-cycle-count"),
            cut_off: None,
            errors: count("reported-uncorrect"),
            all,
        }
    }
}

impl Reading {
    fn of((_, name, _, score, worst, threshold, value, unit, _): Attribute) -> Self {
        Self {
            name,
            value,
            unit: match unit {
                2 => Unit::Milliseconds,
                3 => Unit::Sectors,
                4 => Unit::Millikelvin,
                7 => Unit::Bytes,
                _ => Unit::Plain,
            },
            is_failing: threshold > 0 && score > 0 && score <= threshold,
            score,
            worst,
            threshold,
        }
    }
}

const fn kind_of_a_test(is_thorough: bool) -> &'static str {
    if is_thorough { "extended" } else { "short" }
}

fn warmth(kelvin: Option<f64>) -> Option<f64> {
    kelvin
        .filter(|kelvin| *kelvin > 0.0)
        .map(|kelvin| kelvin - FREEZES_AT)
}

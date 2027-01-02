use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use vde_dates::Dates;
use vde_load::{Engine, Flow, Moment, Process};
use vde_words::{common, numbers, sized};

use crate::words;

const TICKS_A_SECOND: f64 = 100.0;

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Resource {
    #[default]
    Processor,
    Memory,
    Graphics,
    Disk,
    Network,
}

impl Resource {
    pub const ALL: [Self; 5] = [
        Self::Processor,
        Self::Memory,
        Self::Disk,
        Self::Network,
        Self::Graphics,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Processor => words::processor(),
            Self::Memory => words::memory(),
            Self::Graphics => words::graphics(),
            Self::Disk => words::disk(),
            Self::Network => common::network(),
        }
    }

    pub const fn of(self, moment: &Moment) -> f32 {
        match self {
            Self::Processor => moment.processor,
            Self::Memory => moment.memory,
            Self::Graphics => moment.graphics,
            Self::Disk => moment.disk,
            Self::Network => moment.network,
        }
    }

    const fn is_a_share(self) -> bool {
        matches!(self, Self::Processor | Self::Graphics)
    }

    pub fn told(self, amount: f32) -> String {
        match self {
            Self::Processor | Self::Graphics => share_told(amount),
            Self::Memory => sized(amount.max(0.0) as u64),
            Self::Disk | Self::Network => words::a_second(sized(amount.max(0.0) as u64)),
        }
    }

    pub fn told_if_any(self, amount: f32) -> String {
        const WORTH_TELLING: f32 = 0.005;
        const BYTES_WORTH_TELLING: f32 = 1000.0;

        let least = if self.is_a_share() {
            WORTH_TELLING
        } else {
            BYTES_WORTH_TELLING
        };

        if amount < least {
            String::new()
        } else {
            self.told(amount)
        }
    }
}

pub fn both_ways_told(flow: Flow) -> String {
    let told = |amount: f64| Resource::Network.told(amount as f32);

    format!(
        "{} {} \u{b7} {} {}",
        words::received(),
        told(flow.inward),
        words::sent(),
        told(flow.outward)
    )
}

pub fn clock_told(hertz: u64) -> String {
    words::gigahertz(numbers().decimal(hertz as f64 / 1e9, 1))
}

pub fn warmth_told(degrees: f32) -> String {
    words::degrees(numbers().decimal(degrees.into(), 0))
}

pub fn power_told(watts: f32) -> String {
    words::watts(numbers().decimal(watts.into(), 0))
}

pub fn engine_told(engine: Engine) -> &'static str {
    match engine {
        Engine::Drawing => words::drawing(),
        Engine::Video => words::video(),
        Engine::Computing => words::computing(),
        Engine::Copying => words::copying(),
    }
}

pub fn share_told(share: f32) -> String {
    const WHOLE_FROM: f64 = 9.95;

    let percent = f64::from(share.clamp(0.0, 1.0)) * 100.0;
    let places = usize::from((0.05..WHOLE_FROM).contains(&percent));

    words::percent(numbers().decimal(percent, places))
}

pub fn name_of(process: &Process) -> &str {
    process
        .command
        .first()
        .and_then(|program| program.split_ascii_whitespace().next())
        .and_then(|program| program.rsplit('/').next())
        .filter(|name| name.starts_with(&*process.name))
        .unwrap_or(&process.name)
}

pub fn kind_of(process: &Process) -> Option<String> {
    const KIND: &str = "--type=";
    const PART: &str = "--utility-sub-type=";
    const OF_AN_EXTENSION: &str = "--extension-process";
    const OF_A_FOX: &str = "-contentproc";

    let words = || {
        process
            .command
            .iter()
            .flat_map(|word| word.split_ascii_whitespace())
    };
    let after = |flag: &'static str| words().find_map(move |word| word.strip_prefix(flag));

    let told = match &*process.name {
        "WebKitWebProces" | "WebKitWebProcess" => Some(words::web_page()),
        "WebKitNetworkPr" | "WebKitNetworkProcess" => Some(common::network()),
        "WebKitGPUProces" | "WebKitGPUProcess" => Some(words::graphics()),
        "chrome_crashpad" | "crashpad_handler" => Some(words::crash_reports()),

        _ if words().any(|word| word == OF_A_FOX) => words().last().and_then(|kind| match kind {
            "tab" => Some(words::web_page()),
            "gpu" => Some(words::graphics()),
            "socket" => Some(common::network()),
            "rdd" => Some(words::video()),
            "utility" | "forkserver" => Some(words::helper()),
            _ => None,
        }),

        _ => None,
    };

    if let Some(told) = told {
        return Some(told.to_owned());
    }

    let kind = after(KIND)?;
    let told = match kind {
        "renderer" if words().any(|word| word == OF_AN_EXTENSION) => words::extension(),
        "renderer" => words::web_page(),
        "gpu-process" => words::graphics(),
        "crashpad-handler" => words::crash_reports(),
        "zygote" | "broker" => words::helper(),

        "utility" => match after(PART).unwrap_or_default() {
            part if part.contains("network") => common::network(),
            part if part.contains("storage") => words::storage(),
            part if part.contains("audio") => words::audio(),
            part if part.contains("video") => words::video(),
            _ => words::helper(),
        },

        _ => return Some(kind.to_owned()),
    };

    Some(told.to_owned())
}

pub fn called(process: &Process) -> String {
    let name = name_of(process);

    kind_of(process).map_or_else(|| name.to_owned(), |kind| format!("{name} \u{b7} {kind}"))
}

pub fn priority_told(process: &Process) -> &'static str {
    if process.is_real_time {
        return words::real_time();
    }

    match process.nice {
        ..0 => words::high(),
        0 => words::normal(),
        1..15 => words::low(),
        _ => words::lowest(),
    }
}

pub fn lasting(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    let (days, hours) = (minutes / 1440, minutes / 60 % 24);

    if days > 0 {
        words::days_and_hours(days.to_string(), hours.to_string())
    } else if hours > 0 {
        words::hours_and_minutes(hours.to_string(), (minutes % 60).to_string())
    } else {
        words::only_minutes(minutes.to_string())
    }
}

pub fn clock_ago(ago: Duration, dates: &Dates) -> String {
    let at = Timestamp::now()
        .checked_sub(jiff::SignedDuration::try_from(ago).unwrap_or_default())
        .unwrap_or_else(|_| Timestamp::now());

    when_told(&at.to_zoned_datetime(TimeZone::system()), dates)
}

pub fn began_at(ticks: u64, on_for: Duration, dates: &Dates) -> String {
    let begun = Duration::try_from_secs_f64(ticks as f64 / TICKS_A_SECOND).unwrap_or_default();

    clock_ago(on_for.saturating_sub(begun), dates)
}

pub fn at_the_microsecond(at: u64, dates: &Dates) -> Option<String> {
    let at = Timestamp::from_microsecond(at.try_into().ok()?).ok()?;

    Some(when_told(&at.to_zoned_datetime(TimeZone::system()), dates))
}

fn when_told(at: &ZonedDateTime, dates: &Dates) -> String {
    let time = dates.time(at.time());

    if at.date() == ZonedDateTime::now().date() {
        time
    } else {
        format!("{} {time}", dates.day_and_month_in_short(at.date()))
    }
}

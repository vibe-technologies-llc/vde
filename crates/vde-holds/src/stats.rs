use jiff::Timestamp;
use serde_json::Value;

use crate::{
    client::{Client, encoded},
    error::About,
    json::{self, Fields},
    listening::{Listening, Told},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub container_time: u64,
    pub system_time: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usage {
    pub at: Option<Timestamp>,
    pub processor: Option<f64>,
    pub memory: u64,
    pub memory_limit: Option<u64>,
    pub received: u64,
    pub sent: u64,
    pub read: u64,
    pub written: u64,
    pub processes: Option<u64>,
}

fn reading(told: &Value) -> Option<Reading> {
    Some(Reading {
        container_time: told.at("cpu_usage").whole("total_usage")?,
        system_time: told.whole("system_cpu_usage").filter(|time| *time > 0)?,
    })
}

fn processor(before: Reading, now: Reading, processors: u64) -> Option<f64> {
    let used = now.container_time.checked_sub(before.container_time)?;
    let passed = now.system_time.checked_sub(before.system_time)?;

    (passed > 0).then_some(used as f64 / passed as f64 * processors as f64 * 100.0)
}

fn memory(told: &Value) -> u64 {
    let usage = told.whole("usage").unwrap_or(0);
    let stats = told.at("stats");
    let cache = stats
        .whole("total_inactive_file")
        .or_else(|| stats.whole("inactive_file"))
        .unwrap_or(0);

    if cache < usage { usage - cache } else { usage }
}

fn transferred(told: &Value, operation: &str) -> u64 {
    told.at("blkio_stats")
        .items("io_service_bytes_recursive")
        .iter()
        .filter(|entry| {
            entry
                .text("op")
                .is_some_and(|op| op.eq_ignore_ascii_case(operation))
        })
        .filter_map(|entry| entry.whole("value"))
        .fold(0, u64::saturating_add)
}

fn over_networks(told: &Value, field: &str) -> u64 {
    told.entries("networks")
        .into_iter()
        .filter_map(|(_, network)| network.whole(field))
        .fold(0, u64::saturating_add)
}

impl Usage {
    pub(crate) fn of(frame: &Value, previous: Option<Reading>) -> Option<(Self, Option<Reading>)> {
        let at = frame
            .text("read")
            .and_then(|read| read.parse::<Timestamp>().ok())
            .filter(|read| read.as_second() > 0);

        at?;

        let now_told = frame.at("cpu_stats");
        let now = reading(now_told);
        let before = reading(frame.at("precpu_stats")).or(previous);
        let processors = now_told
            .whole("online_cpus")
            .filter(|count| *count > 0)
            .or_else(|| {
                let each = now_told.at("cpu_usage").items("percpu_usage").len();

                (each > 0).then_some(each as u64)
            })
            .unwrap_or(1);
        let memory_told = frame.at("memory_stats");

        let usage = Self {
            at,
            processor: before
                .zip(now)
                .and_then(|(before, now)| processor(before, now, processors)),
            memory: memory(memory_told),
            memory_limit: memory_told.whole("limit").filter(|limit| *limit > 0),
            received: over_networks(frame, "rx_bytes"),
            sent: over_networks(frame, "tx_bytes"),
            read: transferred(frame, "read"),
            written: transferred(frame, "write"),
            processes: frame.at("pids_stats").whole("current"),
        };

        Some((usage, now))
    }
}

impl Client {
    pub fn usage(
        &self,
        container: &str,
        told: impl FnMut(Told<Usage>) -> bool + Send + 'static,
    ) -> Listening {
        let client = self.clone();
        let container = container.to_owned();

        Listening::telling(told, move |ear, tell| {
            let path = format!("/containers/{}/stats?stream=true", encoded(&container));
            let about = About::Container(container.clone());

            let Some(answer) = client.streamed(ear, "GET", &path, &about)? else {
                return Ok(());
            };
            let mut previous = None;

            answer.each_line(|line| {
                let frame = json::parsed(line)?;
                let Some((usage, now)) = Usage::of(&frame, previous) else {
                    return Ok(true);
                };

                previous = now;

                Ok(tell(usage))
            })
        })
    }
}

use std::{
    collections::VecDeque,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;

use crate::{Connection, Pace, SharedFile, SpeedOverTime, Swarm, WorkedPart, lately::Lately};

const UNKNOWN: u64 = u64::MAX;
const AVERAGED: usize = 8;
const MOST_STEPS: usize = 600;
const A_MINUTE: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Default)]
pub(crate) struct Sight {
    pub(crate) finished: Vec<Range<u64>>,
    pub(crate) worked: Vec<WorkedPart>,
    pub(crate) connections: Vec<Connection>,
    pub(crate) files: Option<Arc<[SharedFile]>>,
    pub(crate) swarm: Option<Swarm>,
}

pub(crate) trait Seen: Send + Sync {
    fn sight(&self) -> Sight;
}

pub(crate) struct Progress {
    pub(crate) down: AtomicU64,
    pub(crate) up: AtomicU64,
    pub(crate) done: AtomicU64,
    pub(crate) checked: AtomicU64,
    pub(crate) is_loading: AtomicBool,
    pub(crate) is_checking: AtomicBool,
    pub(crate) is_sharing: AtomicBool,
    pub(crate) can_go_on: AtomicBool,
    size: AtomicU64,
    seen: Mutex<Option<Arc<dyn Seen>>>,
    speeds: Mutex<Speeds>,
}

struct Speeds {
    samples: VecDeque<(Instant, u64, u64)>,
    step: Duration,
    step_began: Option<(Instant, u64, u64)>,
    down: Vec<u64>,
    up: Vec<u64>,
    lately: Lately,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            down: AtomicU64::new(0),
            up: AtomicU64::new(0),
            done: AtomicU64::new(0),
            checked: AtomicU64::new(0),
            is_loading: AtomicBool::new(false),
            is_checking: AtomicBool::new(false),
            is_sharing: AtomicBool::new(false),
            can_go_on: AtomicBool::new(false),
            size: AtomicU64::new(UNKNOWN),
            seen: Mutex::new(None),
            speeds: Mutex::new(Speeds {
                samples: VecDeque::new(),
                step: Duration::from_secs(1),
                step_began: None,
                down: Vec::new(),
                up: Vec::new(),
                lately: Lately::keeping(A_MINUTE),
            }),
        }
    }
}

impl Progress {
    pub(crate) fn size(&self) -> Option<u64> {
        Some(self.size.load(Ordering::Relaxed)).filter(|size| *size != UNKNOWN)
    }

    pub(crate) fn set_size(&self, size: Option<u64>) {
        self.size.store(size.unwrap_or(UNKNOWN), Ordering::Relaxed);
    }

    pub(crate) fn show(&self, seen: Arc<dyn Seen>) {
        *self.seen.lock() = Some(seen);
    }

    pub(crate) fn hide(&self) {
        *self.seen.lock() = None;
    }

    pub(crate) fn sight(&self) -> Option<Sight> {
        let seen = self.seen.lock().clone()?;

        Some(seen.sight())
    }

    pub(crate) fn begin(&self) {
        for flag in [&self.is_loading, &self.is_checking, &self.is_sharing] {
            flag.store(false, Ordering::Relaxed);
        }

        self.speeds.lock().samples.clear();
    }

    pub(crate) fn sample(&self, now: Instant) -> (u64, u64) {
        let down = self.down.load(Ordering::Relaxed);
        let up = self.up.load(Ordering::Relaxed);
        let mut speeds = self.speeds.lock();

        speeds.keep_step(now, down, up);
        speeds.samples.push_back((now, down, up));

        if speeds.samples.len() > AVERAGED {
            speeds.samples.pop_front();
        }

        let Some((since, down_then, up_then)) = speeds.samples.front().copied() else {
            return (0, 0);
        };
        let seconds = now.saturating_duration_since(since).as_secs_f64();

        if seconds < 0.05 {
            return (0, 0);
        }

        let by_second = (
            ((down - down_then) as f64 / seconds) as u64,
            ((up - up_then) as f64 / seconds) as u64,
        );

        speeds.lately.notes(now, by_second);
        by_second
    }

    pub(crate) fn last_minute(&self) -> Vec<Pace> {
        const POINTS: usize = 60;

        self.speeds
            .lock()
            .lately
            .paces(Instant::now(), A_MINUTE, POINTS)
    }

    pub(crate) fn speed_over_time(&self) -> SpeedOverTime {
        let speeds = self.speeds.lock();

        SpeedOverTime {
            step: speeds.step,
            down: speeds.down.clone(),
            up: speeds.up.clone(),
        }
    }
}

impl Speeds {
    fn keep_step(&mut self, now: Instant, down: u64, up: u64) {
        let Some((began, down_then, up_then)) = self.step_began else {
            self.step_began = Some((now, down, up));
            return;
        };
        let passed = now.saturating_duration_since(began);

        if passed < self.step {
            return;
        }

        self.step_began = Some((now, down, up));

        if passed > self.step * 4 {
            return;
        }

        let by_second = |bytes: u64| (bytes as f64 / passed.as_secs_f64()) as u64;

        self.down.push(by_second(down - down_then));
        self.up.push(by_second(up - up_then));

        if self.down.len() >= MOST_STEPS {
            for speeds in [&mut self.down, &mut self.up] {
                *speeds = speeds
                    .chunks(2)
                    .map(|pair| pair.iter().sum::<u64>() / pair.len() as u64)
                    .collect();
            }

            self.step *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_download_keeps_all_of_its_speeds_in_few_steps() {
        let progress = Progress::default();
        let start = Instant::now();

        for second in 0..3000_u64 {
            progress.down.store(second * 500, Ordering::Relaxed);
            progress.sample(start + Duration::from_secs(second));
        }

        let speeds = progress.speed_over_time();

        assert!(speeds.down.len() < MOST_STEPS);
        assert!(speeds.step >= Duration::from_secs(5));
        assert!(speeds.down.iter().all(|speed| *speed == 500));
    }
}

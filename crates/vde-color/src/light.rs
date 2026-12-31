use std::{collections::VecDeque, time::Duration};

use crate::{
    described::{NITS_OF_A_WHITE, PQ_PEAK_NITS},
    transfer::{pq_decoded, pq_encoded},
};

pub const LIGHT_STEPS: usize = 512;

const HARDLY_SEEN: f64 = 1.05;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightCounts(Box<[u32; LIGHT_STEPS]>);

#[derive(Clone, Debug)]
pub struct FollowedLight {
    level: f64,
    latest: f64,
    latest_at: Duration,
    reached_at: Duration,
    cut_at: Option<Duration>,
    is_falling: bool,
    before: VecDeque<(Duration, LightCounts)>,
}

impl LightCounts {
    pub const fn new(counts: Box<[u32; LIGHT_STEPS]>) -> Self {
        Self(counts)
    }

    pub fn of(lights: impl IntoIterator<Item = f64>) -> Self {
        let mut counts = Box::new([0; LIGHT_STEPS]);

        for light in lights {
            let signal = pq_encoded(light * NITS_OF_A_WHITE / PQ_PEAK_NITS);

            counts[((signal * LIGHT_STEPS as f64) as usize).min(LIGHT_STEPS - 1)] += 1;
        }

        Self(counts)
    }

    pub fn total(&self) -> u64 {
        self.0.iter().copied().map(u64::from).sum()
    }

    pub fn brightest(&self) -> f64 {
        light_at(self.brightest_signal())
    }

    fn brightest_signal(&self) -> f64 {
        const ONE_SPECK_IN: u64 = 5000;

        let specks = self.total() / ONE_SPECK_IN;
        let mut brighter = 0;

        for (step, count) in self.0.iter().enumerate().rev() {
            brighter += u64::from(*count);

            if brighter > specks {
                return (step + 1) as f64 / LIGHT_STEPS as f64;
            }
        }

        0.0
    }

    fn apart_from(&self, other: &Self) -> f64 {
        let (ours, theirs) = (self.total().max(1) as f64, other.total().max(1) as f64);
        let mut ahead = 0.0;
        let mut apart = 0.0;

        for (our, their) in self.0.iter().zip(other.0.iter()) {
            ahead += f64::from(*our) / ours - f64::from(*their) / theirs;
            apart += ahead.abs();
        }

        apart / LIGHT_STEPS as f64
    }
}

impl FollowedLight {
    const HELD_FOR: Duration = Duration::from_secs(1);

    pub fn since(counts: LightCounts, at: Duration) -> Self {
        let latest = counts.brightest_signal();

        Self {
            level: latest,
            latest,
            latest_at: at,
            reached_at: at,
            cut_at: None,
            is_falling: false,
            before: VecDeque::from([(at, counts)]),
        }
    }

    pub fn most_light(&self) -> f64 {
        let light = light_at(self.level);

        if light <= HARDLY_SEEN {
            light.min(1.0)
        } else {
            light
        }
    }

    pub fn follow(&mut self, counts: LightCounts, at: Duration) {
        const FALLS_IN_A_SECOND: f64 = 0.1;

        let now = counts.brightest_signal();
        let is_cut = self.is_a_cut(&counts, at);
        let is_a_lone_cut = is_cut
            && self
                .cut_at
                .is_none_or(|last| at.saturating_sub(last) >= Self::HELD_FOR);

        if self.is_reached_by(self.latest) {
            self.reached_at = at;
        }

        if is_cut {
            self.cut_at = Some(at);
            self.before.clear();
        }

        if is_a_lone_cut {
            self.stands_at(now, at);
        } else if self.is_reached_by(now) {
            self.stands_at(self.level.max(now), at);
        } else {
            let falls_from = self.latest_at.max(self.reached_at + Self::HELD_FOR);
            let falls_for = at.saturating_sub(falls_from);

            self.is_falling |= !falls_for.is_zero();
            self.level = now.max(self.level - falls_for.as_secs_f64() * FALLS_IN_A_SECOND);
        }

        self.latest = now;
        self.latest_at = at;
        self.before.push_back((at, counts));
    }

    pub fn settles_at(&self) -> Option<Duration> {
        (!self.is_reached_by(self.latest)).then(|| self.latest_at + Self::HELD_FOR)
    }

    pub fn settle(&mut self, at: Duration) {
        if self.settles_at().is_some_and(|settles| settles <= at) {
            self.stands_at(self.latest, at);
        }
    }

    const fn stands_at(&mut self, level: f64, at: Duration) {
        self.level = level;
        self.reached_at = at;
        self.is_falling = false;
    }

    fn is_reached_by(&self, signal: f64) -> bool {
        const NOISE: f64 = 2.0 / LIGHT_STEPS as f64;

        signal >= self.level - if self.is_falling { 0.0 } else { NOISE }
    }

    fn is_a_cut(&mut self, counts: &LightCounts, at: Duration) -> bool {
        const AT_ONCE: Duration = Duration::from_millis(40);
        const FAR_APART: f64 = 0.1;

        let is_old = |(taken_at, _): &(Duration, _)| at.saturating_sub(*taken_at) >= AT_ONCE;

        while self.before.get(1).is_some_and(is_old) {
            self.before.pop_front();
        }

        self.before
            .front()
            .is_some_and(|(_, before)| before.apart_from(counts) > FAR_APART)
    }
}

pub fn looks_otherwise(before: f64, after: f64, room: f64) -> bool {
    let (before, after) = (before.max(room), after.max(room));

    before.max(after) > before.min(after) * HARDLY_SEEN
}

fn light_at(signal: f64) -> f64 {
    pq_decoded(signal) * PQ_PEAK_NITS / NITS_OF_A_WHITE
}

#[cfg(test)]
mod tests;

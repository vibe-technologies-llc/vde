use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::Pace;

pub(crate) struct Lately {
    began: Instant,
    kept: u64,
    seconds: VecDeque<Second>,
}

#[derive(Clone, Copy)]
struct Second {
    at: u64,
    times: u32,
    down: f32,
    up: f32,
}

impl Lately {
    pub(crate) fn keeping(long: Duration) -> Self {
        Self {
            began: Instant::now(),
            kept: long.as_secs(),
            seconds: VecDeque::new(),
        }
    }

    pub(crate) fn notes(&mut self, now: Instant, (down, up): (u64, u64)) {
        let at = self.second_of(now);

        if let Some(last) = self.seconds.back_mut().filter(|last| last.at == at) {
            last.times += 1;
            last.down += (down as f32 - last.down) / last.times as f32;
            last.up += (up as f32 - last.up) / last.times as f32;
            return;
        }

        self.seconds.push_back(Second {
            at,
            times: 1,
            down: down as f32,
            up: up as f32,
        });

        while self
            .seconds
            .front()
            .is_some_and(|first| first.at + self.kept < at)
        {
            self.seconds.pop_front();
        }
    }

    pub(crate) fn paces(&self, now: Instant, long: Duration, count: usize) -> Vec<Pace> {
        let each = (long.as_secs() / count.max(1) as u64).max(1);
        let until = self.second_of(now) / each;
        let mut sums = vec![(0.0, 0.0); count];

        for second in self.seconds.iter().rev() {
            let bin = second.at / each;

            if bin >= until {
                continue;
            }

            let Some(place) = (count as u64)
                .checked_sub(until - bin)
                .and_then(|place| usize::try_from(place).ok())
            else {
                break;
            };

            sums[place].0 += second.down;
            sums[place].1 += second.up;
        }

        sums.into_iter()
            .map(|(down, up)| Pace {
                down: (down / each as f32) as u64,
                up: (up / each as f32) as u64,
            })
            .collect()
    }

    fn second_of(&self, now: Instant) -> u64 {
        now.saturating_duration_since(self.began).as_secs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn downs(lately: &Lately, at: Duration, long: u64, count: usize) -> Vec<u64> {
        lately
            .paces(lately.began + at, Duration::from_secs(long), count)
            .iter()
            .map(|pace| pace.down)
            .collect()
    }

    #[test]
    fn speeds_are_told_by_the_second_and_those_where_nothing_ran_are_none() {
        let mut lately = Lately::keeping(Duration::from_secs(60));

        for (at, down) in [(0, 100), (200, 300), (1100, 400), (4000, 900)] {
            lately.notes(lately.began + Duration::from_millis(at), (down, 0));
        }

        assert_eq!(
            downs(&lately, Duration::from_secs(4), 6, 6),
            [0, 0, 200, 400, 0, 0]
        );
        assert_eq!(
            downs(&lately, Duration::from_millis(4900), 6, 6),
            [0, 0, 200, 400, 0, 0]
        );
        assert_eq!(
            downs(&lately, Duration::from_secs(5), 6, 6),
            [0, 200, 400, 0, 0, 900]
        );
        assert_eq!(downs(&lately, Duration::from_secs(4), 6, 3), [0, 300, 0]);
        assert_eq!(downs(&lately, Duration::from_secs(900), 6, 6), [0; 6]);
    }

    #[test]
    fn what_is_older_than_wanted_is_forgotten() {
        let mut lately = Lately::keeping(Duration::from_secs(60));

        for second in 0..10_000 {
            lately.notes(lately.began + Duration::from_secs(second), (500, 20));
        }

        assert!(lately.seconds.len() <= 61);
        assert!(
            lately
                .paces(
                    lately.began + Duration::from_secs(10_000),
                    Duration::from_secs(60),
                    60
                )
                .iter()
                .all(|pace| *pace == Pace { down: 500, up: 20 })
        );
    }
}

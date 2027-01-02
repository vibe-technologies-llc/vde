use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const FINE: usize = 300;
const COARSE: usize = 300;
const EACH_COARSE: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    pub processor: f32,
    pub memory: f32,
    pub graphics: f32,
    pub disk: f32,
    pub network: f32,
    pub written: f32,
    pub sent: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Past {
    fine: VecDeque<(Instant, Moment)>,
    coarse: VecDeque<(Instant, Moment)>,
    gathered: Vec<Moment>,
    gathered_since: Option<Instant>,
}

impl Moment {
    pub const UNKNOWN: Self = Self {
        processor: f32::NAN,
        memory: f32::NAN,
        graphics: f32::NAN,
        disk: f32::NAN,
        network: f32::NAN,
        written: f32::NAN,
        sent: f32::NAN,
    };

    fn between(all: &[Self]) -> Self {
        let share = |of: fn(&Self) -> f32| {
            let (sum, count) = all
                .iter()
                .map(of)
                .filter(|amount| !amount.is_nan())
                .fold((0.0, 0.0), |(sum, count), amount| {
                    (sum + amount, count + 1.0)
                });

            if count > 0.0 { sum / count } else { f32::NAN }
        };

        Self {
            processor: share(|moment| moment.processor),
            memory: share(|moment| moment.memory),
            graphics: share(|moment| moment.graphics),
            disk: share(|moment| moment.disk),
            network: share(|moment| moment.network),
            written: share(|moment| moment.written),
            sent: share(|moment| moment.sent),
        }
    }
}

impl Past {
    pub fn gains(&mut self, at: Instant, moment: Moment) {
        let since = *self.gathered_since.get_or_insert(at);

        if at.saturating_duration_since(since) >= EACH_COARSE {
            keep(
                &mut self.coarse,
                (since, Moment::between(&self.gathered)),
                COARSE,
            );
            self.gathered.clear();
            self.gathered_since = Some(at);
        }

        self.gathered.push(moment);
        keep(&mut self.fine, (at, moment), FINE);
    }

    pub fn of_the_last(&self, long: Duration, now: Instant) -> Vec<(Duration, Moment)> {
        let ago = |(at, moment): &(Instant, Moment)| (now.saturating_duration_since(*at), *moment);
        let fine_from = self.fine.front().map(|(at, _)| *at);
        let reaches = fine_from.is_some_and(|from| now.saturating_duration_since(from) >= long);

        self.coarse
            .iter()
            .filter(|(at, _)| !reaches && fine_from.is_none_or(|from| *at < from))
            .chain(&self.fine)
            .map(ago)
            .filter(|(ago, _)| *ago <= long)
            .collect()
    }
}

fn keep(among: &mut VecDeque<(Instant, Moment)>, one: (Instant, Moment), most: usize) {
    if among.len() == most {
        among.pop_front();
    }

    among.push_back(one);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Moment, Past};

    const HOUR: u64 = 3_600;

    fn busy(processor: f32) -> Moment {
        Moment {
            processor,
            ..Moment::default()
        }
    }

    fn hour_long(of: impl Fn(u64) -> f32) -> (Past, Instant) {
        let begun = Instant::now();
        let mut past = Past::default();

        for second in 0..=HOUR {
            past.gains(begun + Duration::from_secs(second), busy(of(second)));
        }

        (past, begun + Duration::from_secs(HOUR))
    }

    #[test]
    fn the_last_minutes_are_known_by_the_second_and_the_hour_more_roughly() {
        let (past, now) = hour_long(|_| 0.5);

        let minute = past.of_the_last(Duration::from_secs(60), now);
        let hour = past.of_the_last(Duration::from_secs(HOUR), now);

        assert_eq!(minute.len(), 61);
        assert_eq!(minute[0].0, Duration::from_secs(60));
        assert_eq!(minute[60].0, Duration::ZERO);
        assert!(hour[0].0 >= Duration::from_secs(HOUR - 24), "{:?}", hour[0]);
        assert!(hour.len() < 601);
        assert!(
            hour.iter()
                .all(|(_, moment)| (moment.processor - 0.5).abs() < 0.001)
        );
        assert!(hour.windows(2).all(|pair| pair[0].0 > pair[1].0));
    }

    #[test]
    fn what_was_long_ago_is_the_middle_of_what_was_seen_then() {
        let (past, now) = hour_long(|second| (second % 2) as f32);

        let hour = past.of_the_last(Duration::from_secs(HOUR), now);

        assert!((hour[0].1.processor - 0.5).abs() < 0.001, "{:?}", hour[0]);
    }

    #[test]
    fn a_past_that_only_just_began_holds_what_there_is() {
        let now = Instant::now();
        let mut past = Past::default();

        assert!(past.of_the_last(Duration::from_secs(60), now).is_empty());

        past.gains(now, busy(1.0));

        assert_eq!(
            past.of_the_last(Duration::from_secs(60), now),
            [(Duration::ZERO, busy(1.0))]
        );
    }
}

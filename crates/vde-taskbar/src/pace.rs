use std::time::{Duration, Instant};

use vde_toolkit::soft_graph::{Curve, Kept, SoftGraph};

const KEPT: usize = 16;

#[derive(Clone, Default)]
pub struct Pace {
    last: Option<(Instant, f32)>,
    rates: Vec<f32>,
    drawn: Kept,
}

impl Pace {
    pub fn gone_on(shares: &[f32]) -> Self {
        let (mut pace, began) = (Self::default(), Instant::now());

        for (at, share) in shares.iter().enumerate() {
            pace.hears(Some(*share), began + Duration::from_secs(at as u64));
        }

        pace
    }

    pub fn hears(&mut self, share: Option<f32>, now: Instant) {
        const LEAST_APART: Duration = Duration::from_millis(200);
        const OF_WHAT_IS_NEW: f32 = 0.5;

        let Some(share) = share else {
            self.last = None;
            self.rates.clear();
            return;
        };
        let Some((before, was)) = self.last else {
            self.last = Some((now, share));
            return;
        };
        let gone = now.saturating_duration_since(before);

        if share < was {
            self.rates.clear();
            self.last = Some((now, share));
            return;
        }

        if gone < LEAST_APART {
            return;
        }

        let rate = (share - was) / gone.as_secs_f32();
        let eased = self
            .rates
            .last()
            .map_or(rate, |last| last + (rate - last) * OF_WHAT_IS_NEW);

        self.rates.push(eased);
        self.last = Some((now, share));

        if self.rates.len() > KEPT {
            self.rates.remove(0);
        }
    }

    pub fn graph(&self) -> (SoftGraph, Kept) {
        const ABOVE_THE_HIGHEST: f32 = 1.15;

        let most = self.rates.iter().copied().fold(f32::EPSILON, f32::max);
        let steady = [0.0, 1.0].map(|at| (at, most / 2.0));
        let last = self.rates.len().saturating_sub(1).max(1) as f32;

        let curve = if self.rates.len() < 2 {
            Curve::through(steady)
        } else {
            Curve::through(
                self.rates
                    .iter()
                    .enumerate()
                    .map(|(at, rate)| (at as f32 / last, *rate)),
            )
        };

        (
            SoftGraph {
                curve,
                most: most * ABOVE_THE_HIGHEST,
                ..SoftGraph::default()
            },
            self.drawn.clone(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{KEPT, Pace};

    #[test]
    fn the_curve_follows_how_fast_it_goes_on_and_not_how_far_it_is() {
        let graph = Pace::gone_on(&[0.0, 0.1, 0.4, 0.5]).graph().0;
        let points = graph.curve.points();

        assert_eq!(points.len(), 3);
        assert!(points[1].1 > points[0].1 && points[1].1 > points[2].1);
        assert_eq!((points[0].0, points[2].0), (0.0, 1.0));
    }

    #[test]
    fn a_line_is_there_from_the_first_word_on_and_old_rates_are_forgotten() {
        assert_eq!(Pace::gone_on(&[0.2]).graph().0.curve.points().len(), 2);

        let many: Vec<f32> = (0..60).map(|at| at as f32 / 60.0).collect();

        assert_eq!(Pace::gone_on(&many).graph().0.curve.points().len(), KEPT);
    }

    #[test]
    fn something_new_that_begins_starts_a_new_curve() {
        assert_eq!(
            Pace::gone_on(&[0.0, 0.5, 0.9, 0.1])
                .graph()
                .0
                .curve
                .points()
                .len(),
            2
        );
    }
}

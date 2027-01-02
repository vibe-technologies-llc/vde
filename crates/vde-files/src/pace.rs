use std::time::Duration;

use vde_toolkit::soft_graph::Curve;

const SEEN_AT: Duration = Duration::from_millis(240);

#[derive(Clone, Debug)]
pub struct Pace {
    steps: Vec<Step>,
    last: (Duration, u64),
    every: Duration,
}

#[derive(Clone, Copy, Debug)]
struct Step {
    done: u64,
    speed: f32,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            last: (Duration::ZERO, 0),
            every: SEEN_AT,
        }
    }
}

impl Pace {
    pub fn notes(&mut self, after: Duration, done: u64) {
        const MOST: usize = 72;

        let (from, had) = self.last;

        let (gone, came) = (after.saturating_sub(from), done.saturating_sub(had));

        if gone < self.every || came == 0 {
            return;
        }

        self.steps.push(Step {
            done,
            speed: (came as f64 / gone.as_secs_f64()) as f32,
        });
        self.last = (after, done);

        if self.steps.len() > MOST {
            self.steps = self
                .steps
                .chunks(2)
                .map(|pair| Step {
                    done: pair[pair.len() - 1].done,
                    speed: pair.iter().map(|step| step.speed).sum::<f32>() / pair.len() as f32,
                })
                .collect();
            self.every *= 2;
        }
    }

    pub fn speed(&self) -> Option<f32> {
        (!self.steps.is_empty()).then(|| self.smooth_at(self.steps.len() - 1))
    }

    pub fn curve(&self, done: u64, whole: u64) -> Curve {
        let Some(speed) = self.speed() else {
            return Curve::default();
        };
        let across = |done: u64| (done as f64 / whole.max(1) as f64).min(1.0) as f32;

        let steps = self
            .steps
            .iter()
            .enumerate()
            .filter(|(_, step)| step.done < done)
            .map(|(at, step)| (across(step.done), self.smooth_at(at)));

        Curve::through(
            [(0.0, self.smooth_at(0) * 0.6)]
                .into_iter()
                .chain(steps)
                .chain([(across(done), speed)]),
        )
    }

    fn smooth_at(&self, at: usize) -> f32 {
        const BESIDE: usize = 2;

        let near = &self.steps[at.saturating_sub(BESIDE)..(at + BESIDE + 1).min(self.steps.len())];

        near.iter().map(|step| step.speed).sum::<f32>() / near.len() as f32
    }
}

pub fn round_above(highest: f32) -> f32 {
    const STEPS: [f32; 8] = [1.2, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 10.0];

    if highest <= 0.0 {
        return 1.0;
    }

    let whole = 10.0_f32.powf(highest.log10().floor());

    STEPS
        .into_iter()
        .map(|step| step * whole)
        .find(|most| *most >= highest * 1.05)
        .unwrap_or(10.0 * whole)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Pace, round_above};

    #[test]
    fn the_curve_of_a_steady_copy_ends_where_it_is_and_lies_at_its_speed() {
        const WHOLE: u64 = 1_000_000;

        let mut pace = Pace::default();

        for at in 1..=50 {
            pace.notes(Duration::from_millis(at * 300), at * 10_000);
        }

        let curve = pace.curve(500_000, WHOLE);
        let (share, speed) = *curve.points().last().unwrap();

        assert!((share - 0.5).abs() < 0.001, "{share}");
        assert!((speed - 33_333.0).abs() < 2_000.0, "{speed}");
    }

    #[test]
    fn a_curve_fills_its_frame_while_nobody_knows_how_much_there_is() {
        let mut pace = Pace::default();

        for at in 1..=5 {
            pace.notes(Duration::from_millis(at * 300), at * 10);
        }

        let curve = pace.curve(50, 50);

        assert!((curve.points().last().unwrap().0 - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_long_copy_keeps_few_steps() {
        let mut pace = Pace::default();

        for at in 1..=100_000 {
            pace.notes(Duration::from_millis(at * 120), at * 10);
        }

        let count = pace.curve(1_000_000, 2_000_000).points().len();

        assert!((30..=76).contains(&count), "{count}");
    }

    #[test]
    fn the_graph_reaches_a_round_number_above_its_highest_place() {
        for (highest, most) in [(84.0, 100.0), (101.0, 120.0), (0.0, 1.0), (47.0, 60.0)] {
            assert!((round_above(highest) - most).abs() < 0.1, "{highest}");
        }
    }
}

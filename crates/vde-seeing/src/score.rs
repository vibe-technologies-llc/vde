use std::{cmp::Ordering, fmt};

use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Score {
    Equal,
    Value(f64),
}

impl Score {
    pub fn is_equal(self) -> bool {
        matches!(self, Self::Equal)
    }

    pub fn value(self) -> Option<f64> {
        match self {
            Self::Equal => None,
            Self::Value(v) => Some(v),
        }
    }

    pub fn cmp_quality(self, other: Self) -> Ordering {
        match (self, other) {
            (Self::Equal, Self::Equal) => Ordering::Equal,
            (Self::Equal, Self::Value(_)) => Ordering::Greater,
            (Self::Value(_), Self::Equal) => Ordering::Less,
            (Self::Value(a), Self::Value(b)) => a.total_cmp(&b),
        }
    }
}

impl fmt::Display for Score {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Equal => write!(formatter, "equal"),
            Self::Value(v) => write!(formatter, "{v:.4}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Planes<T> {
    pub y: T,
    pub u: T,
    pub v: T,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameScore {
    pub planes: Planes<Score>,
    pub combined: Score,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    pub start: usize,
    pub end: usize,
    pub score: Score,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub frames: Vec<FrameScore>,
    pub overall: Planes<Score>,
    pub combined: Score,
    pub lowest_scenes: Vec<Scene>,
}

pub(crate) const DEFAULT_WORST_SCENES: usize = 5;

pub(crate) fn check_rate(fps: f64) -> Result<()> {
    if !fps.is_finite() || fps <= 0.0 {
        return Err(Error::InvalidRate(fps));
    }

    Ok(())
}

pub(crate) struct RunningSum(Vec<f64>);

impl RunningSum {
    pub(crate) fn new(values: impl Iterator<Item = f64>) -> Self {
        let mut total = 0.0;

        let mut sums = vec![total];

        for value in values {
            total += value;
            sums.push(total);
        }

        Self(sums)
    }

    pub(crate) fn mean(&self, start: usize, end: usize) -> f64 {
        (self.0[end] - self.0[start]) * (1.0 / ((end - start) as f64))
    }
}

pub(crate) fn lowest_seconds(
    count: usize,
    fps: f64,
    limit: usize,
    score: impl Fn(usize, usize) -> Score,
) -> Vec<Scene> {
    if count == 0 || limit == 0 {
        return Vec::new();
    }

    let window = (fps.round().max(1.0) as usize).min(count);
    let windows: Vec<(usize, usize, Score)> = (0..=count - window)
        .map(|start| (start, start + window, score(start, start + window)))
        .collect();

    select_lowest_scenes(&windows, limit)
}

fn select_lowest_scenes(window_scores: &[(usize, usize, Score)], limit: usize) -> Vec<Scene> {
    if window_scores.is_empty() || limit == 0 {
        return Vec::new();
    }

    let mut ranked: Vec<Scene> = window_scores
        .iter()
        .map(|&(start, end, score)| Scene { start, end, score })
        .collect();

    ranked.sort_by(|a, b| {
        a.score
            .cmp_quality(b.score)
            .then_with(|| a.start.cmp(&b.start))
    });

    let mut chosen: Vec<Scene> = Vec::with_capacity(limit.min(ranked.len()));

    for candidate in ranked {
        if chosen.len() == limit {
            break;
        }

        let overlaps = chosen
            .iter()
            .any(|picked| candidate.start < picked.end && picked.start < candidate.end);

        if !overlaps {
            chosen.push(candidate);
        }
    }

    chosen
}

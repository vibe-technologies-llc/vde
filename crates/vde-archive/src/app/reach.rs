use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::tree::{ArchiveTree, Node};

const WINDOW: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reached {
    Waits,
    At(f32),
    Done,
}

#[derive(Clone, Debug, Default)]
pub struct Reach {
    pub written: u64,
    asked_for: Option<Vec<PathBuf>>,
    bytes: HashMap<usize, u64>,
    files: HashMap<usize, u64>,
    now: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Pace {
    heard: VecDeque<(Instant, u64)>,
    points: Vec<(f32, f32)>,
}

impl Reach {
    pub fn of_the(asked_for: Option<Vec<PathBuf>>) -> Self {
        Self {
            asked_for,
            ..Self::default()
        }
    }

    pub fn hears(&mut self, tree: &ArchiveTree, written: &[(PathBuf, u64)]) {
        for (path, bytes) in written {
            self.written += bytes;

            let Some(id) = tree.id_of(path) else {
                continue;
            };

            if self.now != Some(id) {
                self.finishes_the_last(tree);
                self.now = Some(id);
            }

            for id in with_those_above(&tree.nodes, id) {
                *self.bytes.entry(id).or_default() += bytes;
            }
        }
    }

    pub fn of(&self, nodes: &[Arc<Node>], node: &Node) -> Option<Reached> {
        if !self.is_asked_for(node) {
            return None;
        }

        let written = self.bytes.get(&node.id).copied();
        let files = self.files.get(&node.id).copied().unwrap_or_default();
        let is_here = self
            .now
            .is_some_and(|now| with_those_above(nodes, now).any(|id| id == node.id));

        let has_all = !is_here && node.size > 0 && written >= Some(node.size);

        Some(if files >= node.file_count.max(1) || has_all {
            Reached::Done
        } else if let Some(written) = written {
            Reached::At((written as f64 / node.size.max(1) as f64).clamp(0.0, 1.0) as f32)
        } else {
            Reached::Waits
        })
    }

    fn is_asked_for(&self, node: &Node) -> bool {
        self.asked_for
            .as_ref()
            .is_none_or(|all| all.iter().any(|path| node.path.starts_with(path)))
    }

    fn finishes_the_last(&mut self, tree: &ArchiveTree) {
        if let Some(last) = self.now.take() {
            for id in with_those_above(&tree.nodes, last) {
                *self.files.entry(id).or_default() += 1;
            }
        }
    }
}

impl Pace {
    pub fn hears(&mut self, now: Instant, done: u64, whole: u64) {
        const BETWEEN_POINTS: f32 = 1.0 / 48.0;

        self.heard.push_back((now, done));

        while self
            .heard
            .get(1)
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) >= WINDOW)
        {
            self.heard.pop_front();
        }

        let Some(speed) = self.speed().filter(|_| whole > 0) else {
            return;
        };
        let share = (done as f64 / whole as f64).clamp(0.0, 1.0) as f32;
        let is_far_enough = self
            .points
            .last()
            .is_none_or(|(at, _)| share - at >= BETWEEN_POINTS);

        if self.points.is_empty() {
            self.points.push((0.0, speed as f32));
        } else if is_far_enough {
            self.points.push((share, speed as f32));
        }
    }

    pub fn speed(&self) -> Option<f64> {
        const LEAST: Duration = Duration::from_millis(200);

        let ((from, before), (to, after)) = (self.heard.front()?, self.heard.back()?);

        let took = to.saturating_duration_since(*from);

        (took >= LEAST && after > before).then(|| (after - before) as f64 / took.as_secs_f64())
    }

    pub fn left(&self, done: u64, whole: u64) -> Option<Duration> {
        const MOST: f64 = 86_400.0;

        let left = whole.checked_sub(done)? as f64 / self.speed()?;

        (left < MOST).then(|| Duration::from_secs_f64(left))
    }

    pub fn points(&self, share: f32) -> Vec<(f32, f32)> {
        let latest = self
            .speed()
            .map(|speed| speed as f32)
            .or_else(|| self.points.last().map(|(_, speed)| *speed));

        self.points
            .iter()
            .copied()
            .filter(|(at, _)| *at < share)
            .chain(latest.map(|speed| (share, speed)))
            .collect()
    }
}

fn with_those_above(nodes: &[Arc<Node>], id: usize) -> impl Iterator<Item = usize> {
    std::iter::successors(Some(id), |id| nodes[*id].parent)
}

use std::{
    collections::HashMap,
    env,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::folders::said;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Use {
    weight: f64,
    last: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Used {
    uses: HashMap<String, Use>,
}

impl Use {
    fn weight_at(self, now: u64) -> f64 {
        const HALVED_AFTER: f64 = 14.0 * 24.0 * 60.0 * 60.0;

        let gone = now.saturating_sub(self.last) as f64;

        self.weight * 0.5_f64.powf(gone / HALVED_AFTER)
    }
}

impl Used {
    pub fn load() -> Self {
        place()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| Self::read(&text))
            .unwrap_or_default()
    }

    pub fn most(&self, count: usize) -> Vec<&str> {
        let now = now();
        let mut used: Vec<(&str, f64)> = self
            .uses
            .iter()
            .map(|(id, used)| (id.as_str(), used.weight_at(now)))
            .collect();

        used.sort_by(|(one, first), (other, second)| {
            second.total_cmp(first).then_with(|| one.cmp(other))
        });
        used.into_iter().take(count).map(|(id, _)| id).collect()
    }

    pub fn weight_of(&self, id: &str) -> f64 {
        self.uses.get(id).map_or(0.0, |used| used.weight_at(now()))
    }

    pub(crate) fn remember(id: &str) {
        let Some(path) = place() else {
            return;
        };
        let mut used = Self::load();

        used.add(id, now());

        let _ = used.keep(&path);
    }

    fn add(&mut self, id: &str, now: u64) {
        let weight = self.uses.get(id).map_or(0.0, |used| used.weight_at(now));

        self.uses.insert(
            id.to_owned(),
            Use {
                weight: weight + 1.0,
                last: now,
            },
        );
    }

    fn read(text: &str) -> Self {
        let uses = text
            .lines()
            .filter_map(|line| {
                let mut words = line.split('\t');

                let id = words.next()?.to_owned();
                let weight = words
                    .next()?
                    .parse()
                    .ok()
                    .filter(|weight: &f64| weight.is_finite() && *weight >= 0.0)?;
                let last = words.next()?.parse().ok()?;

                Some((id, Use { weight, last }))
            })
            .collect();

        Self { uses }
    }

    fn written(&self) -> String {
        let mut lines: Vec<String> = self
            .uses
            .iter()
            .filter(|(id, _)| !id.contains(['\t', '\n']))
            .map(|(id, Use { weight, last })| format!("{id}\t{weight:.4}\t{last}\n"))
            .collect();

        lines.sort_unstable();
        lines.concat()
    }

    fn keep(&self, path: &Path) -> io::Result<()> {
        written_whole(path, &self.written())
    }
}

pub fn written_whole(path: &Path, text: &str) -> io::Result<()> {
    const FOR_ONESELF: u32 = 0o600;

    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let beside = real.with_added_extension(format!("{}.new", process::id()));

    if let Some(folder) = real.parent() {
        fs::create_dir_all(folder)?;
    }

    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(FOR_ONESELF)
        .open(&beside)?;

    fs::metadata(&real)
        .map_or(Ok(()), |before| file.set_permissions(before.permissions()))
        .and_then(|()| file.write_all(text.as_bytes()))
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&beside, &real))
        .inspect_err(|_| {
            let _ = fs::remove_file(&beside);
        })
}

pub(crate) fn state_of_the_desktop() -> Option<PathBuf> {
    said("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".local/state")))
        .map(|folder| folder.join("vde"))
}

fn place() -> Option<PathBuf> {
    state_of_the_desktop().map(|folder| folder.join("programs"))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since: Duration| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::{Used, now};

    #[test]
    fn what_was_used_lately_outweighs_what_was_used_long_ago() {
        const MONTHS: u64 = 90 * 24 * 60 * 60;

        let mut used = Used::default();
        let now = now();

        for _ in 0..5 {
            used.add("old", now - MONTHS);
        }

        used.add("new", now);

        assert_eq!(used.most(5), ["new", "old"]);
        assert_eq!(used.most(1), ["new"]);
        assert_eq!(used.weight_of("never"), 0.0);
    }

    #[test]
    fn what_is_written_reads_the_same_and_what_is_broken_is_left_out() {
        let mut used = Used::default();

        used.add("editor", 1000);
        used.add("editor", 1000);

        assert_eq!(Used::read(&used.written()), used);
        assert_eq!(Used::read("half\t1\nother\tnan\t3\neditor\t2\t1000"), used);
    }
}

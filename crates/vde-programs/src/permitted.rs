use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::used::{state_of_the_desktop, written_whole};

const MOST_KEPT: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LastUsed {
    when: BTreeMap<(String, String), u64>,
}

impl LastUsed {
    pub fn load() -> Self {
        place()
            .map(|path| Self::load_from(&path))
            .unwrap_or_default()
    }

    fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .map(|text| Self::read(&text))
            .unwrap_or_default()
    }

    pub fn of(&self, program: &str, permission: &str) -> Option<SystemTime> {
        let seconds = self
            .when
            .get(&(program.to_owned(), permission.to_owned()))?;

        UNIX_EPOCH.checked_add(Duration::from_secs(*seconds))
    }

    pub fn remember(program: &str, permission: &str) -> io::Result<()> {
        let Some(path) = place() else {
            return Ok(());
        };
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());

        Self::remember_in(&path, program, permission, seconds)
    }

    fn remember_in(path: &Path, program: &str, permission: &str, seconds: u64) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }

        let turn = File::create(path.with_added_extension("lock"))?;

        turn.lock()?;

        let mut used = Self::load_from(path);

        used.add(program, permission, seconds);
        used.keep(path)
    }

    fn add(&mut self, program: &str, permission: &str, seconds: u64) {
        let is_writable = [program, permission]
            .iter()
            .all(|word| !word.contains(['\t', '\n', '\r']));

        if !is_writable {
            return;
        }

        self.when
            .insert((program.to_owned(), permission.to_owned()), seconds);

        while self.when.len() > MOST_KEPT {
            let oldest = self
                .when
                .iter()
                .min_by_key(|(_, seconds)| **seconds)
                .map(|(key, _)| key.clone());

            if let Some(oldest) = oldest {
                self.when.remove(&oldest);
            }
        }
    }

    fn read(text: &str) -> Self {
        let when = text
            .lines()
            .filter_map(|line| {
                let mut words = line.split('\t');

                let program = words.next()?.to_owned();
                let permission = words.next()?.to_owned();
                let seconds = words.next()?.parse().ok()?;

                Some(((program, permission), seconds))
            })
            .collect();

        Self { when }
    }

    fn written(&self) -> String {
        self.when
            .iter()
            .map(|((program, permission), seconds)| format!("{program}\t{permission}\t{seconds}\n"))
            .collect()
    }

    fn keep(&self, path: &Path) -> io::Result<()> {
        written_whole(path, &self.written())
    }
}

fn place() -> Option<PathBuf> {
    state_of_the_desktop().map(|folder| folder.join("permissions-used"))
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs, process, thread,
        time::{Duration, UNIX_EPOCH},
    };

    use super::{LastUsed, MOST_KEPT};

    #[test]
    fn what_was_used_last_is_kept_for_each_program_and_permission() {
        let mut used = LastUsed::default();

        used.add("/usr/bin/bar", "overlay", 10);
        used.add("/usr/bin/bar", "overlay", 20);
        used.add("/usr/bin/bar", "screen", 30);
        used.add("/tmp/a\tb", "overlay", 40);

        let read = LastUsed::read(&used.written());

        assert_eq!(read, used);
        assert_eq!(
            read.of("/usr/bin/bar", "overlay"),
            Some(UNIX_EPOCH + Duration::from_secs(20))
        );
        assert_eq!(read.of("/tmp/a\tb", "overlay"), None);
        assert_eq!(read.of("/usr/bin/bar", "lock"), None);
    }

    #[test]
    fn programs_with_ever_new_names_cannot_make_the_file_grow_without_end() {
        let mut used = LastUsed::default();

        for number in 0..MOST_KEPT + 10 {
            used.add(&format!("/tmp/{number}"), "overlay", number as u64);
        }

        assert_eq!(used.when.len(), MOST_KEPT);
        assert_eq!(used.of("/tmp/9", "overlay"), None);
        assert!(used.of("/tmp/10", "overlay").is_some());
    }

    #[test]
    fn what_several_programs_write_at_once_is_all_kept() {
        const AT_ONCE: u64 = 8;

        let folder = env::temp_dir().join(format!("vde-permitted-{}", process::id()));
        let path = folder.join("permissions-used");

        thread::scope(|all| {
            for number in 0..AT_ONCE {
                let path = &path;

                all.spawn(move || {
                    let program = format!("/usr/bin/{number}");

                    LastUsed::remember_in(path, &program, "microphone", number).unwrap();
                });
            }
        });

        let kept = LastUsed::load_from(&path);

        fs::remove_dir_all(folder).unwrap();

        assert_eq!(kept.when.len(), AT_ONCE as usize);
    }
}

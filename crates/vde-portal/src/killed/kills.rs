use std::{
    collections::HashMap,
    fs,
    mem::MaybeUninit,
    os::fd::OwnedFd,
    path::{Path, PathBuf},
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    fs::inotify::{self, CreateFlags, Reader, WatchFlags},
    io::{Errno, Result},
};

pub struct Kills {
    changes: OwnedFd,
    mounted: PathBuf,
    apps: PathBuf,
    counted: HashMap<PathBuf, u64>,
}

impl Kills {
    pub fn within(mounted: &Path, person: &str) -> Result<Self> {
        let of_the_person = mounted.join(person.trim_start_matches('/'));
        let changes = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;

        inotify::add_watch(
            &changes,
            of_the_person.join("memory.events"),
            WatchFlags::MODIFY,
        )?;

        let apps = of_the_person.join("app.slice");

        Ok(Self {
            changes,
            mounted: mounted.to_owned(),
            counted: counted_below(&apps),
            apps,
        })
    }

    pub fn wait(&mut self) -> Result<Vec<String>> {
        loop {
            match poll(&mut [PollFd::new(&self.changes, PollFlags::IN)], None) {
                Ok(_) | Err(Errno::INTR) => {}
                Err(errno) => return Err(errno),
            }

            self.reads_what_changed()?;

            let killed = self.killed_since();

            if !killed.is_empty() {
                return Ok(killed);
            }
        }
    }

    fn reads_what_changed(&self) -> Result<()> {
        let mut room = [MaybeUninit::uninit(); 1024];

        let mut reader = Reader::new(&self.changes, &mut room);

        loop {
            match reader.next() {
                Ok(_) | Err(Errno::INTR) => {}
                Err(Errno::AGAIN) => return Ok(()),
                Err(errno) => return Err(errno),
            }
        }
    }

    fn killed_since(&mut self) -> Vec<String> {
        let counted = counted_below(&self.apps);

        let killed = counted
            .iter()
            .filter(|(group, count)| **count > self.counted.get(*group).copied().unwrap_or(0))
            .filter_map(|(group, _)| group.strip_prefix(&self.mounted).ok())
            .map(|group| format!("/{}", group.display()))
            .collect();

        self.counted = counted;
        killed
    }
}

fn counted_below(group: &Path) -> HashMap<PathBuf, u64> {
    let mut counted = HashMap::new();
    let mut ahead = vec![group.to_owned()];

    while let Some(group) = ahead.pop() {
        let below = fs::read_dir(&group).into_iter().flatten().flatten();

        ahead.extend(
            below
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .map(|entry| entry.path()),
        );

        let count = fs::read_to_string(group.join("memory.events.local"))
            .ok()
            .and_then(|events| count_in(&events))
            .filter(|count| *count > 0);

        if let Some(count) = count {
            counted.insert(group, count);
        }
    }

    counted
}

fn count_in(events: &str) -> Option<u64> {
    events
        .lines()
        .find_map(|line| line.strip_prefix("oom_kill "))?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::Kills;

    #[test]
    fn an_app_the_kernel_killed_something_of_is_named_once_for_each_time() {
        let mounted = env::temp_dir().join(format!("vde-kills-{}", process::id()));
        let person = mounted.join("me");
        let (first, second) = (
            person.join("app.slice/app-chat.slice/a.scope"),
            person.join("app.slice/b.scope"),
        );

        let counts = |group: &std::path::Path, count: u32| {
            fs::write(
                group.join("memory.events.local"),
                format!("high 9\noom 1\noom_kill {count}\noom_group_kill 0\n"),
            )
            .unwrap();
        };
        let happens = || fs::write(person.join("memory.events"), "high 1\n").unwrap();

        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        happens();
        counts(&first, 2);
        counts(&second, 0);

        let mut kills = Kills::within(&mounted, "/me").unwrap();

        counts(&first, 3);
        happens();

        assert_eq!(
            kills.wait().unwrap(),
            ["/me/app.slice/app-chat.slice/a.scope"]
        );

        counts(&second, 1);
        happens();

        assert_eq!(kills.wait().unwrap(), ["/me/app.slice/b.scope"]);

        fs::remove_dir_all(&mounted).unwrap();
    }
}

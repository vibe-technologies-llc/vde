use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread,
    time::Duration,
};

use vde_toolkit::Desk;

use crate::files::{Files, Message};

pub struct Glances {
    pub every: Duration,
    pub has_the_keys: bool,
    pub is_hidden: bool,
    was_in_front: bool,
    has_been_away: bool,
    of: Vec<(PathBuf, i64)>,
    stops: Option<Sender<()>>,
}

impl Default for Glances {
    fn default() -> Self {
        Self {
            every: Duration::from_secs(10),
            has_the_keys: false,
            is_hidden: false,
            was_in_front: false,
            has_been_away: false,
            of: Vec::new(),
            stops: None,
        }
    }
}

impl Glances {
    fn is_in_front(&self) -> bool {
        self.has_the_keys && !self.is_hidden
    }

    #[cfg(test)]
    pub fn are_cast(&self) -> bool {
        self.stops.is_some()
    }

    fn cast_at(
        &mut self,
        folders: Vec<(PathBuf, i64)>,
        told: impl Fn(PathBuf) -> bool + Send + 'static,
    ) {
        if folders == self.of {
            return;
        }

        self.of.clone_from(&folders);
        self.stops = (!folders.is_empty()).then(|| {
            let (stops, stopped) = channel();
            let every = self.every;

            thread::spawn(move || glance(folders, every, &stopped, told));
            stops
        });
    }
}

impl Files {
    pub fn comes_to_the_front_or_leaves_it(&mut self, desk: &Desk<Message>) {
        let is_in_front = self.glances.is_in_front();
        let was_in_front = std::mem::replace(&mut self.glances.was_in_front, is_in_front);

        if was_in_front && !is_in_front {
            self.glances.has_been_away = true;
        } else if is_in_front && std::mem::take(&mut self.glances.has_been_away) {
            let far: Vec<PathBuf> = self.far_folders_in_view().map(|(path, _)| path).collect();

            for path in far {
                self.read_again(&path, desk);
            }
        }

        self.glance_at_what_lies_far(desk);
    }

    pub fn glance_at_what_lies_far(&mut self, desk: &Desk<Message>) {
        let folders = if self.glances.is_in_front() {
            self.far_folders_in_view().collect()
        } else {
            Vec::new()
        };
        let post = desk.post();

        self.glances
            .cast_at(folders, move |folder| post.send(Message::Changed(folder)));
    }

    fn far_folders_in_view(&self) -> impl Iterator<Item = (PathBuf, i64)> {
        self.sides()
            .into_iter()
            .filter(|_| !self.own.is_in_front())
            .filter_map(|side| self.seen.get(&side))
            .filter(|seen| seen.is_read && seen.search.is_none())
            .map(|seen| &seen.listing.folder)
            .filter(|folder| self.shares.computer_holding(&folder.path).is_some())
            .map(|folder| (folder.path.clone(), folder.changed))
    }
}

fn glance(
    folders: Vec<(PathBuf, i64)>,
    every: Duration,
    stopped: &Receiver<()>,
    told: impl Fn(PathBuf) -> bool,
) {
    let mut known: Vec<(PathBuf, Option<i64>)> = folders
        .into_iter()
        .map(|(folder, changed)| (folder, Some(changed)))
        .collect();

    while stopped.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
        for (folder, changed) in &mut known {
            let now = match fs::metadata(&folder) {
                Ok(about) => Some(about.mtime()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(_) => return,
            };

            if now != *changed {
                *changed = now;

                if !told(folder.clone()) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        fs::File,
        path::{Path, PathBuf},
        process,
        time::{Duration, Instant, SystemTime},
    };

    use vde_shares::{Computer, Joined};
    use vde_toolkit::{App, Desk};
    use vde_work::Orders;

    use crate::files::{Files, Message};

    const PATIENCE: Duration = Duration::from_secs(10);

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-glancing-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("here"), "here").unwrap();
            set_back(&folder);
            Self(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn set_back(folder: &Path) {
        let an_hour_ago = SystemTime::now() - Duration::from_secs(3600);

        File::open(folder)
            .unwrap()
            .set_modified(an_hour_ago)
            .unwrap();
    }

    fn hears_until(files: &mut Files, desk: &mut Desk<Message>, is_done: impl Fn(&Files) -> bool) {
        let until = Instant::now() + PATIENCE;

        while !is_done(files) {
            assert!(Instant::now() < until, "it never came");

            if let Some(message) = desk.next_posted(Duration::from_millis(5)) {
                files.update(message, desk);
            }
        }
    }

    fn lists(files: &Files, name: &str) -> bool {
        files
            .shown()
            .listing
            .folder
            .entries
            .iter()
            .any(|entry| entry.shown == name)
    }

    fn at_another_computer(scratch: &Scratch) -> (Files, Desk<Message>) {
        let mut files = Files::new(scratch.0.clone());
        let mut desk = Desk::default();

        files.glances.every = Duration::from_millis(20);
        files.shares.joined = vec![Joined::Computer {
            computer: Computer::read("sftp://box").unwrap(),
            at: scratch.0.clone(),
        }];
        files.update(Message::Begun(Orders::default()), &mut desk);
        hears_until(&mut files, &mut desk, |files| lists(files, "here"));
        (files, desk)
    }

    #[test]
    fn what_changes_on_another_computer_appears_while_the_window_is_in_front() {
        let scratch = Scratch::new("appears");
        let (mut files, mut desk) = at_another_computer(&scratch);

        assert!(!files.glances.are_cast());

        files.keys_came(&mut desk);

        assert!(files.glances.are_cast());

        files.shown_mut().choose(&["here".into()]);
        fs::write(scratch.0.join("there"), "there").unwrap();
        hears_until(&mut files, &mut desk, |files| lists(files, "there"));

        assert_eq!(
            files.shown().listing.chosen_paths(),
            [scratch.0.join("here")]
        );
    }

    #[test]
    fn nothing_is_asked_behind_and_the_folder_is_read_once_the_window_comes_back() {
        let scratch = Scratch::new("behind");
        let (mut files, mut desk) = at_another_computer(&scratch);

        files.keys_came(&mut desk);
        files.keys_left(&mut desk);

        assert!(!files.glances.are_cast());

        fs::write(scratch.0.join("there"), "there").unwrap();

        let until = Instant::now() + Duration::from_millis(100);

        while Instant::now() < until {
            let message = desk.next_posted(Duration::from_millis(5));

            assert!(!matches!(message, Some(Message::Changed(_))));
        }

        files.keys_came(&mut desk);
        hears_until(&mut files, &mut desk, |files| lists(files, "there"));
    }

    #[test]
    fn a_folder_that_is_gone_from_the_other_computer_is_told_of_once() {
        let scratch = Scratch::new("gone");
        let (mut files, mut desk) = at_another_computer(&scratch);

        files.keys_came(&mut desk);
        fs::remove_dir_all(&scratch.0).unwrap();

        let until = Instant::now() + Duration::from_millis(300);
        let mut told = 0;

        while Instant::now() < until {
            if let Some(message) = desk.next_posted(Duration::from_millis(5)) {
                told += usize::from(matches!(message, Message::Changed(_)));
                files.update(message, &mut desk);
            }
        }

        assert_eq!(told, 1);
    }

    #[test]
    fn a_window_that_is_hidden_asks_nothing_though_it_has_the_keys() {
        let scratch = Scratch::new("hidden");
        let (mut files, mut desk) = at_another_computer(&scratch);

        files.keys_came(&mut desk);
        files.comes_into_sight(false, &mut desk);

        assert!(!files.glances.are_cast());

        files.comes_into_sight(true, &mut desk);

        assert!(files.glances.are_cast());
    }

    #[test]
    fn a_folder_of_this_computer_is_never_glanced_at() {
        let scratch = Scratch::new("near");
        let (mut files, mut desk) = at_another_computer(&scratch);

        files.shares.joined.clear();
        files.keys_came(&mut desk);

        assert!(!files.glances.are_cast());
    }
}

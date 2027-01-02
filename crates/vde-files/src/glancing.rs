use std::{fs, io, os::unix::fs::MetadataExt, path::PathBuf, thread, time::Duration};

use vde_shares::{Heard, KeyringLine, Notice, Notices, Stopped, Stops, stoppable};
use vde_toolkit::Desk;

use crate::files::{Files, Message};

pub struct Glances {
    pub every: Duration,
    pub has_the_keys: bool,
    pub is_hidden: bool,
    was_in_front: bool,
    has_been_away: bool,
    of: Vec<(PathBuf, i64)>,
    stops: Option<Stops>,
    notices: Notices,
    heard: Vec<(PathBuf, Stops)>,
}

struct Glanced {
    folder: PathBuf,
    changed: Option<Changed>,
}

#[derive(Clone, Copy)]
struct Changed {
    seconds: i64,
    within_the_second: Option<i64>,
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
            notices: Notices::default(),
            heard: Vec::new(),
        }
    }
}

impl Glances {
    fn is_in_front(&self) -> bool {
        self.has_the_keys && !self.is_hidden
    }

    #[cfg(test)]
    pub fn are_cast(&self) -> bool {
        self.stops.is_some() || !self.heard.is_empty()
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
            let (stops, stopped) = stoppable();
            let every = self.every;
            let glanced = folders.into_iter().map(Glanced::from).collect();

            thread::spawn(move || glance(glanced, every, &stopped, &told));
            stops
        });
    }

    fn listen_at(
        &mut self,
        folders: Vec<(PathBuf, i64)>,
        keyring: &KeyringLine,
        told: impl Fn(PathBuf) -> bool + Clone + Send + 'static,
    ) {
        self.heard
            .retain(|(heard, _)| folders.iter().any(|(folder, _)| folder == heard));

        for folder in folders {
            if self.heard.iter().any(|(heard, _)| *heard == folder.0) {
                continue;
            }

            let (stops, stopped) = stoppable();
            let (notices, keyring, told) = (self.notices.clone(), keyring.clone(), told.clone());
            let every = self.every;

            self.heard.push((folder.0.clone(), stops));
            thread::spawn(move || {
                let mut glanced = Glanced::from(folder);

                let folder = glanced.folder.clone();

                let heard = notices.listens(&folder, &keyring, &stopped, |notice| match notice {
                    Notice::Silent => glanced.looks(&told),

                    Notice::Changed => {
                        glanced.catches_up();
                        told(folder.clone())
                    }
                });

                if heard == Heard::NoMore {
                    glance(vec![glanced], every, &stopped, &told);
                }
            });
        }
    }
}

impl From<(PathBuf, i64)> for Glanced {
    fn from((folder, changed): (PathBuf, i64)) -> Self {
        Self {
            folder,
            changed: Some(Changed {
                seconds: changed,
                within_the_second: None,
            }),
        }
    }
}

impl Changed {
    fn is_the_same_as(self, now: Self) -> bool {
        self.seconds == now.seconds
            && (self.within_the_second.is_none() || self.within_the_second == now.within_the_second)
    }
}

impl Glanced {
    fn now(&self) -> io::Result<Option<Changed>> {
        match fs::metadata(&self.folder) {
            Ok(about) => Ok(Some(Changed {
                seconds: about.mtime(),
                within_the_second: Some(about.mtime_nsec()),
            })),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn catches_up(&mut self) {
        if let Ok(now) = self.now() {
            self.changed = now;
        }
    }

    fn looks(&mut self, told: &impl Fn(PathBuf) -> bool) -> bool {
        let Ok(now) = self.now() else {
            return false;
        };

        let is_the_same = match (std::mem::replace(&mut self.changed, now), now) {
            (Some(before), Some(now)) => before.is_the_same_as(now),
            (before, now) => before.is_none() && now.is_none(),
        };

        is_the_same || told(self.folder.clone())
    }
}

impl Files {
    pub fn comes_to_the_front_or_leaves_it(&mut self, desk: &Desk<Message>) {
        let is_in_front = self.glances.is_in_front();
        let was_in_front = std::mem::replace(&mut self.glances.was_in_front, is_in_front);

        if was_in_front && !is_in_front {
            self.glances.has_been_away = true;
        } else if is_in_front && std::mem::take(&mut self.glances.has_been_away) {
            let far: Vec<PathBuf> = self
                .far_folders_in_view()
                .into_iter()
                .map(|(path, _)| path)
                .collect();

            for path in far {
                self.read_again(&path, desk);
            }
        }

        self.glance_at_what_lies_far(desk);
    }

    pub fn glance_at_what_lies_far(&mut self, desk: &Desk<Message>) {
        let folders = if self.glances.is_in_front() {
            self.far_folders_in_view()
        } else {
            Vec::new()
        };
        let (of_smb, polled): (Vec<_>, Vec<_>) = folders
            .into_iter()
            .partition(|(folder, _)| self.shares.is_smb(folder));
        let post = desk.post();
        let told = move |folder| post.send(Message::Changed(folder));

        self.glances
            .listen_at(of_smb, &self.shares.keyring, told.clone());
        self.glances.cast_at(polled, told);
    }

    fn far_folders_in_view(&self) -> Vec<(PathBuf, i64)> {
        self.sides()
            .into_iter()
            .filter(|_| !self.own.is_in_front())
            .filter_map(|side| self.seen.get(&side))
            .filter(|seen| seen.is_read && seen.search.is_none())
            .map(|seen| &seen.listing.folder)
            .filter(|folder| self.shares.hold(&folder.path))
            .map(|folder| (folder.path.clone(), folder.changed))
            .collect()
    }
}

fn glance(
    mut folders: Vec<Glanced>,
    every: Duration,
    stopped: &Stopped,
    told: &impl Fn(PathBuf) -> bool,
) {
    while !stopped.is_within(every) {
        if !folders.iter_mut().all(|folder| folder.looks(told)) {
            return;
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

    use vde_shares::{Computer, Joined, ShareKind};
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
        at_what_is_joined(
            scratch,
            Joined::Computer {
                computer: Computer::read("sftp://box").unwrap(),
                at: scratch.0.clone(),
            },
        )
    }

    fn at_a_share(scratch: &Scratch) -> (Files, Desk<Message>) {
        at_what_is_joined(
            scratch,
            Joined::Share {
                kind: ShareKind::Smb,
                host: "box".to_owned(),
                share: "photos".to_owned(),
                at: scratch.0.clone(),
            },
        )
    }

    fn at_an_nfs_share(scratch: &Scratch) -> (Files, Desk<Message>) {
        at_what_is_joined(
            scratch,
            Joined::Share {
                kind: ShareKind::Nfs,
                host: "nas".to_owned(),
                share: "/srv/photos".to_owned(),
                at: scratch.0.clone(),
            },
        )
    }

    fn at_what_is_joined(scratch: &Scratch, joined: Joined) -> (Files, Desk<Message>) {
        let mut files = Files::new(scratch.0.clone());
        let mut desk = Desk::default();

        files.glances.every = Duration::from_millis(20);
        files.shares.joined = vec![joined];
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
    fn what_somebody_else_changes_on_a_share_without_notices_appears_while_it_is_seen() {
        let scratch = Scratch::new("share");
        let (mut files, mut desk) = at_a_share(&scratch);

        assert!(!files.glances.are_cast());

        files.keys_came(&mut desk);

        assert!(files.glances.are_cast());

        for name in ["one", "two"] {
            fs::write(scratch.0.join(name), name).unwrap();
            hears_until(&mut files, &mut desk, |files| lists(files, name));
        }

        files.keys_left(&mut desk);

        assert!(!files.glances.are_cast());
    }

    #[test]
    fn what_somebody_else_changes_on_an_nfs_share_appears_while_it_is_seen() {
        let scratch = Scratch::new("nfs");
        let (mut files, mut desk) = at_an_nfs_share(&scratch);

        assert!(!files.glances.are_cast());

        files.keys_came(&mut desk);

        assert!(files.glances.are_cast());

        fs::write(scratch.0.join("fresh"), "fresh").unwrap();
        hears_until(&mut files, &mut desk, |files| lists(files, "fresh"));

        files.keys_left(&mut desk);

        assert!(!files.glances.are_cast());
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

        let mut until = Instant::now() + Duration::from_secs(10);
        let mut told = 0;

        while Instant::now() < until {
            if let Some(message) = desk.next_posted(Duration::from_millis(5)) {
                if matches!(message, Message::Changed(_)) {
                    told += 1;
                    until = Instant::now() + Duration::from_millis(300);
                }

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

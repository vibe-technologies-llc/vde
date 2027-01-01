use std::{
    collections::{HashMap, HashSet},
    mem::MaybeUninit,
    os::fd::{AsFd, OwnedFd},
    path::PathBuf,
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll},
    fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags},
    io::Errno,
};

#[derive(Clone, Debug)]
pub struct Watch {
    eyes: Eyes,
    _lasts: Arc<Lasts>,
}

#[derive(Clone, Debug)]
struct Eyes {
    changes: Arc<OwnedFd>,
    folders: Arc<Mutex<HashMap<i32, PathBuf>>>,
    wanted: Arc<Mutex<HashSet<PathBuf>>>,
    gone: Arc<Mutex<HashSet<PathBuf>>>,
}

#[derive(Debug)]
struct Lasts(OwnedFd);

impl Drop for Lasts {
    fn drop(&mut self) {
        let _ = rustix::io::write(&self.0, &1_u64.to_ne_bytes());
    }
}

impl Watch {
    pub fn new(told: impl Fn(PathBuf) -> bool + Send + 'static) -> Option<Self> {
        let changes = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).ok()?;
        let over = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK).ok()?;
        let ends = over.try_clone().ok()?;
        let eyes = Eyes {
            changes: Arc::new(changes),
            folders: Arc::default(),
            wanted: Arc::default(),
            gone: Arc::default(),
        };
        let watched = eyes.clone();

        thread::spawn(move || watched.follow(&over, told));
        Some(Self {
            eyes,
            _lasts: Arc::new(Lasts(ends)),
        })
    }

    pub fn look_at(&self, folders: &[PathBuf]) {
        self.eyes.want(folders);
        self.eyes.catch_up();
    }

    pub fn look_at_soon(&self, folders: &[PathBuf]) {
        let eyes = self.eyes.clone();

        self.eyes.want(folders);
        thread::spawn(move || eyes.catch_up());
    }
}

impl Eyes {
    fn want(&self, folders: &[PathBuf]) {
        *self.wanted.lock() = folders.iter().cloned().collect();
        self.gone.lock().clear();
    }

    fn catch_up(&self) -> Vec<PathBuf> {
        let unknown: Vec<PathBuf> = {
            let mut known = self.folders.lock();
            let wanted = self.wanted.lock().clone();

            known.retain(|number, folder| {
                let stays = wanted.contains(folder);

                if !stays {
                    let _ = inotify::remove_watch(&*self.changes, *number);
                }

                stays
            });
            wanted
                .into_iter()
                .filter(|folder| !known.values().any(|known| known == folder))
                .collect()
        };

        let mut found = Vec::new();

        for folder in unknown {
            let watched = inotify::add_watch(
                &*self.changes,
                &folder,
                WatchFlags::CREATE
                    | WatchFlags::DELETE
                    | WatchFlags::MOVED_FROM
                    | WatchFlags::MOVED_TO
                    | WatchFlags::CLOSE_WRITE
                    | WatchFlags::ATTRIB
                    | WatchFlags::DELETE_SELF
                    | WatchFlags::MOVE_SELF,
            );
            let Ok(number) = watched else {
                continue;
            };
            let mut known = self.folders.lock();

            if self.wanted.lock().contains(&folder) {
                found.push(folder.clone());
                known.insert(number, folder);
            } else {
                let _ = inotify::remove_watch(&*self.changes, number);
            }
        }

        found
    }

    fn come_back(&self) -> Vec<PathBuf> {
        let mut gone = self.gone.lock();

        if gone.is_empty() {
            return Vec::new();
        }

        let mut back = self.catch_up();

        back.retain(|folder| gone.remove(folder));
        back
    }

    fn follow(&self, over: &OwnedFd, told: impl Fn(PathBuf) -> bool) {
        const AT_REST: Duration = Duration::from_millis(120);
        const UNTIL_IT_IS_BACK: Timespec = Timespec {
            tv_sec: 1,
            tv_nsec: 0,
        };

        loop {
            let mut polled = [self.changes.as_fd(), over.as_fd()]
                .map(|waited| PollFd::from_borrowed_fd(waited, PollFlags::IN));
            let is_one_gone = !self.gone.lock().is_empty();

            match poll(&mut polled, is_one_gone.then_some(&UNTIL_IT_IS_BACK)) {
                Ok(_) if !polled[1].revents().is_empty() => return,
                Ok(0) => {}
                Ok(_) => thread::sleep(AT_REST),
                Err(Errno::INTR) => continue,
                Err(_) => return,
            }

            for folder in self.changed().into_iter().chain(self.come_back()) {
                if !told(folder) {
                    return;
                }
            }
        }
    }

    fn changed(&self) -> HashSet<PathBuf> {
        let mut room = [MaybeUninit::uninit(); 8192];

        let mut reader = inotify::Reader::new(&*self.changes, &mut room);
        let mut folders = self.folders.lock();
        let mut changed = HashSet::new();

        loop {
            match reader.next() {
                Ok(event) if event.events().contains(ReadFlags::IGNORED) => {
                    if let Some(gone) = folders.remove(&event.wd()) {
                        self.gone.lock().insert(gone.clone());
                        changed.insert(gone);
                    }
                }

                Ok(event) => changed.extend(folders.get(&event.wd()).cloned()),
                Err(Errno::INTR) => {}
                Err(_) => return changed,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process, sync::mpsc::channel, time::Duration};

    use super::Watch;

    #[test]
    fn a_folder_that_changes_is_told_of_until_it_is_looked_at_no_more() {
        const LONG: Duration = Duration::from_secs(5);
        const A_WHILE: Duration = Duration::from_millis(400);

        let folder = env::temp_dir().join(format!("vde-watch-{}", process::id()));
        let (says, told) = channel();

        fs::create_dir_all(&folder).unwrap();

        let watch = Watch::new(move |folder| says.send(folder).is_ok()).unwrap();

        watch.look_at(std::slice::from_ref(&folder));
        fs::write(folder.join("a"), "a").unwrap();

        assert_eq!(told.recv_timeout(LONG), Ok(folder.clone()));

        watch.look_at(&[]);
        fs::write(folder.join("b"), "b").unwrap();

        assert!(told.recv_timeout(A_WHILE).is_err());

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_folder_that_is_made_again_is_watched_again_and_nobody_waits_once_the_watch_is_gone() {
        const LONG: Duration = Duration::from_secs(5);

        let folder = env::temp_dir().join(format!("vde-watch-again-{}", process::id()));
        let (says, told) = channel();

        fs::create_dir_all(&folder).unwrap();

        let watch = Watch::new(move |folder| says.send(folder).is_ok()).unwrap();

        watch.look_at(std::slice::from_ref(&folder));
        fs::remove_dir(&folder).unwrap();

        assert_eq!(told.recv_timeout(LONG), Ok(folder.clone()));

        fs::create_dir(&folder).unwrap();

        assert_eq!(told.recv_timeout(LONG), Ok(folder.clone()));

        while told.recv_timeout(Duration::from_millis(400)).is_ok() {}

        fs::write(folder.join("a"), "a").unwrap();

        assert_eq!(told.recv_timeout(LONG), Ok(folder.clone()));

        drop(watch);

        while told.recv_timeout(LONG).is_ok() {}

        assert_eq!(
            told.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        );

        fs::remove_dir_all(&folder).unwrap();
    }
}

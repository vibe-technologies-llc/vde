use std::{
    collections::{HashMap, VecDeque},
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use parking_lot::{Condvar, Mutex};
use vde_work::Filesystem;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Newest,
    Oldest,
}

#[derive(Debug)]
struct Job<T> {
    number: u64,
    path: PathBuf,
    work: T,
}

#[derive(Debug)]
struct Lane<T> {
    waiting: VecDeque<Job<T>>,
    hands: usize,
}

#[derive(Debug)]
struct State<T> {
    unsorted: VecDeque<Job<T>>,
    lanes: HashMap<Filesystem, Lane<T>>,
    asked: u64,
    is_over: bool,
}

struct Held<T> {
    state: Mutex<State<T>>,
    is_asked: Condvar,
}

pub struct Apart<T> {
    held: Arc<Held<T>>,
}

impl<T> Default for Lane<T> {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            hands: 0,
        }
    }
}

impl<T> State<T> {
    fn how_many_wait(&self) -> usize {
        self.unsorted.len()
            + self
                .lanes
                .values()
                .map(|lane| lane.waiting.len())
                .sum::<usize>()
    }

    fn pass_over_the_oldest(&mut self) -> Option<T> {
        let oldest = std::iter::once(&mut self.unsorted)
            .chain(self.lanes.values_mut().map(|lane| &mut lane.waiting))
            .filter(|waiting| !waiting.is_empty())
            .min_by_key(|waiting| waiting.front().map(|job| job.number))?;

        oldest.pop_front().map(|job| job.work)
    }
}

impl<T> Default for Apart<T> {
    fn default() -> Self {
        Self {
            held: Arc::new(Held {
                state: Mutex::new(State {
                    unsorted: VecDeque::new(),
                    lanes: HashMap::new(),
                    asked: 0,
                    is_over: false,
                }),
                is_asked: Condvar::new(),
            }),
        }
    }
}

impl<T> Drop for Apart<T> {
    fn drop(&mut self) {
        let mut state = self.held.state.lock();

        state.is_over = true;
        state.unsorted.clear();

        for lane in state.lanes.values_mut() {
            lane.waiting.clear();
        }

        self.held.is_asked.notify_all();
    }
}

impl<T> fmt::Debug for Apart<T> {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.debug_struct("Apart")
            .field("waiting", &self.held.state.lock().how_many_wait())
            .finish()
    }
}

impl<T: Send + 'static> Apart<T> {
    pub fn worked<S: Fn(&Path) -> Filesystem>(
        most_hands: usize,
        next: Next,
        look: impl Fn() -> S + Send + 'static,
        does: impl Fn(&Path, T) -> bool + Clone + Send + 'static,
    ) -> Self {
        let apart = Self::default();
        let held = Arc::clone(&apart.held);

        thread::spawn(move || sort(&held, most_hands, next, &look, &does));
        apart
    }

    pub fn ask(&self, path: PathBuf, work: T) -> Option<T> {
        const MOST_WAITING: usize = 300;

        let mut state = self.held.state.lock();

        state.asked += 1;

        let number = state.asked;

        state.unsorted.push_back(Job { number, path, work });

        let passed = (state.how_many_wait() > MOST_WAITING)
            .then(|| state.pass_over_the_oldest())
            .flatten();

        self.held.is_asked.notify_one();
        passed
    }

    pub fn forget(&self) -> Vec<T> {
        let mut state = self.held.state.lock();

        let State {
            unsorted, lanes, ..
        } = &mut *state;

        unsorted
            .drain(..)
            .chain(lanes.values_mut().flat_map(|lane| lane.waiting.drain(..)))
            .map(|job| job.work)
            .collect()
    }
}

fn sort<T: Send + 'static, S: Fn(&Path) -> Filesystem>(
    held: &Arc<Held<T>>,
    most_hands: usize,
    next: Next,
    look: &impl Fn() -> S,
    does: &(impl Fn(&Path, T) -> bool + Clone + Send + 'static),
) {
    loop {
        let unsorted: Vec<(u64, PathBuf)> = {
            let mut state = held.state.lock();

            while state.unsorted.is_empty() && !state.is_over {
                held.is_asked.wait(&mut state);
            }

            if state.is_over {
                return;
            }

            state
                .unsorted
                .iter()
                .map(|job| (job.number, job.path.clone()))
                .collect()
        };

        let filesystem_of = look();
        let sorted: Vec<(u64, Filesystem)> = unsorted
            .into_iter()
            .map(|(number, path)| (number, filesystem_of(&path)))
            .collect();

        let mut wanted = Vec::new();

        {
            let mut state = held.state.lock();

            for (number, filesystem) in sorted {
                if state.unsorted.front().map(|job| job.number) != Some(number) {
                    continue;
                }

                let Some(job) = state.unsorted.pop_front() else {
                    continue;
                };
                let lane = state.lanes.entry(filesystem.clone()).or_default();

                lane.waiting.push_back(job);

                if lane.hands < most_hands {
                    lane.hands += 1;
                    wanted.push(filesystem);
                }
            }
        }

        for filesystem in wanted {
            let (held, does) = (Arc::clone(held), does.clone());

            thread::spawn(move || work_through(&held, &filesystem, next, &does));
        }
    }
}

fn work_through<T>(
    held: &Held<T>,
    filesystem: &Filesystem,
    next: Next,
    does: &impl Fn(&Path, T) -> bool,
) {
    loop {
        let job = {
            let mut state = held.state.lock();

            let Some(lane) = state.lanes.get_mut(filesystem) else {
                return;
            };
            let job = match next {
                Next::Newest => lane.waiting.pop_back(),
                Next::Oldest => lane.waiting.pop_front(),
            };
            let Some(job) = job else {
                lane.hands -= 1;

                if lane.hands == 0 {
                    state.lanes.remove(filesystem);
                }

                return;
            };

            job
        };

        if !does(&job.path, job.work) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::{Path, PathBuf},
        sync::{
            Arc,
            mpsc::{Receiver, channel},
        },
        time::Duration,
    };

    use parking_lot::{Condvar, Mutex};
    use vde_work::Filesystem;

    use super::{Apart, Next};

    const PATIENCE: Duration = Duration::from_secs(10);

    #[derive(Clone, Default)]
    struct Gate(Arc<(Mutex<bool>, Condvar)>);

    impl Gate {
        fn wait(&self) {
            let mut is_open = self.0.0.lock();

            while !*is_open {
                self.0.1.wait(&mut is_open);
            }
        }

        fn open(&self) {
            *self.0.0.lock() = true;
            self.0.1.notify_all();
        }
    }

    struct Tried {
        apart: Apart<String>,
        gate: Gate,
        begun: Receiver<String>,
        done: Receiver<String>,
    }

    impl Tried {
        fn with(most_hands: usize, next: Next) -> Self {
            let (begins, begun) = channel();
            let (ends, done) = channel();
            let gate = Gate::default();
            let shut = gate.clone();

            let apart = Apart::worked(
                most_hands,
                next,
                by_the_first_folder,
                move |path: &Path, name: String| {
                    let _ = begins.send(name.clone());

                    if path.starts_with("/stuck") {
                        shut.wait();
                    }

                    ends.send(name).is_ok()
                },
            );

            Self {
                apart,
                gate,
                begun,
                done,
            }
        }

        fn ask(&self, path: &str) -> Option<String> {
            self.apart.ask(PathBuf::from(path), path.to_owned())
        }

        fn next_done(&self) -> String {
            self.done.recv_timeout(PATIENCE).unwrap()
        }

        fn hands_and_waiting(&self, filesystem: &str) -> (usize, usize) {
            let state = self.apart.held.state.lock();

            state
                .lanes
                .get(&Filesystem::called(filesystem))
                .map_or((0, 0), |lane| (lane.hands, lane.waiting.len()))
        }
    }

    fn by_the_first_folder() -> impl Fn(&Path) -> Filesystem {
        |path| {
            let first = path.iter().nth(1).unwrap().to_str().unwrap();

            Filesystem::called(first)
        }
    }

    #[test]
    fn what_hangs_takes_no_more_than_its_own_hands_and_holds_up_nothing_else() {
        let tried = Tried::with(2, Next::Oldest);

        for place in 0..5 {
            tried.ask(&format!("/stuck/{place}"));
        }

        tried.ask("/near/a");
        tried.ask("/other/b");

        let mut begun: Vec<String> = (0..4)
            .map(|_| tried.begun.recv_timeout(PATIENCE).unwrap())
            .collect();
        let mut done = [tried.next_done(), tried.next_done()];

        begun.sort();
        done.sort();

        assert_eq!(begun, ["/near/a", "/other/b", "/stuck/0", "/stuck/1"]);
        assert_eq!(done, ["/near/a", "/other/b"]);
        assert_eq!(tried.hands_and_waiting("stuck"), (2, 3));

        tried.ask("/near/c");

        assert_eq!(tried.next_done(), "/near/c");

        tried.gate.open();

        let mut done: Vec<String> = (0..5).map(|_| tried.next_done()).collect();

        done.sort();

        assert_eq!(
            done,
            ["/stuck/0", "/stuck/1", "/stuck/2", "/stuck/3", "/stuck/4"]
        );
    }

    #[test]
    fn what_is_no_longer_wanted_of_what_hangs_is_dropped_and_what_is_asked_next_is_done() {
        let tried = Tried::with(1, Next::Newest);

        tried.ask("/stuck/0");

        assert_eq!(tried.begun.recv_timeout(PATIENCE).unwrap(), "/stuck/0");

        tried.ask("/stuck/1");
        tried.ask("/stuck/2");

        let mut forgotten = tried.apart.forget();

        forgotten.sort();

        assert_eq!(forgotten, ["/stuck/1", "/stuck/2"]);

        tried.ask("/stuck/3");
        tried.gate.open();

        assert_eq!(tried.next_done(), "/stuck/0");
        assert_eq!(tried.next_done(), "/stuck/3");
    }

    #[test]
    fn the_oldest_is_passed_over_once_too_much_waits() {
        let apart = Apart::<usize>::default();
        let ask = |place: usize| apart.ask(PathBuf::from("/a"), place);

        for place in 0..300 {
            assert_eq!(ask(place), None);
        }

        assert_eq!(ask(300), Some(0));
        assert_eq!(ask(301), Some(1));
        assert_eq!(apart.forget().len(), 300);
    }
}

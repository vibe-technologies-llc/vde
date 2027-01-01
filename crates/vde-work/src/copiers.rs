use std::{collections::VecDeque, path::PathBuf, sync::Arc, thread::Scope};

use parking_lot::{Condvar, Mutex};

use crate::{
    copying::{self, Going, Keeps},
    error::{Error, Result},
    held::Spot,
};

pub(crate) enum Job {
    Within {
        from: Spot,
        to: Spot,
        keeps: Keeps,
    },
    Whole {
        from: PathBuf,
        to: PathBuf,
        overwrites: bool,
        keeps: Keeps,
    },
}

#[derive(Debug)]
pub(crate) struct Ended {
    pub to: PathBuf,
    pub done: Result<()>,
    pub failed: Vec<Error>,
}

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<(usize, Job)>,
    ended: Vec<(usize, Ended)>,
    given: usize,
    at_work: usize,
    is_given_up: bool,
    is_closed: bool,
}

#[derive(Default)]
struct Queue {
    waiting: Mutex<Waiting>,
    has_jobs: Condvar,
    has_ended: Condvar,
}

pub(crate) struct Copiers(Arc<Queue>);

impl Job {
    fn done_by(self, going: &Going) -> Ended {
        let mut failed = Vec::new();

        let (done, to) = match self {
            Self::Within { from, to, keeps } => (
                copying::copied_alone(&from, &to, keeps, going, &mut failed),
                to.path().to_path_buf(),
            ),

            Self::Whole {
                from,
                to,
                overwrites,
                keeps,
            } => (
                copying::brought(&from, &to, (overwrites, keeps), (going, None), &mut failed),
                to,
            ),
        };

        Ended { to, done, failed }
    }
}

impl Queue {
    fn serves(&self, going: &Going) {
        while let Some((number, job)) = self.next() {
            let is_of_a_folder = matches!(job, Job::Within { .. });

            self.ends(number, is_of_a_folder, job.done_by(going));
        }
    }

    fn next(&self) -> Option<(usize, Job)> {
        let mut waiting = self.waiting.lock();

        self.has_jobs.wait_while(&mut waiting, |waiting| {
            waiting.jobs.is_empty() && !waiting.is_closed
        });

        let next = waiting.jobs.pop_front()?;

        waiting.at_work += 1;
        Some(next)
    }

    fn ends(&self, number: usize, is_of_a_folder: bool, ended: Ended) {
        let mut waiting = self.waiting.lock();

        if is_of_a_folder && ended.done.as_ref().is_err_and(Error::ends_it_all) {
            waiting.is_given_up = true;
            waiting.jobs.clear();
        }

        waiting.at_work -= 1;
        waiting.ended.push((number, ended));
        self.has_ended.notify_one();
    }
}

impl Copiers {
    pub fn begin<'scope>(
        scope: &'scope Scope<'scope, '_>,
        hands: usize,
        going: &'scope Going,
    ) -> Self {
        let queue = Arc::new(Queue::default());

        for _ in 0..hands {
            let queue = Arc::clone(&queue);

            scope.spawn(move || queue.serves(going));
        }

        Self(queue)
    }

    pub fn takes(&self, job: Job) -> Result<()> {
        const MOST_WAITING: usize = 64;

        let mut waiting = self.0.waiting.lock();

        self.0
            .has_ended
            .wait_while(&mut waiting, |waiting| waiting.jobs.len() >= MOST_WAITING);

        if waiting.is_given_up {
            return Err(Error::Stopped);
        }

        let number = waiting.given;

        waiting.given += 1;
        waiting.jobs.push_back((number, job));
        self.0.has_jobs.notify_one();
        Ok(())
    }

    pub fn settled(&self) -> Vec<Ended> {
        let mut waiting = self.0.waiting.lock();

        self.0.has_ended.wait_while(&mut waiting, |waiting| {
            !waiting.jobs.is_empty() || waiting.at_work > 0
        });
        waiting.is_given_up = false;

        let mut ended = std::mem::take(&mut waiting.ended);

        ended.sort_by_key(|(number, _)| *number);
        ended.into_iter().map(|(_, ended)| ended).collect()
    }
}

impl Drop for Copiers {
    fn drop(&mut self) {
        self.0.waiting.lock().is_closed = true;
        self.0.has_jobs.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io,
        path::{Path, PathBuf},
        thread,
    };

    use super::{Copiers, Ended, Job};
    use crate::{
        copying::{Going, Keeps},
        error::Error,
        held::{Owner, Spot},
    };

    fn of_a_folder(name: &str) -> Job {
        let spot = Spot::at(&Path::new("/").join(name)).unwrap();

        Job::Within {
            from: spot.clone(),
            to: spot,
            keeps: Keeps {
                owner: Owner::WhoeverCopies,
                everything: false,
            },
        }
    }

    fn ended(to: &str, done: Result<(), Error>) -> Ended {
        Ended {
            to: PathBuf::from(to),
            done,
            failed: Vec::new(),
        }
    }

    #[test]
    fn once_the_drive_is_full_nothing_more_of_the_folder_is_begun() {
        let going = Going::new(|_| {});

        thread::scope(|scope| {
            let copiers = Copiers::begin(scope, 0, &going);

            copiers.takes(of_a_folder("a")).unwrap();
            copiers.takes(of_a_folder("b")).unwrap();

            let (number, _) = copiers.0.next().unwrap();
            let full = Error::written(
                &PathBuf::from("a"),
                io::Error::from(io::ErrorKind::StorageFull),
            );

            copiers.0.ends(number, true, ended("a", Err(full)));

            assert!(matches!(
                copiers.takes(of_a_folder("c")),
                Err(Error::Stopped)
            ));

            let settled = copiers.settled();

            assert_eq!(settled.len(), 1);
            assert!(
                settled[0]
                    .done
                    .as_ref()
                    .is_err_and(|error| error.ends_it_all())
            );

            copiers.takes(of_a_folder("d")).unwrap();

            assert!(copiers.0.next().is_some());
        });
    }

    #[test]
    fn what_ended_is_told_in_the_order_it_was_given() {
        let going = Going::new(|_| {});

        thread::scope(|scope| {
            let copiers = Copiers::begin(scope, 0, &going);

            for name in ["a", "b", "c"] {
                copiers.takes(of_a_folder(name)).unwrap();
            }

            let taken: Vec<_> = (0..3).map(|_| copiers.0.next().unwrap()).collect();

            for (number, job) in taken.into_iter().rev() {
                let Job::Within { to, .. } = job else {
                    panic!("of a folder");
                };

                copiers
                    .0
                    .ends(number, true, ended(to.path().to_str().unwrap(), Ok(())));
            }

            let order: Vec<PathBuf> = copiers.settled().into_iter().map(|one| one.to).collect();

            assert_eq!(order, ["/a", "/b", "/c"].map(PathBuf::from));
        });
    }
}

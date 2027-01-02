use std::{
    future::poll_fn,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Waker},
    thread,
    time::Duration,
};

use parking_lot::{Condvar, Mutex};

use crate::error::Error;

#[derive(Debug)]
pub enum Told<T> {
    Now(T),
    Ended(Result<(), Error>),
}

#[derive(Debug, Default)]
pub(crate) struct Ear {
    stopped: AtomicBool,
    waiting: Mutex<Option<Waker>>,
    woken: Condvar,
}

#[derive(Debug)]
#[must_use = "what is heard ends when this is dropped"]
pub struct Listening {
    ear: Arc<Ear>,
}

impl Ear {
    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn stop(&self) {
        let waiting = {
            let mut held = self.waiting.lock();

            self.stopped.store(true, Ordering::Release);
            held.take()
        };

        self.woken.notify_all();

        if let Some(waker) = waiting {
            waker.wake();
        }
    }

    pub(crate) fn pause(&self, time: Duration) {
        let mut held = self.waiting.lock();

        if !self.is_stopped() {
            self.woken.wait_for(&mut held, time);
        }
    }

    pub(crate) async fn until_stopped<T>(
        &self,
        mut next: impl FnMut(&mut Context<'_>) -> Poll<T>,
    ) -> Option<T> {
        poll_fn(|context| {
            {
                let mut held = self.waiting.lock();

                if self.is_stopped() {
                    return Poll::Ready(None);
                }

                *held = Some(context.waker().clone());
            }

            next(context).map(Some)
        })
        .await
    }
}

impl Listening {
    pub(crate) fn telling<T: 'static>(
        mut told: impl FnMut(Told<T>) -> bool + Send + 'static,
        work: impl FnOnce(&Ear, &mut dyn FnMut(T) -> bool) -> Result<(), Error> + Send + 'static,
    ) -> Self {
        let ear = Arc::new(Ear::default());
        let of_the_thread = Arc::clone(&ear);

        thread::spawn(move || {
            let ear = of_the_thread;
            let ended = work(&ear, &mut |now| {
                let going = !ear.is_stopped() && told(Told::Now(now));

                if !going {
                    ear.stop();
                }

                going
            });

            if !ear.is_stopped() {
                told(Told::Ended(ended));
            }
        });

        Self { ear }
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.ear.stop();
    }
}

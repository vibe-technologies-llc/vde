use std::{
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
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
    stream: Mutex<Option<UnixStream>>,
    woken: Condvar,
}

#[derive(Debug)]
pub struct Listening {
    ear: Arc<Ear>,
}

impl Ear {
    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(crate) fn stop(&self) {
        let stream = self.stream.lock();

        self.stopped.store(true, Ordering::Release);

        if let Some(stream) = stream.as_ref() {
            let _ = stream.shutdown(Shutdown::Both);
        }

        self.woken.notify_all();
    }

    pub(crate) fn hold(&self, stream: &UnixStream) -> Result<bool, Error> {
        let mut held = self.stream.lock();

        if self.is_stopped() {
            return Ok(false);
        }

        *held = Some(stream.try_clone().map_err(Error::Io)?);

        Ok(true)
    }

    pub(crate) fn pause(&self, time: Duration) {
        let mut held = self.stream.lock();

        if !self.is_stopped() {
            self.woken.wait_for(&mut held, time);
        }
    }
}

impl Listening {
    pub(crate) fn begun(work: impl FnOnce(&Ear) + Send + 'static) -> Self {
        let ear = Arc::new(Ear::default());
        let of_the_thread = Arc::clone(&ear);

        thread::spawn(move || work(&of_the_thread));

        Self { ear }
    }

    pub(crate) fn telling<T: 'static>(
        mut told: impl FnMut(Told<T>) -> bool + Send + 'static,
        work: impl FnOnce(&Ear, &mut dyn FnMut(T) -> bool) -> Result<(), Error> + Send + 'static,
    ) -> Self {
        Self::begun(move |ear| {
            let ended = work(ear, &mut |now| {
                let going = !ear.is_stopped() && told(Told::Now(now));

                if !going {
                    ear.stop();
                }

                going
            });

            if !ear.is_stopped() {
                told(Told::Ended(ended));
            }
        })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.ear.stop();
    }
}

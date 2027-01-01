use std::{
    collections::VecDeque,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    sync::Arc,
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, poll},
    io::{Errno, read, write},
    pipe::{PipeFlags, pipe_with},
};

#[derive(Debug)]
pub struct Mail<O> {
    waiting: Mutex<VecDeque<O>>,
    rung: OwnedFd,
    rings: OwnedFd,
}

impl<O> Mail<O> {
    pub fn new() -> rustix::io::Result<Arc<Self>> {
        let (rung, rings) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;

        Ok(Arc::new(Self {
            waiting: Mutex::new(VecDeque::new()),
            rung,
            rings,
        }))
    }

    pub fn send(&self, order: O) {
        self.waiting.lock().push_back(order);

        let _ = write(&self.rings, &[1]);
    }

    pub fn next(&self) -> Option<O> {
        self.waiting.lock().pop_front()
    }

    pub fn holds(&self, is_wanted: impl Fn(&O) -> bool) -> bool {
        self.waiting.lock().iter().any(is_wanted)
    }

    pub fn bell(&self) -> BorrowedFd<'_> {
        self.rung.as_fd()
    }

    pub fn is_silenced(&self) {
        let mut rings = [0; 64];

        while read(&self.rung, &mut rings).is_ok_and(|read| read > 0) {}
    }

    pub fn waits(&self, beside: Option<BorrowedFd<'_>>) -> rustix::io::Result<()> {
        let mut extra = Vec::new();

        if let Some(fd) = beside {
            extra.push((fd, PollFlags::IN));
        }

        self.waits_with(&extra)
    }

    pub fn waits_with(&self, beside: &[(BorrowedFd<'_>, PollFlags)]) -> rustix::io::Result<()> {
        let mut ready = Vec::with_capacity(1 + beside.len());

        ready.push(PollFd::new(&self.rung, PollFlags::IN));
        ready.extend(
            beside
                .iter()
                .map(|&(fd, flags)| PollFd::from_borrowed_fd(fd, flags)),
        );

        match poll(&mut ready, None) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(errno) => return Err(errno),
        }

        self.is_silenced();
        Ok(())
    }
}

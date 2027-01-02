use std::{os::fd::OwnedFd, time::Instant};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{Errno, read, write},
};

use crate::error::{Error, Result};

const LONGEST_REPORT: usize = 64;

pub trait Line {
    fn send(&mut self, report: &[u8]) -> Result<()>;
    fn recv(&mut self, until: Instant) -> Result<Vec<u8>>;
}

pub struct HidrawLine {
    device: OwnedFd,
}

impl HidrawLine {
    pub const fn new(device: OwnedFd) -> Self {
        Self { device }
    }
}

impl Line for HidrawLine {
    fn send(&mut self, report: &[u8]) -> Result<()> {
        loop {
            match write(&self.device, report) {
                Ok(written) if written == report.len() => return Ok(()),
                Ok(_) => return Err(Error::Gone),
                Err(Errno::INTR) => {}

                Err(Errno::NODEV | Errno::PIPE | Errno::IO | Errno::CONNRESET) => {
                    return Err(Error::Gone);
                }

                Err(errno) => return Err(Error::Io(errno.into())),
            }
        }
    }

    fn recv(&mut self, until: Instant) -> Result<Vec<u8>> {
        loop {
            let left = until.saturating_duration_since(Instant::now());

            if left.is_zero() {
                return Err(Error::NoAnswerInTime);
            }

            let timeout = Timespec::try_from(left).ok();
            let mut ready = [PollFd::new(&self.device, PollFlags::IN)];

            match poll(&mut ready, timeout.as_ref()) {
                Ok(0) => return Err(Error::NoAnswerInTime),
                Ok(_) => {}
                Err(Errno::INTR) => continue,
                Err(errno) => return Err(Error::Io(errno.into())),
            }

            let events = ready[0].revents();

            if events.intersects(PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL)
                && !events.contains(PollFlags::IN)
            {
                return Err(Error::Gone);
            }

            let mut buffer = [0_u8; LONGEST_REPORT];

            match read(&self.device, &mut buffer) {
                Ok(0) => return Err(Error::Gone),
                Ok(length) => return Ok(buffer[..length].to_vec()),
                Err(Errno::AGAIN | Errno::INTR) => {}

                Err(Errno::NODEV | Errno::IO | Errno::CONNRESET | Errno::PIPE) => {
                    return Err(Error::Gone);
                }

                Err(errno) => return Err(Error::Io(errno.into())),
            }
        }
    }
}

use std::{
    io,
    os::fd::{AsFd, OwnedFd},
    thread,
    time::{Duration, Instant},
};

use allblue_pal::{PalError, unix::hidraw};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{Errno, read, write},
};

use crate::error::{Error, Result};

const LONGEST_REPORT: usize = 64;
const LONGEST_FEATURE_REPORT: usize = 1024;

pub trait Line {
    fn send(&mut self, report: &[u8]) -> Result<()>;
    fn recv(&mut self, until: Instant) -> Result<Vec<u8>>;
    fn send_feature(&mut self, report: &[u8]) -> Result<()>;
    fn get_feature(&mut self, report_id: u8, length: usize) -> Result<Vec<u8>>;

    fn pause(&mut self, duration: Duration) {
        if !duration.is_zero() {
            thread::sleep(duration);
        }
    }
}

pub struct HidrawLine {
    device: OwnedFd,
}

impl HidrawLine {
    pub const fn new(device: OwnedFd) -> Self {
        Self { device }
    }
}

fn feature_error(error: PalError) -> Option<Error> {
    let Some(code) = error.os_code else {
        return Some(Error::BadAnswer);
    };

    let errno = Errno::from_raw_os_error(code);

    match errno {
        Errno::INTR => None,
        Errno::TIMEDOUT => Some(Error::NoAnswerInTime),
        Errno::NODEV | Errno::PIPE | Errno::IO | Errno::CONNRESET => Some(Error::Gone),
        _ => Some(Error::Io(io::Error::from_raw_os_error(code))),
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

    fn send_feature(&mut self, report: &[u8]) -> Result<()> {
        if report.is_empty() || report.len() > LONGEST_FEATURE_REPORT {
            return Err(Error::BadAnswer);
        }

        let mut frame = report.to_vec();

        loop {
            match hidraw::send_feature(self.device.as_fd(), &mut frame) {
                Ok(written) if written == frame.len() => return Ok(()),
                Ok(_) => return Err(Error::Gone),

                Err(error) => {
                    if let Some(mapped) = feature_error(error) {
                        return Err(mapped);
                    }
                }
            }
        }
    }

    fn get_feature(&mut self, report_id: u8, length: usize) -> Result<Vec<u8>> {
        if length == 0 || length > LONGEST_FEATURE_REPORT {
            return Err(Error::BadAnswer);
        }

        let mut frame = vec![0_u8; length];

        frame[0] = report_id;

        loop {
            match hidraw::get_feature(self.device.as_fd(), &mut frame) {
                Ok(count) => {
                    frame.truncate(count);
                    return Ok(frame);
                }

                Err(error) => {
                    if let Some(mapped) = feature_error(error) {
                        return Err(mapped);
                    }

                    frame.fill(0);
                    frame[0] = report_id;
                }
            }
        }
    }
}

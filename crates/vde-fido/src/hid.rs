use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{Errno, read, write},
};

use crate::error::{Error, Result};

pub const LONGEST: usize = 7609;

pub const INIT: u8 = 0x06;
pub const CBOR: u8 = 0x10;
pub const CANCEL: u8 = 0x11;
pub const KEEPALIVE: u8 = 0x3b;
pub const FAILED: u8 = 0x3f;

pub const REPORT: usize = 64;
pub const IN_THE_FIRST: usize = REPORT - 7;
pub const IN_THE_REST: usize = REPORT - 5;
pub const EVERYBODY: [u8; 4] = [0xff; 4];

const BEGINS: u8 = 0x80;

pub struct Wait<'a> {
    pub until: Instant,
    pub woken_by: Option<BorrowedFd<'a>>,
    pub is_called_off: &'a mut dyn FnMut() -> bool,
}

#[derive(Debug)]
pub struct Line {
    device: OwnedFd,
    channel: [u8; 4],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Message {
    pub command: u8,
    pub said: Vec<u8>,
}

#[derive(Default)]
struct Gathered {
    command: Option<u8>,
    said: Vec<u8>,
    length: usize,
    next: u8,
}

enum Woke {
    Reads([u8; REPORT]),
    CalledOff,
}

impl Gathered {
    fn takes(&mut self, report: &[u8; REPORT]) -> Result<Option<Message>> {
        let kind = report[4];

        if kind & BEGINS != 0 {
            let command = kind & !BEGINS;

            if command == KEEPALIVE {
                return Ok(None);
            }

            let length = usize::from(u16::from_be_bytes([report[5], report[6]]));

            if length > LONGEST {
                return Err(Error::AnswerTooLong { length });
            }

            *self = Self {
                command: Some(command),
                said: report[7..].iter().copied().take(length).collect(),
                length,
                next: 0,
            };
        } else if self.command.is_some() {
            if kind != self.next {
                return Err(Error::OutOfOrder {
                    expected: self.next,
                    got: kind,
                });
            }

            let left = self.length - self.said.len();

            self.said.extend(report[5..].iter().take(left));
            self.next = self.next.wrapping_add(1);
        }

        Ok(self
            .command
            .filter(|_| self.said.len() == self.length)
            .map(|command| {
                self.command = None;

                Message {
                    command,
                    said: std::mem::take(&mut self.said),
                }
            }))
    }
}

impl Line {
    pub fn opened(device: OwnedFd, wait: &mut Wait<'_>) -> Result<Self> {
        const NEWS_OF_CBOR: u8 = 0x04;

        let mut nonce = [0; 8];

        getrandom::fill(&mut nonce).map_err(|source| Error::NoChance { source })?;

        let mut line = Self {
            device,
            channel: EVERYBODY,
        };

        line.send(INIT, &nonce)?;

        let told = loop {
            let message = line.heard(wait)?;

            if message.command == INIT && message.said.starts_with(&nonce) {
                break message.said;
            }
        };
        let missing = Error::Missing {
            what: "its channel",
        };
        let channel = told.get(8..12).and_then(|channel| channel.try_into().ok());

        let (Some(channel), Some(can)) = (channel, told.get(16)) else {
            return Err(missing);
        };

        if can & NEWS_OF_CBOR == 0 {
            return Err(Error::TooOld);
        }

        line.channel = channel;
        Ok(line)
    }

    pub fn is_gone(&self) -> bool {
        let mut ready = [PollFd::new(&self.device, PollFlags::empty())];
        let zero = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };

        match poll(&mut ready, Some(&zero)) {
            Ok(_) => ready[0]
                .revents()
                .intersects(PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL),

            Err(Errno::INTR) => false,
            Err(_) => true,
        }
    }

    pub fn call(&mut self, command: u8, asked: &[u8], wait: &mut Wait<'_>) -> Result<Vec<u8>> {
        self.send(command, asked)?;

        loop {
            let message = self.heard(wait)?;

            match message.command {
                told if told == command => return Ok(message.said),

                FAILED => {
                    return Err(Error::LineRefused {
                        code: message.said.first().copied().unwrap_or_default(),
                    });
                }

                _ => {}
            }
        }
    }

    fn send(&self, command: u8, asked: &[u8]) -> Result<()> {
        for report in reports(self.channel, command, asked)? {
            let mut numbered = [0; REPORT + 1];

            numbered[1..].copy_from_slice(&report);

            loop {
                match write(&self.device, &numbered) {
                    Ok(_) => break,
                    Err(Errno::INTR) => {}
                    Err(Errno::PIPE | Errno::NODEV) => return Err(Error::Gone),

                    Err(errno) => {
                        return Err(Error::NotSent {
                            source: errno.into(),
                        });
                    }
                }
            }
        }

        Ok(())
    }

    fn heard(&self, wait: &mut Wait<'_>) -> Result<Message> {
        const TO_CALL_OFF: Duration = Duration::from_millis(500);

        let mut gathered = Gathered::default();

        loop {
            match self.woken(wait)? {
                Woke::Reads(report) => {
                    if report[..4] != self.channel {
                        continue;
                    }

                    if let Some(message) = gathered.takes(&report)? {
                        return Ok(message);
                    }
                }

                Woke::CalledOff => {
                    if self.channel != EVERYBODY && self.send(CANCEL, &[]).is_ok() {
                        self.is_silent_by(Instant::now() + TO_CALL_OFF);
                    }

                    return Err(Error::CalledOff);
                }
            }
        }
    }

    fn is_silent_by(&self, until: Instant) {
        let mut gathered = Gathered::default();
        let mut nothing_calls_off = || false;

        let mut wait = Wait {
            until,
            woken_by: None,
            is_called_off: &mut nothing_calls_off,
        };

        while let Ok(Woke::Reads(report)) = self.woken(&mut wait) {
            let is_answered =
                report[..4] == self.channel && !matches!(gathered.takes(&report), Ok(None));

            if is_answered {
                return;
            }
        }
    }

    fn woken(&self, wait: &mut Wait<'_>) -> Result<Woke> {
        loop {
            let left = wait.until.saturating_duration_since(Instant::now());

            if left.is_zero() {
                return Err(Error::NoAnswerInTime);
            }

            let left = Timespec::try_from(left).ok();
            let mut ready = vec![PollFd::new(&self.device, PollFlags::IN)];

            ready.extend(
                wait.woken_by
                    .as_ref()
                    .map(|fd| PollFd::from_borrowed_fd(fd.as_fd(), PollFlags::IN)),
            );

            match poll(&mut ready, left.as_ref()) {
                Ok(_) => {}
                Err(Errno::INTR) => continue,

                Err(errno) => {
                    return Err(Error::NotHeard {
                        source: errno.into(),
                    });
                }
            }

            let is_woken = ready.get(1).is_some_and(|fd| !fd.revents().is_empty());
            let has_news = !ready[0].revents().is_empty();

            if is_woken && (wait.is_called_off)() {
                return Ok(Woke::CalledOff);
            }

            if !has_news {
                continue;
            }

            let mut report = [0; REPORT + 1];

            match read(&self.device, &mut report) {
                Ok(0) => return Err(Error::Gone),

                Ok(REPORT) => {
                    let mut whole = [0; REPORT];

                    whole.copy_from_slice(&report[..REPORT]);
                    return Ok(Woke::Reads(whole));
                }

                Ok(length) => return Err(Error::ReportCutShort { length }),
                Err(Errno::AGAIN | Errno::INTR) => {}
                Err(Errno::NODEV | Errno::IO | Errno::CONNRESET) => return Err(Error::Gone),

                Err(errno) => {
                    return Err(Error::NotHeard {
                        source: errno.into(),
                    });
                }
            }
        }
    }
}

impl AsFd for Line {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.device.as_fd()
    }
}

pub fn reports(channel: [u8; 4], command: u8, said: &[u8]) -> Result<Vec<[u8; REPORT]>> {
    let length = u16::try_from(said.len())
        .ok()
        .filter(|_| said.len() <= LONGEST)
        .ok_or(Error::AnswerTooLong { length: said.len() })?;
    let (first, rest) = said.split_at(said.len().min(IN_THE_FIRST));

    let mut report = [0; REPORT];

    report[..4].copy_from_slice(&channel);
    report[4] = BEGINS | command;
    report[5..7].copy_from_slice(&length.to_be_bytes());
    report[7..7 + first.len()].copy_from_slice(first);

    let further = rest.chunks(IN_THE_REST).zip(0..).map(|(part, which)| {
        let mut report = [0; REPORT];

        report[..4].copy_from_slice(&channel);
        report[4] = which;
        report[5..5 + part.len()].copy_from_slice(part);
        report
    });

    Ok(std::iter::once(report).chain(further).collect())
}

#[cfg(any(test, feature = "stand-in"))]
pub fn gathered(reports: &mut impl Iterator<Item = [u8; REPORT]>) -> Result<Option<Message>> {
    let mut gathered = Gathered::default();

    for report in reports {
        if let Some(message) = gathered.takes(&report)? {
            return Ok(Some(message));
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::{CBOR, KEEPALIVE, LONGEST, Message, REPORT, gathered, reports};
    use crate::error::Error;

    const CHANNEL: [u8; 4] = [1, 2, 3, 4];

    #[test]
    fn a_long_message_is_cut_into_reports_and_put_together_again() {
        for length in [0, 1, 57, 58, 116, 117, 1000, LONGEST] {
            let said: Vec<u8> = (0..length)
                .map(|at| u8::try_from(at % 251).unwrap())
                .collect();
            let cut = reports(CHANNEL, CBOR, &said).unwrap();

            let together = gathered(&mut cut.into_iter()).unwrap().unwrap();

            assert_eq!(
                together,
                Message {
                    command: CBOR,
                    said
                }
            );
        }

        assert!(matches!(
            reports(CHANNEL, CBOR, &[0; LONGEST + 1]),
            Err(Error::AnswerTooLong { .. })
        ));
    }

    #[test]
    fn an_answer_said_to_be_longer_than_any_is_refused_at_once() {
        let mut report = [0; REPORT];

        report[4] = 0x80 | CBOR;
        report[5..7].copy_from_slice(&u16::MAX.to_be_bytes());

        assert!(matches!(
            gathered(&mut std::iter::once(report)),
            Err(Error::AnswerTooLong { length: 65_535 })
        ));
    }

    #[test]
    fn parts_out_of_order_are_refused_and_what_was_never_begun_is_passed_over() {
        let cut = reports(CHANNEL, CBOR, &[9; 200]).unwrap();
        let skipped = [cut[0], cut[2]];
        let stray = [cut[1], cut[2]];

        assert!(matches!(
            gathered(&mut skipped.into_iter()),
            Err(Error::OutOfOrder {
                expected: 0,
                got: 1
            })
        ));
        assert_eq!(gathered(&mut stray.into_iter()).unwrap(), None);
    }

    #[test]
    fn a_sign_of_life_is_no_answer() {
        let mut alive = reports(CHANNEL, KEEPALIVE, &[2]).unwrap();

        alive.extend(reports(CHANNEL, CBOR, &[0]).unwrap());

        let answered = gathered(&mut alive.into_iter()).unwrap().unwrap();

        assert_eq!(answered.command, CBOR);
    }

    #[test]
    fn no_noise_brings_it_down() {
        let mut noise = 0x9e37_79b9_7f4a_7c15_u64;

        for _ in 0..3000 {
            let mut all = (0..6).map(|_| {
                let mut report = [0; REPORT];

                for byte in &mut report {
                    noise ^= noise << 13;
                    noise ^= noise >> 7;
                    noise ^= noise << 17;
                    *byte = noise.to_le_bytes()[5];
                }

                report
            });

            let _ = gathered(&mut all);
        }
    }
}

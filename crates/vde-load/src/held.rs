use std::{fs, os::fd::OwnedFd, time::Duration};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    process::{
        Pid, PidfdFlags, Signal, getpriority_process, pidfd_open, pidfd_send_signal,
        setpriority_process,
    },
};

use crate::{
    error::{Error, Result},
    process::{Stat, Who},
};

#[derive(Debug)]
pub struct Held {
    who: Who,
    process: Pid,
    pidfd: OwnedFd,
}

impl Held {
    pub fn of(who: Who) -> Result<Self> {
        let gone = || Error::Gone { pid: who.pid };
        let process = i32::try_from(who.pid)
            .ok()
            .and_then(Pid::from_raw)
            .ok_or_else(gone)?;
        let pidfd = pidfd_open(process, PidfdFlags::empty())
            .map_err(|source| Error::of(who.pid, source))?;

        let held = Self {
            who,
            process,
            pidfd,
        };

        if held.is_still_the_same() {
            Ok(held)
        } else {
            Err(gone())
        }
    }

    pub fn asks_it_to_end(&self) -> Result<()> {
        self.sends(Signal::TERM)
    }

    pub fn ends_it(&self) -> Result<()> {
        self.sends(Signal::KILL)
    }

    pub fn pauses_it(&self) -> Result<()> {
        self.sends(Signal::STOP)
    }

    pub fn lets_it_go_on(&self) -> Result<()> {
        self.sends(Signal::CONT)
    }

    pub fn gives_it_the_priority(&self, nice: i32) -> Result<()> {
        if !self.is_still_the_same() {
            return Err(Error::Gone { pid: self.who.pid });
        }

        setpriority_process(Some(self.process), nice)
            .map_err(|source| Error::of(self.who.pid, source))
    }

    pub fn priority(&self) -> Result<i32> {
        getpriority_process(Some(self.process)).map_err(|source| Error::of(self.who.pid, source))
    }

    pub fn has_ended_within(&self, patience: Duration) -> bool {
        let mut polled = [PollFd::new(&self.pidfd, PollFlags::IN)];
        let patience = Timespec {
            tv_sec: patience.as_secs().try_into().unwrap_or(i64::MAX),
            tv_nsec: patience.subsec_nanos().into(),
        };

        poll(&mut polled, Some(&patience)).is_ok_and(|ready| ready > 0)
    }

    fn sends(&self, signal: Signal) -> Result<()> {
        match pidfd_send_signal(&self.pidfd, signal) {
            Ok(()) => Ok(()),
            Err(Errno::SRCH) => Err(Error::Gone { pid: self.who.pid }),
            Err(source) => Err(Error::of(self.who.pid, source)),
        }
    }

    fn is_still_the_same(&self) -> bool {
        fs::read(format!("/proc/{}/stat", self.who.pid))
            .ok()
            .and_then(|told| Stat::told_by(&String::from_utf8_lossy(&told)))
            .is_some_and(|stat| stat.began == self.who.began)
            && !self.has_ended_within(Duration::ZERO)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        process::{Child, Command},
        time::Duration,
    };

    use super::Held;
    use crate::{
        error::Error,
        process::{Stat, State, Who},
    };

    const PATIENCE: Duration = Duration::from_secs(5);

    struct Sleeper(Child);

    impl Sleeper {
        fn begun() -> Self {
            Self(Command::new("sleep").arg("60").spawn().unwrap())
        }

        fn stat(&self) -> Stat {
            let told = fs::read_to_string(format!("/proc/{}/stat", self.0.id())).unwrap();

            Stat::told_by(&told).unwrap()
        }

        fn who(&self) -> Who {
            Who {
                pid: self.0.id(),
                began: self.stat().began,
            }
        }

        fn comes_to(&self, state: State) -> bool {
            (0..500).any(|_| {
                std::thread::sleep(Duration::from_millis(5));
                self.stat().state == state
            })
        }
    }

    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn a_process_is_paused_goes_on_and_ends() {
        let sleeper = Sleeper::begun();
        let held = Held::of(sleeper.who()).unwrap();

        held.pauses_it().unwrap();

        assert!(sleeper.comes_to(State::IsPaused));

        held.lets_it_go_on().unwrap();

        assert!(sleeper.comes_to(State::Rests));
        assert!(!held.has_ended_within(Duration::ZERO));

        held.asks_it_to_end().unwrap();

        assert!(held.has_ended_within(PATIENCE));
        assert!(matches!(
            Held::of(sleeper.who()),
            Err(Error::Gone { pid }) if pid == sleeper.0.id()
        ));
    }

    #[test]
    fn a_number_that_was_given_to_another_process_is_never_reached() {
        let sleeper = Sleeper::begun();
        let who = sleeper.who();
        let another = Who {
            began: who.began + 1,
            ..who
        };

        assert!(matches!(Held::of(another), Err(Error::Gone { .. })));
        assert!(matches!(
            Held::of(Who { pid: 0, began: 0 }),
            Err(Error::Gone { pid: 0 })
        ));
    }

    #[test]
    fn a_process_can_be_made_to_wait_behind_others() {
        let sleeper = Sleeper::begun();
        let held = Held::of(sleeper.who()).unwrap();

        let behind = (sleeper.stat().nice + 1).clamp(10, 19);

        held.gives_it_the_priority(behind).unwrap();

        assert_eq!(held.priority().unwrap(), behind);
        assert_eq!(sleeper.stat().nice, behind);
    }
}

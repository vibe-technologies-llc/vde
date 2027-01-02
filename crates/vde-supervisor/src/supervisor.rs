use std::{
    fs, io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::{fs::FileTypeExt, net::UnixStream, process::CommandExt},
    },
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    process::{Pid, PidfdFlags, Signal, kill_process, pidfd_open, set_child_subreaper},
};
use signal_hook::{
    SigId,
    consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP},
    flag, low_level,
};

use crate::{
    error::{Op, Result},
    part::{Importance, Part},
    restarts::{Restarts, Verdict},
};

const TIME_TO_LEAVE: Duration = Duration::from_secs(3);
const BETWEEN_LOOKS: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Asked,
    LoggedOut,
    GaveUp { part: &'static str },
}

enum State {
    Running { child: Child, handle: OwnedFd },
    Due { at: Instant },
    Finished,
}

struct Watched {
    part: Part,
    restarts: Restarts,
    state: State,
}

pub struct Supervisor {
    watched: Vec<Watched>,
    signals: UnixStream,
    registered: Vec<SigId>,
}

impl Supervisor {
    pub fn new(parts: Vec<Part>) -> Result<Self> {
        set_child_subreaper(None).map_err(Op::LeavingOrphansToOthers.failed())?;

        let failed = || Op::ListeningForSignals;
        let (signals, told) = UnixStream::pair().map_err(failed().failed())?;
        let now = Instant::now();

        let mut supervisor = Self {
            watched: parts
                .into_iter()
                .map(|part| Watched {
                    part,
                    restarts: Restarts::default(),
                    state: State::Due { at: now },
                })
                .collect(),
            signals,
            registered: Vec::new(),
        };

        for signal in [SIGTERM, SIGINT, SIGQUIT, SIGHUP] {
            let told = told.try_clone().map_err(failed().failed())?;
            let registered = low_level::pipe::register(signal, told).map_err(failed().failed())?;

            supervisor.registered.push(registered);
        }

        let never_stops = flag::register(SIGTSTP, Arc::default()).map_err(failed().failed())?;

        supervisor.registered.push(never_stops);

        Ok(supervisor)
    }

    pub fn run(mut self) -> Result<Ended> {
        loop {
            if let Some(ended) = self.start_what_is_due() {
                return Ok(ended);
            }

            if self.wait()? {
                return Ok(Ended::Asked);
            }

            if let Some(ended) = self.look_after_the_ended() {
                return Ok(ended);
            }
        }
    }

    fn start_what_is_due(&mut self) -> Option<Ended> {
        let now = Instant::now();

        self.watched
            .iter_mut()
            .filter(|watched| matches!(watched.state, State::Due { at } if at <= now))
            .find_map(Watched::start)
    }

    fn look_after_the_ended(&mut self) -> Option<Ended> {
        self.watched.iter_mut().find_map(Watched::looked_after)
    }

    fn wait(&self) -> Result<bool> {
        let next = self
            .watched
            .iter()
            .filter_map(|watched| match watched.state {
                State::Due { at } => Some(at.saturating_duration_since(Instant::now())),
                State::Running { .. } | State::Finished => None,
            })
            .min()
            .and_then(|left| Timespec::try_from(left).ok());

        let mut polled = vec![PollFd::new(&self.signals, PollFlags::IN)];

        polled.extend(
            self.watched
                .iter()
                .filter_map(|watched| match &watched.state {
                    State::Running { handle, .. } => Some(PollFd::new(handle, PollFlags::IN)),
                    State::Due { .. } | State::Finished => None,
                }),
        );

        match poll(&mut polled, next.as_ref()) {
            Ok(_) => Ok(!polled[0].revents().is_empty()),
            Err(Errno::INTR) => Ok(false),
            Err(errno) => Err(Op::Waiting.failed()(errno)),
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        for registered in self.registered.drain(..) {
            low_level::unregister(registered);
        }

        for importance in [Importance::Replaceable, Importance::Vital] {
            let mut leaving: Vec<&mut Child> = self
                .watched
                .iter_mut()
                .filter(|watched| watched.part.importance == importance)
                .filter_map(|watched| match &mut watched.state {
                    State::Running { child, .. } => Some(child),
                    State::Due { .. } | State::Finished => None,
                })
                .collect();

            see_out(&mut leaving);
        }
    }
}

impl Watched {
    fn start(&mut self) -> Option<Ended> {
        match spawned(&self.part) {
            Ok((child, handle)) => {
                tracing::info!(part = self.part.name, pid = child.id(), "started");
                self.state = State::Running { child, handle };
                None
            }

            Err(error) => {
                tracing::error!(
                    part = self.part.name,
                    error = &error as &dyn std::error::Error,
                    "could not be started"
                );
                self.failed()
            }
        }
    }

    fn looked_after(&mut self) -> Option<Ended> {
        let State::Running { child, .. } = &mut self.state else {
            return None;
        };

        match child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => self.ended(status),

            Err(error) => {
                tracing::error!(
                    part = self.part.name,
                    error = &error as &dyn std::error::Error,
                    "could not be waited for"
                );
                None
            }
        }
    }

    fn ended(&mut self, status: ExitStatus) -> Option<Ended> {
        if !status.success() {
            tracing::warn!(part = self.part.name, %status, "failed");
            return self.failed();
        }

        tracing::info!(part = self.part.name, "finished");
        self.state = State::Finished;

        (self.part.importance == Importance::Vital).then_some(Ended::LoggedOut)
    }

    fn failed(&mut self) -> Option<Ended> {
        let now = Instant::now();

        match self.restarts.failed(now, self.part.importance) {
            Verdict::Again { after } => {
                self.state = State::Due { at: now + after };
                None
            }

            Verdict::GiveUp => {
                self.state = State::Finished;
                Some(Ended::GaveUp {
                    part: self.part.name,
                })
            }
        }
    }
}

fn spawned(part: &Part) -> io::Result<(Child, OwnedFd)> {
    if let Some(socket) = &part.own_socket {
        clear_socket(socket)?;
    }

    let stdin = match &part.stdin {
        Some(held) => Stdio::from(held.as_fd().try_clone_to_owned()?),
        None => Stdio::null(),
    };

    let mut child = Command::new(&part.program)
        .args(&part.arguments)
        .envs(part.environment.iter().map(|(name, value)| (name, value)))
        .stdin(stdin)
        .process_group(0)
        .spawn()?;

    match pidfd_open(Pid::from_child(&child), PidfdFlags::empty()) {
        Ok(handle) => Ok((child, handle)),

        Err(errno) => {
            child.kill()?;
            child.wait()?;
            Err(errno.into())
        }
    }
}

fn clear_socket(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(about) if about.file_type().is_socket() => match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },

        Ok(_) => Err(io::Error::from(io::ErrorKind::AlreadyExists)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn see_out(leaving: &mut Vec<&mut Child>) {
    let is_still_here = |child: &mut &mut Child| matches!(child.try_wait(), Ok(None));

    leaving.retain_mut(is_still_here);

    for child in leaving.iter() {
        if let Err(errno) = kill_process(Pid::from_child(child), Signal::TERM) {
            tracing::warn!(pid = child.id(), %errno, "could not be asked to leave");
        }
    }

    let until = Instant::now() + TIME_TO_LEAVE;

    while !leaving.is_empty() && Instant::now() < until {
        thread::sleep(BETWEEN_LOOKS);
        leaving.retain_mut(is_still_here);
    }

    for child in leaving {
        if let Err(error) = child.kill().and_then(|()| child.wait()) {
            tracing::warn!(
                pid = child.id(),
                error = &error as &dyn std::error::Error,
                "could not be ended"
            );
        }
    }
}

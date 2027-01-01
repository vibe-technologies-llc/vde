use std::{
    env, io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    process::{Child, Command, Stdio},
    thread,
};

use rustix::io::{FdFlags, fcntl_setfd};

use crate::{
    desktop::Desktop,
    error::{Error, Result},
};

#[derive(Debug)]
pub struct Server {
    process: Child,
    pub managed_over: Option<UnixStream>,
}

impl Server {
    pub fn started(display: &str, door: &UnixListener, desktop: &Desktop) -> Result<Self> {
        const SECONDS_WITHOUT_ANYBODY: &str = "10";

        let failed = |source| Error::Sockets { source };
        let (ours, theirs) = UnixStream::pair().map_err(failed)?;
        let (managed_over, manages) = UnixStream::pair().map_err(failed)?;
        let door = door.try_clone().map_err(failed)?;

        let handed = [
            OwnedFd::from(theirs),
            OwnedFd::from(manages),
            OwnedFd::from(door),
        ];

        for socket in &handed {
            fcntl_setfd(socket, FdFlags::empty()).map_err(|errno| failed(errno.into()))?;
        }

        let [desktop_at, manages, door] = handed.each_ref().map(|fd| fd.as_raw_fd().to_string());

        desktop.let_in(&ours);
        desktop.flush()?;

        let process = Command::new("Xwayland")
            .arg(display)
            .args(["-rootless", "-terminate", SECONDS_WITHOUT_ANYBODY])
            .args(["-listenfd", &door, "-wm", &manages])
            .env("WAYLAND_SOCKET", desktop_at)
            .env_remove("DISPLAY")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|source| Error::NotStarted { source })?;

        drop(handed);
        let_it_go_first(process.id());

        Ok(Self {
            process,
            managed_over: Some(managed_over),
        })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn let_it_go_first(process: u32) {
    thread::spawn(move || match vde_seat::let_go_first(process) {
        Ok(nice) => tracing::info!(nice, "Xwayland goes before other programs"),
        Err(error) => tracing::info!(
            error = &error as &dyn std::error::Error,
            "Xwayland takes its turn with other programs"
        ),
    });
}

pub fn display() -> Result<String> {
    env::var("DISPLAY")
        .ok()
        .filter(|display| {
            display
                .strip_prefix(':')
                .is_some_and(|number| number.parse::<u32>().is_ok())
        })
        .ok_or(Error::NoNumber)
}

pub fn turn_away_who_knocked(door: &UnixListener) {
    while let Err(error) = door.accept() {
        if error.kind() != io::ErrorKind::Interrupted {
            return;
        }
    }
}

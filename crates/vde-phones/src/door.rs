use std::{
    fs,
    io::{Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    pipe::{PipeFlags, pipe_with},
};
use vde_kin::Session;
use vde_phones_client::{Error as ClientError, Gate, Line, Reply, Request, opened_door};

use crate::{
    error::{Error, Result},
    service::ServiceHandle,
};

pub const MOST_CLIENTS: usize = 32;

pub struct DoorServer {
    path: PathBuf,
    stopped: Arc<AtomicBool>,
    wake: Option<fs::File>,
    thread: Option<JoinHandle<()>>,
}

struct ClientSlot(Arc<AtomicUsize>);

impl Drop for ClientSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl DoorServer {
    pub fn start(path: PathBuf, gate: Gate, service: ServiceHandle) -> Result<Self> {
        let listener = opened_door(&path)?;

        listener
            .set_nonblocking(true)
            .map_err(|source| Error::Door(ClientError::LineBroke { source }))?;

        let (wake_read, wake_write) = pipe_with(PipeFlags::CLOEXEC).map_err(|error| {
            Error::Door(ClientError::LineBroke {
                source: error.into(),
            })
        })?;
        let stopped = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stopped);

        let thread = thread::Builder::new()
            .name("vde-phones-door".to_owned())
            .spawn(move || accept_loop(listener, wake_read, gate, service, stop_flag))
            .map_err(|source| Error::Thread { source })?;

        Ok(Self {
            path,
            stopped,
            wake: Some(fs::File::from(wake_write)),
            thread: Some(thread),
        })
    }

    #[cfg(test)]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for DoorServer {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);

        if let Some(mut wake) = self.wake.take() {
            let _ = wake.write_all(&[1]);
        }

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }

        let _ = fs::remove_file(&self.path);
    }
}

fn accept_loop(
    listener: UnixListener,
    wake: OwnedFd,
    gate: Gate,
    service: ServiceHandle,
    stopped: Arc<AtomicBool>,
) {
    let mut session = Session::of_this_process();
    let active = Arc::new(AtomicUsize::new(0));

    while !stopped.load(Ordering::Relaxed) {
        let mut fds = [
            PollFd::new(&listener, PollFlags::IN),
            PollFd::new(&wake, PollFlags::IN),
        ];

        if poll(&mut fds, None).is_err() {
            continue;
        }

        if stopped.load(Ordering::Relaxed) || !fds[1].revents().is_empty() {
            break;
        }

        if fds[0].revents().is_empty() {
            continue;
        }

        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    if !gate.admits(&mut session, &stream) {
                        tracing::warn!("rejected caller not belonging to this session");
                        continue;
                    }

                    let current = active.fetch_add(1, Ordering::Relaxed);

                    if current >= MOST_CLIENTS {
                        active.fetch_sub(1, Ordering::Relaxed);
                        continue;
                    }

                    let slot = ClientSlot(Arc::clone(&active));
                    let service = service.clone();
                    let _ = stream.set_nonblocking(false);

                    let _ = thread::Builder::new()
                        .name("vde-phones-client".to_owned())
                        .spawn(move || {
                            let _slot = slot;

                            serve_client(stream, &service);
                        });
                }

                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
    }
}

fn serve_client(stream: UnixStream, service: &ServiceHandle) {
    const IO_TIMEOUT: Duration = Duration::from_secs(10);

    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let mut line = Line::over(stream);

    loop {
        match line.hears::<Request>() {
            Ok(Request::Watch) => {
                serve_watcher(&mut line, service);
                return;
            }

            Ok(Request::OpenFiles { device }) => match service.open_files(device) {
                Ok(stream) => {
                    if line
                        .says_with_fd(&Reply::FilesOpened, stream.as_fd())
                        .is_err()
                    {
                        return;
                    }
                }

                Err(refusal) => {
                    if line.says(&Reply::Refused { refusal }).is_err() {
                        return;
                    }
                }
            },

            Ok(request) => {
                let reply = service.ask(request);

                if line.says(&reply).is_err() {
                    return;
                }
            }

            Err(ClientError::UnsupportedVersion { got, supported }) => {
                let _ = line.says(&Reply::UnsupportedVersion { got, supported });

                return;
            }

            Err(ClientError::Malformed { .. } | ClientError::Empty) => {
                let _ = line.says(&Reply::Malformed);

                return;
            }

            Err(_) => return,
        }
    }
}

fn serve_watcher(line: &mut Line, service: &ServiceHandle) {
    let Some((id, updates)) = service.watch() else {
        return;
    };

    line.clear_read_timeout();

    if let Ok(mut caller) = line.stream().try_clone() {
        let service = service.clone();

        let _ = thread::Builder::new()
            .name("vde-phones-caller".to_owned())
            .spawn(move || {
                let mut unasked = [0; 64];

                while caller.read(&mut unasked).is_ok_and(|read| read > 0) {}

                service.unwatch(id);
            });
    }

    for mut state in updates.iter() {
        while let Ok(newer) = updates.try_recv() {
            state = newer;
        }

        if line.says(&Reply::State(Box::new(state))).is_err() {
            break;
        }
    }

    service.unwatch(id);

    let _ = line.stream().shutdown(Shutdown::Both);
}

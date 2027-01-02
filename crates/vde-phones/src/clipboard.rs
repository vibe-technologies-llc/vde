use std::{
    env, fs,
    io::{Read, Write},
    os::fd::{AsFd, OwnedFd},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    pipe::{PipeFlags, pipe_with},
};
use vde_tether::words::LONGEST_CLIP;
use vde_wayland::{FromTheClipboard, SharedClipboard};

pub const SECRET_MIME: &str = "x-kde-passwordManagerHint";
const CUT_KDE: &str = "application/x-kde-cutselection";
const CUT_GNOME: &str = "x-special/gnome-copied-files";
const FILES_MIME: &str = "text/uri-list";
const PLAIN_MIMES: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
const READ_TIMEOUT: Duration = Duration::from_secs(2);
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);

pub type LockCheck = Arc<dyn Fn() -> bool + Send + Sync>;
pub type OnLocalCopy = Arc<dyn Fn(Vec<String>, String) + Send + Sync>;

pub fn default_lock_check() -> LockCheck {
    Arc::new(|| {
        env::var_os("VDE_OPEN_WHILE_THERE_IS")
            .map(PathBuf::from)
            .is_some_and(|mark| !mark.exists())
    })
}

pub fn text_mime_to_share(kinds: &[String]) -> Option<&'static str> {
    if kinds.iter().any(|kind| {
        kind == SECRET_MIME || kind == CUT_KDE || kind == CUT_GNOME || kind == FILES_MIME
    }) {
        return None;
    }

    PLAIN_MIMES
        .into_iter()
        .find(|wanted| kinds.iter().any(|kind| kind == wanted))
}

pub trait ClipboardPort: Send + Sync {
    fn set_text(&self, text: String);

    fn set_active(&self, active: bool);
}

enum Order {
    SetText(String),
    Stop,
}

struct RunningWorker {
    orders: Sender<Order>,
    wake: Mutex<fs::File>,
    stopped: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RunningWorker {
    fn stop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);

        let _ = self.orders.send(Order::Stop);
        let _ = self.wake.lock().write_all(&[1]);

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub struct WaylandClipboard {
    on_copy: OnLocalCopy,
    worker: Mutex<Option<RunningWorker>>,
}

impl WaylandClipboard {
    pub fn new(on_copy: OnLocalCopy) -> Arc<Self> {
        Arc::new(Self {
            on_copy,
            worker: Mutex::new(None),
        })
    }

    fn start_worker(&self) {
        let mut slot = self.worker.lock();

        if slot.is_some() {
            return;
        }

        let Ok((wake_read, wake_write)) = pipe_with(PipeFlags::CLOEXEC) else {
            return;
        };
        let (orders_tx, orders_rx) = mpsc::channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stopped);
        let on_copy = Arc::clone(&self.on_copy);

        let Ok(thread) = thread::Builder::new()
            .name("vde-phones-clipboard".to_owned())
            .spawn(move || wayland_loop(wake_read, orders_rx, stop_flag, on_copy))
        else {
            return;
        };

        *slot = Some(RunningWorker {
            orders: orders_tx,
            wake: Mutex::new(fs::File::from(wake_write)),
            stopped,
            thread: Some(thread),
        });
    }

    fn stop_worker(&self) {
        if let Some(mut worker) = self.worker.lock().take() {
            worker.stop();
        }
    }
}

impl Drop for WaylandClipboard {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

impl ClipboardPort for WaylandClipboard {
    fn set_text(&self, text: String) {
        let guard = self.worker.lock();

        if let Some(worker) = guard.as_ref() {
            let _ = worker.orders.send(Order::SetText(text));
            let _ = worker.wake.lock().write_all(&[1]);
        }
    }

    fn set_active(&self, active: bool) {
        if active {
            self.start_worker();
        } else {
            self.stop_worker();
        }
    }
}

fn wayland_loop(
    wake_read: OwnedFd,
    orders: Receiver<Order>,
    stopped: Arc<AtomicBool>,
    on_copy: OnLocalCopy,
) {
    let Ok(mut clipboard) = SharedClipboard::taken() else {
        return;
    };
    let mut wake_file = fs::File::from(wake_read);

    let _ = set_nonblocking(wake_file.as_fd());
    let mut held_text: Arc<[u8]> = Arc::from([]);
    let offered_mimes: Vec<String> = PLAIN_MIMES.into_iter().map(str::to_owned).collect();

    while !stopped.load(Ordering::Relaxed) {
        let _ = clipboard.flush();

        let (has_clipboard, has_wake) = {
            let mut fds = [
                PollFd::new(&clipboard, PollFlags::IN),
                PollFd::new(&wake_file, PollFlags::IN),
            ];

            if poll(&mut fds, None).is_err() {
                continue;
            }

            (!fds[0].revents().is_empty(), !fds[1].revents().is_empty())
        };

        if has_wake {
            let mut drain = [0_u8; 64];

            while wake_file.read(&mut drain).is_ok_and(|n| n > 0) {}

            while let Ok(order) = orders.try_recv() {
                match order {
                    Order::SetText(text) => {
                        held_text = Arc::from(text.into_bytes());
                        clipboard.holds(&offered_mimes);

                        let _ = clipboard.flush();
                    }

                    Order::Stop => return,
                }
            }
        }

        if has_clipboard {
            let Ok(events) = clipboard.hears() else {
                return;
            };

            for event in events {
                match event {
                    FromTheClipboard::Holds { kinds, is_ours } => {
                        if is_ours {
                            continue;
                        }

                        let Some(mime) = text_mime_to_share(&kinds) else {
                            continue;
                        };
                        let Ok((read_end, write_end)) = pipe_with(PipeFlags::CLOEXEC) else {
                            continue;
                        };

                        if clipboard.reads(mime, write_end.as_fd()) {
                            let _ = clipboard.flush();

                            drop(write_end);

                            let on_copy = Arc::clone(&on_copy);

                            let _ = thread::Builder::new()
                                .name("vde-phones-clip-in".to_owned())
                                .spawn(move || {
                                    if let Some(text) = read_bounded_utf8(read_end) {
                                        on_copy(kinds, text);
                                    }
                                });
                        }
                    }

                    FromTheClipboard::Wants { kind, into } => {
                        if PLAIN_MIMES.contains(&kind.as_str()) && !held_text.is_empty() {
                            let bytes = Arc::clone(&held_text);

                            let _ = thread::Builder::new()
                                .name("vde-phones-clip-out".to_owned())
                                .spawn(move || write_bounded(into, &bytes));
                        }
                    }

                    FromTheClipboard::Over => return,
                }
            }
        }
    }
}

fn set_nonblocking(fd: rustix::fd::BorrowedFd<'_>) -> rustix::io::Result<()> {
    let flags = fcntl_getfl(fd)?;

    fcntl_setfl(fd, flags | OFlags::NONBLOCK)
}

fn read_bounded_utf8(fd: OwnedFd) -> Option<String> {
    let _ = set_nonblocking(fd.as_fd());

    let mut file = fs::File::from(fd);
    let mut out = Vec::new();
    let mut chunk = [0_u8; 8192];
    let deadline = Instant::now() + READ_TIMEOUT;

    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,

            Ok(count) => {
                if out.len() + count > LONGEST_CLIP {
                    return None;
                }

                out.extend_from_slice(&chunk[..count]);
            }

            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                let left = deadline.saturating_duration_since(Instant::now());

                if left.is_zero() {
                    return None;
                }

                let timeout = Timespec {
                    tv_sec: left.as_secs() as i64,
                    tv_nsec: i64::from(left.subsec_nanos()),
                };
                let mut fds = [PollFd::new(&file, PollFlags::IN)];

                if poll(&mut fds, Some(&timeout)).is_err() || fds[0].revents().is_empty() {
                    return None;
                }
            }

            Err(_) => return None,
        }
    }

    if out.is_empty() {
        return None;
    }

    String::from_utf8(out).ok()
}

fn write_bounded(fd: OwnedFd, bytes: &[u8]) {
    let _ = set_nonblocking(fd.as_fd());

    let mut file = fs::File::from(fd);
    let mut written = 0;
    let deadline = Instant::now() + WRITE_TIMEOUT;

    while written < bytes.len() {
        match file.write(&bytes[written..]) {
            Ok(0) => return,
            Ok(count) => written += count,

            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                let left = deadline.saturating_duration_since(Instant::now());

                if left.is_zero() {
                    return;
                }

                let timeout = Timespec {
                    tv_sec: left.as_secs() as i64,
                    tv_nsec: i64::from(left.subsec_nanos()),
                };
                let mut fds = [PollFd::new(&file, PollFlags::OUT)];

                if poll(&mut fds, Some(&timeout)).is_err() || fds[0].revents().is_empty() {
                    return;
                }
            }

            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SECRET_MIME, text_mime_to_share};

    #[test]
    fn passwords_and_files_are_never_shared_and_plain_text_prefers_utf8() {
        let plain = ["text/plain", "text/plain;charset=utf-8"].map(str::to_owned);
        let secret = ["text/plain;charset=utf-8", SECRET_MIME].map(str::to_owned);
        let files = ["text/plain", "text/uri-list"].map(str::to_owned);
        let image = ["image/png"].map(str::to_owned);

        assert_eq!(text_mime_to_share(&plain), Some("text/plain;charset=utf-8"));
        assert_eq!(text_mime_to_share(&secret), None);
        assert_eq!(text_mime_to_share(&files), None);
        assert_eq!(text_mime_to_share(&image), None);
    }
}

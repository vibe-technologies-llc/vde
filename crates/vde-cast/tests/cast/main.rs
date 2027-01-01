mod cards;
mod compositor;
mod patches;
mod waiting;

use std::{
    io::{BufRead, BufReader},
    os::fd::BorrowedFd,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use vde_stream::stand_ins::{Consumer, Daemon};

use crate::compositor::{Compositor, PART, SCREEN, SIZE, WINDOW};

const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug)]
pub enum What {
    Screen,
    Window,
    Region,
}

pub struct Film {
    child: Child,
    stdin: Option<ChildStdin>,
    passes_on: Option<JoinHandle<()>>,
    pub node: u32,
}

impl Film {
    pub fn of(daemon: &Daemon, compositor: &Compositor, what: What) -> Self {
        let (kind, name) = match what {
            What::Screen => ("screen", SCREEN),
            What::Window => ("window", WINDOW),
            What::Region => ("region", SCREEN),
        };
        let numbers = [
            SIZE.width,
            SIZE.height,
            PART.origin.x,
            PART.origin.y,
            PART.size.width,
            PART.size.height,
        ]
        .map(|number| number.to_string());
        let region = matches!(what, What::Region).then_some(numbers);

        let mut child = Command::new(env!("CARGO_BIN_EXE_vde-cast"))
            .args([kind, name])
            .args(region.into_iter().flatten())
            .env("WAYLAND_DISPLAY", compositor.socket())
            .env("PIPEWIRE_RUNTIME_DIR", daemon.folder())
            .env("XDG_RUNTIME_DIR", daemon.folder())
            .env_remove("WAYLAND_SOCKET")
            .env_remove("PIPEWIRE_REMOTE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let stdin = child.stdin.take();
        let told = BufReader::new(child.stdout.take().unwrap());
        let (says, said) = mpsc::channel();

        let passes_on = thread::spawn(move || {
            for line in told.lines().map_while(Result::ok) {
                let node = line.split(' ').next().and_then(|node| node.parse().ok());

                match node {
                    Some(node) => {
                        let _ = says.send(node);
                    }

                    None => eprintln!("{line}"),
                }
            }
        });

        let mut film = Self {
            child,
            stdin,
            passes_on: Some(passes_on),
            node: 0,
        };

        film.node = said.recv_timeout(PATIENCE).expect("vde-cast named no node");
        film
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        const TO_LEAVE_BY_ITSELF: Duration = Duration::from_secs(2);

        drop(self.stdin.take());

        let asked = Instant::now();

        while matches!(self.child.try_wait(), Ok(None)) && asked.elapsed() < TO_LEAVE_BY_ITSELF {
            thread::sleep(Duration::from_millis(5));
        }

        let _ = self.child.kill();
        let _ = self.child.wait();

        if let Some(passes_on) = self.passes_on.take() {
            let _ = passes_on.join();
        }
    }
}

pub fn until(viewer: &mut Consumer, what: &str, mut is_so: impl FnMut(&mut Consumer) -> bool) {
    let asked = Instant::now();

    while !is_so(viewer) {
        assert!(asked.elapsed() < PATIENCE, "waited too long for {what}");

        waits(viewer);
        viewer.look();
    }
}

pub fn waits(viewer: &Consumer) {
    let fds: Vec<BorrowedFd<'_>> = viewer.waits_on().collect();
    let mut polled: Vec<PollFd<'_>> = fds
        .iter()
        .map(|fd| PollFd::from_borrowed_fd(*fd, PollFlags::IN))
        .collect();
    let soon = Timespec {
        tv_sec: 0,
        tv_nsec: 2_000_000,
    };

    poll(&mut polled, Some(&soon)).unwrap();
}

pub fn joins(viewer: &mut Consumer, node: u32) {
    until(viewer, "both ends to be there", |viewer| {
        viewer.finds_both_ends(node)
    });
    viewer.watches(node);
    viewer.is_linked_to(node);
}

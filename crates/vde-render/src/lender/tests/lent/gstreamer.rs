use std::{
    env, fs,
    io::{IoSlice, Write},
    mem::MaybeUninit,
    os::{fd::BorrowedFd, unix::net::UnixStream},
    path::PathBuf,
    process::{self, Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
use vde_core::DmaBuf;

pub(super) const NEW_BUFFER: u32 = 0;
pub(super) const CAPS: u32 = 2;
pub(super) const END_OF_STREAM: u32 = 3;
pub(super) const LONG_ENOUGH: Duration = Duration::from_secs(20);

pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-lent-{}-{name}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    pub(super) fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) struct Running(Child);

impl Running {
    pub(super) fn of(command: &mut Command) -> Self {
        Self(command.stdin(Stdio::null()).spawn().unwrap())
    }

    pub(super) fn has_ended(&mut self) -> bool {
        self.0.try_wait().unwrap().is_some()
    }

    pub(super) fn has_succeeded(&mut self) -> bool {
        let until = Instant::now() + LONG_ENOUGH;

        while Instant::now() < until {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status.success();
            }

            thread::sleep(Duration::from_millis(10));
        }

        false
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) fn pipeline(elements: &[String]) -> Command {
    let mut command = Command::new("gst-launch-1.0");

    command.arg("-q").args(elements).stdout(Stdio::null());
    command
}

fn answers(program: &str, asked: &[&str]) -> bool {
    Command::new(program)
        .args(asked)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub(super) fn are_installed(elements: &[&str]) -> bool {
    answers("ffmpeg", &["-version"])
        && elements
            .iter()
            .all(|element| answers("gst-inspect-1.0", &["--exists", element]))
}

pub(super) fn named_layout(format: &str, modifier: u64) -> String {
    if modifier == DmaBuf::LINEAR {
        format.to_owned()
    } else {
        format!("{format}:{modifier:#018x}")
    }
}

pub(super) fn said(stream: &UnixStream, kind: u32, payload: &[u8], fds: &[BorrowedFd<'_>]) {
    let mut head = [0; 8];

    head[..4].copy_from_slice(&kind.to_ne_bytes());
    head[4..].copy_from_slice(&u32::try_from(payload.len()).unwrap().to_ne_bytes());

    let mut room = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];

    let mut beside = SendAncillaryBuffer::new(&mut room);

    if !fds.is_empty() {
        assert!(beside.push(SendAncillaryMessage::ScmRights(fds)));
    }

    let sent = sendmsg(
        stream,
        &[IoSlice::new(&head)],
        &mut beside,
        SendFlags::empty(),
    )
    .unwrap();

    assert_eq!(sent, head.len());

    (&*stream).write_all(payload).unwrap();
}

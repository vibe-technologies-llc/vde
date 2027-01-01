use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsFd, OwnedFd},
    path::PathBuf,
    sync::{Arc, mpsc::Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    io::Errno,
    pipe::{PipeFlags, pipe_with},
};
use vde_core::{path_of, without_percents};

use crate::{
    Clipboard, Waker,
    given::{ARE_CUT, FILES, FILES_AND_WHY, MADE_WHEN_ASKED, TEXT},
};

const MOST_BYTES: usize = 64 << 20;
const PIECE: usize = 1 << 16;
const LONGEST_SILENCE: Duration = Duration::from_secs(5);
const CHECK_EVERY: Duration = Duration::from_millis(50);

pub(crate) trait Bytes: Send + 'static {
    fn as_bytes(&self) -> &[u8];
}

impl Bytes for Arc<str> {
    fn as_bytes(&self) -> &[u8] {
        str::as_bytes(self)
    }
}

impl Bytes for Arc<[u8]> {
    fn as_bytes(&self) -> &[u8] {
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    pub most_bytes: usize,
    pub longest_silence: Duration,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            most_bytes: MOST_BYTES,
            longest_silence: LONGEST_SILENCE,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrived {
    pub from: Source,
    pub text: String,
    pub files: Vec<PathBuf>,
    pub are_cut: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Text,
    Files,
    FilesAndWhy,
}

#[derive(Debug)]
pub(crate) struct Reading {
    pub from: OwnedFd,
    pub are_cut: Option<OwnedFd>,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Pasted(Clipboard),
    Dropped { x: i32, y: i32 },
}

impl Reading {
    pub const fn of(from: OwnedFd, are_files: bool) -> Self {
        Self {
            from,
            are_cut: None,
            kind: if are_files { Kind::Files } else { Kind::Text },
        }
    }
}

pub(crate) fn preferred(offered: &[String]) -> Option<&str> {
    TEXT.iter()
        .find_map(|wanted| offered.iter().find(|offered| offered == wanted))
        .or_else(|| offered.iter().find(|offered| *offered == FILES))
        .map(String::as_str)
}

pub(crate) fn preferred_for_a_drop(offered: &[String]) -> Option<&str> {
    offered
        .iter()
        .find(|offered| *offered == FILES)
        .map(String::as_str)
        .or_else(|| preferred(offered))
}

pub(crate) fn preferred_for_files(offered: &[String]) -> Option<(&'static str, Kind)> {
    [(FILES_AND_WHY, Kind::FilesAndWhy), (FILES, Kind::Files)]
        .into_iter()
        .find(|(kind, _)| offered.iter().any(|offered| offered == kind))
}

pub(crate) fn says_whether_they_are_cut(offered: &[String]) -> bool {
    offered.iter().any(|kind| kind == ARE_CUT)
}

pub(crate) fn pipe() -> Option<(OwnedFd, OwnedFd)> {
    pipe_with(PipeFlags::CLOEXEC).ok()
}

pub(crate) fn patience_for(offered: &[String]) -> Bounds {
    const LONGEST_WAIT_FOR_MAKING: Duration = Duration::from_secs(60 * 60);

    if offered.iter().any(|kind| kind == MADE_WHEN_ASKED) {
        Bounds {
            longest_silence: LONGEST_WAIT_FOR_MAKING,
            ..Bounds::default()
        }
    } else {
        Bounds::default()
    }
}

pub(crate) fn send(bytes: impl Bytes, into: OwnedFd) {
    send_within(bytes, into, Bounds::default());
}

pub(crate) fn send_within(bytes: impl Bytes, into: OwnedFd, bounds: Bounds) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut left = bytes.as_bytes();
        let mut file = File::from(into);

        set_nonblocking(&file);

        while !left.is_empty() && is_ready(&file, PollFlags::OUT, bounds.longest_silence) {
            match file.write(&left[..left.len().min(PIECE)]) {
                Ok(0) => return,
                Ok(written) => left = &left[written..],
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                Err(_) => return,
            }
        }
    })
}

pub(crate) fn receive(
    reading: Reading,
    source: Source,
    arrived: Sender<Arrived>,
    waker: Waker,
    once_read: impl FnOnce(bool) + Send + 'static,
) {
    receive_within(
        reading,
        source,
        arrived,
        waker,
        Bounds::default(),
        once_read,
    );
}

pub(crate) fn receive_within(
    reading: Reading,
    source: Source,
    arrived: Sender<Arrived>,
    waker: Waker,
    bounds: Bounds,
    once_read: impl FnOnce(bool) + Send + 'static,
) -> JoinHandle<()> {
    thread::spawn(move || {
        #[derive(Clone, Copy)]
        enum Part {
            Main,
            AreCut,
        }

        let mut pipes = vec![(Part::Main, reading.from)];

        if let Some(are_cut) = reading.are_cut {
            pipes.push((Part::AreCut, are_cut));
        }

        let parts = all_of(pipes, bounds, || true);
        let mut bytes = None;
        let mut said_apart = false;

        for (part, content) in parts {
            match part {
                Part::Main => bytes = Some(content),
                Part::AreCut => said_apart = content.starts_with(b"1"),
            }
        }

        once_read(bytes.is_some());

        let whole = String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned();
        let (why, list) = match reading.kind {
            Kind::FilesAndWhy => whole.split_once('\n').unwrap_or_default(),
            Kind::Text | Kind::Files => ("", whole.as_str()),
        };
        let are_cut = said_apart || why.trim() == "cut";
        let are_files = reading.kind != Kind::Text;

        let files = if are_files {
            files_in(list)
        } else {
            Vec::new()
        };
        let text = match source {
            _ if !are_files => whole,
            Source::Pasted(_) => paths_in(list),
            Source::Dropped { .. } => format!("{} ", paths_in(list)),
        };

        if !text.is_empty() && text != " " {
            let _ = arrived.send(Arrived {
                from: source,
                text,
                files,
                are_cut,
            });
        }

        waker.wake();
    })
}

enum State {
    Open(File),
    Whole,
    Dropped,
}

struct Slot<K> {
    kind: K,
    bytes: Vec<u8>,
    state: State,
}

impl<K> Slot<K> {
    fn open(kind: K, from: OwnedFd) -> Self {
        let file = File::from(from);

        set_nonblocking(&file);

        Self {
            kind,
            bytes: Vec::new(),
            state: State::Open(file),
        }
    }

    fn drop_it(&mut self) {
        self.state = State::Dropped;
        self.bytes = Vec::new();
    }
}

pub(crate) fn all<K>(
    pipes: Vec<(K, OwnedFd)>,
    is_still_wanted: impl FnMut() -> bool,
) -> Vec<(K, Vec<u8>)> {
    all_of(pipes, Bounds::default(), is_still_wanted)
}

pub(crate) fn all_of<K>(
    pipes: Vec<(K, OwnedFd)>,
    bounds: Bounds,
    mut is_still_wanted: impl FnMut() -> bool,
) -> Vec<(K, Vec<u8>)> {
    let mut slots: Vec<Slot<K>> = pipes
        .into_iter()
        .map(|(kind, from)| Slot::open(kind, from))
        .collect();
    let mut piece = vec![0; PIECE];
    let mut last_heard = Instant::now();

    loop {
        if !is_still_wanted() {
            return Vec::new();
        }

        let open: Vec<usize> = slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| matches!(slot.state, State::Open(_)).then_some(index))
            .collect();

        if open.is_empty() {
            break;
        }

        let Some(left) = bounds.longest_silence.checked_sub(last_heard.elapsed()) else {
            break;
        };

        if left.is_zero() {
            break;
        }

        let wait = timespec(left.min(CHECK_EVERY));
        let mut poll_fds: Vec<PollFd<'_>> = open
            .iter()
            .filter_map(|&index| match &slots[index].state {
                State::Open(file) => Some(PollFd::from_borrowed_fd(file.as_fd(), PollFlags::IN)),
                State::Whole | State::Dropped => None,
            })
            .collect();

        let ready = match poll(&mut poll_fds, Some(&wait)) {
            Ok(ready) => ready,
            Err(Errno::INTR) => continue,
            Err(_) => break,
        };

        if ready == 0 {
            continue;
        }

        let events: Vec<(usize, PollFlags)> = open
            .iter()
            .zip(poll_fds.iter())
            .filter_map(|(&index, fd)| {
                let flags = fd.revents();

                (!flags.is_empty()).then_some((index, flags))
            })
            .collect();
        let mut heard = false;

        for (index, flags) in events {
            if flags.intersects(PollFlags::ERR | PollFlags::NVAL) {
                slots[index].drop_it();
                continue;
            }

            if !flags.intersects(PollFlags::IN | PollFlags::HUP) {
                continue;
            }

            let State::Open(file) = &mut slots[index].state else {
                continue;
            };

            match file.read(&mut piece) {
                Ok(0) => {
                    slots[index].state = State::Whole;
                    heard = true;
                }

                Ok(length) => {
                    slots[index].bytes.extend_from_slice(&piece[..length]);
                    trim_to_limit(&mut slots, bounds.most_bytes);
                    heard = true;
                }

                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}

                Err(_) => slots[index].drop_it(),
            }
        }

        if heard {
            last_heard = Instant::now();
        }
    }

    slots
        .into_iter()
        .filter_map(|slot| matches!(slot.state, State::Whole).then_some((slot.kind, slot.bytes)))
        .collect()
}

fn trim_to_limit<K>(slots: &mut [Slot<K>], most_bytes: usize) {
    let mut total: usize = slots.iter().map(|slot| slot.bytes.len()).sum();

    while total > most_bytes {
        let Some(largest) = slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| !matches!(slot.state, State::Dropped))
            .max_by_key(|(_, slot)| slot.bytes.len())
            .map(|(index, _)| index)
        else {
            break;
        };

        total -= slots[largest].bytes.len();
        slots[largest].drop_it();
    }
}

fn set_nonblocking(file: &File) {
    if let Ok(flags) = fcntl_getfl(file) {
        let _ = fcntl_setfl(file, flags | OFlags::NONBLOCK);
    }
}

fn timespec(duration: Duration) -> Timespec {
    Timespec {
        tv_sec: i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: duration.subsec_nanos().into(),
    }
}

fn is_ready(file: &File, wanted: PollFlags, longest_silence: Duration) -> bool {
    let longest = timespec(longest_silence);

    poll(
        &mut [PollFd::from_borrowed_fd(file.as_fd(), wanted)],
        Some(&longest),
    )
    .is_ok_and(|ready| ready > 0)
}

pub(crate) fn files_in(list: &str) -> Vec<PathBuf> {
    list.lines()
        .filter_map(|line| path_of(line.trim()))
        .collect()
}

pub(crate) fn paths_in(list: &str) -> String {
    list.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|address| match address.strip_prefix("file://") {
            Some(rest) => {
                let path = rest.find('/').map_or(rest, |start| &rest[start..]);

                quoted(&String::from_utf8_lossy(&without_percents(path)))
            }

            None => quoted(address),
        })
        .collect::<Vec<String>>()
        .join(" ")
}

fn quoted(path: &str) -> String {
    let is_plain = path
        .chars()
        .all(|letter| letter.is_alphanumeric() || "/._-+:@%,=~".contains(letter));

    if is_plain {
        path.to_owned()
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        io::{Read, Write},
        os::fd::OwnedFd,
        path::PathBuf,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc::channel,
        },
        thread,
        time::{Duration, Instant},
    };

    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    use super::{
        Arrived, Bounds, Kind, Reading, Source, all_of, paths_in, pipe, preferred, receive,
        receive_within, send, send_within,
    };
    use crate::{Clipboard, Waker};

    const SHORT: Bounds = Bounds {
        most_bytes: 128,
        longest_silence: Duration::from_millis(50),
    };

    fn text_from(from: OwnedFd) -> Reading {
        Reading {
            from,
            are_cut: None,
            kind: Kind::Text,
        }
    }

    fn is_woken(waker: &Waker) -> bool {
        let now = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };

        poll(
            &mut [PollFd::from_borrowed_fd(waker.fd(), PollFlags::IN)],
            Some(&now),
        )
        .is_ok_and(|ready| ready > 0)
    }

    #[test]
    fn text_goes_through_a_pipe_whole_though_it_does_not_fit_in_it() {
        let text = "mauve ".repeat(100_000);
        let (from, into) = pipe().unwrap();
        let (arrived, arriving) = channel();
        let source = Source::Pasted(Clipboard::Clipboard);

        send(Arc::<str>::from(text.as_str()), into);
        receive(
            text_from(from),
            source,
            arrived,
            Waker::new().unwrap(),
            |_| {},
        );

        assert_eq!(
            arriving.recv_timeout(Duration::from_secs(10)).unwrap(),
            Arrived {
                from: source,
                text,
                files: Vec::new(),
                are_cut: false,
            }
        );
    }

    #[test]
    fn files_become_paths_a_shell_reads_back() {
        assert_eq!(
            paths_in(
                "# from a file manager\r\nfile:///a/b%20c.txt\r\nfile://box/d\r\nfile:///it%27s\r\n"
            ),
            "'/a/b c.txt' /d '/it'\\''s'"
        );
    }

    #[test]
    fn files_let_go_of_leave_room_for_the_next_and_their_giver_is_told_once_they_are_read() {
        let (from, into) = pipe().unwrap();
        let (arrived, arriving) = channel();
        let (read, is_read) = channel();
        let source = Source::Dropped { x: 1, y: 2 };

        send(Arc::<str>::from("file:///a/b\r\n"), into);
        receive(
            Reading {
                from,
                are_cut: None,
                kind: Kind::Files,
            },
            source,
            arrived,
            Waker::new().unwrap(),
            move |is_whole| {
                read.send(is_whole).unwrap();
            },
        );

        let longest = Duration::from_secs(10);

        assert_eq!(
            arriving.recv_timeout(longest).unwrap(),
            Arrived {
                from: source,
                text: "/a/b ".to_owned(),
                files: vec![PathBuf::from("/a/b")],
                are_cut: false,
            }
        );
        assert_eq!(is_read.recv_timeout(longest), Ok(true));
    }

    #[test]
    fn files_that_were_cut_say_so_in_either_way() {
        let taken = |list: &str, apart: Option<&str>, kind| {
            let (from, into) = pipe().unwrap();
            let (arrived, arriving) = channel();
            let are_cut = apart.map(|said| {
                let (from, into) = pipe().unwrap();

                send(Arc::<str>::from(said), into);
                from
            });

            let reading = Reading {
                from,
                are_cut,
                kind,
            };
            let source = Source::Pasted(Clipboard::Clipboard);

            send(Arc::<str>::from(list), into);
            receive(reading, source, arrived, Waker::new().unwrap(), |_| {});

            let arrived = arriving.recv_timeout(Duration::from_secs(10)).unwrap();

            (arrived.files, arrived.are_cut)
        };
        let file = vec![PathBuf::from("/a")];

        assert_eq!(
            taken("cut\nfile:///a", None, Kind::FilesAndWhy),
            (file.clone(), true)
        );
        assert_eq!(
            taken("copy\nfile:///a", None, Kind::FilesAndWhy),
            (file.clone(), false)
        );
        assert_eq!(
            taken("file:///a\r\n", Some("1"), Kind::Files),
            (file.clone(), true)
        );
        assert_eq!(
            taken("file:///a\r\n", Some("0"), Kind::Files),
            (file, false)
        );
    }

    #[test]
    fn utf_8_is_preferred_and_a_picture_is_never_taken_for_text() {
        let offered = |kinds: &[&str]| {
            kinds
                .iter()
                .map(|kind| (*kind).to_owned())
                .collect::<Vec<String>>()
        };

        assert_eq!(
            preferred(&offered(&["STRING", "text/plain;charset=utf-8"])),
            Some("text/plain;charset=utf-8")
        );
        assert_eq!(preferred(&offered(&["image/png"])), None);
    }

    #[test]
    fn a_peer_that_falls_silent_pastes_nothing_half_sent_and_wakes_the_window() {
        let (from, into) = pipe().unwrap();
        let (arrived, arriving) = channel();
        let (read, is_read) = channel();
        let waker = Waker::new().unwrap();
        let mut peer = File::from(into);

        peer.write_all(b"half sent").unwrap();

        let worker = receive_within(
            text_from(from),
            Source::Pasted(Clipboard::Clipboard),
            arrived,
            waker.clone(),
            SHORT,
            move |is_whole| {
                read.send(is_whole).unwrap();
            },
        );

        worker.join().unwrap();
        drop(peer);

        assert!(arriving.try_recv().is_err());
        assert_eq!(is_read.try_recv(), Ok(false));
        assert!(is_woken(&waker));
    }

    #[test]
    fn a_peer_that_sends_more_than_the_limit_is_refused_and_wakes_the_window() {
        let (from, into) = pipe().unwrap();
        let (arrived, arriving) = channel();
        let (read, is_read) = channel();
        let waker = Waker::new().unwrap();
        let mut peer = File::from(into);

        peer.write_all(&[b'a'; SHORT.most_bytes + 1]).unwrap();

        let worker = receive_within(
            text_from(from),
            Source::Pasted(Clipboard::Clipboard),
            arrived,
            waker.clone(),
            SHORT,
            move |is_whole| {
                read.send(is_whole).unwrap();
            },
        );

        worker.join().unwrap();
        drop(peer);

        assert!(arriving.try_recv().is_err());
        assert_eq!(is_read.try_recv(), Ok(false));
        assert!(is_woken(&waker));
    }

    #[test]
    fn a_peer_that_hangs_up_at_once_pastes_nothing_and_wakes_the_window() {
        let (from, into) = pipe().unwrap();
        let (arrived, arriving) = channel();
        let (read, is_read) = channel();
        let waker = Waker::new().unwrap();

        drop(into);

        let worker = receive_within(
            text_from(from),
            Source::Pasted(Clipboard::Clipboard),
            arrived,
            waker.clone(),
            SHORT,
            move |is_whole| {
                read.send(is_whole).unwrap();
            },
        );

        worker.join().unwrap();

        assert!(arriving.try_recv().is_err());
        assert_eq!(is_read.try_recv(), Ok(true));
        assert!(is_woken(&waker));
    }

    #[test]
    fn a_peer_that_hangs_up_half_way_leaves_what_arrived_and_ends_cleanly() {
        let (from, into) = pipe().unwrap();
        let (arrived, arriving) = channel();
        let (read, is_read) = channel();
        let waker = Waker::new().unwrap();
        let source = Source::Pasted(Clipboard::Clipboard);
        let mut peer = File::from(into);

        peer.write_all(b"half").unwrap();
        drop(peer);

        let worker = receive_within(
            text_from(from),
            source,
            arrived,
            waker.clone(),
            SHORT,
            move |is_whole| {
                read.send(is_whole).unwrap();
            },
        );

        worker.join().unwrap();

        assert_eq!(
            arriving.try_recv(),
            Ok(Arrived {
                from: source,
                text: "half".to_owned(),
                files: Vec::new(),
                are_cut: false,
            })
        );
        assert_eq!(is_read.try_recv(), Ok(true));
        assert!(is_woken(&waker));
    }

    #[test]
    fn sending_to_a_peer_that_never_reads_gives_up_instead_of_hanging() {
        let (from, into) = pipe().unwrap();
        let payload: Arc<str> = Arc::from("x".repeat(256 << 10));
        let started = Instant::now();

        let worker = send_within(payload, into, SHORT);

        worker.join().unwrap();
        drop(from);

        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn sending_to_a_peer_that_reads_a_little_and_stops_gives_up_instead_of_hanging() {
        let (from, into) = pipe().unwrap();
        let payload: Arc<str> = Arc::from("x".repeat(256 << 10));
        let mut reader = File::from(from);
        let started = Instant::now();

        let worker = send_within(payload, into, SHORT);
        let mut tiny = [0_u8; 64];

        let _ = reader.read(&mut tiny);

        worker.join().unwrap();
        drop(reader);

        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn sending_to_a_peer_that_closes_ends_the_thread() {
        let (from, into) = pipe().unwrap();
        let payload: Arc<str> = Arc::from("x".repeat(256 << 10));

        drop(from);

        let worker = send_within(payload, into, SHORT);

        worker.join().unwrap();
    }

    #[test]
    fn kinds_written_in_reverse_from_one_thread_arrive_whole_and_in_the_order_offered() {
        let first = vec![b'a'; 96 << 10];
        let second = vec![b'b'; 96 << 10];
        let third = vec![b'c'; 96 << 10];
        let (from_first, into_first) = pipe().unwrap();
        let (from_second, into_second) = pipe().unwrap();
        let (from_third, into_third) = pipe().unwrap();

        let expected = vec![
            ("first", first.clone()),
            ("second", second.clone()),
            ("third", third.clone()),
        ];

        let writer = thread::spawn(move || {
            for (into, bytes) in [
                (into_third, third),
                (into_second, second),
                (into_first, first),
            ] {
                let mut file = File::from(into);

                let _ = file.write_all(&bytes);
            }
        });

        let bounds = Bounds {
            most_bytes: 1 << 20,
            longest_silence: Duration::from_millis(100),
        };
        let arrived = all_of(
            vec![
                ("first", from_first),
                ("second", from_second),
                ("third", from_third),
            ],
            bounds,
            || true,
        );

        writer.join().unwrap();

        assert_eq!(arrived, expected);
    }

    #[test]
    fn a_silent_pipe_costs_only_itself() {
        let (from_silent, into_silent) = pipe().unwrap();
        let (from_spoken, into_spoken) = pipe().unwrap();

        File::from(into_spoken).write_all(b"here").unwrap();

        let arrived = all_of(
            vec![("silent", from_silent), ("spoken", from_spoken)],
            SHORT,
            || true,
        );

        drop(into_silent);

        assert_eq!(arrived, vec![("spoken", b"here".to_vec())]);
    }

    #[test]
    fn a_pipe_that_never_ends_but_trickles_does_not_hold_the_others_back() {
        let (from_trickle, into_trickle) = pipe().unwrap();
        let (from_done, into_done) = pipe().unwrap();
        let done_bytes = vec![b'd'; 96 << 10];
        let done_written = Arc::new(AtomicBool::new(false));
        let finished_while_trickling = Arc::new(AtomicBool::new(false));
        let done_flag = Arc::clone(&done_written);
        let saw_done = Arc::clone(&finished_while_trickling);
        let payload = done_bytes.clone();

        let trickler = thread::spawn(move || {
            let mut file = File::from(into_trickle);

            for _ in 0..20 {
                if done_flag.load(Ordering::Relaxed) {
                    saw_done.store(true, Ordering::Relaxed);
                    break;
                }

                if file.write_all(&[b't'; 16]).is_err() {
                    break;
                }

                thread::sleep(Duration::from_millis(10));
            }

            if saw_done.load(Ordering::Relaxed) {
                while file.write_all(&[b't'; 32 << 10]).is_ok() {}
            }
        });

        let done_flag = Arc::clone(&done_written);
        let finisher = thread::spawn(move || {
            let mut file = File::from(into_done);

            if file.write_all(&payload).is_ok() {
                drop(file);
                done_flag.store(true, Ordering::Relaxed);
            }
        });

        let bounds = Bounds {
            most_bytes: 200 << 10,
            longest_silence: Duration::from_millis(100),
        };
        let arrived = all_of(
            vec![("trickle", from_trickle), ("done", from_done)],
            bounds,
            || true,
        );

        trickler.join().unwrap();
        finisher.join().unwrap();

        assert!(finished_while_trickling.load(Ordering::Relaxed));
        assert_eq!(arrived, vec![("done", done_bytes)]);
    }

    #[test]
    fn over_the_limit_the_largest_kind_is_dropped_and_the_smaller_ones_stay() {
        let (from_first, into_first) = pipe().unwrap();
        let (from_large, into_large) = pipe().unwrap();
        let (from_second, into_second) = pipe().unwrap();
        let first = vec![b'a'; 40];
        let large = vec![b'b'; 90];
        let second = vec![b'c'; 40];

        File::from(into_first).write_all(&first).unwrap();
        File::from(into_large).write_all(&large).unwrap();
        File::from(into_second).write_all(&second).unwrap();

        let arrived = all_of(
            vec![
                ("first", from_first),
                ("large", from_large),
                ("second", from_second),
            ],
            SHORT,
            || true,
        );

        assert_eq!(arrived, vec![("first", first), ("second", second)]);
    }

    #[test]
    fn a_newer_copy_ends_the_reading_at_once() {
        let (from, into) = pipe().unwrap();
        let wanted = Arc::new(AtomicBool::new(true));
        let stop = Arc::clone(&wanted);
        let started = Instant::now();

        let stopper = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            stop.store(false, Ordering::Relaxed);
        });

        let bounds = Bounds {
            most_bytes: 128,
            longest_silence: Duration::from_secs(5),
        };
        let arrived = all_of(vec![("slow", from)], bounds, || {
            wanted.load(Ordering::Relaxed)
        });

        stopper.join().unwrap();
        drop(into);

        assert!(arrived.is_empty());
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn pasting_files_and_cut_mark_written_in_reverse_order_from_one_thread_keeps_both() {
        let (from, into) = pipe().unwrap();
        let (from_cut, into_cut) = pipe().unwrap();
        let (arrived, arriving) = channel();
        let (read, is_read) = channel();
        let list = "file:///a/file.txt\r\n".repeat(5_000);
        let list_for_writer = list.clone();

        let writer = thread::spawn(move || {
            let _ = File::from(into).write_all(list_for_writer.as_bytes());
            let _ = File::from(into_cut).write_all(b"1");
        });

        let bounds = Bounds {
            most_bytes: 1 << 20,
            longest_silence: Duration::from_millis(100),
        };
        let worker = receive_within(
            Reading {
                from,
                are_cut: Some(from_cut),
                kind: Kind::Files,
            },
            Source::Pasted(Clipboard::Clipboard),
            arrived,
            Waker::new().unwrap(),
            bounds,
            move |is_whole| {
                read.send(is_whole).unwrap();
            },
        );

        worker.join().unwrap();
        writer.join().unwrap();

        let pasted = arriving.try_recv().unwrap();

        assert_eq!(is_read.try_recv(), Ok(true));
        assert!(pasted.are_cut);
        assert_eq!(pasted.files.len(), 5_000);
    }
}

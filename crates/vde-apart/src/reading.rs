use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io::{self, IoSlice, IoSliceMut, Read, Seek, Write},
    mem::MaybeUninit,
    ops::ControlFlow,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::{net::UnixStream, process::CommandExt},
    },
    process::{Command, ExitCode, Stdio},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
    io::Errno,
    net::{
        RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
        SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
    },
    process::{
        Pid, PidfdFlags, Resource, Rlimit, Signal, geteuid, pidfd_open, pidfd_send_signal,
        setrlimit,
    },
};
use zeroize::Zeroizing;

use crate::{
    bounds::{Besides, is_shut_in},
    error::{Error, Result},
};

pub(crate) const NAMED: &str = "vde-reads";
const DONE: u32 = u32::MAX;
const FAILED: u32 = u32::MAX - 1;
const LARGEST_PART: u32 = 64 << 20;
const LARGEST_ASKED: u32 = 16 << 20;
const HEAD: usize = 8;
const HANDED_AT_ONCE: usize = 128;
const MOST_HANDED: u32 = 1024;

static STARTS: OnceLock<Box<dyn Fn(&'static str) -> Command + Send + Sync>> = OnceLock::new();
static AT_REST: Mutex<Vec<Hand>> = Mutex::new(Vec::new());

pub type Tells<'a> = dyn FnMut(&[u8]) -> io::Result<()> + 'a;
pub(crate) type Request = (Vec<File>, Zeroizing<Vec<u8>>);

#[derive(Debug)]
pub struct Reader {
    pub asked: &'static str,
    pub prepares: fn(),
    pub reads: fn(File, &[u8], &mut Tells<'_>) -> io::Result<()>,
    pub patience: Duration,
    pub seconds_of_work: u64,
    pub most_told: u64,
}

#[derive(Debug)]
pub(crate) struct Hand {
    of: &'static str,
    pub(crate) talk: UnixStream,
    process: OwnedFd,
}

enum Ended {
    Done,
    Failed,
    Enough,
}

struct Unheard {
    error: Error,
    is_worth_another_try: bool,
}

impl Drop for Hand {
    fn drop(&mut self) {
        self.ends();
    }
}

impl Hand {
    pub(crate) fn begins(of: &'static str, mut program: Command, out: Stdio) -> io::Result<Self> {
        const NOBODY: u32 = 65_534;

        let (talk, theirs) = UnixStream::pair()?;

        if geteuid().is_root() {
            program.uid(NOBODY).gid(NOBODY);
        }

        let mut child = program
            .env_clear()
            .current_dir("/")
            .stdin(OwnedFd::from(theirs))
            .stdout(out)
            .stderr(Stdio::null())
            .spawn()?;

        let process = pidfd_open(Pid::from_child(&child), PidfdFlags::empty());

        if process.is_err() {
            let _ = child.kill();
        }

        thread::spawn(move || child.wait());

        Ok(Self {
            of,
            talk,
            process: process?,
        })
    }

    pub(crate) fn ends(&self) {
        let _ = pidfd_send_signal(&self.process, Signal::KILL);
    }

    fn at_rest(of: &str) -> Option<Self> {
        let mut at_rest = AT_REST.lock();

        at_rest.retain(Self::is_there);

        let place = at_rest.iter().position(|hand| hand.of == of)?;

        Some(at_rest.swap_remove(place))
    }

    fn is_there(&self) -> bool {
        let now = Timespec::default();

        matches!(
            poll(&mut [PollFd::new(&self.process, PollFlags::IN)], Some(&now)),
            Ok(0)
        )
    }

    fn rests(self) {
        const MOST_AT_REST: usize = 4;

        let mut at_rest = AT_REST.lock();

        if at_rest.len() < MOST_AT_REST {
            at_rest.push(self);
        }
    }

    fn hears(
        &self,
        reader: &Reader,
        is_called_off: &dyn Fn() -> bool,
        heard: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> std::result::Result<Ended, Unheard> {
        let mut told = 0_u64;
        let mut part = Vec::new();

        loop {
            let until = Instant::now() + reader.patience;
            let is_first = told == 0;
            let broke = |error| Unheard {
                is_worth_another_try: is_first && matches!(error, Error::Broke { .. }),
                error,
            };
            let mut length = [0; 4];

            self.fills(&mut length, until, is_called_off)
                .map_err(broke)?;

            let length = u32::from_ne_bytes(length);

            match length {
                DONE => return Ok(Ended::Done),
                FAILED => return Ok(Ended::Failed),
                _ => {}
            }

            if length > LARGEST_PART {
                return Err(broke(Error::TooMuch {
                    most: LARGEST_PART.into(),
                }));
            }

            told += u64::from(length) + 4;

            if told > reader.most_told {
                return Err(broke(Error::TooMuch {
                    most: reader.most_told,
                }));
            }

            part.resize(length as usize, 0);
            self.fills(&mut part, until, is_called_off).map_err(broke)?;

            if heard(&part).is_break() {
                return Ok(Ended::Enough);
            }
        }
    }

    fn fills(
        &self,
        mut into: &mut [u8],
        until: Instant,
        is_called_off: &dyn Fn() -> bool,
    ) -> Result<()> {
        const UNTIL_LOOKED_WHETHER_WANTED: Duration = Duration::from_millis(100);

        let broke = |source| Error::Broke { source };

        while !into.is_empty() {
            if is_called_off() {
                return Err(Error::CalledOff);
            }

            let left = until.saturating_duration_since(Instant::now());

            if left.is_zero() {
                return Err(Error::Silent);
            }

            self.talk
                .set_read_timeout(Some(left.min(UNTIL_LOOKED_WHETHER_WANTED)))
                .map_err(broke)?;

            match (&self.talk).read(into) {
                Ok(0) => return Err(broke(io::ErrorKind::UnexpectedEof.into())),
                Ok(length) => into = &mut into[length..],

                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}

                Err(error) => return Err(broke(error)),
            }
        }

        Ok(())
    }
}

pub fn serves(readers: &[&'static Reader]) -> Option<ExitCode> {
    let asked = env::args_os().nth(1);
    let Some(reader) = readers
        .iter()
        .find(|reader| asked.as_deref() == Some(OsStr::new(reader.asked)))
    else {
        STARTS.get_or_init(|| Box::new(this_program));
        return None;
    };

    let served = io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .map_err(|source| Error::NotAnswered { source })
        .and_then(|talk| served_over(&File::from(talk), reader));

    Some(vde_core::outcome(NAMED, served))
}

pub fn served_over(talk: &File, reader: &Reader) -> Result<()> {
    let _ = fs::write("/proc/thread-self/comm", NAMED);

    (reader.prepares)();
    held_back(Some(reader.seconds_of_work), false)
        .map_err(|source| Error::NotLimited { source })?;
    is_shut_in(Besides::AskingAboutFiles)?;
    serve(talk, reader).map_err(|source| Error::NotAnswered { source })
}

pub fn read_shut_in(reader: &'static Reader, file: File, said: &[u8]) -> Result<Vec<Vec<u8>>> {
    let said = Zeroizing::new(said.to_vec());
    let reads = thread::spawn(move || {
        let mut parts = Vec::new();

        (reader.prepares)();
        is_shut_in(Besides::AskingAboutFiles)?;
        (reader.reads)(file, &said, &mut |part| {
            parts.push(part.to_vec());
            Ok(())
        })
        .map_err(|source| Error::Broke { source })?;

        Ok(parts)
    });

    reads.join().map_err(|_| Error::NotRead)?
}

pub fn read(
    reader: &'static Reader,
    file: &File,
    said: &[u8],
    is_called_off: &dyn Fn() -> bool,
    heard: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<()> {
    match STARTS.get() {
        Some(starts) => read_apart(starts, reader, file, said, is_called_off, heard),
        None => read_here(reader, file, said, is_called_off, heard),
    }
}

fn read_apart(
    starts: &dyn Fn(&'static str) -> Command,
    reader: &'static Reader,
    file: &File,
    said: &[u8],
    is_called_off: &dyn Fn() -> bool,
    heard: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<()> {
    let mut at_rest = Hand::at_rest(reader.asked);

    loop {
        let is_fresh = at_rest.is_none();
        let hand = match at_rest.take() {
            Some(hand) => hand,
            None => Hand::begins(reader.asked, starts(reader.asked), Stdio::null())
                .map_err(|source| Error::NotStarted { source })?,
        };
        let ended = asks(&hand.talk, &[file.as_fd()], said)
            .map_err(|source| Unheard {
                error: Error::Broke { source },
                is_worth_another_try: true,
            })
            .and_then(|()| hand.hears(reader, is_called_off, heard));

        match ended {
            Ok(Ended::Done) => {
                hand.rests();
                return Ok(());
            }

            Ok(Ended::Failed) => {
                hand.rests();
                return Err(Error::NotRead);
            }

            Ok(Ended::Enough) => return Ok(()),
            Err(unheard) if unheard.is_worth_another_try && !is_fresh => {}
            Err(unheard) => return Err(unheard.error),
        }
    }
}

fn read_here(
    reader: &Reader,
    file: &File,
    said: &[u8],
    is_called_off: &dyn Fn() -> bool,
    heard: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<()> {
    let file = file
        .try_clone()
        .map_err(|source| Error::NotStarted { source })?;
    let mut is_enough = false;

    let done = (reader.reads)(file, said, &mut |part| {
        is_enough = heard(part).is_break();

        if is_enough || is_called_off() {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    });

    if is_enough {
        Ok(())
    } else if is_called_off() {
        Err(Error::CalledOff)
    } else {
        done.map_err(|_| Error::NotRead)
    }
}

pub fn held(bytes: &[u8]) -> io::Result<File> {
    let mut held = File::from(memfd_create("what is read apart", MemfdFlags::CLOEXEC)?);

    held.write_all(bytes)?;
    held.rewind()?;
    Ok(held)
}

pub(crate) fn asks(mut talk: &UnixStream, files: &[BorrowedFd<'_>], said: &[u8]) -> io::Result<()> {
    let length = u32::try_from(said.len())
        .ok()
        .filter(|length| *length <= LARGEST_ASKED)
        .ok_or(io::ErrorKind::InvalidInput)?;
    let mut left = u32::try_from(files.len())
        .ok()
        .filter(|count| *count <= MOST_HANDED)
        .ok_or(io::ErrorKind::InvalidInput)?;

    for handed in files.chunks(HANDED_AT_ONCE) {
        left -= handed.len() as u32;
        hands(talk, handed, length, left)?;
    }

    talk.write_all(said)
}

fn hands(talk: &UnixStream, files: &[BorrowedFd<'_>], length: u32, left: u32) -> io::Result<()> {
    let mut head = [0; HEAD];
    let mut room = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(HANDED_AT_ONCE))];

    head[..4].copy_from_slice(&length.to_ne_bytes());
    head[4..].copy_from_slice(&left.to_ne_bytes());

    let mut beside = SendAncillaryBuffer::new(&mut room);

    beside.push(SendAncillaryMessage::ScmRights(files));

    let sent = sendmsg(
        talk,
        &[IoSlice::new(&head)],
        &mut beside,
        SendFlags::NOSIGNAL,
    )?;

    if sent == head.len() {
        Ok(())
    } else {
        Err(io::ErrorKind::WriteZero.into())
    }
}

pub(crate) fn this_program(asked: &'static str) -> Command {
    let mut program = Command::new("/proc/self/exe");

    program.arg0(NAMED).arg(asked);
    program
}

pub(crate) fn held_back(seconds_of_work: Option<u64>, may_write: bool) -> io::Result<()> {
    const MEMORY: u64 = 2 << 30;

    for (resource, most) in [
        (Resource::As, Some(MEMORY)),
        (Resource::Cpu, seconds_of_work),
        (Resource::Core, Some(0)),
        (Resource::Fsize, (!may_write).then_some(0)),
    ] {
        let Some(most) = most else {
            continue;
        };

        setrlimit(
            resource,
            Rlimit {
                current: Some(most),
                maximum: Some(most),
            },
        )?;
    }

    Ok(())
}

fn serve(mut talk: &File, reader: &Reader) -> io::Result<()> {
    const RESTS_FOR: Timespec = Timespec {
        tv_sec: 10,
        tv_nsec: 0,
    };

    loop {
        match poll(&mut [PollFd::new(talk, PollFlags::IN)], Some(&RESTS_FOR)) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(Errno::INTR) => continue,
            Err(errno) => return Err(errno.into()),
        }

        let Some((mut files, said)) = taken(talk)? else {
            return Ok(());
        };
        let file = files.pop().ok_or(io::ErrorKind::InvalidData)?;

        let done = (reader.reads)(file, &said, &mut |part| {
            let length = u32::try_from(part.len())
                .ok()
                .filter(|length| *length <= LARGEST_PART)
                .ok_or(io::ErrorKind::InvalidData)?;

            talk.write_all(&length.to_ne_bytes())?;
            talk.write_all(part)
        });

        let ending = if done.is_ok() { DONE } else { FAILED };

        talk.write_all(&ending.to_ne_bytes())?;
    }
}

pub(crate) fn taken(mut talk: &File) -> io::Result<Option<Request>> {
    let mut files = Vec::new();

    let length = loop {
        let Some((length, left)) = takes_what_is_handed(talk, &mut files)? else {
            return Ok(None);
        };

        if length > LARGEST_ASKED || files.len() + left as usize > MOST_HANDED as usize {
            return Err(io::ErrorKind::InvalidData.into());
        }

        if left == 0 {
            break length;
        }
    };
    let mut said = Zeroizing::new(vec![0; length as usize]);

    talk.read_exact(&mut said)?;

    if files.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }

    Ok(Some((files, said)))
}

fn takes_what_is_handed(mut talk: &File, files: &mut Vec<File>) -> io::Result<Option<(u32, u32)>> {
    let mut head = [0; HEAD];
    let mut room = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(HANDED_AT_ONCE))];

    let mut beside = RecvAncillaryBuffer::new(&mut room);

    let heard = recvmsg(
        talk,
        &mut [IoSliceMut::new(&mut head)],
        &mut beside,
        RecvFlags::CMSG_CLOEXEC,
    )?;

    files.extend(
        beside
            .drain()
            .filter_map(|message| match message {
                RecvAncillaryMessage::ScmRights(files) => Some(files.map(File::from)),
                _ => None,
            })
            .flatten(),
    );

    if heard.bytes == 0 {
        return Ok(None);
    }

    talk.read_exact(&mut head[heard.bytes..])?;

    let [one, two, three, four, rest @ ..] = head;

    Ok(Some((
        u32::from_ne_bytes([one, two, three, four]),
        u32::from_ne_bytes(rest),
    )))
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        fs::{self, File},
        io::{self, Read},
        net::TcpListener,
        ops::ControlFlow,
        os::{fd::AsFd, unix::net::UnixStream},
        process::{self, Command},
        thread,
        time::Duration,
    };

    use super::{Hand, Reader, Tells, read_apart, read_here, served_over};
    use crate::error::Error;

    const PATIENCE: Duration = Duration::from_secs(20);
    const ASKED_OF_A_TEST: &str = "--reads-for-a-test";

    static ECHO: Reader = Reader {
        asked: ASKED_OF_A_TEST,
        prepares: || {},
        reads: tries_everything,
        patience: PATIENCE,
        seconds_of_work: 60,
        most_told: 1 << 20,
    };

    fn tries_everything(mut file: File, said: &[u8], tells: &mut Tells<'_>) -> io::Result<()> {
        match said {
            b"read" => {
                let mut held = Vec::new();

                file.read_to_end(&mut held)?;
                tells(&held)
            }

            b"reach" => {
                let reached = [
                    File::open("/etc/passwd").is_ok(),
                    File::create("/dev/shm/vde-apart-escaped").is_ok(),
                    TcpListener::bind("127.0.0.1:0").is_ok(),
                    Command::new("/usr/bin/true").status().is_ok(),
                    UnixStream::pair().is_ok(),
                ];

                tells(&reached.map(u8::from))
            }

            b"fail" => Err(io::ErrorKind::InvalidData.into()),
            b"die" => process::abort(),

            b"sleep" => {
                thread::sleep(PATIENCE);
                Ok(())
            }

            _ => loop {
                tells(&[0; 4096])?;
            },
        }
    }

    #[test]
    #[ignore = "is the process that the tests read by, not a test"]
    fn reads_for_the_tests() {
        if rustix::net::sockopt::socket_type(io::stdin()).is_ok() {
            let talk = File::from(io::stdin().as_fd().try_clone_to_owned().unwrap());

            served_over(&talk, &ECHO).unwrap();
        }
    }

    fn by_this_test(_: &'static str) -> Command {
        let mut program = Command::new(env::current_exe().unwrap());

        program.args([
            "reading::tests::reads_for_the_tests",
            "--exact",
            "--ignored",
            "--nocapture",
        ]);
        program
    }

    fn held(name: &str, text: &str) -> File {
        let path = env::temp_dir().join(format!("vde-apart-{name}-{}", process::id()));

        fs::write(&path, text).unwrap();

        let file = File::options().read(true).write(true).open(&path).unwrap();

        fs::remove_file(path).unwrap();
        file
    }

    fn told(said: &[u8], file: &File) -> (crate::error::Result<()>, Vec<u8>) {
        let mut all = Vec::new();

        let read = read_apart(&by_this_test, &ECHO, file, said, &|| false, &mut |part| {
            all.extend_from_slice(part);
            ControlFlow::Continue(())
        });

        (read, all)
    }

    #[test]
    fn a_file_is_read_apart_and_the_same_process_reads_the_next_one() {
        for text in ["one", "another"] {
            let (read, all) = told(b"read", &held("same", text));

            read.unwrap();

            assert_eq!(all, text.as_bytes());
        }

        assert!(Hand::at_rest(ASKED_OF_A_TEST).is_some());
    }

    #[test]
    fn what_reads_reaches_nothing_but_the_file_it_was_given() {
        let (read, reached) = told(b"reach", &held("reach", "kept"));

        read.unwrap();

        assert_eq!(reached, [0; 5]);
    }

    #[test]
    fn a_reader_that_fails_dies_or_sleeps_is_told_of_and_takes_nobody_with_it() {
        let file = held("fails", "text");

        assert!(matches!(told(b"fail", &file).0, Err(Error::NotRead)));
        assert!(matches!(told(b"die", &file).0, Err(Error::Broke { .. })));
        assert!(matches!(
            told(b"flood", &file).0,
            Err(Error::TooMuch { .. })
        ));

        told(b"read", &held("after", "still")).0.unwrap();
    }

    #[test]
    fn what_nobody_wants_any_more_is_given_up() {
        let file = held("given-up", "text");
        let mut parts = 0;

        let read = read_apart(&by_this_test, &ECHO, &file, b"sleep", &|| true, &mut |_| {
            ControlFlow::Continue(())
        });

        assert!(matches!(read, Err(Error::CalledOff)));

        read_apart(
            &by_this_test,
            &ECHO,
            &file,
            b"flood",
            &|| false,
            &mut |_| {
                parts += 1;
                ControlFlow::Break(())
            },
        )
        .unwrap();

        assert_eq!(parts, 1);
    }

    #[test]
    fn a_program_that_reads_nothing_apart_reads_by_itself() {
        let mut all = Vec::new();

        read_here(
            &ECHO,
            &held("here", "text"),
            b"read",
            &|| false,
            &mut |part| {
                all.extend_from_slice(part);
                ControlFlow::Continue(())
            },
        )
        .unwrap();

        assert_eq!(all, b"text");
    }
}

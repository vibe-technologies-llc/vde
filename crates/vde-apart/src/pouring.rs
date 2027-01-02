use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
    process::{Command, ExitCode, Stdio},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    pipe::{PipeFlags, fcntl_setpipe_size, pipe_with},
};
use zeroize::Zeroizing;

use crate::{
    bounds::{Besides, is_shut_in},
    error::{Error, Result},
    reading::{Hand, NAMED, asks, held_back, taken, this_program},
};

const UNTIL_LOOKED_WHETHER_WANTED: Duration = Duration::from_millis(100);

static APART: OnceLock<Vec<&'static str>> = OnceLock::new();

#[derive(Debug)]
pub struct Pourer {
    pub asked: &'static str,
    pub prepares: fn(),
    pub pours: fn(Handed) -> io::Result<()>,
    pub patience: Duration,
}

#[derive(Debug)]
pub struct Handed {
    pub read: Vec<File>,
    pub goal: Option<File>,
    pub said: Zeroizing<Vec<u8>>,
    pub fed: File,
    pub out: File,
}

#[derive(Debug)]
enum Talk {
    Apart(Hand),
    Here(UnixStream),
}

#[derive(Debug)]
pub struct Poured {
    from: File,
    talk: Talk,
    patience: Duration,
}

impl Poured {
    pub fn read(&self, into: &mut [u8], is_called_off: &dyn Fn() -> bool) -> Result<usize> {
        loop {
            match (&self.from).read(into) {
                Ok(length) => return Ok(length),

                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    self.waits(is_called_off)?;
                }

                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(source) => return Err(Error::Broke { source }),
            }
        }
    }

    pub fn read_asleep(&self, into: &mut [u8], patience: Option<Duration>) -> Result<usize> {
        let until = patience.map(|patience| Instant::now() + patience);

        loop {
            match (&self.from).read(into) {
                Ok(length) => return Ok(length),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(source) => return Err(Error::Broke { source }),
            }

            let left = until.map(|until| until.saturating_duration_since(Instant::now()));

            if left.is_some_and(|left| left.is_zero()) {
                return Err(Error::Silent);
            }

            let wait = left.and_then(|left| Timespec::try_from(left).ok());

            match poll(&mut [PollFd::new(&self.from, PollFlags::IN)], wait.as_ref()) {
                Ok(_) | Err(Errno::INTR) => {}

                Err(errno) => {
                    return Err(Error::Broke {
                        source: errno.into(),
                    });
                }
            }
        }
    }

    pub fn ends(&self) {
        match &self.talk {
            Talk::Apart(hand) => hand.ends(),

            Talk::Here(talk) => {
                let _ = talk.shutdown(Shutdown::Both);
            }
        }
    }

    fn waits(&self, is_called_off: &dyn Fn() -> bool) -> Result<()> {
        ready(
            self.from.as_fd(),
            PollFlags::IN,
            self.patience,
            is_called_off,
        )
    }

    pub fn feeds(&self, mut bytes: &[u8], is_called_off: &dyn Fn() -> bool) -> Result<()> {
        let mut talk = match &self.talk {
            Talk::Apart(hand) => &hand.talk,
            Talk::Here(talk) => talk,
        };
        let broke = |source| Error::Broke { source };

        talk.set_write_timeout(Some(UNTIL_LOOKED_WHETHER_WANTED))
            .map_err(broke)?;

        while !bytes.is_empty() {
            ready(talk.as_fd(), PollFlags::OUT, self.patience, is_called_off)?;

            match talk.write(bytes) {
                Ok(0) => return Err(broke(io::ErrorKind::WriteZero.into())),
                Ok(length) => bytes = &bytes[length..],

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

pub fn pours(pourers: &[&'static Pourer]) -> Option<ExitCode> {
    let asked = env::args_os().nth(1);
    let Some(pourer) = pourers
        .iter()
        .find(|pourer| asked.as_deref() == Some(OsStr::new(pourer.asked)))
    else {
        APART.get_or_init(|| pourers.iter().map(|pourer| pourer.asked).collect());
        return None;
    };

    let not_answered = |source| Error::NotAnswered { source };
    let talk = io::stdin().as_fd().try_clone_to_owned();
    let out = io::stdout().as_fd().try_clone_to_owned();
    let served = talk
        .and_then(|talk| Ok((File::from(talk), File::from(out?))))
        .map_err(not_answered)
        .and_then(|(talk, out)| poured_over(talk, out, pourer));

    Some(vde_core::outcome(NAMED, served))
}

pub fn poured(
    pourer: &'static Pourer,
    read: &[File],
    goal: Option<&File>,
    said: &[u8],
) -> Result<Poured> {
    if APART.get().is_some_and(|all| all.contains(&pourer.asked)) {
        poured_apart(this_program, pourer, read, goal, said)
    } else {
        poured_by_a_thread(pourer, read, goal, said, false)
    }
}

pub fn poured_shut_in(
    pourer: &'static Pourer,
    read: &[File],
    goal: Option<&File>,
    said: &[u8],
) -> Result<Poured> {
    poured_by_a_thread(pourer, read, goal, said, true)
}

pub(crate) fn poured_apart(
    starts: impl Fn(&'static str) -> Command,
    pourer: &'static Pourer,
    read: &[File],
    goal: Option<&File>,
    said: &[u8],
) -> Result<Poured> {
    let not_started = |source| Error::NotStarted { source };
    let (from, out) = pipe().map_err(not_started)?;

    let hand =
        Hand::begins(pourer.asked, starts(pourer.asked), Stdio::from(out)).map_err(not_started)?;
    let files: Vec<BorrowedFd<'_>> = read.iter().chain(goal).map(AsFd::as_fd).collect();
    let mut asked = Zeroizing::new(Vec::with_capacity(said.len() + 1));

    asked.push(u8::from(goal.is_some()));
    asked.extend_from_slice(said);
    asks(&hand.talk, &files, &asked).map_err(|source| Error::Broke { source })?;

    Ok(Poured {
        from,
        talk: Talk::Apart(hand),
        patience: pourer.patience,
    })
}

fn poured_by_a_thread(
    pourer: &'static Pourer,
    read: &[File],
    goal: Option<&File>,
    said: &[u8],
    is_held: bool,
) -> Result<Poured> {
    let not_started = |source| Error::NotStarted { source };
    let (from, out) = pipe().map_err(not_started)?;
    let (talk, theirs) = UnixStream::pair().map_err(not_started)?;

    let handed = Handed {
        read: read
            .iter()
            .map(File::try_clone)
            .collect::<io::Result<_>>()
            .map_err(not_started)?,
        goal: goal.map(File::try_clone).transpose().map_err(not_started)?,
        said: Zeroizing::new(said.to_vec()),
        fed: File::from(std::os::fd::OwnedFd::from(theirs)),
        out,
    };

    thread::Builder::new()
        .spawn(move || {
            (pourer.prepares)();

            if !is_held || is_shut_in(Besides::AskingAboutFiles).is_ok() {
                let _ = (pourer.pours)(handed);
            }
        })
        .map_err(not_started)?;

    Ok(Poured {
        from,
        talk: Talk::Here(talk),
        patience: pourer.patience,
    })
}

fn pipe() -> io::Result<(File, File)> {
    const HELD_ON_THE_WAY: usize = 1 << 20;

    let (from, out) = pipe_with(PipeFlags::CLOEXEC)?;

    let _ = fcntl_setpipe_size(&out, HELD_ON_THE_WAY);

    rustix::io::ioctl_fionbio(&from, true)?;
    Ok((File::from(from), File::from(out)))
}

fn poured_over(talk: File, out: File, pourer: &Pourer) -> Result<()> {
    let _ = fs::write("/proc/thread-self/comm", NAMED);

    (pourer.prepares)();

    let not_answered = |source| Error::NotAnswered { source };
    let Some((mut read, mut said)) = taken(&talk).map_err(not_answered)? else {
        return Ok(());
    };
    let garbled = || not_answered(io::ErrorKind::InvalidData.into());

    if said.is_empty() {
        return Err(garbled());
    }

    let goal = match said.remove(0) {
        0 => None,
        _ => Some(read.pop().ok_or_else(garbled)?),
    };

    if read.is_empty() {
        return Err(garbled());
    }

    held_back(None, goal.is_some()).map_err(|source| Error::NotLimited { source })?;
    is_shut_in(Besides::AskingAboutFiles)?;
    (pourer.pours)(Handed {
        read,
        goal,
        said,
        fed: talk,
        out,
    })
    .map_err(not_answered)
}

fn ready(
    file: BorrowedFd<'_>,
    wanted: PollFlags,
    patience: Duration,
    is_called_off: &dyn Fn() -> bool,
) -> Result<()> {
    let until = Instant::now() + patience;

    loop {
        if is_called_off() {
            return Err(Error::CalledOff);
        }

        let left = until.saturating_duration_since(Instant::now());

        if left.is_zero() {
            return Err(Error::Silent);
        }

        let wait = Timespec::try_from(left.min(UNTIL_LOOKED_WHETHER_WANTED)).ok();

        match poll(&mut [PollFd::from_borrowed_fd(file, wanted)], wait.as_ref()) {
            Ok(0) | Err(Errno::INTR) => {}
            Ok(_) => return Ok(()),

            Err(errno) => {
                return Err(Error::Broke {
                    source: errno.into(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        fs::{self, File},
        io::{self, Read, Seek, Write},
        net::TcpListener,
        os::fd::AsFd,
        process::{self, Command},
        time::Duration,
    };

    use super::{Handed, Poured, Pourer, poured_apart, poured_over};
    use crate::{error::Error, reading::held};

    const MARKED: &[u8] = b"poured from here:";

    static POURS: Pourer = Pourer {
        asked: "--pours-for-a-test",
        prepares: || {},
        pours: tries_everything,
        patience: Duration::from_secs(5),
    };

    fn tries_everything(mut handed: Handed) -> io::Result<()> {
        match handed.said.as_slice() {
            b"read" => {
                for read in &mut handed.read {
                    io::copy(read, &mut handed.out)?;
                }

                Ok(())
            }

            b"reach" => {
                let reached = [
                    File::open("/etc/passwd").is_ok(),
                    File::create("/dev/shm/vde-apart-escaped").is_ok(),
                    TcpListener::bind("127.0.0.1:0").is_ok(),
                    Command::new("/usr/bin/true").status().is_ok(),
                    handed.read[0].write_all(b"changed").is_ok(),
                ];

                handed.out.write_all(&reached.map(u8::from))
            }

            b"write" => {
                let mut goal = handed.goal.ok_or(io::ErrorKind::NotFound)?;

                goal.write_all(b"written")?;
                handed.out.write_all(b"done")
            }

            b"die" => process::abort(),
            _ => handed.fed.read_exact(&mut [0]),
        }
    }

    #[test]
    #[ignore = "is the process that the tests pour by, not a test"]
    fn pours_for_the_tests() {
        if rustix::net::sockopt::socket_type(io::stdin()).is_ok() {
            let talk = File::from(io::stdin().as_fd().try_clone_to_owned().unwrap());
            let mut out = File::from(io::stdout().as_fd().try_clone_to_owned().unwrap());

            out.write_all(MARKED).unwrap();
            poured_over(talk, out, &POURS).unwrap();
            process::exit(0);
        }
    }

    fn by_this_test(_: &'static str) -> Command {
        let mut program = Command::new(env::current_exe().unwrap());

        program.args([
            "pouring::tests::pours_for_the_tests",
            "--exact",
            "--ignored",
            "--nocapture",
        ]);
        program
    }

    fn begun(said: &[u8], files: &[File], goal: Option<&File>) -> Poured {
        let poured = poured_apart(by_this_test, &POURS, files, goal, said).unwrap();
        let mut heard = Vec::new();

        while !heard.ends_with(MARKED) {
            let mut byte = [0];

            assert_eq!(poured.read(&mut byte, &|| false).unwrap(), 1);

            heard.push(byte[0]);
        }

        poured
    }

    fn all_of(poured: &Poured) -> Vec<u8> {
        let mut all = Vec::new();
        let mut piece = [0; 64];

        loop {
            match poured.read(&mut piece, &|| false).unwrap() {
                0 => return all,
                length => all.extend_from_slice(&piece[..length]),
            }
        }
    }

    #[test]
    fn a_process_pours_what_it_was_handed_and_writes_into_that_alone() {
        let file = [held(b"the contents").unwrap()];
        let mut goal = held(b"").unwrap();

        assert_eq!(all_of(&begun(b"read", &file, None)), b"the contents");
        assert_eq!(all_of(&begun(b"write", &file, Some(&goal))), b"done");

        let mut written = String::new();

        goal.rewind().unwrap();
        goal.read_to_string(&mut written).unwrap();

        assert_eq!(written, "written");
    }

    #[test]
    fn many_files_are_handed_over_in_their_order_with_the_one_to_write_into() {
        let files = || -> Vec<File> {
            (0..300)
                .map(|number| held(format!("{number} ").as_bytes()).unwrap())
                .collect()
        };
        let goal = held(b"").unwrap();
        let wanted: String = (0..300).map(|number| format!("{number} ")).collect();

        assert_eq!(all_of(&begun(b"read", &files(), None)), wanted.as_bytes());
        assert_eq!(
            all_of(&begun(b"read", &files(), Some(&goal))),
            wanted.as_bytes()
        );
    }

    #[test]
    fn what_pours_reaches_nothing_but_what_it_was_handed() {
        let path = env::temp_dir().join(format!("vde-apart-pours-{}", process::id()));

        fs::write(&path, "kept").unwrap();

        let file = [File::open(&path).unwrap()];

        assert_eq!(all_of(&begun(b"reach", &file, None)), [0; 5]);
        assert_eq!(fs::read(&path).unwrap(), b"kept");

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_process_that_dies_ends_its_stream_and_one_that_hangs_can_be_left() {
        let file = [held(b"").unwrap()];

        assert_eq!(all_of(&begun(b"die", &file, None)), b"");

        let hangs = begun(b"hang", &file, None);

        assert!(matches!(
            hangs.read(&mut [0], &|| true),
            Err(Error::CalledOff)
        ));
        assert!(matches!(
            hangs.read(&mut [0], &|| false),
            Err(Error::Silent)
        ));
    }
}

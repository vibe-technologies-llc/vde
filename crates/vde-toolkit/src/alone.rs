use std::{
    env, fs,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::{
        fs::OpenOptionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use rustix::{
    fs::{FlockOperation, Mode, fchmod, flock},
    io::Errno,
    net::{
        AddressFamily, SocketAddrUnix, SocketFlags, SocketType, bind, listen, socket_with,
        sockopt::socket_peercred,
    },
    process::geteuid,
};

const ENDS_WHAT_IS_SAID: char = '\0';
const IS_HEARD: u8 = 1;
const ANSWERS_WITHIN: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedAgain {
    pub said: String,
    pub token: Option<String>,
}

#[derive(Debug)]
pub struct Alone {
    listener: UnixListener,
    place: PathBuf,
    _lock: File,
}

#[derive(Debug)]
pub enum Started {
    Alone(Alone),
    Already,
}

impl AskedAgain {
    fn read(written: &str) -> Option<Self> {
        let (said, token) = written.split_once(ENDS_WHAT_IS_SAID)?;

        Some(Self {
            said: said.to_owned(),
            token: (!token.is_empty()).then(|| token.to_owned()),
        })
    }
}

impl Started {
    pub fn as_the_only(program: &str, said: &str) -> io::Result<Self> {
        let folder = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute())
            .ok_or(io::ErrorKind::NotFound)?;
        let display = env::var("WAYLAND_DISPLAY").unwrap_or_default();
        let display = display.rsplit('/').next().unwrap_or_default();
        let token = env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();

        Self::at(&folder.join(format!("{program}-{display}")), said, &token)
    }

    fn at(place: &Path, said: &str, token: &str) -> io::Result<Self> {
        const ONLY_THE_OWNER: u32 = 0o600;
        const TRIES: u32 = 40;
        const BETWEEN: Duration = Duration::from_millis(25);

        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(ONLY_THE_OWNER)
            .open(place.with_extension("lock"))?;
        let place = place.with_extension("socket");

        for _ in 0..TRIES {
            match flock(&lock, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => {
                    return Ok(Self::Alone(Alone {
                        listener: bound_for_the_same_person(&place)?,
                        place,
                        _lock: lock,
                    }));
                }

                Err(Errno::WOULDBLOCK) => {}
                Err(error) => return Err(error.into()),
            }

            if tell(&place, said, token).is_ok() {
                return Ok(Self::Already);
            }

            thread::sleep(BETWEEN);
        }

        Err(io::ErrorKind::TimedOut.into())
    }
}

impl Alone {
    pub fn hears(self, told: impl Fn(AskedAgain) -> bool + Send + 'static) {
        thread::spawn(move || {
            let Self {
                listener,
                place,
                _lock,
            } = self;

            for stream in listener.incoming().flatten() {
                let Ok(Some(asked)) = heard(&stream) else {
                    continue;
                };

                if !told(asked) {
                    break;
                }

                drop((&stream).write_all(&[IS_HEARD]));
            }

            drop(fs::remove_file(place));
        });
    }
}

pub fn bound_for_the_same_person(place: &Path) -> io::Result<UnixListener> {
    const MOST_WAITING: i32 = 128;

    if let Err(error) = fs::remove_file(place)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }

    let socket = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC,
        None,
    )?;

    fchmod(&socket, Mode::RUSR | Mode::WUSR)?;
    bind(&socket, &SocketAddrUnix::new(place)?)?;
    listen(&socket, MOST_WAITING)?;
    Ok(socket.into())
}

fn tell(place: &Path, said: &str, token: &str) -> io::Result<()> {
    let mut stream = UnixStream::connect(place)?;

    of_the_same_person(&stream)?;
    stream.set_read_timeout(Some(ANSWERS_WITHIN))?;
    stream.write_all(format!("{said}{ENDS_WHAT_IS_SAID}{token}").as_bytes())?;
    stream.shutdown(Shutdown::Write)?;
    stream.read_exact(&mut [0])
}

pub fn of_the_same_person(stream: &UnixStream) -> io::Result<()> {
    if socket_peercred(stream)?.uid == geteuid() {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

fn heard(stream: &UnixStream) -> io::Result<Option<AskedAgain>> {
    const MOST: u64 = 1 << 22;

    let mut written = String::new();

    of_the_same_person(stream)?;
    stream.set_read_timeout(Some(ANSWERS_WITHIN))?;
    stream.take(MOST).read_to_string(&mut written)?;
    Ok(AskedAgain::read(&written))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process, sync::mpsc::channel, time::Duration};

    use super::{AskedAgain, Started};

    #[test]
    fn what_is_started_twice_tells_the_first_what_was_asked_and_after_it_ended_is_the_first_itself()
    {
        const SOON: Duration = Duration::from_secs(5);

        let folder = env::temp_dir().join(format!("vde-toolkit-alone-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        let place = folder.join("settings");
        let Started::Alone(first) = Started::at(&place, "", "").unwrap() else {
            panic!("nobody else was there");
        };
        let (sender, asked) = channel();

        first.hears(move |again| sender.send(again).is_ok());

        let second = Started::at(&place, "Default programs", "token").unwrap();

        assert!(matches!(second, Started::Already));
        assert_eq!(
            asked.recv_timeout(SOON).unwrap(),
            AskedAgain {
                said: "Default programs".to_owned(),
                token: Some("token".to_owned()),
            }
        );

        drop(asked);

        assert!(matches!(
            Started::at(&place, "", "").unwrap(),
            Started::Alone(_)
        ));

        fs::remove_dir_all(&folder).unwrap();
    }
}

use std::{
    collections::HashMap,
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::Shutdown,
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::{Condvar, Mutex};
use vde_pty::{Origin, origin_of_peer};
use vde_toolkit::{Door, Post, bound_for_the_same_person, of_the_same_person};

use crate::{
    app::Message,
    errand::{Answer, Asker, Awaited, Does, Errand, Listed, Refusal, Told},
    error::{Error, Result},
    shell::Shell,
};

const ANSWERS_WITHIN: Duration = Duration::from_secs(5);

struct Room {
    number: u64,
    post: Post<Message>,
    door: Option<Door>,
}

#[derive(Default)]
pub struct Rooms {
    open: Mutex<Vec<Room>>,
    came: Condvar,
    next: AtomicU64,
    tickets: Mutex<HashMap<u64, Awaited>>,
}

pub struct Lodging {
    rooms: Arc<Rooms>,
    pub number: u64,
}

impl Rooms {
    pub fn lodges(self: &Arc<Self>, post: Post<Message>, door: Option<Door>) -> Lodging {
        let number = self.next.fetch_add(1, Ordering::Relaxed);

        self.open.lock().push(Room { number, post, door });
        self.came.notify_all();

        Lodging {
            rooms: Arc::clone(self),
            number,
        }
    }

    pub fn ticket_for(&self, awaited: Awaited) -> u64 {
        let ticket = self.next.fetch_add(1, Ordering::Relaxed);

        self.tickets.lock().insert(ticket, awaited);
        ticket
    }

    pub fn redeems(&self, ticket: u64) -> Option<Awaited> {
        self.tickets.lock().remove(&ticket)
    }

    fn hears(&self, stream: UnixStream) -> io::Result<()> {
        const MOST: u64 = 1 << 22;
        const SAID_WITHIN: Duration = Duration::from_millis(500);

        let mut said = String::new();

        of_the_same_person(&stream)?;
        stream.set_read_timeout(Some(SAID_WITHIN))?;
        (&stream).take(MOST).read_to_string(&mut said)?;

        let errand = Errand::heard(&said).ok_or(io::ErrorKind::InvalidData)?;
        let may_type = !matches!(errand.does, Does::Type { .. })
            || origin_of_peer(&stream, &Shell::origins()) == Origin::Outside;
        let asker = Asker::over(stream)?;

        if may_type {
            self.carries_out(errand, asker);
        } else {
            asker.hears(&Answer::Refused(Refusal::FromInside));
        }

        Ok(())
    }

    fn carries_out(&self, errand: Errand, asker: Asker) {
        let mut open = self.open.lock();

        if open.is_empty() {
            self.came.wait_for(&mut open, ANSWERS_WITHIN);
        }

        let Some(latest) = open.last() else {
            return;
        };

        if let Does::OpenAWindow(mut start) = errand.does {
            let waits = errand.waits;
            let ticket = self.ticket_for(Awaited { asker, waits });

            start.ticket = Some(ticket);

            let is_open = latest
                .door
                .as_ref()
                .is_some_and(|door| door.opens(start.said(), errand.token));

            if !is_open {
                self.redeems(ticket);
            }

            return;
        }

        let is_for_one = errand.tab().is_none() && errand.does != Does::List;
        let asked = if is_for_one {
            &open[open.len() - 1..]
        } else {
            &open[..]
        };
        let told = Told { errand, asker };

        for room in asked {
            room.post.send(Message::Asked(told.clone()));
        }
    }
}

impl Lodging {
    pub fn is_used(&self) {
        let mut open = self.rooms.open.lock();

        if let Some(place) = open.iter().position(|room| room.number == self.number) {
            let room = open.remove(place);

            open.push(room);
        }
    }
}

impl Drop for Lodging {
    fn drop(&mut self) {
        self.rooms
            .open
            .lock()
            .retain(|room| room.number != self.number);
    }
}

pub fn place() -> Option<PathBuf> {
    let folder = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)?;
    let display = env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let display = display.rsplit('/').next().unwrap_or_default();

    folder
        .is_absolute()
        .then(|| folder.join(format!("vde-terminal-{display}.asks")))
}

pub fn listens(place: &Path, rooms: Arc<Rooms>) -> io::Result<()> {
    const AFTER_A_FAULT: Duration = Duration::from_millis(200);

    let listener: UnixListener = bound_for_the_same_person(place)?;

    thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    if let Err(error) = rooms.hears(stream) {
                        eprintln!("vde-terminal: what was asked was not understood: {error}");
                    }
                }

                Err(_) => thread::sleep(AFTER_A_FAULT),
            }
        }
    });
    Ok(())
}

pub fn stops_listening(place: &Path) {
    let _ = fs::remove_file(place);
}

pub fn asks(place: &Path, errand: &Errand, out: impl Write) -> Result<ExitCode> {
    let told = |source| Error::NotAsked { source };

    let mut stream = UnixStream::connect(place).map_err(|source| match source.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => Error::NotRunning,
        _ => told(source),
    })?;

    of_the_same_person(&stream).map_err(told)?;
    stream
        .set_read_timeout(Some(ANSWERS_WITHIN))
        .map_err(told)?;
    stream.write_all(errand.said().as_bytes()).map_err(told)?;
    stream.shutdown(Shutdown::Write).map_err(told)?;
    answered(stream, errand, out)
}

pub fn answered(stream: UnixStream, errand: &Errand, mut out: impl Write) -> Result<ExitCode> {
    let told = |source| Error::NotAsked { source };
    let mut lines = BufReader::new(stream);
    let mut line = String::new();
    let mut is_heard = false;

    loop {
        line.clear();

        if lines.read_line(&mut line).map_err(told)? == 0 {
            break;
        }

        match Answer::heard(line.trim_end()).ok_or(Error::NotUnderstood)? {
            Answer::Listed(listed) => {
                writeln!(out, "{}", line_of(&listed)).map_err(told)?;
            }

            Answer::Opened { tab } => writeln!(out, "{tab}").map_err(told)?,
            Answer::Typed => {}

            Answer::Done(code) => {
                return Ok(code.map_or(ExitCode::FAILURE, |code| ExitCode::from(code as u8)));
            }

            Answer::Refused(refusal) => return Err(Error::Refused(Box::new(refusal))),
        }

        is_heard = true;

        if errand.waits {
            lines.get_ref().set_read_timeout(None).map_err(told)?;
        }
    }

    match errand.tab() {
        _ if is_heard && errand.waits => Err(Error::ClosedBefore),
        _ if is_heard => Ok(ExitCode::SUCCESS),
        Some(tab) => Err(Error::NoSuchTab { tab }),
        None => Err(Error::NoAnswer),
    }
}

fn line_of(listed: &Listed) -> String {
    let shown = if listed.is_shown { "shown" } else { "-" };
    let folder = listed
        .folder
        .as_ref()
        .map_or_else(|| "-".to_owned(), |folder| folder.display().to_string());

    [
        &listed.tab.to_string(),
        &listed.window.to_string(),
        shown,
        listed.running.as_deref().unwrap_or("-"),
        &folder,
        &listed.title,
    ]
    .map(vde_vt::laid_bare)
    .join("\t")
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        process,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    use vde_toolkit::{Offscreen, config::Settings, widgets::Measure};

    use super::{Errand, Result, Rooms, asks, listens};
    use crate::{app::Terminals, asked::Start, errand::Does, error::Error};

    struct Running {
        window: Offscreen<Terminals>,
        place: PathBuf,
    }

    impl Running {
        fn new(name: &str) -> Self {
            let place = env::temp_dir().join(format!("vde-asks-{name}-{}", process::id()));
            let rooms = Arc::new(Rooms::default());
            let start = Start {
                folder: Some("/usr".into()),
                command: ["/bin/sh", "-c", "read word"].map(Into::into).to_vec(),
                ..Start::default()
            };

            let mut window = Offscreen::of(
                Terminals::starting(start).lodged_in(&rooms, None),
                &Settings::default(),
                Measure::like(1.0, 8.0, 17.0),
            );

            window.hears_what_is_posted();
            listens(&place, rooms).unwrap();
            Self { window, place }
        }

        fn asked(&mut self, does: Does, waits: bool) -> (Result<String>, String) {
            const PATIENCE: Duration = Duration::from_secs(10);

            let errand = Errand {
                does,
                waits,
                token: None,
            };
            let place = self.place.clone();
            let is_over = Arc::new(AtomicBool::new(false));
            let over = Arc::clone(&is_over);
            let begun = Instant::now();

            let asking = thread::spawn(move || {
                let mut out = Vec::new();

                let outcome = asks(&place, &errand, &mut out).map(|code| format!("{code:?}"));

                over.store(true, Ordering::Release);
                (outcome, String::from_utf8(out).unwrap())
            });

            while !is_over.load(Ordering::Acquire) {
                assert!(begun.elapsed() < PATIENCE);

                self.window.hears_what_is_posted();
                thread::sleep(Duration::from_millis(2));
            }

            asking.join().unwrap()
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.place);
        }
    }

    fn code(code: u8) -> String {
        format!("{:?}", process::ExitCode::from(code))
    }

    #[test]
    fn a_tab_is_opened_with_the_surroundings_of_who_asks_and_its_end_is_told() {
        let mut running = Running::new("open");
        let start = Start {
            folder: Some("/usr/lib".into()),
            command: [
                "/bin/sh",
                "-c",
                "test \"$ASKED$PWD\" = it/usr/lib && exit 7",
            ]
            .map(Into::into)
            .to_vec(),
            environment: Some(vec![("ASKED".into(), "it".into())]),
            ticket: None,
            reaches: None,
            transfer: None,
        };
        let does = Does::OpenATab {
            beside: None,
            start,
        };

        let (outcome, said) = running.asked(does, true);

        assert_eq!(outcome.unwrap(), code(7));
        assert!(said.trim().parse::<u64>().is_ok(), "{said}");
    }

    #[test]
    fn what_cannot_be_started_is_told_to_who_asked() {
        let mut running = Running::new("missing");
        let does = Does::OpenATab {
            beside: None,
            start: Start {
                command: vec!["/nowhere/at-all".into()],
                ..Start::default()
            },
        };

        assert!(matches!(
            running.asked(does, false).0,
            Err(Error::Refused(_))
        ));
    }

    #[test]
    fn tabs_are_listed_and_one_that_is_not_there_is_named() {
        let mut running = Running::new("list");

        let tab = running.window.app().tabs.focused().id.number();
        let (outcome, said) = running.asked(Does::List, false);

        assert_eq!(outcome.unwrap(), code(0));
        assert_eq!(said, format!("{tab}\t0\tshown\t-\t/usr\tsh\n"));

        let nowhere = Does::Watch {
            tab: Some(u64::MAX),
        };

        assert!(matches!(
            running.asked(nowhere, true).0,
            Err(Error::NoSuchTab { tab: u64::MAX })
        ));
    }

    #[test]
    fn only_the_same_person_reaches_the_socket() {
        let running = Running::new("mode");
        let mode = fs::metadata(&running.place).unwrap().permissions().mode();

        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn without_a_running_terminal_it_is_said_so() {
        let nowhere = env::temp_dir().join("vde-asks-nowhere");
        let errand = Errand {
            does: Does::List,
            waits: false,
            token: None,
        };

        assert!(matches!(
            asks(&nowhere, &errand, Vec::new()),
            Err(Error::NotRunning)
        ));
    }
}

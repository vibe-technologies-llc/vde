use std::{
    env, fs,
    io::{self, BufReader, Read, Write},
    os::{
        fd::AsFd,
        unix::fs::{DirBuilderExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    process::ChildStdin,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    process::getuid,
};
use serde::{Deserialize, Serialize};
use vde_load::{Counted, Counting};

use crate::{
    error::Result,
    helper::{asked_once, hear, hear_secret, say, started_with},
    whole::{gone, written_whole},
};

const ALLOWED_IN: &str = "/etc/vde/network-of-apps";
const DISMISSED: i32 = 126;
const REFUSED: i32 = 127;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum TrafficTrouble {
    #[error("the password was not given")]
    Dismissed,
    #[error("this is not allowed")]
    NotAllowed,
    #[error("the helper could not be asked")]
    NoHelper,
    #[error("pkexec did not say who asks")]
    NobodyAsks,
    #[error("it was not turned on for the person who asks")]
    NotTurnedOn,
    #[error("the kernel did not count")]
    NotCounted,
    #[error("it could not be noted who may ask")]
    NotKept,
}

#[derive(Debug, Deserialize, Serialize)]
enum Said {
    Counted {
        since: Duration,
        sockets: Vec<[u64; 4]>,
    },
    Trouble(TrafficTrouble),
}

#[derive(Debug, Default)]
struct Heard {
    newest: Option<Counting>,
    trouble: Option<TrafficTrouble>,
}

#[derive(Debug)]
pub struct Traffic {
    heard: Arc<Mutex<Heard>>,
    _ends_with_this: ChildStdin,
}

impl Traffic {
    pub fn is_counted() -> std::result::Result<Self, TrafficTrouble> {
        let (mut child, into, from) =
            started_with("network").map_err(|_| TrafficTrouble::NoHelper)?;
        let heard = Arc::new(Mutex::new(Heard::default()));
        let hears = Arc::clone(&heard);

        thread::spawn(move || {
            let mut from = BufReader::new(from);

            while let Ok(said) = hear(&mut from) {
                hears.lock().takes(said);
            }

            let ended = child.wait().ok().and_then(|ended| ended.code());

            hears.lock().trouble.get_or_insert(match ended {
                Some(DISMISSED | REFUSED) => TrafficTrouble::NotAllowed,
                _ => TrafficTrouble::NoHelper,
            });
        });

        Ok(Self {
            heard,
            _ends_with_this: into,
        })
    }

    pub fn newest(&self) -> Option<Counting> {
        self.heard.lock().newest.take()
    }

    pub fn trouble(&self) -> Option<TrafficTrouble> {
        self.heard.lock().trouble
    }
}

impl Heard {
    fn takes(&mut self, said: Said) {
        match said {
            Said::Trouble(trouble) => self.trouble = Some(trouble),

            Said::Counted { since, sockets } => {
                self.newest = Some(Counting {
                    since,
                    sockets: sockets
                        .into_iter()
                        .map(|[group, socket, inward, outward]| Counted {
                            group,
                            socket,
                            inward,
                            outward,
                        })
                        .collect(),
                });
            }
        }
    }
}

pub fn may_count_traffic() -> bool {
    !cfg!(test) && is_allowed_in(Path::new(ALLOWED_IN), getuid().as_raw())
}

pub fn allows_traffic(is_allowed: bool) -> std::result::Result<(), TrafficTrouble> {
    match asked_once("network-access", is_allowed) {
        Ok((Ok(done), _)) => done,
        Ok((Err(_), Some(DISMISSED))) => Err(TrafficTrouble::Dismissed),
        Ok((Err(_), Some(REFUSED))) => Err(TrafficTrouble::NotAllowed),
        _ => Err(TrafficTrouble::NoHelper),
    }
}

pub fn serve_traffic_access(mut from: impl Read, mut into: impl Write) -> Result<()> {
    let is_allowed = hear_secret(&mut from)?;
    let done = the_person_who_asks().and_then(|person| {
        is_noted_in(Path::new(ALLOWED_IN), person, is_allowed).map_err(|_| TrafficTrouble::NotKept)
    });

    say(&mut into, &done)
}

pub fn serve_traffic<C>(
    from: impl AsFd,
    mut into: impl Write,
    counts_for: impl FnOnce(u32) -> std::result::Result<C, TrafficTrouble>,
) -> Result<()>
where
    C: FnMut() -> std::result::Result<Vec<Counted>, TrafficTrouble>,
{
    let begun = the_person_who_asks().and_then(|person| {
        if is_allowed_in(Path::new(ALLOWED_IN), person) {
            counts_for(person)
        } else {
            Err(TrafficTrouble::NotTurnedOn)
        }
    });

    match begun {
        Ok(counts) => tells(from, into, counts),
        Err(trouble) => say(&mut into, &Said::Trouble(trouble)),
    }
}

fn tells(
    from: impl AsFd,
    mut into: impl Write,
    mut counts: impl FnMut() -> std::result::Result<Vec<Counted>, TrafficTrouble>,
) -> Result<()> {
    const AT_FIRST: Duration = Duration::from_millis(250);
    const EVERY: Duration = Duration::from_secs(1);

    let begun = Instant::now();
    let mut next = begun + AT_FIRST;

    while is_still_listened_to(&from, next) {
        let said = match counts() {
            Ok(all) => Said::Counted {
                since: begun.elapsed(),
                sockets: all
                    .into_iter()
                    .map(|counted| {
                        [
                            counted.group,
                            counted.socket,
                            counted.inward,
                            counted.outward,
                        ]
                    })
                    .collect(),
            },

            Err(trouble) => return say(&mut into, &Said::Trouble(trouble)),
        };

        say(&mut into, &said)?;
        next = Instant::now() + EVERY;
    }

    Ok(())
}

fn is_still_listened_to(from: &impl AsFd, until: Instant) -> bool {
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let left = Timespec {
            tv_sec: left.as_secs().try_into().unwrap_or(i64::MAX),
            tv_nsec: left.subsec_nanos().into(),
        };

        match poll(&mut [PollFd::new(from, PollFlags::IN)], Some(&left)) {
            Ok(0) => return true,
            Err(Errno::INTR) => {}
            _ => return false,
        }
    }
}

fn the_person_who_asks() -> std::result::Result<u32, TrafficTrouble> {
    env::var("PKEXEC_UID")
        .ok()
        .and_then(|person| person.parse().ok())
        .ok_or(TrafficTrouble::NobodyAsks)
}

fn allowed_in(path: &Path) -> Vec<u32> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.parse().ok())
        .collect()
}

fn is_allowed_in(path: &Path, person: u32) -> bool {
    allowed_in(path).contains(&person)
}

fn is_noted_in(path: &Path, person: u32, is_allowed: bool) -> io::Result<()> {
    const ENTERED_BY_ALL: u32 = 0o755;

    let mut all = allowed_in(path);

    all.retain(|one| *one != person);

    if is_allowed {
        all.push(person);
    }

    if all.is_empty() {
        return gone(path);
    }

    let folder = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);

    if !folder.is_dir() {
        fs::DirBuilder::new().mode(ENTERED_BY_ALL).create(&folder)?;
        fs::set_permissions(&folder, fs::Permissions::from_mode(ENTERED_BY_ALL))?;
    }

    let text: String = all.iter().map(|person| format!("{person}\n")).collect();

    written_whole(path, &text)
}

#[cfg(test)]
mod tests {
    use std::{fs, io, os::unix::fs::PermissionsExt, thread, time::Duration};

    use vde_load::Counted;

    use super::{Heard, Said, TrafficTrouble, is_allowed_in, is_noted_in, tells};
    use crate::{helper::hear, scratch::Scratch};

    const COUNTED: Counted = Counted {
        group: 7,
        socket: 9,
        inward: 1_500,
        outward: 40,
    };

    #[test]
    fn who_may_ask_is_noted_one_by_one_and_forgotten_again() {
        let scratch = Scratch::new("traffic");
        let path = scratch.at("vde/network-of-apps");
        let notes = |person, is_allowed| is_noted_in(&path, person, is_allowed).unwrap();

        assert!(!is_allowed_in(&path, 1_000));

        notes(1_000, true);
        notes(1_000, true);
        notes(1_001, true);

        assert_eq!(fs::read_to_string(&path).unwrap(), "1000\n1001\n");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );

        notes(1_000, false);

        assert!(!is_allowed_in(&path, 1_000));
        assert!(is_allowed_in(&path, 1_001));
        assert!(!is_allowed_in(&path, 100));

        notes(1_001, false);

        assert!(!path.exists());
    }

    #[test]
    fn what_is_counted_is_told_until_the_one_who_listens_is_gone() {
        let (listens, asks) = io::pipe().unwrap();
        let (mut answers, says) = io::pipe().unwrap();

        let telling = thread::spawn(move || tells(listens, says, || Ok(vec![COUNTED])));
        let mut heard = Heard::default();

        heard.takes(hear(&mut answers).unwrap());

        let counting = heard.newest.take().unwrap();

        assert_eq!(counting.sockets, [COUNTED]);
        assert!(counting.since >= Duration::from_millis(250));

        drop(asks);

        telling.join().unwrap().unwrap();

        assert!(hear::<Said>(&mut answers).is_err());
    }

    #[test]
    fn a_word_from_who_listens_ends_it_as_none_is_expected() {
        use std::io::Write;

        let (listens, mut asks) = io::pipe().unwrap();

        asks.write_all(b"?").unwrap();

        tells(listens, io::sink(), || panic!("nothing is to be counted")).unwrap();
    }

    #[test]
    fn a_kernel_that_does_not_count_is_told_of_once() {
        let (listens, _asks) = io::pipe().unwrap();
        let (mut answers, says) = io::pipe().unwrap();

        tells(listens, says, || Err(TrafficTrouble::NotCounted)).unwrap();

        let mut heard = Heard::default();

        heard.takes(hear(&mut answers).unwrap());

        assert_eq!(heard.trouble, Some(TrafficTrouble::NotCounted));
        assert!(heard.newest.is_none());
    }
}

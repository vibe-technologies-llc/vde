use std::{
    collections::HashMap,
    ffi::OsStr,
    path::PathBuf,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use parking_lot::Mutex;
use vde_drives::{
    Abilities, Deed, Disk, Done, Drives, Error, Holds, Image, Job, Move, Part, Saved, Speed, Told,
    Watching,
};
use vde_status::{AskedOfOngoing, Heeded, Ongoing, TellsOngoing, Tidings};
use vde_toolkit::{Door, Post, Stay};
use vde_words::sized;

use crate::{
    app::Message,
    measured::{self, Tested},
    moves, naming, words,
};

const ITSELF: &str = "vde-disks";
const WORTH_SHOWING: Duration = Duration::from_millis(350);

pub static BENCH: LazyLock<Bench> = LazyLock::new(Bench::default);

#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub is_reached: bool,
    pub is_known: bool,
    pub disks: Vec<Disk>,
    pub jobs: Vec<Job>,
    pub used: HashMap<PathBuf, (u64, u64)>,
    pub abilities: Abilities,
}

#[derive(Clone, Debug)]
pub enum Errand {
    Does(Deed),
    SavesADisk(Box<Disk>, PathBuf),
    SavesAPart(Box<Part>, PathBuf),
    Writes(Box<Disk>, PathBuf, Image),
    Measures(Box<Disk>),
    Moves {
        disk: Box<Disk>,
        name: String,
        moving: Move,
    },
}

#[derive(Debug)]
pub enum Outcome {
    Did(Done),
    Saved(Saved, PathBuf),
    Written,
    Measured(Speed),
    Moved { unreadable: u64 },
    Failed(Error),
}

#[derive(Clone, Debug)]
pub struct Finished {
    pub errand: Errand,
    pub outcome: Arc<Outcome>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Underway {
    pub number: u64,
    pub disk: String,
    pub what: String,
    pub share: Option<f32>,
    pub told: Option<(u64, u64)>,
    pub left: Option<Duration>,
    pub can_be_stopped: bool,
    pub is_an_image_written: bool,
    pub pace: Arc<[(f32, f64)]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Phase {
    pub is_verifying: bool,
    pub share: f32,
    pub bytes: Option<(u64, u64)>,
}

struct Running {
    errand: Errand,
    shown: Underway,
    meter: Option<Arc<Meter>>,
    _stay: Option<Stay>,
}

#[derive(Default)]
pub struct Bench {
    held: Mutex<Held>,
    drives: Mutex<Option<Drives>>,
}

#[derive(Default)]
struct Held {
    windows: Vec<Post<Message>>,
    door: Option<Door>,
    seen: Arc<Seen>,
    running: Vec<Running>,
    begun: u64,
}

struct Meter {
    number: u64,
    is_stopped: AtomicBool,
    done: AtomicU64,
    whole: AtomicU64,
    begun: Instant,
    told_at: Mutex<Instant>,
    pace: Mutex<Pace>,
}

struct Pace {
    since: Instant,
    done: u64,
    all: Vec<(f32, f64)>,
}

impl Underway {
    const VERIFIES_FROM: f32 = 0.5;

    pub fn phase(&self) -> Phase {
        let share = self.share.unwrap_or_default();
        let is_verifying = share >= Self::VERIFIES_FROM;
        let begun = if is_verifying {
            Self::VERIFIES_FROM
        } else {
            0.0
        };

        Phase {
            share: ((share - begun) / Self::VERIFIES_FROM).clamp(0.0, 1.0),
            bytes: self.told.map(|(done, whole)| {
                let half = whole / 2;
                let before = if is_verifying { half.min(done) } else { 0 };

                ((done - before).min(half), half)
            }),
            is_verifying,
        }
    }

    pub fn pace_of_the_phase(&self) -> Vec<(f32, f64)> {
        let is_verifying = self.phase().is_verifying;
        let begun = if is_verifying {
            Self::VERIFIES_FROM
        } else {
            0.0
        };

        self.pace
            .iter()
            .filter(|(at, _)| (*at >= Self::VERIFIES_FROM) == is_verifying)
            .map(|(at, pace)| ((at - begun) / Self::VERIFIES_FROM, *pace))
            .collect()
    }

    pub fn shown_share(&self) -> Option<f32> {
        if self.is_an_image_written {
            Some(self.phase().share)
        } else {
            self.share
        }
    }
}

impl Errand {
    fn disk<'a>(&'a self, seen: &'a Seen) -> Option<&'a Disk> {
        match self {
            Self::SavesADisk(disk, _)
            | Self::Writes(disk, ..)
            | Self::Measures(disk)
            | Self::Moves { disk, .. } => Some(disk),
            Self::SavesAPart(part, _) => seen.disk_of(part),
            Self::Does(deed) => seen.disk_touched_by(deed),
        }
    }

    const fn is_ours(&self) -> bool {
        !matches!(self, Self::Does(_))
    }

    const fn can_be_stopped(&self) -> bool {
        match self {
            Self::Does(_) => false,
            Self::Moves { moving, .. } => moving.keeps_the_old_place_whole(),
            _ => true,
        }
    }

    const fn disk_it_empties(&self) -> Option<&Disk> {
        match self {
            Self::Writes(disk, ..)
            | Self::Does(Deed::Clear { disk, .. } | Deed::EraseItself(disk, _)) => Some(disk),
            _ => None,
        }
    }

    const fn is_told_of_without_a_window(&self) -> bool {
        matches!(
            self,
            Self::SavesADisk(..)
                | Self::SavesAPart(..)
                | Self::Writes(..)
                | Self::Moves { .. }
                | Self::Does(
                    Deed::Format(..)
                        | Deed::Make { .. }
                        | Deed::Clear { .. }
                        | Deed::EraseItself(..)
                        | Deed::Resize { .. }
                        | Deed::Check(_)
                        | Deed::Mend(_)
                )
        )
    }

    fn done(&self, watching: &Meter) -> Outcome {
        let done = match self {
            Self::Does(_) => return Outcome::Did(Done::Nothing),

            Self::SavesADisk(disk, into) => disk
                .save(into, watching)
                .map(|saved| Outcome::Saved(saved, into.clone())),

            Self::SavesAPart(part, into) => part
                .save(into, watching)
                .map(|saved| Outcome::Saved(saved, into.clone())),

            Self::Writes(disk, from, Image::WholeDrive) => {
                disk.write(from, watching).map(|()| Outcome::Written)
            }

            Self::Writes(disk, from, Image::Disc) => disk
                .fill_from_a_disc(from, watching)
                .map(|()| Outcome::Written),

            Self::Measures(disk) => disk
                .measure(&|speed| {
                    BENCH.tells(&Message::Measured(disk.id().to_owned(), speed.clone()));
                    !watching.is_stopped()
                })
                .map(Outcome::Measured),

            Self::Moves { disk, moving, .. } => disk
                .moves(moving, &|now| moves::notes(moving, now), watching)
                .map(|unreadable| Outcome::Moved { unreadable }),
        };

        done.unwrap_or_else(Outcome::Failed)
    }
}

impl Seen {
    pub fn disk(&self, id: &str) -> Option<&Disk> {
        self.disks.iter().find(|disk| disk.id() == id)
    }

    pub fn disk_of(&self, part: &Part) -> Option<&Disk> {
        self.disks
            .iter()
            .find(|disk| disk.parts().iter().any(|known| known.device == part.device))
    }

    fn disk_touched_by(&self, deed: &Deed) -> Option<&Disk> {
        match deed {
            Deed::Make { disk, .. } | Deed::Clear { disk, .. } => self.disk(disk.id()),

            Deed::TakeOut(disk)
            | Deed::EraseItself(disk, _)
            | Deed::LookAtTheHealth(disk)
            | Deed::Test { disk, .. }
            | Deed::StopTheTest(disk)
            | Deed::CloseTheImage(disk) => self.disk(disk.id()),

            Deed::Open(part)
            | Deed::Close(part)
            | Deed::Unlock(part, _)
            | Deed::Lock(part)
            | Deed::Format(part, _)
            | Deed::Remove(part)
            | Deed::Resize { part, .. }
            | Deed::Rename(part, _)
            | Deed::ChangePassphrase { part, .. }
            | Deed::BeginsAtStart(part, _)
            | Deed::Check(part)
            | Deed::Mend(part) => self.disk_of(part),

            Deed::OpenAnImage(_) | Deed::Stop(_) => None,
        }
    }

    fn learns_what_is_used(&mut self) {
        self.used = self
            .disks
            .iter()
            .flat_map(Disk::parts)
            .filter(|part| matches!(part.holds, Holds::Files(_)))
            .filter_map(|part| Some((part.device.clone(), part.used()?)))
            .collect();
    }
}

impl Meter {
    fn of(number: u64) -> Self {
        Self {
            number,
            is_stopped: AtomicBool::new(false),
            done: AtomicU64::new(0),
            whole: AtomicU64::new(0),
            begun: Instant::now(),
            told_at: Mutex::new(Instant::now()),
            pace: Mutex::new(Pace {
                since: Instant::now(),
                done: 0,
                all: Vec::new(),
            }),
        }
    }

    fn pace(&self) -> Option<Arc<[(f32, f64)]>> {
        const EVERY: Duration = Duration::from_millis(1000);

        let (done, whole) = self.told();
        let mut pace = self.pace.lock();

        let gone = pace.since.elapsed();

        if gone < EVERY || whole == 0 {
            return None;
        }

        let speed = done.saturating_sub(pace.done) as f64 / gone.as_secs_f64();

        pace.gains((done as f64 / whole as f64) as f32, speed);
        pace.since = Instant::now();
        pace.done = done;
        Some(Arc::from(pace.all.as_slice()))
    }

    fn told(&self) -> (u64, u64) {
        (
            self.done.load(Ordering::Relaxed),
            self.whole.load(Ordering::Relaxed),
        )
    }

    fn left(&self) -> Option<Duration> {
        const KNOWN_AFTER: Duration = Duration::from_secs(4);

        let gone = self.begun.elapsed();
        let (done, whole) = self.told();

        (gone >= KNOWN_AFTER && done > 0 && whole > done)
            .then(|| gone.mul_f64((whole - done) as f64 / done as f64))
    }
}

impl Pace {
    fn gains(&mut self, share: f32, speed: f64) {
        const MOST: usize = 160;

        self.all.push((share, speed));

        if self.all.len() > MOST {
            self.all = self
                .all
                .chunks(2)
                .map(|pair| {
                    let count = pair.len() as f64;
                    let speed = pair.iter().map(|(_, speed)| speed).sum::<f64>() / count;
                    let share = pair.iter().map(|(share, _)| share).sum::<f32>() / count as f32;

                    (share, speed)
                })
                .collect();
        }
    }
}

impl Watching for Meter {
    fn expect(&self, bytes: u64) {
        self.whole.fetch_add(bytes, Ordering::Relaxed);
    }

    fn advance(&self, bytes: u64) {
        const EVERY: Duration = Duration::from_millis(120);

        self.done.fetch_add(bytes, Ordering::Relaxed);

        let mut told_at = self.told_at.lock();

        if told_at.elapsed() >= EVERY {
            *told_at = Instant::now();
            drop(told_at);
            BENCH.goes_on(self);
        }
    }

    fn at(&self, _: &OsStr) {}

    fn is_stopped(&self) -> bool {
        self.is_stopped.load(Ordering::Relaxed)
    }
}

impl Bench {
    pub fn joined_by(&'static self, post: Post<Message>, door: Option<Door>) -> Arc<Seen> {
        if !cfg!(test) {
            self.drives
                .lock()
                .get_or_insert_with(|| Drives::watched(|told| BENCH.hears(told)));
        }

        let mut held = self.held.lock();

        post.send(Message::Underway(held.shown()));
        held.windows.push(post);
        held.door = door;
        Arc::clone(&held.seen)
    }

    pub fn reads_the_health_of(&self, disk: &Disk) {
        if let Some(drives) = &*self.drives.lock() {
            drives.reads_the_health_of(disk);
        }
    }

    pub fn begins(&'static self, errand: Errand) {
        let mut held = self.held.lock();

        held.begun += 1;

        let number = held.begun;
        let meter = errand.is_ours().then(|| Arc::new(Meter::of(number)));

        let shown = Underway {
            number,
            disk: errand
                .disk(&held.seen)
                .map(|disk| disk.id().to_owned())
                .unwrap_or_default(),
            what: naming::told_of_an_errand(&errand),
            share: None,
            told: None,
            left: None,
            can_be_stopped: errand.can_be_stopped(),
            is_an_image_written: matches!(errand, Errand::Writes(..)),
            pace: Arc::default(),
        };
        let stay = held.door.as_ref().and_then(Door::stays_without_a_window);

        held.running.push(Running {
            errand: errand.clone(),
            shown,
            meter: meter.clone(),
            _stay: stay,
        });
        drop(held);
        thread::spawn(move || {
            thread::sleep(WORTH_SHOWING);
            self.tells_what_goes_on();
        });

        match (errand, meter) {
            (Errand::Does(deed), _) => {
                if let Some(drives) = &*self.drives.lock() {
                    drives.does(number, deed);
                }
            }

            (errand, Some(meter)) => {
                thread::spawn(move || self.ends(number, errand.done(&meter)));
            }

            (_, None) => {}
        }
    }

    pub fn stops(&self, number: u64) {
        let held = self.held.lock();
        let Some(running) = held
            .running
            .iter()
            .find(|running| running.shown.number == number)
        else {
            return;
        };

        if let Some(meter) = &running.meter {
            meter.is_stopped.store(true, Ordering::Relaxed);
            return;
        }

        let job = held
            .seen
            .disk(&running.shown.disk)
            .and_then(|disk| held.seen.jobs.iter().find(|job| job.is_on(disk)))
            .filter(|job| job.can_be_stopped)
            .cloned();

        if let (Some(job), Some(drives)) = (job, &*self.drives.lock()) {
            drives.does(0, Deed::Stop(job));
        }
    }

    fn stops_all(&self) {
        let all: Vec<u64> = self
            .held
            .lock()
            .running
            .iter()
            .filter(|running| running.shown.can_be_stopped)
            .map(|running| running.shown.number)
            .collect();

        for number in all {
            self.stops(number);
        }
    }

    fn hears(&'static self, told: Told) -> bool {
        match told {
            Told::All { disks, jobs } => {
                let mut seen = Seen {
                    is_reached: true,
                    is_known: true,
                    disks,
                    jobs,
                    ..Seen::default()
                };

                seen.learns_what_is_used();
                self.held.lock().sees(seen);
                self.tells_what_is_seen();
                self.tells_what_goes_on();
            }

            Told::Can(abilities) => {
                let mut held = self.held.lock();

                held.seen = Arc::new(Seen {
                    abilities,
                    ..(*held.seen).clone()
                });
                drop(held);
                self.tells_what_is_seen();
            }

            Told::Done(number, done) => {
                self.ends(number, done.map_or_else(Outcome::Failed, Outcome::Did));
            }

            Told::Readings(disk, readings) => {
                self.tells(&Message::Readings(
                    disk.id().to_owned(),
                    readings.unwrap_or_default(),
                ));
            }

            Told::Lost => {
                let mut held = self.held.lock();

                let abilities = held.seen.abilities.clone();

                held.seen = Arc::new(Seen {
                    is_known: true,
                    abilities,
                    ..Seen::default()
                });

                let given_up: Vec<u64> = held
                    .running
                    .iter()
                    .filter(|running| running.meter.is_none())
                    .map(|running| running.shown.number)
                    .collect();

                drop(held);
                self.tells_what_is_seen();

                for number in given_up {
                    self.ends(number, Outcome::Failed(Error::Stopped));
                }
            }
        }

        true
    }

    fn goes_on(&self, meter: &Meter) {
        let mut held = self.held.lock();

        if let Some(running) = held
            .running
            .iter_mut()
            .find(|running| running.shown.number == meter.number)
        {
            let (done, whole) = meter.told();

            running.shown.told = (whole > 0).then_some((done, whole));
            running.shown.share =
                (whole > 0).then(|| (done as f64 / whole as f64).clamp(0.0, 1.0) as f32);
            running.shown.left = meter.left();

            if let Some(pace) = meter.pace() {
                running.shown.pace = pace;
            }
        }

        drop(held);
        self.tells_what_goes_on();
    }

    fn ends(&self, number: u64, outcome: Outcome) {
        let mut held = self.held.lock();

        let Some(place) = held
            .running
            .iter()
            .position(|running| running.shown.number == number)
        else {
            return;
        };
        let ended = held.running.remove(place);
        let door = held.door.clone();

        drop(held);

        if let Some(disk) = ended.errand.disk_it_empties()
            && !matches!(outcome, Outcome::Failed(_))
            && let Err(error) = moves::forgets_those_on(disk)
        {
            eprintln!("vde-disks: a move that no longer matters is still noted: {error}");
        }

        if let (Errand::Measures(disk), Outcome::Measured(speed)) = (&ended.errand, &outcome) {
            notes_the_speed(disk, speed);
        }

        if let Outcome::Failed(error) = &outcome {
            eprintln!("vde-disks: what was begun failed: {error}");
        }

        self.tells_what_goes_on();

        let finished = Finished {
            outcome: Arc::new(outcome),
            errand: ended.errand.clone(),
        };
        let is_heard = self.tells(&Message::Finished(finished.clone()));

        if is_heard || !finished.errand.is_told_of_without_a_window() {
            return;
        }

        if let Some((title, body)) = naming::told_of_the_end(&finished) {
            let tidings = Tidings {
                program: words::disks().to_owned(),
                icon: ITSELF.to_owned(),
                is_urgent: matches!(&*finished.outcome, Outcome::Failed(_)),
                does: vde_words::common::open().to_owned(),
                title,
                body,
            };

            tidings.told(ITSELF, move |heeded| {
                if let (Heeded::Pressed { token }, Some(door)) = (heeded, door) {
                    door.opens(String::new(), token);
                }

                drop(ended);
            });
        }
    }

    fn tells(&self, message: &Message) -> bool {
        let mut held = self.held.lock();

        held.windows.retain(|post| post.send(message.clone()));
        !held.windows.is_empty()
    }

    fn tells_what_is_seen(&self) {
        let seen = Arc::clone(&self.held.lock().seen);

        self.tells(&Message::Seen(seen));
    }

    fn tells_what_goes_on(&self) {
        static TELLS: LazyLock<TellsOngoing> = LazyLock::new(|| {
            TellsOngoing::heeding(|asked| match asked {
                AskedOfOngoing::Stop(number) => BENCH.stops(number),
                AskedOfOngoing::StopAll => BENCH.stops_all(),

                AskedOfOngoing::Show => {
                    let door = BENCH.held.lock().door.clone();

                    if let Some(door) = door {
                        door.opens(String::new(), None);
                    }
                }
            })
        });

        let shown = self.held.lock().shown();

        if !cfg!(test) {
            TELLS.goes_on(shown.iter().map(Ongoing::from).collect());
        }

        self.tells(&Message::Underway(shown));
    }
}

impl Held {
    fn shown(&self) -> Vec<Underway> {
        self.running
            .iter()
            .map(|running| running.shown.clone())
            .collect()
    }

    fn sees(&mut self, seen: Seen) {
        for running in self
            .running
            .iter_mut()
            .filter(|running| running.meter.is_none())
        {
            let job = seen
                .disk(&running.shown.disk)
                .and_then(|disk| seen.jobs.iter().find(|job| job.is_on(disk)));

            running.shown.share = job.and_then(|job| job.share);
            running.shown.left = job.and_then(|job| job.left);
            running.shown.can_be_stopped = job.is_some_and(|job| job.can_be_stopped);
        }

        self.seen = Arc::new(Seen {
            abilities: self.seen.abilities.clone(),
            ..seen
        });
    }
}

impl From<&Underway> for Ongoing {
    fn from(underway: &Underway) -> Self {
        let bytes = underway
            .told
            .map(|(done, whole)| words::done_of(sized(done), sized(whole)));

        Self {
            number: underway.number,
            program: ITSELF.to_owned(),
            what: underway.what.clone(),
            about: [bytes, underway.left.map(naming::told_left)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" \u{b7} "),
            share: underway.share,
            can_be_stopped: underway.can_be_stopped,
            ..Self::default()
        }
    }
}

fn notes_the_speed(disk: &Disk, speed: &Speed) {
    if cfg!(test) || speed.reads.is_empty() {
        return;
    }

    let tested = Tested {
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        speed: speed.clone(),
    };

    if let Err(error) = measured::keeps(disk, tested) {
        eprintln!("vde-disks: the speed of a drive is not kept: {error}");
    }
}

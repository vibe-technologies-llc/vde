use std::{
    ops::Range,
    os::unix::fs::FileExt,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use smol::{
    Task, Timer,
    channel::{Receiver, Sender},
    future::FutureExt,
};

use crate::{
    Address, Checksum, Clash, Connection, ConnectionState, Found, Garbled, Link, Reason, Source,
    Torrent, Via, WorkedPart,
    checksum::{Hasher, to_hex},
    disk::{CannotOpen, Journal, SMALL, Target, Version, forget_unfinished},
    http::{Arrived, Ask, Bit, Body, Client, Crew, Halt, Head, Manners, Place},
    names::{name_from_address, safe_name},
    parts::{Claim, Parts, Spans, Thief},
    progress::{Progress, Seen, Sight},
    throttle::Throttle,
};

const ROOM: usize = 256 * 1024;
const TICK: Duration = Duration::from_millis(250);
const NOTED_EVERY: Duration = Duration::from_secs(4);
const STANDS_STILL: Duration = Duration::from_secs(3);
const IS_SILENT: Duration = Duration::from_secs(30);
const MEASURED_EVERY: Duration = Duration::from_millis(50);
const LEAST_BY_HAND: u64 = 1024 * 1024;
const COMPARED: u64 = 4096;
const MOST_CHANGES: u32 = 3;
const MOST_STRIKES: u32 = 3;
const HANDS_AT_FIRST: u32 = 4;
const FIRST_PAUSE: Duration = Duration::from_millis(500);

pub(crate) struct Job {
    pub(crate) crew: Crew,
    pub(crate) client: Arc<Client>,
    pub(crate) manners: Arc<Manners>,
    pub(crate) link: Link,
    pub(crate) folder: PathBuf,
    pub(crate) name: Option<String>,
    pub(crate) kept: Option<PathBuf>,
    pub(crate) clash: Clash,
    pub(crate) checksum: Option<Checksum>,
    pub(crate) progress: Arc<Progress>,
    pub(crate) facts: Arc<Mutex<Facts>>,
    pub(crate) throttles: [Arc<Throttle>; 2],
    pub(crate) by_server: u32,
    pub(crate) by_download: u32,
    pub(crate) stop: Receiver<()>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Facts {
    pub(crate) path: Option<PathBuf>,
    pub(crate) came_from: Option<Address>,
    pub(crate) checksum: Option<Checksum>,
    pub(crate) matches: Option<bool>,
    pub(crate) torrent: Option<Torrent>,
}

#[derive(Clone, Debug)]
pub(crate) enum Outcome {
    Finished {
        path: PathBuf,
        is_settled: bool,
    },
    Stopped,
    NameTaken(PathBuf),
    NeedsSignIn {
        server: Address,
        realm: String,
        refused: bool,
    },
    Failed {
        reason: Reason,
        wait: Option<Duration>,
    },
}

struct Haul {
    job: Job,
    target: Target,
    parts: Mutex<Parts>,
    hands: Mutex<Vec<Hand>>,
    sources: Mutex<Vec<Mirror>>,
    begins_in: AtomicU64,
}

struct Mirror {
    address: Address,
    arrived_at: Option<Address>,
    version: Option<Version>,
    strikes: u32,
    most: u32,
    rests_until: Option<Instant>,
    is_dead: bool,
    speed: f64,
}

struct Hand {
    number: u32,
    mirror: usize,
    sight: Arc<HandSight>,
    seen_loaded: u64,
    moved_at: Instant,
    _task: Task<()>,
}

struct HandSight {
    connection: Mutex<Connection>,
    loaded: AtomicU64,
}

enum Ended {
    Stopped,
    Changed,
    WithoutRanges,
    Halt(Halt),
}

struct First {
    arrived: Arrived,
    mirror: usize,
    at: u64,
    end: Option<u64>,
    size: Option<u64>,
    in_parts: bool,
    given: Vec<u8>,
}

enum Judged {
    Goes(Box<First>),
    Empty,
    StartOver,
}

impl From<Halt> for Ended {
    fn from(halt: Halt) -> Self {
        Self::Halt(halt)
    }
}

impl From<Reason> for Ended {
    fn from(reason: Reason) -> Self {
        Self::Halt(reason.into())
    }
}

impl From<Halt> for Outcome {
    fn from(halt: Halt) -> Self {
        match halt {
            Halt::Failed { reason, wait } => Self::Failed {
                reason: *reason,
                wait,
            },
            Halt::NeedsSignIn {
                server,
                realm,
                refused,
            } => Self::NeedsSignIn {
                server,
                realm,
                refused,
            },
        }
    }
}

impl From<CannotOpen> for Outcome {
    fn from(cannot: CannotOpen) -> Self {
        match cannot {
            CannotOpen::Taken(path) => Self::NameTaken(path),
            CannotOpen::Reason(reason) => Self::Failed { reason, wait: None },
        }
    }
}

impl Mirror {
    const fn new(address: Address, most: u32) -> Self {
        Self {
            address,
            arrived_at: None,
            version: None,
            strikes: 0,
            most,
            rests_until: None,
            is_dead: false,
            speed: 0.0,
        }
    }

    fn target(&self) -> Address {
        self.arrived_at
            .clone()
            .unwrap_or_else(|| self.address.clone())
    }
}

pub(crate) async fn run(mut job: Job) -> Outcome {
    let mut recovered = job.kept.as_deref().and_then(|path| {
        let recovered = Journal::recover(path);

        if recovered.is_none() {
            forget_unfinished(path);
        }

        recovered
    });
    let mut single = false;
    let mut changes = 0;

    loop {
        let mut mirrors: Vec<Mirror> = std::iter::once(&job.link.address)
            .chain(job.link.trusted_mirrors())
            .map(|address| Mirror::new(address.clone(), job.by_server.max(1)))
            .collect();
        let stop = job.stop.clone();

        let asked = async { Some(ask_first(&job, &mut mirrors, recovered.as_ref(), single).await) }
            .or(async {
                let _ = stop.recv().await;

                None
            })
            .await;

        let first = match asked {
            None => return Outcome::Stopped,
            Some(Err(halt)) => return halt.into(),
            Some(Ok(Judged::Empty)) => return finish_empty(&job),

            Some(Ok(Judged::StartOver)) => {
                changes += 1;

                if let Some(recovered) = recovered.take() {
                    recovered.target.give_up();
                }

                if changes > MOST_CHANGES {
                    return Outcome::Failed {
                        reason: Reason::KeepsChanging,
                        wait: None,
                    };
                }

                continue;
            }

            Some(Ok(Judged::Goes(first))) => first,
        };

        let haul = match prepare(job, mirrors, &first, recovered.take()) {
            Ok(haul) => haul,
            Err(outcome) => return *outcome,
        };
        let (haul, journal) = haul;
        let haul = Arc::new(haul);

        haul.job.progress.show(haul.clone());

        let ended = match lead(&haul, *first, journal).await {
            Ok(followed) => return finish(&haul, followed).await,
            Err(ended) => ended,
        };

        match ended {
            Ended::Stopped => return Outcome::Stopped,
            Ended::Halt(halt) => return halt.into(),

            Ended::Changed | Ended::WithoutRanges => {
                haul.target.give_up();
                single |= matches!(ended, Ended::WithoutRanges);
                changes += 1;
                haul.job.progress.done.store(0, Ordering::Relaxed);

                if changes > MOST_CHANGES {
                    return Outcome::Failed {
                        reason: Reason::KeepsChanging,
                        wait: None,
                    };
                }

                job = haul.job.again(haul.target.path.clone());
            }
        }
    }
}

pub(crate) async fn inspect(client: &Client, manners: &Manners, link: Link) -> Result<Found, Halt> {
    let mut first_trouble = None;

    for address in std::iter::once(&link.address).chain(link.trusted_mirrors()) {
        let mut mirror = Mirror::new(address.clone(), 1);

        match ask_fresh(client, manners, link.size, &mut mirror, false).await {
            Ok(judged) => {
                let (name, size, can_go_on) = match &judged {
                    Judged::Goes(first) => (
                        first.arrived.head.name().unwrap_or_else(|| {
                            name_from_address(if first.arrived.address.path().ends_with('/') {
                                &link.address
                            } else {
                                &first.arrived.address
                            })
                        }),
                        first.size,
                        first.in_parts,
                    ),

                    Judged::Empty | Judged::StartOver => {
                        (name_from_address(&link.address), Some(0), false)
                    }
                };

                return Ok(Found {
                    name: link.name.clone().unwrap_or(name),
                    source: Source::Link(link.clone()),
                    size,
                    can_go_on,
                    files: Arc::default(),
                    people: 0,
                });
            }

            Err(halt) => {
                first_trouble.get_or_insert(halt);
            }
        }
    }

    Err(first_trouble.unwrap_or_else(|| Reason::NotThere { status: 404 }.into()))
}

pub(crate) fn status_reason(head: &Head) -> Halt {
    let status = head.status;
    let reason = match status {
        404 | 410 => Reason::NotThere { status },
        403 | 451 => Reason::NotAllowed { status },
        408 | 425 | 429 | 503 | 509 => Reason::ServerBusy { status },
        500..=599 => Reason::ServerTrouble { status },
        _ => Reason::UnexpectedStatus { status },
    };

    Halt::Failed {
        reason: Box::new(reason),
        wait: head.wait(),
    }
}

impl Job {
    fn again(&self, path: PathBuf) -> Self {
        Self {
            crew: self.crew.clone(),
            client: self.client.clone(),
            manners: self.manners.clone(),
            link: self.link.clone(),
            folder: self.folder.clone(),
            name: self.name.clone(),
            kept: Some(path),
            clash: self.clash,
            checksum: self.checksum.clone(),
            progress: self.progress.clone(),
            facts: self.facts.clone(),
            throttles: self.throttles.clone(),
            by_server: self.by_server,
            by_download: self.by_download,
            stop: self.stop.clone(),
        }
    }

    fn room(&self) -> usize {
        self.throttles
            .iter()
            .fold(ROOM, |most, throttle| throttle.bite(most))
    }
}

async fn ask_first(
    job: &Job,
    mirrors: &mut [Mirror],
    recovered: Option<&crate::disk::Recovered>,
    single: bool,
) -> Result<Judged, Halt> {
    let mut first_trouble = None;

    for (place, mirror) in mirrors.iter_mut().enumerate() {
        let asked = match recovered {
            Some(recovered) => ask_on(job, mirror, recovered).await,

            None => ask_fresh(&job.client, &job.manners, job.link.size, mirror, single).await,
        };

        match asked {
            Ok(Judged::Goes(mut first)) => {
                first.mirror = place;

                return Ok(Judged::Goes(first));
            }

            Ok(other) => return Ok(other),

            Err(halt) => {
                mirror.is_dead = true;
                first_trouble.get_or_insert(halt);
            }
        }
    }

    Err(first_trouble.unwrap_or_else(|| Reason::NotThere { status: 404 }.into()))
}

async fn ask_fresh(
    client: &Client,
    manners: &Manners,
    expected: Option<u64>,
    mirror: &mut Mirror,
    single: bool,
) -> Result<Judged, Halt> {
    let mut range = (!single).then_some((0, None));

    loop {
        let arrived = client
            .travel(
                Ask {
                    address: mirror.address.clone(),
                    range,
                    if_range: None,
                    apart: false,
                },
                manners,
            )
            .await?;
        let head = &arrived.head;
        let garbled = |what| Reason::Garbled {
            host: arrived.address.bare_host().to_owned(),
            what,
        };

        let length = head.length().map_err(garbled)?;
        let (size, in_parts) = match head.status {
            200..=205 => (length, false),

            206 => {
                let part = head
                    .part()
                    .filter(|part| {
                        part.start == 0
                            && part.size == Some(part.end)
                            && length.is_none_or(|length| length == part.end)
                    })
                    .filter(|_| range.is_some());

                let Some(part) = part else {
                    if range.take().is_none() {
                        return Err(garbled(Garbled::Part).into());
                    }

                    continue;
                };

                (part.size, true)
            }

            416 if range.is_some() => {
                if head.size_of_a_refused_range() == Some(0) {
                    return Ok(Judged::Empty);
                }

                range = None;
                continue;
            }

            _ => return Err(status_reason(head)),
        };

        if let (Some(expected), Some(found)) = (expected, size)
            && expected != found
        {
            return Err(Reason::LengthDiffers { expected, found }.into());
        }

        mirror.version = Some(Version::of(head));
        mirror.arrived_at = Some(arrived.address.clone());

        return Ok(Judged::Goes(Box::new(First {
            mirror: 0,
            at: 0,
            end: size,
            size,
            in_parts,
            given: Vec::new(),
            arrived,
        })));
    }
}

async fn ask_on(
    job: &Job,
    mirror: &mut Mirror,
    recovered: &crate::disk::Recovered,
) -> Result<Judged, Halt> {
    let size = recovered.journal.size();
    let parts = Parts::new(Some(size), recovered.done.clone());
    let Some(gap) = parts.first_gap() else {
        return ask_about_the_end(job, mirror, recovered).await;
    };
    let known = recovered.journal.version(&mirror.address).cloned();
    let condition = known.as_ref().and_then(Version::condition);

    let compared = if condition.is_some() {
        0
    } else {
        recovered
            .done
            .ranges()
            .iter()
            .rfind(|span| span.end == gap.start)
            .map_or(0, |span| (span.end - span.start).min(COMPARED))
    };
    let start = gap.start - compared;
    let mut arrived = job
        .client
        .travel(
            Ask {
                address: mirror.address.clone(),
                range: Some((start, Some(gap.end))),
                if_range: condition,
                apart: false,
            },
            &job.manners,
        )
        .await?;

    let version = Version::of(&arrived.head);

    match arrived.head.status {
        206 => {}
        200..=205 | 416 => return Ok(Judged::StartOver),
        _ => return Err(status_reason(&arrived.head)),
    }

    let fits = arrived.head.part().is_some_and(|part| {
        part.start == start && part.end == gap.end && part.size.is_none_or(|found| found == size)
    }) && known.is_none_or(|known| known.fits(&version));

    if !fits {
        return Ok(Judged::StartOver);
    }

    let mut given = Vec::new();

    if compared > 0 {
        let mut room = vec![0; 16 * 1024];
        let mut before = vec![0; compared as usize];

        while (given.len() as u64) < compared {
            match arrived.body.next(&mut room).await? {
                Bit::Filled(length) => given.extend_from_slice(&room[..length]),
                Bit::Given(bytes) => given.extend_from_slice(&bytes),
                Bit::End => return Ok(Judged::StartOver),
            }
        }

        let is_read = recovered
            .target
            .file
            .read_exact_at(&mut before, start)
            .is_ok();

        if !is_read || given[..compared as usize] != before {
            return Ok(Judged::StartOver);
        }

        given.drain(..compared as usize);
    }

    mirror.version = Some(version);
    mirror.arrived_at = Some(arrived.address.clone());

    Ok(Judged::Goes(Box::new(First {
        mirror: 0,
        at: gap.start,
        end: Some(gap.end),
        size: Some(size),
        in_parts: true,
        given,
        arrived,
    })))
}

async fn ask_about_the_end(
    job: &Job,
    mirror: &mut Mirror,
    recovered: &crate::disk::Recovered,
) -> Result<Judged, Halt> {
    let size = recovered.journal.size();
    let known = recovered.journal.version(&mirror.address).cloned();

    let arrived = job
        .client
        .travel(
            Ask {
                address: mirror.address.clone(),
                range: Some((size.saturating_sub(1), Some(size))),
                if_range: known.as_ref().and_then(Version::condition),
                apart: false,
            },
            &job.manners,
        )
        .await?;
    let version = Version::of(&arrived.head);

    if arrived.head.status != 206
        || arrived
            .head
            .part()
            .and_then(|part| part.size)
            .is_some_and(|found| found != size)
        || known.is_some_and(|known| !known.fits(&version))
    {
        return Ok(Judged::StartOver);
    }

    Ok(Judged::Goes(Box::new(First {
        mirror: 0,
        at: size,
        end: Some(size),
        size: Some(size),
        in_parts: true,
        given: Vec::new(),
        arrived,
    })))
}

fn wanted_path(job: &Job, head: Option<&Head>, arrived_at: &Address) -> PathBuf {
    if let Some(kept) = &job.kept {
        return kept.clone();
    }

    let name = job
        .name
        .clone()
        .or_else(|| job.link.name.as_deref().and_then(safe_name))
        .or_else(|| head.and_then(Head::name))
        .unwrap_or_else(|| {
            let bare = arrived_at.path().ends_with('/');

            name_from_address(if bare { &job.link.address } else { arrived_at })
        });

    job.folder.join(name)
}

fn finish_empty(job: &Job) -> Outcome {
    let wanted = wanted_path(job, None, &job.link.address);
    let target = match Target::open(&wanted, job.clash) {
        Ok(target) => target,
        Err(cannot) => return cannot.into(),
    };

    job.progress.set_size(Some(0));

    match target.finish(job.clash) {
        Ok(path) => Outcome::Finished {
            path,
            is_settled: false,
        },
        Err(reason) => Outcome::Failed { reason, wait: None },
    }
}

fn prepare(
    job: Job,
    mut mirrors: Vec<Mirror>,
    first: &First,
    recovered: Option<crate::disk::Recovered>,
) -> Result<(Haul, Option<Journal>), Box<Outcome>> {
    let failed = |reason| Box::new(Outcome::Failed { reason, wait: None });
    let head = &first.arrived.head;

    job.progress.set_size(first.size);
    job.progress
        .can_go_on
        .store(first.in_parts, Ordering::Relaxed);
    job.progress.is_loading.store(true, Ordering::Relaxed);

    if first.in_parts {
        for address in head.mirrors(&first.arrived.address) {
            if mirrors.iter().all(|mirror| mirror.address != address) {
                mirrors.push(Mirror::new(address, job.by_server.max(1)));
            }
        }
    }

    let (target, journal, done) = if let Some(recovered) = recovered {
        (recovered.target, Some(recovered.journal), recovered.done)
    } else {
        let wanted = wanted_path(&job, Some(head), &first.arrived.address);
        let target =
            Target::open(&wanted, job.clash).map_err(|cannot| Box::new(Outcome::from(cannot)))?;
        let journal = match first.size {
            Some(size) if size > SMALL => {
                let begun = target.make_room(size).and_then(|()| {
                    first
                        .in_parts
                        .then(|| {
                            let versions = mirrors
                                .iter()
                                .filter_map(|mirror| {
                                    Some((mirror.address.clone(), mirror.version.clone()?))
                                })
                                .collect();

                            Journal::begin(&target, size, versions, &Spans::default())
                        })
                        .transpose()
                });

                begun.map_err(|reason| {
                    target.give_up();

                    failed(reason)
                })?
            }

            _ => None,
        };

        (target, journal, Spans::default())
    };

    {
        let mut facts = job.facts.lock();

        facts.path = Some(target.path.clone());
        facts.came_from = Some(first.arrived.address.clone());
        facts.checksum = job
            .checksum
            .clone()
            .or_else(|| job.link.checksum.clone())
            .or_else(|| head.checksum().filter(|_| first.at == 0));
        facts.matches = None;
    }

    job.progress.done.store(done.total(), Ordering::Relaxed);

    Ok((
        Haul {
            target,
            parts: Mutex::new(Parts::new(first.size, done)),
            hands: Mutex::default(),
            sources: Mutex::new(mirrors),
            begins_in: AtomicU64::new(0),
            job,
        },
        journal,
    ))
}

struct Lead {
    told: Sender<(u32, Result<(), Ended>)>,
    next_hand: u32,
    wanted: u32,
    places: Vec<(u32, Option<Place>)>,
    best_speed: f64,
    grew_at: Instant,
    down_then: u64,
}

async fn lead(
    haul: &Arc<Haul>,
    mut first: First,
    journal: Option<Journal>,
) -> Result<Option<Followed>, Ended> {
    let (told, heard) = smol::channel::unbounded();
    let size = first.size.unwrap_or(u64::MAX);
    let left = size.saturating_sub(haul.job.progress.done.load(Ordering::Relaxed));
    let wanted = if first.in_parts {
        haul.most_hands()
            .min(haul.fewest_to_begin_with())
            .min(u32::try_from(left / LEAST_BY_HAND).unwrap_or(u32::MAX))
            .max(1)
    } else {
        1
    };
    let now = Instant::now();

    let mut lead = Lead {
        told,
        next_hand: 0,
        wanted,
        places: Vec::new(),
        best_speed: 0.0,
        grew_at: now,
        down_then: haul.job.progress.down.load(Ordering::Relaxed),
    };
    let mut keeper = Keeper::new(haul, journal);

    if !first.given.is_empty() {
        let given = std::mem::take(&mut first.given);

        haul.target.write(&given, first.at)?;
        haul.parts
            .lock()
            .take(u32::MAX, first.at..first.at + given.len() as u64);
        haul.parts
            .lock()
            .advance(u32::MAX, first.at + given.len() as u64);
        haul.parts.lock().release(u32::MAX);
        haul.job
            .progress
            .done
            .fetch_add(given.len() as u64, Ordering::Relaxed);
        first.at += given.len() as u64;
    }

    if first.end.is_none_or(|end| first.at < end) {
        lead.send_first(haul, first);
    }

    lead.fill(haul);

    let mut next_tick = now + TICK;

    let result = loop {
        if haul.parts.lock().is_whole() {
            break Ok(());
        }

        let event = async { heard.recv().await.ok() }
            .or(async {
                let _ = haul.job.stop.recv().await;

                Some((u32::MAX, Err(Ended::Stopped)))
            })
            .or(async {
                Timer::at(next_tick).await;

                None
            })
            .await;

        match event {
            Some((_, Err(Ended::Stopped))) => break Err(Ended::Stopped),

            Some((number, ended)) => {
                lead.places.retain(|(hand, _)| *hand != number);

                let mirror = haul.let_go(number);

                if let (Err(ended), Some(mirror)) = (ended, mirror)
                    && let Err(ended) = haul.strike(mirror, ended)
                {
                    break Err(ended);
                }
            }

            None => {
                let now = Instant::now();

                next_tick = now + TICK;

                if let Err(ended) = haul.look_after_hands(now) {
                    break Err(ended);
                }

                lead.grow(haul, now);

                if let Err(reason) = keeper.keep(haul, now).await {
                    break Err(reason.into());
                }
            }
        }

        lead.fill(haul);
    };

    haul.let_all_go();

    let closed = keeper.close(haul, result.is_ok()).await;

    result?;
    closed?;

    Ok(keeper.followed().await)
}

impl Lead {
    fn send_first(&mut self, haul: &Arc<Haul>, first: First) {
        let start = first.at;
        let asked_end = first.end.unwrap_or(u64::MAX);

        let length = asked_end - start;
        let end = if self.wanted > 1 {
            start + length.div_ceil(u64::from(self.wanted))
        } else {
            asked_end
        };
        let host = haul.sources.lock()[first.mirror].address.host().to_owned();

        haul.parts.lock().take(self.next_hand, start..end);
        self.send(
            haul,
            first.mirror,
            Some(Claim {
                start,
                end,
                instead_of: None,
            }),
            Some((first.arrived, asked_end)),
            haul.job.client.place(&host, None),
        );
    }

    fn send(
        &mut self,
        haul: &Arc<Haul>,
        mirror: usize,
        claim: Option<Claim>,
        begun: Option<(Arrived, u64)>,
        place: Option<Place>,
    ) {
        let number = self.next_hand;
        let sight = Arc::new(HandSight {
            connection: Mutex::new(Connection {
                host: haul.sources.lock()[mirror].target().bare_host().to_owned(),
                address: None,
                via: Via::Http1,
                encrypted: false,
                state: ConnectionState::Connecting,
                down: 0,
                up: 0,
                loaded: 0,
            }),
            loaded: AtomicU64::new(0),
        });

        self.next_hand += 1;
        self.places.push((number, place));

        let mut hands = haul.hands.lock();
        let worker = Worker {
            haul: haul.clone(),
            number,
            mirror,
            sight: sight.clone(),
            speed: None,
        };
        let told = self.told.clone();

        let task = haul.job.crew.spawn(async move {
            let ended = worker.work(claim, begun).await;
            let _ = told.send((number, ended)).await;
        });

        hands.push(Hand {
            number,
            mirror,
            sight,
            seen_loaded: 0,
            moved_at: Instant::now(),
            _task: task,
        });
    }

    fn fill(&mut self, haul: &Arc<Haul>) {
        loop {
            let busy = haul.hands.lock().len() as u32;

            if busy >= self.wanted {
                return;
            }

            let Some(mirror) = haul.free_mirror(Instant::now()) else {
                return;
            };
            let host = haul.sources.lock()[mirror].address.host().to_owned();
            let most = (busy > 0).then_some(haul.job.by_server);

            let Some(place) = haul.job.client.place(&host, most) else {
                return;
            };
            let claimed = haul.parts.lock().claim(Thief {
                hand: self.next_hand,
                speed: None,
                seconds_to_begin: haul.seconds_to_begin(),
                hands_to_come: u64::from(self.wanted - busy),
            });
            let Some(claim) = claimed else {
                return;
            };

            if let Some(replaced) = claim.instead_of {
                self.places.retain(|(hand, _)| *hand != replaced);
                haul.let_go(replaced);
            }

            self.send(haul, mirror, Some(claim), None, Some(place));
        }
    }

    fn grow(&mut self, haul: &Haul, now: Instant) {
        const STEP: Duration = Duration::from_millis(1500);

        let passed = now.saturating_duration_since(self.grew_at);

        if passed < STEP || self.wanted == 1 {
            return;
        }

        let down = haul.job.progress.down.load(Ordering::Relaxed);
        let speed = (down - self.down_then) as f64 / passed.as_secs_f64();

        self.grew_at = now;
        self.down_then = down;

        if speed > self.best_speed * 1.1 && self.wanted < haul.most_hands() {
            self.best_speed = speed;
            self.wanted = (self.wanted + 2).min(haul.most_hands());
        }
    }
}

impl Haul {
    fn most_hands(&self) -> u32 {
        self.sources
            .lock()
            .iter()
            .filter(|mirror| !mirror.is_dead)
            .map(|mirror| mirror.most)
            .sum::<u32>()
            .clamp(1, self.job.by_download.max(1))
    }

    fn fewest_to_begin_with(&self) -> u32 {
        HANDS_AT_FIRST * self.sources.lock().len() as u32
    }

    fn seconds_to_begin(&self) -> f64 {
        self.begins_in.load(Ordering::Relaxed) as f64 / 1e6
    }

    fn free_mirror(&self, now: Instant) -> Option<usize> {
        let hands = self.hands.lock();
        let mirrors = self.sources.lock();
        let working = |place: usize| hands.iter().filter(|hand| hand.mirror == place).count();
        let best = mirrors
            .iter()
            .map(|mirror| mirror.speed)
            .fold(0.0, f64::max);

        mirrors
            .iter()
            .enumerate()
            .filter(|(place, mirror)| {
                !mirror.is_dead
                    && mirror.rests_until.is_none_or(|until| until <= now)
                    && working(*place) < mirror.most as usize
            })
            .min_by_key(|(place, mirror)| {
                let is_slow = mirror.speed > 0.0 && mirror.speed * 4.0 < best;

                (is_slow, working(*place))
            })
            .map(|(place, _)| place)
    }

    fn let_go(&self, number: u32) -> Option<usize> {
        let gone = {
            let mut hands = self.hands.lock();

            let place = hands.iter().position(|hand| hand.number == number)?;

            hands.swap_remove(place)
        };
        let mirror = gone.mirror;

        drop(gone);
        self.parts.lock().release(number);

        Some(mirror)
    }

    fn let_all_go(&self) {
        let gone = std::mem::take(&mut *self.hands.lock());
        let numbers: Vec<u32> = gone.iter().map(|hand| hand.number).collect();

        drop(gone);

        let mut parts = self.parts.lock();

        for number in numbers {
            parts.release(number);
        }
    }

    fn strike(&self, place: usize, ended: Ended) -> Result<(), Ended> {
        let halt = match ended {
            Ended::Halt(halt) => halt,
            other => return Err(other),
        };
        let hands = self.hands.lock();
        let working = hands.iter().filter(|hand| hand.mirror == place).count() as u32;
        let anybody = !hands.is_empty();
        let mut mirrors = self.sources.lock();
        let goes_on = self.job.progress.can_go_on.load(Ordering::Relaxed);
        let now = Instant::now();
        let mirror = &mut mirrors[place];

        mirror.strikes += 1;

        match &halt {
            Halt::NeedsSignIn { .. } => mirror.is_dead = true,

            Halt::Failed { reason, wait } => {
                if is_of_this_computer(reason) {
                    return Err(Ended::Halt(halt));
                }

                if working > 0 {
                    if is_too_many(reason) {
                        mirror.most = working;
                    }

                    mirror.rests_until = Some(now + wait.unwrap_or(FIRST_PAUSE));
                } else if mirror.arrived_at.take().is_some() && mirror.strikes < MOST_STRIKES {
                    mirror.rests_until = wait.map(|wait| now + wait);
                } else if !is_passing(reason) || mirror.strikes >= MOST_STRIKES {
                    mirror.is_dead = true;
                } else {
                    let pause = wait.unwrap_or(FIRST_PAUSE * mirror.strikes);

                    mirror.rests_until = Some(now + pause);
                }
            }
        }

        let waits_long = mirrors
            .iter()
            .filter(|mirror| !mirror.is_dead)
            .all(|mirror| {
                mirror
                    .rests_until
                    .is_some_and(|until| until > now + Duration::from_secs(5))
            });

        if !anybody && (waits_long || !goes_on) {
            Err(Ended::Halt(halt))
        } else {
            Ok(())
        }
    }

    fn look_after_hands(&self, now: Instant) -> Result<(), Ended> {
        let limited = self
            .job
            .throttles
            .iter()
            .any(|throttle| throttle.bite(ROOM) < ROOM);
        let mut silent = Vec::new();

        {
            let mut hands = self.hands.lock();
            let mut parts = self.parts.lock();

            for hand in hands.iter_mut() {
                let loaded = hand.sight.loaded.load(Ordering::Relaxed);
                let is_loading = hand.sight.connection.lock().state != ConnectionState::Connecting;

                if loaded != hand.seen_loaded || !is_loading {
                    hand.seen_loaded = loaded;
                    hand.moved_at = now;
                    continue;
                }

                let still = now.saturating_duration_since(hand.moved_at);

                if still >= IS_SILENT {
                    silent.push((hand.number, hand.mirror));
                } else if still >= STANDS_STILL && !limited {
                    parts.measured(hand.number, 0.0, true);
                    hand.sight.connection.lock().state = ConnectionState::Waiting;
                }
            }
        }

        for (number, mirror) in silent {
            self.let_go(number);

            let host = self.sources.lock()[mirror].address.bare_host().to_owned();

            self.strike(
                mirror,
                Reason::Silent {
                    host,
                    seconds: IS_SILENT.as_secs(),
                }
                .into(),
            )?;
        }

        Ok(())
    }
}

struct Worker {
    haul: Arc<Haul>,
    number: u32,
    mirror: usize,
    sight: Arc<HandSight>,
    speed: Option<f64>,
}

impl Worker {
    async fn work(
        mut self,
        claim: Option<Claim>,
        mut begun: Option<(Arrived, u64)>,
    ) -> Result<(), Ended> {
        let mut room = Vec::new();
        let mut claim = claim;

        while let Some(part) = claim.take().or_else(|| self.next_claim()) {
            let (arrived, asked_end) = match begun.take() {
                Some(begun) => begun,
                None => (self.ask(part.start..part.end).await?, part.end),
            };

            self.sight_of(&arrived);

            let before = self.sight.loaded.load(Ordering::Relaxed);
            let loaded = self
                .load(arrived.body, part.start, asked_end, &mut room)
                .await;

            if self.sight.loaded.load(Ordering::Relaxed) > before {
                self.haul.sources.lock()[self.mirror].strikes = 0;
            }

            loaded?;
            self.haul.parts.lock().release(self.number);
        }

        Ok(())
    }

    fn next_claim(&self) -> Option<Claim> {
        if !self.haul.job.progress.can_go_on.load(Ordering::Relaxed) {
            return None;
        }

        let claim = self.haul.parts.lock().claim(Thief {
            hand: self.number,
            speed: self.speed,
            seconds_to_begin: self.haul.seconds_to_begin(),
            hands_to_come: 1,
        })?;

        if let Some(replaced) = claim.instead_of {
            self.haul.let_go(replaced);
        }

        self.sight.connection.lock().state = ConnectionState::Connecting;

        Some(claim)
    }

    fn sight_of(&self, arrived: &Arrived) {
        let mut connection = self.sight.connection.lock();

        arrived.address.bare_host().clone_into(&mut connection.host);
        connection.address = arrived.peer;
        connection.via = arrived.via;
        connection.encrypted = arrived.address.is_secure();
        connection.state = ConnectionState::Loading;
    }

    async fn ask(&self, range: Range<u64>) -> Result<Arrived, Ended> {
        let (address, version) = {
            let mirrors = self.haul.sources.lock();
            let mirror = &mirrors[self.mirror];

            (mirror.target(), mirror.version.clone())
        };
        let began = Instant::now();

        let arrived = self
            .haul
            .job
            .client
            .travel(
                Ask {
                    address,
                    range: Some((range.start, Some(range.end))),
                    if_range: version.as_ref().and_then(Version::condition),
                    apart: true,
                },
                &self.haul.job.manners,
            )
            .await?;
        let found = Version::of(&arrived.head);
        let size = self.haul.parts.lock().size();

        self.haul.begins_in.store(
            u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );

        match arrived.head.status {
            206 => {}

            200 if version.is_none() => {
                return Err(Reason::UnexpectedStatus { status: 200 }.into());
            }

            200 | 416 => {
                let is_same = version.is_some_and(|version| version.fits(&found))
                    && arrived.head.length().ok().flatten() == size;

                return Err(if is_same {
                    Ended::WithoutRanges
                } else {
                    Ended::Changed
                });
            }

            _ => return Err(status_reason(&arrived.head).into()),
        }

        let length = arrived.head.length().ok().flatten();
        let Some(part) = arrived.head.part() else {
            return Err(Ended::WithoutRanges);
        };

        if let (Some(expected), Some(other)) = (size, part.size)
            && expected != other
        {
            return Err(match version {
                Some(_) => Ended::Changed,
                None => Reason::LengthDiffers {
                    expected,
                    found: other,
                }
                .into(),
            });
        }

        if part.start != range.start
            || part.end != range.end
            || length.is_some_and(|length| length != part.end - part.start)
        {
            return Err(Ended::WithoutRanges);
        }

        let mut mirrors = self.haul.sources.lock();

        let mirror = &mut mirrors[self.mirror];

        match &mirror.version {
            Some(known) if !known.fits(&found) => return Err(Ended::Changed),
            Some(_) => {}
            None => mirror.version = Some(found),
        }

        mirror.arrived_at = Some(arrived.address.clone());

        Ok(arrived)
    }

    async fn load(
        &mut self,
        mut body: Body,
        start: u64,
        asked_end: u64,
        room: &mut Vec<u8>,
    ) -> Result<(), Ended> {
        let haul = self.haul.clone();
        let job = &haul.job;
        let mut at = start;
        let mut measured_at = Instant::now();
        let mut measured_from = at;
        let most = job.room();

        if room.len() < most {
            room.resize(
                most.min(usize::try_from(asked_end - start).unwrap_or(ROOM).max(1)),
                0,
            );
        }

        loop {
            let Some(end) = haul.parts.lock().end_of(self.number) else {
                return Ok(());
            };

            if at >= end {
                if end == asked_end {
                    let _ = body.next(&mut room[..]).await;
                }

                return Ok(());
            }

            let most = job.room().min(room.len());
            let bit = body.next(&mut room[..most]).await?;
            let bytes = match &bit {
                Bit::Filled(length) => &room[..*length],
                Bit::Given(bytes) => &bytes[..],

                Bit::End => {
                    if end != u64::MAX {
                        return Err(Reason::ConnectionLost {
                            host: self.sight.connection.lock().host.clone(),
                        }
                        .into());
                    }

                    let mut parts = haul.parts.lock();

                    parts.ends_at(at);
                    job.progress.set_size(Some(at));

                    return Ok(());
                }
            };
            let fits = usize::try_from(end - at)
                .unwrap_or(usize::MAX)
                .min(bytes.len());

            haul.target.write(&bytes[..fits], at)?;
            at += fits as u64;

            if haul.parts.lock().advance(self.number, at).is_none() {
                return Ok(());
            }

            self.sight.loaded.fetch_add(fits as u64, Ordering::Relaxed);
            job.progress.done.fetch_add(fits as u64, Ordering::Relaxed);
            job.progress
                .down
                .fetch_add(bytes.len() as u64, Ordering::Relaxed);

            for throttle in &job.throttles {
                throttle.take(bytes.len()).await;
            }

            let passed = measured_at.elapsed();

            if passed >= MEASURED_EVERY {
                let speed = (at - measured_from) as f64 / passed.as_secs_f64();
                let speed = self
                    .speed
                    .map_or(speed, |before| before.mul_add(0.7, speed * 0.3));

                self.speed = Some(speed);
                measured_at = Instant::now();
                measured_from = at;
                haul.parts.lock().measured(self.number, speed, false);
                haul.sources.lock()[self.mirror].speed = speed;

                let mut connection = self.sight.connection.lock();

                connection.down = speed as u64;
                connection.state = ConnectionState::Loading;
            }
        }
    }
}

type Followed = (Hasher, u64);

struct Keeper {
    journal: Option<Journal>,
    noting: Option<Task<(Journal, Result<(), Reason>)>>,
    noted_at: Instant,
    noted: u64,
    followed: Option<Followed>,
    following: Option<Task<Option<Followed>>>,
}

impl Keeper {
    fn new(haul: &Haul, mut journal: Option<Journal>) -> Self {
        if let Some(journal) = &mut journal {
            for mirror in haul.sources.lock().iter() {
                if let Some(version) = &mirror.version
                    && journal.version(&mirror.address) != Some(version)
                {
                    let _ = journal.know(mirror.address.clone(), version.clone());
                }
            }
        }

        Self {
            journal,
            noting: None,
            noted_at: Instant::now(),
            noted: haul.job.progress.done.load(Ordering::Relaxed),
            followed: haul
                .job
                .facts
                .lock()
                .checksum
                .as_ref()
                .map(|checksum| (checksum.algorithm().hasher(), 0)),
            following: None,
        }
    }

    async fn keep(&mut self, haul: &Arc<Haul>, now: Instant) -> Result<(), Reason> {
        if self.noting.as_ref().is_some_and(Task::is_finished) {
            self.noted_down().await?;
        }

        let done = haul.job.progress.done.load(Ordering::Relaxed);

        if now.saturating_duration_since(self.noted_at) >= NOTED_EVERY
            && done != self.noted
            && let Some(journal) = self.journal.take()
        {
            self.noted = done;
            self.noted_at = now;
            self.noting = Some(note(haul, journal));
        }

        if self.following.as_ref().is_some_and(Task::is_finished)
            && let Some(following) = self.following.take()
        {
            self.followed = following.await;
        }

        if let Some((_, at)) = &self.followed {
            let until = haul.parts.lock().finished().unbroken_length();

            if until - at >= LEAST_BY_HAND
                && let Some(followed) = self.followed.take()
            {
                self.following = Some(follow(haul, followed, until));
            }
        }

        Ok(())
    }

    async fn followed(mut self) -> Option<Followed> {
        match self.following.take() {
            Some(following) => following.await,
            None => self.followed,
        }
    }

    async fn noted_down(&mut self) -> Result<(), Reason> {
        if let Some(noting) = self.noting.take() {
            let (journal, result) = noting.await;

            self.journal = Some(journal);
            result?;
        }

        Ok(())
    }

    async fn close(&mut self, haul: &Arc<Haul>, is_whole: bool) -> Result<(), Reason> {
        self.noted_down().await?;

        if let Some(journal) = self.journal.take() {
            if !is_whole {
                return note(haul, journal).await.1;
            }
        } else if !is_whole {
            haul.target.give_up();
            haul.job.progress.done.store(0, Ordering::Relaxed);
        }

        Ok(())
    }
}

fn note(haul: &Arc<Haul>, mut journal: Journal) -> Task<(Journal, Result<(), Reason>)> {
    let haul = haul.clone();

    smol::unblock(move || {
        let done = haul.parts.lock().finished();
        let result = journal.note(&haul.target, &done);

        (journal, result)
    })
}

fn follow(haul: &Arc<Haul>, followed: Followed, until: u64) -> Task<Option<Followed>> {
    let haul = haul.clone();

    smol::unblock(move || {
        let (mut hasher, mut at) = followed;
        let mut room = vec![0; ROOM];

        while at < until {
            let most = ROOM.min(usize::try_from(until - at).unwrap_or(ROOM));

            haul.target.file.read_exact_at(&mut room[..most], at).ok()?;
            hasher.update(&room[..most]);
            at += most as u64;
            haul.job.progress.checked.store(at, Ordering::Relaxed);
        }

        Some((hasher, at))
    })
}

async fn finish(haul: &Arc<Haul>, followed: Option<Followed>) -> Outcome {
    let failed = |reason| Outcome::Failed { reason, wait: None };
    let size = haul.parts.lock().size().unwrap_or_default();
    let expected = haul.job.facts.lock().checksum.clone();

    if let Some(expected) = expected {
        let followed = followed.unwrap_or_else(|| (expected.algorithm().hasher(), 0));

        haul.job.progress.is_checking.store(true, Ordering::Relaxed);

        let Some((hasher, _)) = follow(haul, followed, size).await else {
            return failed(Reason::DiskTrouble {
                path: haul.target.path.clone(),
                code: 0,
            });
        };
        let found = to_hex(&hasher.finish());
        let matches = found == expected.digits();

        haul.job.facts.lock().matches = Some(matches);

        if !matches {
            haul.target.give_up();
            haul.job.progress.done.store(0, Ordering::Relaxed);

            return failed(Reason::ChecksumDiffers {
                algorithm: expected.algorithm(),
                expected: expected.digits(),
                found,
            });
        }
    }

    let is_settled = size > SMALL;

    if is_settled {
        let settling = haul.clone();

        if let Err(reason) = smol::unblock(move || settling.target.settle()).await {
            return failed(reason);
        }
    }

    match haul.target.finish(haul.job.clash) {
        Ok(path) => Outcome::Finished { path, is_settled },
        Err(reason) => failed(reason),
    }
}

impl Seen for Haul {
    fn sight(&self) -> Sight {
        let parts = self.parts.lock();
        let worked = parts
            .taken()
            .iter()
            .map(|taken| WorkedPart {
                at: taken.at,
                until: taken.end.min(parts.size().unwrap_or(taken.at)),
            })
            .collect();
        let finished = parts.finished().ranges().to_vec();

        drop(parts);

        Sight {
            finished,
            worked,
            connections: self
                .hands
                .lock()
                .iter()
                .map(|hand| Connection {
                    loaded: hand.sight.loaded.load(Ordering::Relaxed),
                    ..hand.sight.connection.lock().clone()
                })
                .collect(),
            files: None,
            swarm: None,
        }
    }
}

const fn is_too_many(reason: &Reason) -> bool {
    matches!(
        reason,
        Reason::ServerBusy { .. } | Reason::NotAllowed { .. } | Reason::ConnectionRefused { .. }
    )
}

fn is_of_this_computer(reason: &Reason) -> bool {
    matches!(
        reason,
        Reason::DiskFull { .. }
            | Reason::FolderMissing { .. }
            | Reason::NotWritable { .. }
            | Reason::DiskTrouble { .. }
            | Reason::ProcessorTooOld
    )
}

pub(crate) fn is_passing(reason: &Reason) -> bool {
    matches!(
        reason,
        Reason::HostNotFound { .. }
            | Reason::HostUnreachable { .. }
            | Reason::ConnectionRefused { .. }
            | Reason::ConnectionLost { .. }
            | Reason::Silent { .. }
            | Reason::ServerBusy { .. }
            | Reason::ServerTrouble { .. }
            | Reason::NobodyHasTheList
    )
}

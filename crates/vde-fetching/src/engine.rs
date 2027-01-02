use std::{
    collections::HashMap,
    ops::Range,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime},
};

use parking_lot::Mutex;
use smol::{
    Executor, Task, Timer,
    channel::{Receiver, Sender},
    future::FutureExt,
};

use crate::{
    Address, CannotStart, ChecksumState, ClashAnswer, Details, Download, DownloadLimits, Event,
    Found, Hour, Id, Inquiry, Leftover, Limits, Order, Pace, Priority, Reason, Setup, SharedFile,
    SignIn, Snapshot, Source, Start, State, Waiting,
    disk::{Journal, forget_unfinished, settle_all},
    haul::{self, Facts, Job, Outcome, is_passing},
    http::{Client, Crew, Halt, Manners, ProxyTable},
    lately::Lately,
    list::{self, Kept, Stage, Store},
    names::safe_name,
    progress::Progress,
    protocol::Protocols,
    sftp::SftpClient,
    throttle::Throttle,
    torrent,
};

const TICK: Duration = Duration::from_millis(250);
const SHOWN_EVERY: Duration = Duration::from_millis(50);
const KEPT_EVERY: Duration = Duration::from_millis(1000);
const SETTLED_EVERY: Duration = Duration::from_secs(2);
const LOOKS_AT_THE_CLOCK: Duration = Duration::from_secs(20);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
const LAST_WORDS: Duration = Duration::from_secs(10);
const LINES_KEPT: Duration = Duration::from_secs(21);
const AN_HOUR: Duration = Duration::from_secs(3600);
const WORKERS: usize = 3;

pub(crate) enum Command {
    Add(Id, Box<Order>),
    Inspect(Inquiry, Box<Source>, Option<SignIn>),
    Forget(Inquiry),
    Pause(Vec<Id>),
    Resume(Vec<Id>),
    PauseAll,
    ResumeAll,
    Remove(Vec<Id>, Leftover),
    MoveBefore(Vec<Id>, Option<Id>),
    SignIn(Id, SignIn),
    LeadTo(Id, Box<Address>),
    AnswerClash(Id, ClashAnswer),
    AllowWithoutEncryption(Id),
    ChooseFiles(Id, Vec<Priority>),
    Limit(Id, DownloadLimits),
    SetLimits(Box<Limits>),
    Stop,
}

enum Message {
    Command(Command),
    Ended(Id, Outcome),
    IsWhole(Id, PathBuf),
    Inspected(Inquiry, Result<Found, Halt>),
    Settled(Vec<Id>),
    Written,
}

pub(crate) struct Shared {
    last_id: AtomicU64,
    limits: Mutex<Limits>,
    snapshot: Mutex<Arc<Snapshot>>,
    shown: Mutex<HashMap<Id, Arc<Shown>>>,
    lately: Mutex<Lately>,
    messages: Sender<Message>,
}

struct Shown {
    progress: Arc<Progress>,
    facts: Arc<Mutex<Facts>>,
    about: Mutex<About>,
}

struct About {
    source: Source,
    path: PathBuf,
    limits: DownloadLimits,
    finished: Vec<Range<u64>>,
    files: Arc<[SharedFile]>,
}

struct Entry {
    id: Id,
    kept: Kept,
    state: State,
    shown: Arc<Shown>,
    sign_in: Option<(Address, SignIn)>,
    asked_by: Option<Address>,
    running: Option<Running>,
    throttles: [Arc<Throttle>; 2],
    attempt: u32,
    done_before: u64,
    speed: (u64, u64),
    row: Arc<Download>,
    is_changed: bool,
    is_removed: bool,
}

struct Running {
    stop: Sender<()>,
    then: Then,
    _task: Task<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Wait,
    Pause,
    Remove(Leftover),
}

struct Keeper {
    setup: Setup,
    shared: Arc<Shared>,
    crew: Crew,
    protocols: Arc<Protocols>,
    swarm: Arc<torrent::Swarms>,
    messages: Receiver<Message>,
    store: Store,
    limits: Limits,
    hour: Hour,
    entries: Vec<Entry>,
    inquiries: HashMap<Inquiry, Task<()>>,
    throttles: [Arc<Throttle>; 2],
    events: Vec<Event>,
    revision: u64,
    is_changed: bool,
    shown_at: Instant,
    ticked_at: Instant,
    clock_at: Instant,
    is_unwritten: bool,
    is_writing: bool,
    written_at: Instant,
    unsettled: Vec<Id>,
    is_settling: bool,
    settled_at: Instant,
    lines_drop_at: Option<Instant>,
}

impl Shared {
    pub(crate) fn next_id(&self) -> Id {
        Id(self.last_id.fetch_add(1, Ordering::Relaxed) + 1)
    }

    pub(crate) fn command(&self, command: Command) {
        let _ = self.messages.try_send(Message::Command(command));
    }

    pub(crate) fn set_limits(&self, limits: Limits) {
        *self.limits.lock() = limits;
    }

    pub(crate) fn limits(&self) -> Limits {
        self.limits.lock().clone()
    }

    pub(crate) fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.lock().clone()
    }

    pub(crate) fn paces(&self, long: Duration, count: usize) -> Vec<Pace> {
        self.lately.lock().paces(Instant::now(), long, count)
    }

    pub(crate) fn details(&self, id: Id) -> Option<Details> {
        let shown = self.shown.lock().get(&id)?.clone();
        let sight = shown.progress.sight();
        let facts = shown.facts.lock().clone();
        let about = shown.about.lock();
        let checksum = match (facts.checksum, facts.matches) {
            (None, _) => ChecksumState::NotGiven,
            (Some(checksum), None) => ChecksumState::CheckedWhenFinished(checksum),
            (Some(checksum), Some(true)) => ChecksumState::Matches(checksum),
            (Some(checksum), Some(false)) => ChecksumState::Differs(checksum),
        };

        Some(Details {
            source: about.source.clone(),
            came_from: facts.came_from,
            path: facts.path.unwrap_or_else(|| about.path.clone()),
            size: shown.progress.size(),
            finished_parts: sight
                .as_ref()
                .map_or_else(|| about.finished.clone(), |sight| sight.finished.clone()),
            worked_parts: sight
                .as_ref()
                .map(|sight| sight.worked.clone())
                .unwrap_or_default(),
            connections: sight
                .as_ref()
                .map(|sight| sight.connections.clone())
                .unwrap_or_default(),
            speed: shown.progress.speed_over_time(),
            last_minute: shown.progress.last_minute(),
            checksum,
            limits: about.limits,
            files: sight
                .as_ref()
                .and_then(|sight| sight.files.clone())
                .unwrap_or_else(|| about.files.clone()),
            swarm: sight.and_then(|sight| sight.swarm),
        })
    }
}

pub(crate) fn start(setup: Setup) -> Result<(Arc<Shared>, JoinHandle<()>), CannotStart> {
    let (store, kept) = Store::open(&setup.state_folder)?;
    let (told, messages) = smol::channel::unbounded();
    let shared = Arc::new(Shared {
        last_id: AtomicU64::new(kept.iter().map(|kept| kept.id).max().unwrap_or(0)),
        limits: Mutex::new(setup.limits.clone()),
        snapshot: Mutex::default(),
        shown: Mutex::default(),
        lately: Mutex::new(Lately::keeping(AN_HOUR)),
        messages: told,
    });
    let crew: Crew = Arc::new(Executor::new());
    let client = Client::new(
        crew.clone(),
        setup.trust.clone(),
        ProxyTable::new(&setup.proxies),
    );
    let sftp = SftpClient::new(setup.sftp_ssh.clone(), setup.sftp_dial.clone());

    let protocols = Arc::new(Protocols::new(client, sftp));
    let (ends, ended) = smol::channel::bounded::<()>(1);
    let workers = std::thread::available_parallelism()
        .map_or(1, |cores| cores.get().saturating_sub(1))
        .min(WORKERS);

    for number in 0..workers {
        let (crew, ended) = (crew.clone(), ended.clone());

        std::thread::Builder::new()
            .name(format!("fetching {number}"))
            .spawn(move || {
                let _ = smol::block_on(crew.run(ended.recv()));
            })
            .map_err(CannotStart::Thread)?;
    }

    let now = Instant::now();
    let mut keeper = Keeper {
        swarm: torrent::Swarms::new(crew.clone(), protocols.http().clone(), &setup),
        limits: setup.limits.clone(),
        setup,
        shared: shared.clone(),
        crew: crew.clone(),
        protocols,
        messages,
        store,
        hour: Hour::Limited,
        entries: Vec::new(),
        inquiries: HashMap::new(),
        throttles: [Arc::new(Throttle::new(None)), Arc::new(Throttle::new(None))],
        events: Vec::new(),
        revision: 0,
        is_changed: true,
        shown_at: now,
        ticked_at: now,
        clock_at: now,
        is_unwritten: false,
        is_writing: false,
        written_at: now,
        unsettled: Vec::new(),
        is_settling: false,
        settled_at: now,
        lines_drop_at: None,
    };

    for kept in kept {
        keeper.take_up(kept);
    }

    keeper.look_at_the_clock();
    keeper.show();

    let thread = std::thread::Builder::new()
        .name("fetching".to_owned())
        .spawn(move || {
            smol::block_on(crew.run(keeper.run()));
            drop(ends);
        })
        .map_err(CannotStart::Thread)?;

    Ok((shared, thread))
}

impl Entry {
    fn new(id: Id, kept: Kept, state: State, sign_in: Option<(Address, SignIn)>) -> Self {
        let progress = Arc::new(Progress::default());

        progress.set_size(kept.size);
        progress.done.store(kept.done, Ordering::Relaxed);
        progress.up.store(kept.sent, Ordering::Relaxed);
        progress.can_go_on.store(kept.can_go_on, Ordering::Relaxed);

        let finished = match (&kept.stage, kept.size, &kept.path) {
            (Stage::Finished { .. }, Some(size), _) => std::iter::once(0..size).collect(),

            (_, _, Some(path)) if kept.done > 0 && !kept.source.is_torrent() => {
                Journal::recover(path)
                    .map(|found| found.done.ranges().to_vec())
                    .unwrap_or_default()
            }

            _ => Vec::new(),
        };
        let shown = Arc::new(Shown {
            progress,
            facts: Arc::new(Mutex::new(Facts {
                path: kept.path.clone(),
                came_from: kept.came_from.clone(),
                checksum: kept.checksum.clone(),
                matches: kept.matches,
                torrent: None,
                files: None,
            })),
            about: Mutex::new(About {
                source: kept.source.clone(),
                path: kept.folder.join(shown_name(&kept)),
                limits: kept.limits,
                finished,
                files: torrent::files_of(&kept.source, &kept.files),
            }),
        });
        let mut entry = Self {
            id,
            state,
            sign_in,
            asked_by: None,
            running: None,
            throttles: [
                Arc::new(Throttle::new(kept.limits.down)),
                Arc::new(Throttle::new(kept.limits.up)),
            ],
            attempt: 0,
            done_before: kept.done,
            speed: (0, 0),
            row: Arc::new(row_of(id, &kept, &State::Paused, (0, 0))),
            is_changed: true,
            is_removed: false,
            shown,
            kept,
        };

        entry.renew_row();
        entry
    }

    fn set(&mut self, state: State) {
        if self.state != state {
            self.state = state;
            self.is_changed = true;
        }
    }

    fn renew_row(&mut self) {
        let row = row_of(self.id, &self.kept, &self.state, self.speed);

        if *self.row != row {
            self.row = Arc::new(row);
        }

        self.is_changed = false;
    }

    fn learn(&mut self) -> bool {
        let progress = &self.shown.progress;
        let facts = self.shown.facts.lock();
        let kept = &mut self.kept;

        let mut is_news = kept.path != facts.path || kept.size != progress.size();

        if kept.path != facts.path {
            kept.path.clone_from(&facts.path);
        }

        if kept.came_from != facts.came_from {
            kept.came_from.clone_from(&facts.came_from);
        }

        if facts.checksum.is_some() && kept.checksum != facts.checksum {
            kept.checksum.clone_from(&facts.checksum);
        }

        if let Some(torrent) = &facts.torrent
            && !matches!(&kept.source, Source::Torrent(known) if Arc::ptr_eq(&known.0, &torrent.0))
        {
            kept.source = Source::Torrent(torrent.clone());
            self.shown.about.lock().source = kept.source.clone();
            is_news = true;
        }

        if kept.files.is_empty()
            && let Some(files) = &facts.files
        {
            kept.files = files.clone();
            self.shown.about.lock().files = torrent::files_of(&kept.source, &kept.files);
            is_news = true;
        }

        kept.matches = facts.matches;
        kept.size = progress.size();
        kept.done = progress.done.load(Ordering::Relaxed);
        kept.sent = progress.up.load(Ordering::Relaxed);
        kept.can_go_on = progress.can_go_on.load(Ordering::Relaxed);
        drop(facts);

        is_news
    }

    fn measure(&mut self, now: Instant) -> bool {
        let is_news = self.learn();
        let progress = self.shown.progress.clone();

        self.speed = progress.sample(now);
        self.is_changed = true;

        if self
            .running
            .as_ref()
            .is_some_and(|running| running.then == Then::Wait)
        {
            let is = |flag: &std::sync::atomic::AtomicBool| flag.load(Ordering::Relaxed);

            self.state = if is(&progress.is_sharing) {
                State::Sharing
            } else if is(&progress.is_checking) {
                State::Checking {
                    checked: progress.checked.load(Ordering::Relaxed),
                }
            } else if is(&progress.is_loading) {
                State::Downloading
            } else {
                State::Starting
            };
        }

        is_news
    }

    fn stop(&mut self, then: Then) -> bool {
        let Some(running) = &mut self.running else {
            return false;
        };

        running.then = then;
        running.stop.close();

        true
    }

    fn takes_a_place(&self) -> bool {
        self.running.is_some() && self.state != State::Sharing
    }
}

impl Keeper {
    async fn run(mut self) {
        loop {
            self.advance();

            let now = Instant::now();

            if (self.is_changed || !self.events.is_empty())
                && now.saturating_duration_since(self.shown_at) >= SHOWN_EVERY
            {
                self.show();
            }

            let wake = self.next_wake(now);
            let heard = async { self.messages.recv().await.ok() }
                .or(async {
                    match wake {
                        Some(at) => {
                            Timer::at(at).await;
                        }

                        None => std::future::pending().await,
                    }

                    None
                })
                .await;

            if let Some(message) = heard {
                let mut next = Some(message);

                while let Some(message) = next {
                    if self.hear(message) {
                        return self.end().await;
                    }

                    next = self.messages.try_recv().ok();
                }
            }

            self.do_what_is_due(Instant::now());
        }
    }

    async fn end(mut self) {
        for entry in &mut self.entries {
            entry.stop(
                entry
                    .running
                    .as_ref()
                    .map_or(Then::Wait, |running| running.then),
            );
        }

        let all_ended = async {
            while self.entries.iter().any(|entry| entry.running.is_some()) {
                match self.messages.recv().await {
                    Ok(Message::Ended(id, outcome)) => self.ended(id, outcome),
                    Ok(Message::IsWhole(id, path)) => self.is_whole(id, path),
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        };

        all_ended
            .or(async {
                Timer::after(LAST_WORDS).await;
            })
            .await;

        let unsettled = std::mem::take(&mut self.unsettled);

        settle_all(&self.paths_of(&unsettled));
        self.settled(&unsettled);
        list::write(&self.store.path(), &self.kept());
        self.show();
    }

    fn take_up(&mut self, mut kept: Kept) {
        if matches!(
            kept.stage,
            Stage::Finished {
                is_settled: false,
                ..
            }
        ) {
            kept.stage = Stage::Waits;
            kept.clash = crate::Clash::Replace;
            kept.done = 0;
        }

        let state = match &kept.stage {
            Stage::Waits => State::Waiting(Waiting::ForItsTurn),
            Stage::Paused => State::Paused,
            Stage::Finished { at, .. } => State::Finished { at: *at },
            Stage::Failed(reason) => State::Failed(reason.clone()),
        };

        self.push(Entry::new(Id(kept.id), kept, state, None));
    }

    fn push(&mut self, entry: Entry) {
        self.shared
            .shown
            .lock()
            .insert(entry.id, entry.shown.clone());
        self.entries.push(entry);
        self.is_changed = true;
    }

    fn hear(&mut self, message: Message) -> bool {
        match message {
            Message::Command(Command::Stop) => return true,
            Message::Command(command) => self.obey(command),
            Message::Ended(id, outcome) => self.ended(id, outcome),
            Message::IsWhole(id, path) => self.is_whole(id, path),

            Message::Inspected(inquiry, answer) => {
                if self.inquiries.remove(&inquiry).is_some() {
                    self.events.push(match answer {
                        Ok(found) => Event::Inspected {
                            inquiry,
                            found: Ok(found),
                        },
                        Err(Halt::Failed { reason, .. }) => Event::Inspected {
                            inquiry,
                            found: Err(*reason),
                        },
                        Err(Halt::NeedsSignIn {
                            server,
                            realm,
                            refused,
                        }) => Event::InspectionNeedsSignIn {
                            inquiry,
                            host: server.host().to_owned(),
                            realm,
                            refused,
                        },
                    });
                }
            }

            Message::Settled(ids) => {
                self.is_settling = false;
                self.settled(&ids);
            }

            Message::Written => self.is_writing = false,
        }

        false
    }

    fn obey(&mut self, command: Command) {
        self.is_changed = true;
        self.is_unwritten = true;

        match command {
            Command::Add(id, order) => self.add(id, *order),
            Command::Inspect(inquiry, source, sign_in) => self.inspect(inquiry, *source, sign_in),

            Command::Forget(inquiry) => {
                self.inquiries.remove(&inquiry);
            }

            Command::Pause(ids) => self.pause(|entry| ids.contains(&entry.id)),
            Command::PauseAll => self.pause(|_| true),
            Command::Resume(ids) => self.resume(|entry| ids.contains(&entry.id)),
            Command::ResumeAll => self.resume(|entry| entry.state == State::Paused),
            Command::Remove(ids, leftover) => self.remove(&ids, leftover),

            Command::MoveBefore(ids, before) => {
                let (moved, mut rest): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.entries)
                    .into_iter()
                    .partition(|entry| ids.contains(&entry.id));
                let place = before
                    .and_then(|before| rest.iter().position(|entry| entry.id == before))
                    .unwrap_or(rest.len());

                rest.splice(place..place, moved);
                self.entries = rest;
            }

            Command::SignIn(id, sign_in) => {
                if let Some(entry) = self.entry(id) {
                    let server = entry.asked_by.clone().or(match &entry.kept.source {
                        Source::Link(link) => Some(link.address.clone()),
                        Source::Magnet(_) | Source::Torrent(_) => None,
                    });

                    entry.sign_in = server.map(|server| (server, sign_in));

                    if matches!(entry.state, State::NeedsSignIn { .. }) {
                        entry.wait_again();
                    }
                }
            }

            Command::LeadTo(id, address) => {
                if let Some(entry) = self.entry(id)
                    && let Source::Link(link) = &mut entry.kept.source
                {
                    link.address = *address;
                    link.mirrors.clear();
                    entry.kept.came_from = None;
                    entry.shown.facts.lock().came_from = None;
                    entry.shown.about.lock().source = entry.kept.source.clone();
                    entry.stop(Then::Wait);
                }
            }

            Command::AnswerClash(id, answer) => {
                if let Some(entry) = self.entry(id)
                    && let State::NameTaken { .. } = entry.state
                {
                    entry.kept.path = None;
                    entry.shown.facts.lock().path = None;

                    match answer {
                        ClashAnswer::AddNumber => entry.kept.clash = crate::Clash::AddNumber,
                        ClashAnswer::Replace => entry.kept.clash = crate::Clash::Replace,
                        ClashAnswer::Rename(name) => entry.kept.name = Some(name),
                    }

                    entry.wait_again();
                }
            }

            Command::AllowWithoutEncryption(id) => {
                if let Some(entry) = self.entry(id) {
                    entry.kept.may_leave_encryption = true;

                    if matches!(
                        entry.state,
                        State::Failed(
                            Reason::LeavesSecureConnection { .. } | Reason::PlainTextSignIn { .. }
                        )
                    ) {
                        entry.wait_again();
                    }
                }
            }

            Command::ChooseFiles(id, files) => {
                let swarm = self.swarm.clone();

                if let Some(entry) = self.entry(id) {
                    entry.shown.about.lock().files = torrent::files_of(&entry.kept.source, &files);
                    entry.kept.files = files;
                    swarm.choose(id, &entry.kept.files);

                    if matches!(entry.state, State::Finished { .. } | State::Sharing) {
                        entry.stop(Then::Wait);
                        entry.kept.stage = Stage::Waits;
                        entry.wait_again();
                    }
                }
            }

            Command::Limit(id, limits) => {
                if let Some(entry) = self.entry(id) {
                    entry.kept.limits = limits;
                    entry.throttles[0].set(limits.down);
                    entry.throttles[1].set(limits.up);
                    entry.shown.about.lock().limits = limits;
                    entry.is_changed = true;
                }
            }

            Command::SetLimits(limits) => {
                self.limits = *limits;
                self.look_at_the_clock();
            }

            Command::Stop => {}
        }
    }

    fn entry(&mut self, id: Id) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.id == id && !entry.is_removed)
    }

    fn add(&mut self, id: Id, order: Order) {
        let is_paused = order.start == Start::Paused;
        let sign_in = match (&order.source, order.sign_in) {
            (Source::Link(link), Some(sign_in)) => Some((link.address.clone(), sign_in)),
            _ => None,
        };
        let checksum = order.checksum.or_else(|| match &order.source {
            Source::Link(link) => link.checksum.clone(),
            Source::Magnet(_) | Source::Torrent(_) => None,
        });

        let kept = Kept {
            id: id.0,
            size: order.source.size(),
            source: order.source,
            folder: order.folder,
            name: order.name,
            clash: order.clash,
            checksum,
            matches: None,
            referrer: order.referrer,
            limits: order.limits,
            files: order.files,
            may_leave_encryption: false,
            added: SystemTime::now(),
            path: None,
            came_from: None,
            done: 0,
            sent: 0,
            can_go_on: false,
            stage: if is_paused {
                Stage::Paused
            } else {
                Stage::Waits
            },
        };
        let state = if is_paused {
            State::Paused
        } else {
            State::Waiting(Waiting::ForItsTurn)
        };

        self.push(Entry::new(id, kept, state, sign_in));
    }

    fn inspect(&mut self, inquiry: Inquiry, source: Source, sign_in: Option<SignIn>) {
        let told = self.shared.messages.clone();
        let protocols = self.protocols.clone();
        let swarm = self.swarm.clone();

        let task = self.crew.spawn(async move {
            let answer = match source {
                Source::Link(link) => {
                    let manners = Manners::new(
                        link.address.clone(),
                        sign_in.map(|sign_in| (link.address.clone(), sign_in)),
                        None,
                        false,
                    );

                    haul::inspect(&protocols, &manners, link).await
                }

                Source::Torrent(torrent) => Ok(torrent::found(torrent, 0, Vec::new())),
                Source::Magnet(magnet) => swarm.inspect(magnet).await.map_err(Halt::from),
            };
            let _ = told.send(Message::Inspected(inquiry, answer)).await;
        });

        self.inquiries.insert(inquiry, task);
    }

    fn pause(&mut self, which: impl Fn(&Entry) -> bool) {
        for entry in self.entries.iter_mut().filter(|entry| which(entry)) {
            if matches!(entry.state, State::Finished { .. }) || entry.is_removed {
                continue;
            }

            if entry.state == State::Sharing {
                entry.stop(Then::Wait);
                continue;
            }

            entry.stop(Then::Pause);
            entry.kept.stage = Stage::Paused;
            entry.speed = (0, 0);
            entry.set(State::Paused);
        }
    }

    fn resume(&mut self, which: impl Fn(&Entry) -> bool) {
        for entry in self.entries.iter_mut().filter(|entry| which(entry)) {
            let can = matches!(
                entry.state,
                State::Paused
                    | State::Failed(_)
                    | State::NeedsSignIn { .. }
                    | State::Waiting(Waiting::ToTryAgain { .. })
            );

            if can && !entry.is_removed {
                entry.wait_again();
            }
        }
    }

    fn remove(&mut self, ids: &[Id], leftover: Leftover) {
        for entry in &mut self.entries {
            if ids.contains(&entry.id) {
                entry.is_removed = true;
                self.shared.shown.lock().remove(&entry.id);

                if !entry.stop(Then::Remove(leftover)) {
                    clean_up(entry, leftover);
                }
            }
        }

        self.entries
            .retain(|entry| !entry.is_removed || entry.running.is_some());
    }

    fn ended(&mut self, id: Id, outcome: Outcome) {
        let Some(place) = self.entries.iter().position(|entry| entry.id == id) else {
            return;
        };
        let attempts = self.setup.attempts;

        self.lines_drop_at = Some(Instant::now() + LINES_KEPT);

        let entry = &mut self.entries[place];
        let then = entry
            .running
            .take()
            .map_or(Then::Wait, |running| running.then);

        if let Some(sight) = entry.shown.progress.sight() {
            let mut about = entry.shown.about.lock();

            about.finished = sight.finished;

            if let Some(files) = sight.files {
                about.files = files;
            }
        }

        entry.shown.progress.hide();
        entry.learn();
        entry.speed = (0, 0);
        entry.is_changed = true;
        self.is_changed = true;
        self.is_unwritten = true;

        if let Then::Remove(leftover) = then {
            if let Outcome::Finished { path, .. } = outcome {
                entry.kept.path = Some(path);
                entry.kept.stage = Stage::Finished {
                    at: SystemTime::now(),
                    is_settled: true,
                };
            }

            clean_up(entry, leftover);
            self.entries.remove(place);

            return;
        }

        match outcome {
            Outcome::Finished { path, is_settled } => {
                let at = match entry.kept.stage {
                    Stage::Finished { at, .. } => at,
                    _ => SystemTime::now(),
                };
                let was_finished = matches!(entry.kept.stage, Stage::Finished { .. });

                entry.kept.done = entry.kept.size.unwrap_or(entry.kept.done);
                entry.kept.path = Some(path.clone());
                entry.shown.facts.lock().path = Some(path.clone());
                entry.shown.about.lock().finished =
                    entry.kept.size.map(|size| 0..size).into_iter().collect();
                entry.kept.stage = Stage::Finished { at, is_settled };
                entry.set(State::Finished { at });

                if !is_settled {
                    self.unsettled.push(id);
                }

                if !was_finished {
                    self.events.push(Event::Finished { id, path });
                }
            }

            Outcome::Stopped => {
                if then == Then::Wait && entry.state.is_running() {
                    entry.set(match entry.kept.stage {
                        Stage::Finished { at, .. } => State::Finished { at },
                        _ => State::Waiting(Waiting::ForItsTurn),
                    });
                }
            }

            _ if then == Then::Pause => {}

            Outcome::NameTaken(path) => {
                entry.set(State::NameTaken { path: path.clone() });
                self.events.push(Event::NameTaken { id, path });
            }

            Outcome::NeedsSignIn {
                server,
                realm,
                refused,
            } => {
                let host = server.host().to_owned();

                entry.asked_by = Some(server);
                entry.set(State::NeedsSignIn {
                    host: host.clone(),
                    realm: realm.clone(),
                    refused,
                });
                self.events.push(Event::NeedsSignIn {
                    id,
                    host,
                    realm,
                    refused,
                });
            }

            Outcome::Failed { reason, wait } => {
                if entry.kept.done > entry.done_before {
                    entry.attempt = 0;
                }

                entry.attempt += 1;

                if is_passing(&reason) && entry.attempt < attempts {
                    let pause = wait.unwrap_or_else(|| {
                        Duration::from_secs(1 << (entry.attempt - 1).min(6)).min(LONGEST_PAUSE)
                    });

                    entry.set(State::Waiting(Waiting::ToTryAgain {
                        at: SystemTime::now() + pause,
                        attempt: entry.attempt,
                    }));
                } else {
                    entry.kept.stage = Stage::Failed(reason.clone());
                    entry.set(State::Failed(reason.clone()));
                    self.events.push(Event::Failed { id, reason });
                }
            }
        }
    }

    fn is_whole(&mut self, id: Id, path: PathBuf) {
        let Some(entry) = self.entry(id) else {
            return;
        };

        entry.learn();
        entry.kept.path = Some(path.clone());

        if !matches!(entry.kept.stage, Stage::Finished { .. }) {
            entry.kept.stage = Stage::Finished {
                at: SystemTime::now(),
                is_settled: true,
            };
            entry.set(State::Sharing);
            self.events.push(Event::Finished { id, path });
        }

        self.is_changed = true;
        self.is_unwritten = true;
    }

    fn settled(&mut self, ids: &[Id]) {
        for entry in &mut self.entries {
            if ids.contains(&entry.id)
                && let Stage::Finished { is_settled, .. } = &mut entry.kept.stage
            {
                *is_settled = true;
            }
        }

        self.is_unwritten = true;
    }

    fn advance(&mut self) {
        if self.hour == Hour::Paused {
            for entry in &mut self.entries {
                if entry.state.is_running() {
                    entry.stop(Then::Wait);
                    entry.set(State::Waiting(Waiting::ForTheSchedule));
                    self.is_changed = true;
                } else if entry.state == State::Waiting(Waiting::ForItsTurn) {
                    entry.set(State::Waiting(Waiting::ForTheSchedule));
                    self.is_changed = true;
                }
            }

            return;
        }

        let mut free = (self.limits.downloads_at_once.max(1) as usize).saturating_sub(
            self.entries
                .iter()
                .filter(|entry| entry.takes_a_place())
                .count(),
        );
        let now = SystemTime::now();

        for place in 0..self.entries.len() {
            if free == 0 {
                break;
            }

            let entry = &self.entries[place];
            let goes = match entry.state {
                State::Waiting(Waiting::ToTryAgain { at, .. }) => at <= now,
                State::Waiting(_) => true,
                _ => false,
            };

            if goes && entry.running.is_none() && !entry.is_removed {
                self.begin(place);
                free -= 1;
            }
        }
    }

    fn begin(&mut self, place: usize) {
        let entry = &mut self.entries[place];
        let id = entry.id;
        let kept = &entry.kept;
        let (stop, stopped) = smol::channel::bounded::<()>(1);
        let told = self.shared.messages.clone();
        let progress = entry.shown.progress.clone();

        progress.begin();

        let task = match &kept.source {
            Source::Link(link) => {
                let job = Job {
                    crew: self.crew.clone(),
                    protocols: self.protocols.clone(),
                    manners: Arc::new(Manners::new(
                        link.address.clone(),
                        entry.sign_in.clone(),
                        kept.referrer.clone(),
                        kept.may_leave_encryption,
                    )),
                    link: link.clone(),
                    folder: kept.folder.clone(),
                    name: kept.name.clone(),
                    kept: kept.path.clone(),
                    clash: kept.clash,
                    checksum: kept.checksum.clone(),
                    progress,
                    facts: entry.shown.facts.clone(),
                    throttles: [self.throttles[0].clone(), entry.throttles[0].clone()],
                    by_server: self.limits.connections_by_server.max(1),
                    by_download: self.limits.connections_by_download.max(1),
                    stop: stopped,
                };

                self.crew.spawn(async move {
                    let outcome = haul::run(job).await;
                    let _ = told.send(Message::Ended(id, outcome)).await;
                })
            }

            Source::Magnet(_) | Source::Torrent(_) => {
                let share = torrent::Share {
                    id,
                    source: kept.source.clone(),
                    folder: kept.folder.clone(),
                    name: kept.name.clone(),
                    kept: kept.path.clone(),
                    clash: kept.clash,
                    files: kept.files.clone(),
                    progress,
                    facts: entry.shown.facts.clone(),
                    down: [self.throttles[0].clone(), entry.throttles[0].clone()],
                    up: [self.throttles[1].clone(), entry.throttles[1].clone()],
                    by_server: self.limits.connections_by_server.max(1),
                    people: self.limits.people_by_torrent.max(1),
                    share_until: self.limits.share_until_ratio,
                    tell_whole: Box::new({
                        let told = told.clone();

                        move |path| {
                            let _ = told.try_send(Message::IsWhole(id, path));
                        }
                    }),
                    stop: stopped,
                };
                let swarm = self.swarm.clone();

                self.crew.spawn(async move {
                    let outcome = swarm.run(share).await;
                    let _ = told.send(Message::Ended(id, outcome)).await;
                })
            }
        };

        entry.done_before = kept.done;
        entry.running = Some(Running {
            stop,
            then: Then::Wait,
            _task: task,
        });
        entry.set(State::Starting);
        self.is_changed = true;
    }

    fn look_at_the_clock(&mut self) {
        self.clock_at = Instant::now();

        let hour = self.limits.schedule.as_ref().map_or(Hour::Limited, |week| {
            let now = jiff::ZonedDateTime::now();

            week.hour(
                usize::try_from(now.weekday().to_monday_zero_offset()).unwrap_or(0),
                usize::try_from(now.hour()).unwrap_or(0),
            )
        });
        let (down, up) = match hour {
            Hour::Limited => (self.limits.down, self.limits.up),
            Hour::Unlimited | Hour::Paused => (None, None),
        };

        self.throttles[0].set(down);
        self.throttles[1].set(up);

        if self.hour == Hour::Paused && hour != Hour::Paused {
            for entry in &mut self.entries {
                if entry.state == State::Waiting(Waiting::ForTheSchedule) {
                    entry.set(State::Waiting(Waiting::ForItsTurn));
                }
            }

            self.is_changed = true;
        }

        self.hour = hour;
    }

    fn next_wake(&self, now: Instant) -> Option<Instant> {
        let is_running = self.entries.iter().any(|entry| entry.running.is_some());
        let retries = self.entries.iter().filter_map(|entry| match entry.state {
            State::Waiting(Waiting::ToTryAgain { at, .. }) => Some(
                now + at
                    .duration_since(SystemTime::now())
                    .unwrap_or(Duration::from_millis(1)),
            ),
            _ => None,
        });

        [
            is_running.then(|| self.ticked_at + TICK),
            (self.is_changed || !self.events.is_empty()).then(|| self.shown_at + SHOWN_EVERY),
            (self.is_unwritten && !self.is_writing).then(|| self.written_at + KEPT_EVERY),
            (!self.unsettled.is_empty() && !self.is_settling)
                .then(|| self.settled_at + SETTLED_EVERY),
            self.limits
                .schedule
                .is_some()
                .then(|| self.clock_at + LOOKS_AT_THE_CLOCK),
        ]
        .into_iter()
        .flatten()
        .chain(retries)
        .chain(self.lines_drop_at)
        .min()
    }

    fn do_what_is_due(&mut self, now: Instant) {
        let is_due = |at: Instant, after: Duration| now.saturating_duration_since(at) >= after;

        if is_due(self.ticked_at, TICK) {
            self.ticked_at = now;

            for entry in &mut self.entries {
                if entry.running.is_some() {
                    self.is_unwritten |= entry.measure(now);
                    self.is_changed = true;
                }
            }
        }

        if self.limits.schedule.is_some() && is_due(self.clock_at, LOOKS_AT_THE_CLOCK) {
            self.look_at_the_clock();
        }

        if self.is_unwritten && !self.is_writing && is_due(self.written_at, KEPT_EVERY) {
            let kept = self.kept();
            let path = self.store.path();
            let told = self.shared.messages.clone();

            self.is_unwritten = false;
            self.is_writing = true;
            self.written_at = now;
            smol::unblock(move || {
                list::write(&path, &kept);

                let _ = told.try_send(Message::Written);
            })
            .detach();
        }

        if self.lines_drop_at.is_some_and(|at| at <= now) {
            self.lines_drop_at = None;
            self.protocols.drop_idle();
        }

        if !self.unsettled.is_empty() && !self.is_settling && is_due(self.settled_at, SETTLED_EVERY)
        {
            let ids = std::mem::take(&mut self.unsettled);
            let paths = self.paths_of(&ids);
            let told = self.shared.messages.clone();

            self.is_settling = true;
            self.settled_at = now;
            smol::unblock(move || {
                settle_all(&paths);

                let _ = told.try_send(Message::Settled(ids));
            })
            .detach();
        }
    }

    fn paths_of(&self, ids: &[Id]) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|entry| ids.contains(&entry.id))
            .filter_map(|entry| entry.kept.path.clone())
            .collect()
    }

    fn kept(&self) -> Vec<Kept> {
        self.entries
            .iter()
            .filter(|entry| !entry.is_removed)
            .map(|entry| entry.kept.clone())
            .collect()
    }

    fn show(&mut self) {
        let mut down = 0;
        let mut up = 0;

        for entry in &mut self.entries {
            if entry.is_changed {
                entry.renew_row();
            }

            down += entry.speed.0;
            up += entry.speed.1;
        }

        self.revision += 1;
        self.is_changed = false;
        self.shown_at = Instant::now();
        self.shared.lately.lock().notes(self.shown_at, (down, up));
        *self.shared.snapshot.lock() = Arc::new(Snapshot {
            downloads: self
                .entries
                .iter()
                .filter(|entry| !entry.is_removed)
                .map(|entry| entry.row.clone())
                .collect(),
            down,
            up,
            revision: self.revision,
        });

        (self.setup.tell)(Event::Changed);

        for event in std::mem::take(&mut self.events) {
            (self.setup.tell)(event);
        }
    }
}

impl Entry {
    fn wait_again(&mut self) {
        self.attempt = 0;
        self.kept.stage = match self.kept.stage {
            Stage::Finished { .. } => self.kept.stage.clone(),
            _ => Stage::Waits,
        };

        if let Some(running) = &mut self.running {
            running.then = Then::Wait;
        }

        self.set(State::Waiting(Waiting::ForItsTurn));
    }
}

fn clean_up(entry: &Entry, leftover: Leftover) {
    let Some(path) = &entry.kept.path else {
        return;
    };

    if entry.kept.source.is_torrent() {
        torrent::clean_up(&entry.kept, leftover);
    } else if !matches!(entry.kept.stage, Stage::Finished { .. }) {
        forget_unfinished(path);
    } else if leftover == Leftover::Delete {
        let _ = std::fs::remove_file(path);
    }
}

fn shown_name(kept: &Kept) -> String {
    kept.path
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .or_else(|| kept.name.clone())
        .unwrap_or_else(|| {
            let name = kept.source.name();

            safe_name(&name).unwrap_or(name)
        })
}

fn row_of(id: Id, kept: &Kept, state: &State, (down, up): (u64, u64)) -> Download {
    let left = kept.size.map(|size| size.saturating_sub(kept.done));

    Download {
        id,
        name: shown_name(kept),
        folder: kept
            .path
            .as_ref()
            .and_then(|path| path.parent())
            .unwrap_or(&kept.folder)
            .into(),
        state: state.clone(),
        size: kept.size,
        done: kept.done,
        down,
        up,
        time_left: left
            .filter(|_| down > 0 && *state == State::Downloading)
            .map(|left| Duration::from_secs(left.div_ceil(down))),
        added: kept.added,
        is_torrent: kept.source.is_torrent(),
        can_go_on: kept.can_go_on,
        limits: kept.limits,
    }
}

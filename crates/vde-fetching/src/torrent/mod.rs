pub(crate) mod bencode;
mod bits;
mod board;
mod crowd;
mod datagrams;
mod dht;
mod file_tree;
mod files;
mod info;
mod local;
mod merkle;
pub(crate) mod metainfo;
mod pipe;
mod program;
mod sums;
mod swarm;
mod tracker;
pub(crate) mod utp;
mod web_seed;
mod words;

use std::{
    collections::HashMap,
    net::{Ipv6Addr, SocketAddr, SocketAddrV6, TcpListener},
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::net::{
    AddressFamily, SocketFlags, SocketType, bind, listen, socket_with,
    sockopt::{set_ipv6_v6only, set_socket_reuseaddr},
};
use smol::{
    Async, Task, Timer,
    channel::{Receiver, Sender},
    future::FutureExt,
};

use self::{
    bits::Bits,
    board::Board,
    crowd::Crowd,
    datagrams::Ports,
    dht::Dht,
    files::{Files, keep_bits, kept_bits},
    info::{ReachWays, ask_around, reach},
    local::{LocalDiscovery, LocalRegistration},
    metainfo::{Identity, InfoHash, Metainfo, Name, NotATorrent},
    pipe::Line,
    sums::{Sums, Verdict},
    swarm::Swarm,
    tracker::{Announcer, Occasion},
    utp::Utp,
    web_seed::WebSeeds,
};
use crate::{
    Clash, Found, Id, Leftover, Magnet, Priority, Reason, Setup, SharedFile, Source, Torrent,
    disk::{CannotOpen, disk_reason, has_room, journal_of, moved_into_place, reserve, unfinished},
    haul::{Facts, Outcome},
    http::{Client, Crew},
    list::{Kept, Stage},
    progress::Progress,
    throttle::Throttle,
};

const TICK: Duration = Duration::from_millis(500);
const NOTED_EVERY: Duration = Duration::from_secs(5);
const SERVES_ANEW: Duration = Duration::from_secs(5);
const PASSES_PEOPLE_ON: Duration = Duration::from_secs(60);
const LOOKS_AROUND_EVERY: Duration = Duration::from_secs(300);
const LOOKS_AROUND_SOON: Duration = Duration::from_secs(5);
const TO_FIND_ANYBODY: Duration = Duration::from_secs(90);
const TO_BE_WELCOMED: Duration = Duration::from_secs(10);
const MEETS_AT_ONCE: usize = 16;
const MOST_WAITING: usize = 64;
const MOST_TRACKERS: usize = 40;

type Running = HashMap<InfoHash, (Id, Arc<Swarm>)>;

pub(crate) struct Share {
    pub(crate) id: Id,
    pub(crate) source: Source,
    pub(crate) folder: PathBuf,
    pub(crate) name: Option<String>,
    pub(crate) kept: Option<PathBuf>,
    pub(crate) clash: Clash,
    pub(crate) files: Vec<Priority>,
    pub(crate) progress: Arc<Progress>,
    pub(crate) facts: Arc<Mutex<Facts>>,
    pub(crate) down: [Arc<Throttle>; 2],
    pub(crate) up: [Arc<Throttle>; 2],
    pub(crate) by_server: u32,
    pub(crate) people: u32,
    pub(crate) share_until: Option<f32>,
    pub(crate) tell_whole: Box<dyn Fn(PathBuf) + Send + Sync>,
    pub(crate) stop: Receiver<()>,
}

pub(crate) struct Swarms {
    crew: Crew,
    client: Arc<Client>,
    own_id: [u8; 20],
    shares: bool,
    finds_local: bool,
    meeting_points: Vec<String>,
    wanted_port: u16,
    local_loopback: Option<u16>,
    disable_ipv6: bool,
    disable_tcp_peers: bool,
    disable_utp: bool,
    disable_peer_encryption: bool,
    open: OnceLock<Open>,
    running: Arc<Mutex<Running>>,
}

#[derive(Default)]
struct Open {
    port: Option<u16>,
    utp: Option<Arc<Utp>>,
    dht: Option<Arc<Dht>>,
    local: Option<Arc<LocalDiscovery>>,
}

struct Begun {
    path: PathBuf,
    root: PathBuf,
    have: Bits,
}

impl Swarms {
    pub(crate) fn new(crew: Crew, client: Arc<Client>, setup: &Setup) -> Arc<Self> {
        let mut own_id = *b"-VF0100-000000000000";

        let _ = getrandom::fill(&mut own_id[8..]);

        Arc::new(Self {
            crew,
            client,
            own_id,
            shares: setup.share_with_strangers,
            finds_local: setup.find_local_peers,
            meeting_points: setup.meeting_points.clone(),
            wanted_port: setup.port.unwrap_or(0),
            local_loopback: setup.local_peers_loopback,
            disable_ipv6: setup.disable_ipv6,
            disable_tcp_peers: setup.disable_tcp_peers,
            disable_utp: setup.disable_utp,
            disable_peer_encryption: setup.disable_peer_encryption,
            open: OnceLock::new(),
            running: Arc::default(),
        })
    }

    pub(crate) fn choose(&self, id: Id, files: &[Priority]) {
        for (running, swarm) in self.running.lock().values() {
            if *running == id {
                swarm.board.lock().choose(&swarm.metainfo, files);
                *swarm.priorities.lock() = files.to_vec();
                swarm.tell_of_a_change();
            }
        }
    }

    pub(crate) async fn inspect(&self, magnet: Magnet) -> Result<Found, Reason> {
        let crowd = Arc::new(Crowd::default());
        let torrent = self.described(&magnet, &crowd, &Arc::default()).await?;
        let priorities = magnet.selected_priorities(&torrent.0);

        Ok(found(torrent, crowd.size(), priorities))
    }

    pub(crate) async fn run(&self, mut share: Share) -> Outcome {
        let stop = share.stop.clone();
        let crowd = Arc::new(Crowd::default());
        let described = async {
            Some(match &share.source {
                Source::Torrent(torrent) => Ok(torrent.clone()),
                Source::Magnet(magnet) => self.described(magnet, &crowd, &share.progress).await,
                Source::Link(_) => Err(Reason::NobodyHasTheList),
            })
        };

        let torrent = described
            .or(async {
                let _ = stop.recv().await;

                None
            })
            .await;

        match torrent {
            None => Outcome::Stopped,
            Some(Err(reason)) => Outcome::Failed { reason, wait: None },

            Some(Ok(torrent)) => {
                if share.files.is_empty()
                    && let Source::Magnet(magnet) = &share.source
                {
                    let chosen = magnet.selected_priorities(&torrent.0);

                    if !chosen.is_empty() {
                        share.files = chosen.clone();
                        share.facts.lock().files = Some(chosen);
                    }
                }

                share.facts.lock().torrent = Some(torrent.clone());
                self.share(share, torrent, crowd)
                    .await
                    .unwrap_or_else(|reason| Outcome::Failed { reason, wait: None })
            }
        }
    }

    fn open(&self) -> &Open {
        self.open.get_or_init(|| {
            if !self.shares {
                return Open::default();
            }

            let tcp_port = (!self.disable_tcp_peers)
                .then(|| self.welcome_everybody())
                .flatten();
            let ports = Ports::open(
                &self.crew,
                tcp_port.unwrap_or(self.wanted_port),
                !self.disable_ipv6,
            );
            let allow_utp = !self.disable_utp && !self.client.has_proxy();

            let utp = allow_utp.then(|| Utp::start(&self.crew, &ports)).flatten();

            if let Some(utp) = &utp {
                self.accept_utp(utp.clone());
            }

            let port = tcp_port.or_else(|| utp.as_ref().and_then(|_| ports.port()));
            let local = self
                .finds_local
                .then(|| {
                    port.and_then(|port| {
                        LocalDiscovery::start(&self.crew, port, self.local_loopback)
                    })
                })
                .flatten();

            Open {
                port,
                utp,
                dht: Dht::start(
                    &self.crew,
                    self.client.clone(),
                    &ports,
                    self.meeting_points.clone(),
                ),
                local,
            }
        })
    }

    fn reach_ways(&self) -> ReachWays {
        ReachWays {
            utp: self.open().utp.clone(),
            allow_tcp: !self.disable_tcp_peers,
            try_encrypted: !self.disable_peer_encryption,
        }
    }

    fn welcome_everybody(&self) -> Option<u16> {
        let (listeners, port) = self.open_listeners()?;

        for listener in listeners {
            self.accept_on(listener);
        }

        Some(port)
    }

    fn open_listeners(&self) -> Option<(Vec<Async<TcpListener>>, u16)> {
        let any_v4 = |port| SocketAddr::from(([0, 0, 0, 0], port));
        let allow_v6 = !self.disable_ipv6;

        if self.wanted_port == 0 && allow_v6 {
            for _ in 0..3 {
                if let Ok(v4) = Async::<TcpListener>::bind(any_v4(0))
                    && let Ok(port) = v4.get_ref().local_addr().map(|address| address.port())
                    && let Some(v6) = open_v6_listener(port)
                {
                    return Some((vec![v4, v6], port));
                }
            }
        }

        if let Ok(v4) = Async::<TcpListener>::bind(any_v4(self.wanted_port))
            .or_else(|_| Async::<TcpListener>::bind(any_v4(0)))
            && let Ok(port) = v4.get_ref().local_addr().map(|address| address.port())
        {
            let mut listeners = vec![v4];

            if allow_v6 && let Some(v6) = open_v6_listener(port) {
                listeners.push(v6);
            }

            return Some((listeners, port));
        }

        if allow_v6
            && let Some(v6) = open_v6_listener(self.wanted_port).or_else(|| open_v6_listener(0))
            && let Ok(port) = v6.get_ref().local_addr().map(|address| address.port())
        {
            return Some((vec![v6], port));
        }

        None
    }

    fn accept_on(&self, listener: Async<TcpListener>) {
        let running = self.running.clone();
        let crew = self.crew.clone();
        let own_id = self.own_id;

        self.crew
            .spawn(async move {
                let waiting = Arc::new(());

                loop {
                    let Ok((socket, address)) = listener.accept().await else {
                        Timer::after(Duration::from_secs(1)).await;
                        continue;
                    };
                    let shared: Vec<Name> = running
                        .lock()
                        .iter()
                        .filter_map(|(hash, (_, swarm))| swarm.metainfo.identity.name(hash))
                        .collect();

                    if shared.is_empty() || Arc::strong_count(&waiting) > MOST_WAITING {
                        continue;
                    }

                    let (running, waiting) = (running.clone(), waiting.clone());

                    crew.spawn(async move {
                        let met = async {
                            pipe::welcome(Line::tcp(socket), &shared, &own_id)
                                .await
                                .ok()
                        }
                        .or(async {
                            Timer::after(TO_BE_WELCOMED).await;

                            None
                        })
                        .await
                        .filter(|met| met.their_id != own_id);

                        drop(waiting);

                        let Some(met) = met else {
                            return;
                        };
                        let swarm = running
                            .lock()
                            .get(&met.info_hash)
                            .map(|(_, swarm)| swarm.clone());

                        if let Some(swarm) = swarm
                            && !swarm.crowd.is_banned(address)
                            && swarm.peer_count() < swarm.most_people
                        {
                            swarm.attend(met, address, false).await;
                        }
                    })
                    .detach();
                }
            })
            .detach();
    }

    fn accept_utp(&self, utp: Arc<Utp>) {
        let running = self.running.clone();
        let crew = self.crew.clone();
        let own_id = self.own_id;

        self.crew
            .spawn(async move {
                let waiting = Arc::new(());

                while let Some((stream, address)) = utp.accept().await {
                    let shared: Vec<Name> = running
                        .lock()
                        .iter()
                        .filter_map(|(hash, (_, swarm))| swarm.metainfo.identity.name(hash))
                        .collect();

                    if shared.is_empty() || Arc::strong_count(&waiting) > MOST_WAITING {
                        continue;
                    }

                    let (running, waiting) = (running.clone(), waiting.clone());

                    crew.spawn(async move {
                        let met = async {
                            pipe::welcome(Line::utp(stream), &shared, &own_id)
                                .await
                                .ok()
                        }
                        .or(async {
                            Timer::after(TO_BE_WELCOMED).await;

                            None
                        })
                        .await
                        .filter(|met| met.their_id != own_id);

                        drop(waiting);

                        let Some(met) = met else {
                            return;
                        };
                        let swarm = running
                            .lock()
                            .get(&met.info_hash)
                            .map(|(_, swarm)| swarm.clone());

                        if let Some(swarm) = swarm
                            && !swarm.crowd.is_banned(address)
                            && swarm.peer_count() < swarm.most_people
                        {
                            swarm.attend(met, address, false).await;
                        }
                    })
                    .detach();
                }
            })
            .detach();
    }

    fn announcers(
        &self,
        identity: &Identity,
        crowd: &Arc<Crowd>,
        progress: &Arc<Progress>,
    ) -> Vec<Announcer> {
        identity
            .names()
            .into_iter()
            .map(|name| Announcer {
                client: self.client.clone(),
                crowd: crowd.clone(),
                progress: progress.clone(),
                info_hash: name.hash,
                own_id: self.own_id,
                port: self.open().port.unwrap_or(1),
            })
            .collect()
    }

    fn listen_nearby(
        &self,
        identity: &Identity,
        crowd: &Arc<Crowd>,
        wake: Option<&Sender<()>>,
    ) -> Vec<LocalRegistration> {
        identity
            .names()
            .iter()
            .filter_map(|name| {
                self.open()
                    .local
                    .as_ref()
                    .map(|local| local.register(name.hash, crowd.clone(), wake.cloned()))
            })
            .collect()
    }

    fn search(
        &self,
        announcer: &Announcer,
        trackers: &[String],
        is_private: bool,
    ) -> Vec<Task<()>> {
        let mut tasks: Vec<Task<()>> = trackers
            .iter()
            .take(MOST_TRACKERS)
            .map(|tracker| {
                self.crew
                    .spawn(announcer.clone().keep_announcing(tracker.clone()))
            })
            .collect();

        if let Some(dht) = self.open().dht.clone().filter(|_| !is_private) {
            let (crew, crowd) = (self.crew.clone(), announcer.crowd.clone());
            let (info_hash, port) = (announcer.info_hash, self.open().port);

            tasks.push(self.crew.spawn(async move {
                let mut soon = LOOKS_AROUND_SOON;

                loop {
                    dht.find(&crew, info_hash, &crowd, port).await;
                    Timer::after(if crowd.is_empty() {
                        soon
                    } else {
                        LOOKS_AROUND_EVERY
                    })
                    .await;
                    soon = (soon * 2).min(LOOKS_AROUND_EVERY);
                }
            }));
        }

        tasks
    }

    async fn described(
        &self,
        magnet: &Magnet,
        crowd: &Arc<Crowd>,
        progress: &Arc<Progress>,
    ) -> Result<Torrent, Reason> {
        for person in &magnet.people {
            if let Some((host, port)) = person.rsplit_once(':')
                && let Ok(port) = port.parse()
                && let Ok(addresses) = self.client.resolve(host, port).await
            {
                crowd.add(addresses);
            }
        }

        let announcers = self.announcers(&magnet.identity, crowd, progress);
        let _searching: Vec<Task<()>> = announcers
            .iter()
            .flat_map(|announcer| self.search(announcer, &magnet.trackers, false))
            .collect();
        let _nearby = self.listen_nearby(&magnet.identity, crowd, None);
        let asked = async {
            ask_around(
                &self.crew,
                crowd,
                magnet.identity,
                self.own_id,
                self.reach_ways(),
            )
            .await
            .map_err(reason_of)
        };
        let mut metainfo = asked
            .or(async {
                Timer::after(TO_FIND_ANYBODY).await;

                Err(Reason::NobodyHasTheList)
            })
            .await?;

        metainfo.trackers = magnet
            .trackers
            .iter()
            .map(|tracker| vec![tracker.clone()])
            .collect();
        metainfo.web_seeds = magnet.web_seeds.clone();

        Ok(Torrent(Arc::new(metainfo)))
    }

    async fn share(
        &self,
        share: Share,
        torrent: Torrent,
        crowd: Arc<Crowd>,
    ) -> Result<Outcome, Reason> {
        let metainfo = torrent.0;
        let progress = share.progress.clone();
        let described = metainfo.clone();
        let sums = Arc::new(smol::unblock(move || Sums::new(described)).await);

        let begun = match begin(&share, &metainfo, &sums).await {
            Ok(begun) => begun,
            Err(CannotOpen::Taken(path)) => return Ok(Outcome::NameTaken(path)),
            Err(CannotOpen::Reason(reason)) => return Err(reason),
        };
        let (changed, heard) = smol::channel::bounded(1);
        let mut board = Board::new(&metainfo, begun.have, &share.files);

        board.asks_only_for(sums.provable());

        let swarm = Arc::new(Swarm {
            crew: self.crew.clone(),
            files: Arc::new(Files::new(metainfo.clone(), begun.root)),
            sums,
            hashes_on_their_way: Mutex::default(),
            blocks_on_their_way: Mutex::default(),
            one_lands_at_a_time: Mutex::default(),
            board: Mutex::new(board),
            priorities: Mutex::new(share.files.clone()),
            peers: Mutex::default(),
            crowd: crowd.clone(),
            progress: progress.clone(),
            down: share.down.clone(),
            up: share.up.clone(),
            broken: Mutex::new(None),
            changed,
            own_port: self.open().port,
            shares_people: self.shares && !metainfo.private,
            most_people: share.people as usize,
            web_seeds: WebSeeds::new(&metainfo, share.by_server),
            metainfo: metainfo.clone(),
        });

        swarm.files.make_empty(&share.files)?;
        progress.set_size(Some(swarm.amounts().1));
        progress.show(swarm.clone());
        progress.can_go_on.store(true, Ordering::Relaxed);
        progress.is_checking.store(false, Ordering::Relaxed);
        progress.is_loading.store(true, Ordering::Relaxed);
        self.running.lock().extend(
            metainfo
                .identity
                .names()
                .iter()
                .map(|name| (name.hash, (share.id, swarm.clone()))),
        );

        let trackers: Vec<String> = metainfo.trackers.iter().flatten().cloned().collect();
        let announcers = self.announcers(&metainfo.identity, &crowd, &progress);

        let searching: Vec<Task<()>> = announcers
            .iter()
            .flat_map(|announcer| self.search(announcer, &trackers, metainfo.private))
            .collect();
        let nearby = if metainfo.private {
            Vec::new()
        } else {
            self.listen_nearby(&metainfo.identity, &crowd, Some(&swarm.changed))
        };
        let tell_trackers = |occasion| {
            for announcer in &announcers {
                for tracker in trackers.iter().take(MOST_TRACKERS) {
                    let (announcer, tracker) = (announcer.clone(), tracker.clone());

                    self.crew
                        .spawn(async move {
                            announcer.announce(&tracker, occasion).await;
                        })
                        .detach();
                }
            }
        };
        let outcome = self
            .lead(&share, &swarm, &begun.path, &heard, &tell_trackers)
            .await;

        for name in metainfo.identity.names() {
            self.running.lock().remove(&name.hash);
        }

        drop(nearby);
        drop(searching);
        swarm.let_all_go();
        tell_trackers(Occasion::Ends);

        outcome
    }

    async fn lead(
        &self,
        share: &Share,
        swarm: &Arc<Swarm>,
        path: &Path,
        heard: &Receiver<()>,
        tell_trackers: &(impl Fn(Occasion) + Sync),
    ) -> Result<Outcome, Reason> {
        let began = Instant::now();
        let journal = journal_of(path);
        let mut whole: Option<PathBuf> = None;
        let mut meeting: Vec<Task<()>> = Vec::new();
        let mut web_tasks: Vec<Task<()>> = Vec::new();
        let mut round = 0;
        let (mut noted_at, mut served_at, mut passed_at) = (began, began, began);
        let mut noted = swarm.board.lock().have.ones();
        let mut lacks_sums = true;

        loop {
            let now = Instant::now();
            let is_due = |at: Instant, after| now.saturating_duration_since(at) >= after;

            if let Some(reason) = swarm.broken.lock().take() {
                return Err(reason);
            }

            if lacks_sums && !swarm.sums.lacks_some() {
                lacks_sums = false;

                if let Some(metainfo) = swarm.sums.metainfo_with_layers() {
                    share.facts.lock().torrent = Some(Torrent(Arc::new(metainfo)));
                }
            }

            let (done, size) = swarm.amounts();

            swarm.progress.done.store(done, Ordering::Relaxed);

            if whole.is_none() {
                swarm.progress.set_size(Some(size));

                if swarm.board.lock().has_all_it_wants() {
                    let finished = make_whole(share, swarm, path).await?;

                    swarm.progress.is_sharing.store(true, Ordering::Relaxed);
                    (share.tell_whole)(finished.clone());
                    tell_trackers(Occasion::IsWhole);
                    whole = Some(finished);
                }
            }

            if let Some(path) = &whole
                && share.share_until.is_none_or(|ratio| swarm.ratio() >= ratio)
            {
                return Ok(finished(path.clone()));
            }

            meeting.retain(|task| !task.is_finished());

            while meeting.len() < MEETS_AT_ONCE
                && swarm.peer_count() + meeting.len() < swarm.most_people
                && let Some(address) = swarm.crowd.next(now)
            {
                meeting.push(self.meet(swarm, address));
            }

            if whole.is_none() {
                swarm
                    .web_seeds
                    .start_more(swarm, &self.client, now, &mut web_tasks);
            } else {
                web_tasks.clear();
            }

            swarm.look_after(now, whole.is_some());

            if is_due(served_at, SERVES_ANEW)
                || is_due(served_at, TICK) && !is_due(began, SERVES_ANEW)
            {
                round += 1;
                served_at = now;
                swarm.choose_whom_to_serve(round, whole.is_some());
            }

            if is_due(passed_at, PASSES_PEOPLE_ON) {
                passed_at = now;
                swarm.pass_people_on();
            }

            let have = swarm.board.lock().have.ones();

            if whole.is_none() && have != noted && is_due(noted_at, NOTED_EVERY) {
                noted_at = now;
                noted = have;
                note(swarm, &journal).await?;
            }

            let is_stopped = async {
                let _ = share.stop.recv().await;

                true
            }
            .or(async {
                let _ = heard.recv().await;

                false
            })
            .or(async {
                Timer::at(now + TICK).await;

                false
            })
            .await;

            if is_stopped {
                return match whole {
                    Some(path) => Ok(finished(path)),

                    None => {
                        note(swarm, &journal).await?;

                        Ok(Outcome::Stopped)
                    }
                };
            }
        }
    }

    fn meet(&self, swarm: &Arc<Swarm>, address: SocketAddr) -> Task<()> {
        let swarm = swarm.clone();
        let own_id = self.own_id;
        let crew = self.crew.clone();
        let ways = self.reach_ways();

        self.crew.spawn(async move {
            if swarm.knows(address) {
                return;
            }

            match reach(
                &crew,
                address,
                &swarm.metainfo.identity.names(),
                &own_id,
                &ways,
            )
            .await
            {
                Some(met) => crew
                    .spawn(swarm.clone().attend(met, address, true))
                    .detach(),
                None => swarm.crowd.left(address, false),
            }
        })
    }
}

pub(crate) fn clean_up(kept: &Kept, leftover: Leftover) {
    let Some(path) = &kept.path else {
        return;
    };

    if !matches!(kept.stage, Stage::Finished { .. }) {
        remove_all(&unfinished(path));

        let _ = std::fs::remove_file(journal_of(path));
    } else if leftover == Leftover::Delete {
        remove_all(path);
    }
}

pub(crate) fn found(torrent: Torrent, people: u32, priorities: Vec<Priority>) -> Found {
    Found {
        name: torrent.0.name.clone(),
        size: Some(torrent.0.size),
        can_go_on: true,
        files: torrent.0.files.clone().into(),
        priorities,
        people,
        source: Source::Torrent(torrent),
    }
}

pub(crate) fn files_of(source: &Source, priorities: &[Priority]) -> Arc<[SharedFile]> {
    match source {
        Source::Torrent(torrent) => {
            Files::new(torrent.0.clone(), PathBuf::new()).shown(&Bits::default(), priorities)
        }

        Source::Link(_) | Source::Magnet(_) => Arc::default(),
    }
}

const fn finished(path: PathBuf) -> Outcome {
    Outcome::Finished {
        path,
        is_settled: true,
    }
}

async fn begin(
    share: &Share,
    metainfo: &Arc<Metainfo>,
    sums: &Arc<Sums>,
) -> Result<Begun, CannotOpen> {
    if let Some(path) = &share.kept {
        let part = unfinished(path);

        if part.symlink_metadata().is_ok() {
            let have = match kept_bits(&journal_of(path), metainfo) {
                Some(have) => have,
                None => look_through(share, metainfo, sums, &part).await,
            };

            return Ok(Begun {
                path: path.clone(),
                root: part,
                have,
            });
        }

        if path.symlink_metadata().is_ok() {
            return Ok(Begun {
                path: path.clone(),
                root: path.clone(),
                have: look_through(share, metainfo, sums, path).await,
            });
        }
    }

    let wanted = share.kept.clone().unwrap_or_else(|| {
        share
            .folder
            .join(share.name.as_deref().unwrap_or(&metainfo.name))
    });
    let size = metainfo
        .files
        .iter()
        .enumerate()
        .filter(|(place, file)| {
            !file.is_padding && share.files.get(*place) != Some(&Priority::Skip)
        })
        .map(|(_, file)| file.size)
        .sum();
    let path = reserve(&wanted, share.clash, metainfo.in_a_folder)?;
    let root = unfinished(&path);

    if let Err(reason) = has_room(&root, size) {
        remove_all(&root);

        return Err(CannotOpen::Reason(reason));
    }

    share.facts.lock().path = Some(path.clone());

    Ok(Begun {
        path,
        root,
        have: Bits::new(metainfo.piece_count()),
    })
}

async fn look_through(
    share: &Share,
    metainfo: &Arc<Metainfo>,
    sums: &Arc<Sums>,
    root: &Path,
) -> Bits {
    let files = Files::new(metainfo.clone(), root.to_owned());
    let (metainfo, sums) = (metainfo.clone(), sums.clone());
    let progress = share.progress.clone();
    let is_stopped = Arc::new(AtomicBool::new(false));
    let stops = is_stopped.clone();

    progress.checked.store(0, Ordering::Relaxed);
    progress.is_checking.store(true, Ordering::Relaxed);

    let looking = smol::unblock(move || {
        let mut have = Bits::new(metainfo.piece_count());

        for piece in 0..metainfo.piece_count() {
            if is_stopped.load(Ordering::Relaxed) {
                break;
            }

            if files.judged(piece, &sums) == Verdict::Right {
                have.set(piece);
            }

            progress
                .checked
                .fetch_add(metainfo.piece_size(piece).into(), Ordering::Relaxed);
        }

        for piece in sums.prove_by_what_was_found().right {
            have.set(piece);
        }

        have
    });

    async {
        let _ = share.stop.recv().await;

        stops.store(true, Ordering::Relaxed);
        std::future::pending().await
    }
    .or(looking)
    .await
}

async fn note(swarm: &Arc<Swarm>, journal: &Path) -> Result<(), Reason> {
    let swarm = swarm.clone();
    let journal = journal.to_owned();

    smol::unblock(move || {
        let have = swarm.board.lock().have.clone();

        swarm.files.settle()?;
        keep_bits(&journal, &swarm.metainfo, &have)
            .map_err(|trouble| disk_reason(&journal, &trouble, 0))
    })
    .await
}

async fn make_whole(share: &Share, swarm: &Arc<Swarm>, path: &Path) -> Result<PathBuf, Reason> {
    let whole = swarm.clone();
    let clash = share.clash;
    let path = path.to_owned();

    let finished = smol::unblock(move || {
        whole.prove_what_is_whole()?;
        whole.files.settle()?;

        if unfinished(&path).symlink_metadata().is_err() {
            return Ok(path);
        }

        whole.files.drop_skipped(&whole.priorities.lock());

        let finished = moved_into_place(&path, clash)?;

        whole.files.moved_to(finished.clone());

        Ok(finished)
    })
    .await?;

    share.facts.lock().path = Some(finished.clone());

    Ok(finished)
}

fn open_v6_listener(port: u16) -> Option<Async<TcpListener>> {
    let fd = socket_with(
        AddressFamily::INET6,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )
    .ok()?;

    set_socket_reuseaddr(&fd, true).ok()?;
    set_ipv6_v6only(&fd, true).ok()?;
    bind(&fd, &SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, port, 0, 0)).ok()?;
    listen(&fd, 128).ok()?;

    Async::new(TcpListener::from(fd)).ok()
}

const fn reason_of(why: NotATorrent) -> Reason {
    match why {
        NotATorrent::HalvesDiffer => Reason::TorrentHalvesDiffer,
        NotATorrent::TooNew { version } => Reason::TorrentTooNew { version },

        NotATorrent::Unreadable | NotATorrent::OneRootForTwoSizes | NotATorrent::LayersDiffer => {
            Reason::TorrentUnreadable
        }
    }
}

fn remove_all(path: &Path) {
    let is_folder = path
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir());
    let _ = if is_folder {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
}

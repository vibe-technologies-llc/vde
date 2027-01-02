use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use smol::{
    Timer,
    channel::{Receiver, Sender, unbounded},
    future::FutureExt,
};

use super::{
    bencode::{Value, Writer as Bencode},
    bits::Bits,
    board::{Block, Board, Giver, Put},
    crowd::{Crowd, compact, compact_people, compact_people_of_six},
    files::Files,
    metainfo::{BLOCK, Metainfo},
    pipe::{Met, Reader, Writer},
    web_seed::WebSeeds,
    words::{self, INFO_PART, OUR_INFO, OUR_PEOPLE, PIECE_HEAD, Ways, Word},
};
use crate::{
    Connection, ConnectionState, Priority, Reason, Via, WorkedPart,
    http::Crew,
    parts::Spans,
    progress::{Progress, Seen, Sight},
    throttle::Throttle,
};

const FEWEST_ASKED: usize = 16;
const MOST_ASKED: usize = 400;
const USUALLY_ASKED: usize = 250;
const MOST_TO_SERVE: usize = 500;
const LARGEST_SERVED: u32 = 128 * 1024;
const SAYS_SOMETHING: Duration = Duration::from_secs(90);
const IS_GONE: Duration = Duration::from_secs(160);
const IS_SLACK: Duration = Duration::from_secs(20);
const MOST_BROKEN: u32 = 3;
const SERVED_AT_ONCE: usize = 4;
const MOST_TOLD: usize = 50;
const MOST_HEARD: usize = 200;

pub(crate) struct Swarm {
    pub(crate) crew: Crew,
    pub(crate) metainfo: Arc<Metainfo>,
    pub(crate) files: Files,
    pub(crate) board: Mutex<Board>,
    pub(crate) priorities: Mutex<Vec<Priority>>,
    pub(crate) peers: Mutex<Vec<Arc<Peer>>>,
    pub(crate) crowd: Arc<Crowd>,
    pub(crate) progress: Arc<Progress>,
    pub(crate) down: [Arc<Throttle>; 2],
    pub(crate) up: [Arc<Throttle>; 2],
    pub(crate) broken: Mutex<Option<Reason>>,
    pub(crate) changed: Sender<()>,
    pub(crate) own_port: Option<u16>,
    pub(crate) shares_people: bool,
    pub(crate) most_people: usize,
    pub(crate) web_seeds: WebSeeds,
}

pub(crate) struct Peer {
    address: SocketAddr,
    is_ours: bool,
    is_encrypted: bool,
    orders: Sender<Say>,
    gone: Sender<()>,
    has: Mutex<Bits>,
    asked: Mutex<Vec<Block>>,
    ways: Mutex<Ways>,
    cancelled: Mutex<Vec<Block>>,
    to_serve: AtomicUsize,
    is_choked: AtomicBool,
    is_interested: AtomicBool,
    chokes_us: AtomicBool,
    interests_us: AtomicBool,
    broken_pieces: AtomicU32,
    down: AtomicU64,
    up: AtomicU64,
    pace: Mutex<Pace>,
}

struct Pace {
    heard_at: Instant,
    gave_at: Instant,
    sampled_at: Instant,
    down: u64,
    up: u64,
    down_speed: f64,
    up_speed: f64,
}

enum Say {
    Words(Vec<u8>),
    Serve(Block, u32),
}

impl Peer {
    fn new(address: SocketAddr, met: &Met, is_ours: bool, count: u32) -> (Self, Heard) {
        let (orders, to_say) = unbounded();
        let (gone, is_gone) = smol::channel::bounded(1);
        let now = Instant::now();

        (
            Self {
                address,
                is_ours,
                is_encrypted: met.is_encrypted,
                orders,
                gone,
                has: Mutex::new(Bits::new(count)),
                asked: Mutex::default(),
                ways: Mutex::default(),
                cancelled: Mutex::default(),
                to_serve: AtomicUsize::new(0),
                is_choked: AtomicBool::new(true),
                is_interested: AtomicBool::new(false),
                chokes_us: AtomicBool::new(true),
                interests_us: AtomicBool::new(false),
                broken_pieces: AtomicU32::new(0),
                down: AtomicU64::new(0),
                up: AtomicU64::new(0),
                pace: Mutex::new(Pace {
                    heard_at: now,
                    gave_at: now,
                    sampled_at: now,
                    down: 0,
                    up: 0,
                    down_speed: 0.0,
                    up_speed: 0.0,
                }),
            },
            Heard { to_say, is_gone },
        )
    }

    fn say(&self, words: Vec<u8>) {
        let _ = self.orders.try_send(Say::Words(words));
    }

    fn leave(&self) {
        self.gone.close();
    }

    fn sample(&self, now: Instant) {
        let (down, up) = (
            self.down.load(Ordering::Relaxed),
            self.up.load(Ordering::Relaxed),
        );
        let mut pace = self.pace.lock();

        let seconds = now.saturating_duration_since(pace.sampled_at).as_secs_f64();

        if seconds > 0.1 {
            let mixed = |before: f64, bytes: u64| before.mul_add(0.6, bytes as f64 / seconds * 0.4);

            pace.down_speed = mixed(pace.down_speed, down - pace.down);
            pace.up_speed = mixed(pace.up_speed, up - pace.up);
            pace.down = down;
            pace.up = up;
            pace.sampled_at = now;
        }
    }
}

struct Heard {
    to_say: Receiver<Say>,
    is_gone: Receiver<()>,
}

impl Swarm {
    pub(crate) fn ratio(&self) -> f32 {
        self.progress.up.load(Ordering::Relaxed) as f32 / self.metainfo.size as f32
    }

    pub(crate) fn amounts(&self) -> (u64, u64) {
        let have = self.board.lock().have.clone();

        self.files.amounts(&have, &self.priorities.lock())
    }

    pub(crate) fn let_all_go(&self) {
        for peer in self.peers.lock().iter() {
            peer.leave();
        }
    }

    pub(crate) fn peer_count(&self) -> usize {
        self.peers.lock().len()
    }

    pub(crate) fn knows(&self, address: SocketAddr) -> bool {
        self.peers.lock().iter().any(|peer| peer.address == address)
    }

    pub(crate) async fn attend(self: Arc<Self>, met: Met, address: SocketAddr, is_ours: bool) {
        let (peer, heard) = Peer::new(address, &met, is_ours, self.metainfo.piece_count());
        let peer = Arc::new(peer);

        {
            let mut peers = self.peers.lock();

            if peers.iter().any(|known| known.address == address) {
                return;
            }

            peers.push(peer.clone());
        }

        let have = self.board.lock().have.clone();

        if have.ones() > 0 {
            peer.say(words::bits(have.bytes()));
        }

        if met.speaks_extensions {
            peer.say(Ways::ours(
                Some(self.metainfo.info.len()),
                self.own_port,
                self.shares_people,
            ));
        }

        let speaking = self
            .crew
            .spawn(self.clone().speak(peer.clone(), met.writer, heard.to_say));
        let mut reader = met.reader;

        let result = self
            .listen(&peer, &mut reader)
            .or(async {
                let _ = heard.is_gone.recv().await;

                Ok(())
            })
            .await;

        drop(speaking);
        self.peers.lock().retain(|known| !Arc::ptr_eq(known, &peer));

        {
            let mut board = self.board.lock();

            board.loses(&peer.has.lock());

            for block in std::mem::take(&mut *peer.asked.lock()) {
                board.give_back(block);
            }
        }

        let was_useful = peer.down.load(Ordering::Relaxed) + peer.up.load(Ordering::Relaxed) > 0;
        let was_wrong = result.is_err_and(|trouble| trouble.kind() == io::ErrorKind::InvalidData);

        if was_wrong && !was_useful {
            self.crowd.ban(address);
        }

        self.crowd.left(address, was_useful);
        self.tell_of_a_change();
    }

    pub(crate) fn tell_of_a_change(&self) {
        let _ = self.changed.try_send(());
    }

    async fn speak(self: Arc<Self>, peer: Arc<Peer>, mut writer: Writer, to_say: Receiver<Say>) {
        loop {
            let next = async { to_say.recv().await.map(Some) }
                .or(async {
                    Timer::after(SAYS_SOMETHING).await;

                    Ok(None)
                })
                .await;
            let said = match next {
                Err(_) => break,
                Ok(None) => writer.write(&mut [0; 4]).await,
                Ok(Some(Say::Words(mut words))) => writer.write(&mut words).await,

                Ok(Some(Say::Serve(block, length))) => {
                    peer.to_serve.fetch_sub(1, Ordering::Relaxed);
                    self.serve(&peer, &mut writer, block, length).await
                }
            };

            if said.is_err() {
                break;
            }
        }

        peer.leave();
    }

    async fn serve(
        &self,
        peer: &Peer,
        writer: &mut Writer,
        (piece, begin): Block,
        length: u32,
    ) -> io::Result<()> {
        let was_cancelled = {
            let mut cancelled = peer.cancelled.lock();

            let before = cancelled.len();

            cancelled.retain(|block| *block != (piece, begin));
            cancelled.len() != before
        };

        if was_cancelled || peer.is_choked.load(Ordering::Relaxed) {
            return Ok(());
        }

        let at = u64::from(piece) * u64::from(self.metainfo.piece_length) + u64::from(begin);
        let mut message = Vec::with_capacity(4 + PIECE_HEAD + length as usize);

        message.extend_from_slice(&(length + PIECE_HEAD as u32).to_be_bytes());
        message.push(7);
        message.extend_from_slice(&piece.to_be_bytes());
        message.extend_from_slice(&begin.to_be_bytes());
        message.resize(4 + PIECE_HEAD + length as usize, 0);

        if self.files.read(at, &mut message[4 + PIECE_HEAD..]).is_err() {
            return Ok(());
        }

        for throttle in &self.up {
            throttle.take(length as usize).await;
        }

        writer.write(&mut message).await?;
        peer.up.fetch_add(length.into(), Ordering::Relaxed);
        self.progress.up.fetch_add(length.into(), Ordering::Relaxed);

        Ok(())
    }

    async fn listen(self: &Arc<Self>, peer: &Arc<Peer>, reader: &mut Reader) -> io::Result<()> {
        loop {
            let word = Word::hear(reader).await?;

            peer.pace.lock().heard_at = Instant::now();

            match word {
                Word::Silence | Word::Unknown => {}

                Word::Choke => {
                    peer.chokes_us.store(true, Ordering::Relaxed);

                    let mut board = self.board.lock();

                    for block in std::mem::take(&mut *peer.asked.lock()) {
                        board.give_back(block);
                    }
                }

                Word::Unchoke => {
                    peer.chokes_us.store(false, Ordering::Relaxed);
                    self.ask_more(peer);
                }

                Word::Interested => peer.interests_us.store(true, Ordering::Relaxed),
                Word::NotInterested => peer.interests_us.store(false, Ordering::Relaxed),
                Word::Have(piece) => self.hear_have(peer, piece)?,
                Word::Bits(bytes) => self.hear_bits(peer, &bytes)?,
                Word::Request(block, length) => self.hear_request(peer, block, length)?,

                Word::Cancel(block) => {
                    let mut cancelled = peer.cancelled.lock();

                    if cancelled.len() < MOST_TO_SERVE && peer.to_serve.load(Ordering::Relaxed) > 0
                    {
                        cancelled.push(block);
                    }
                }

                Word::Piece(block, length) => {
                    self.take(peer, block, length, reader).await?;
                    reader.used(PIECE_HEAD + length);

                    for throttle in &self.down {
                        throttle.take(length).await;
                    }

                    self.ask_more(peer);
                }

                Word::Extended(way, body) => self.hear_extended(peer, way, &body)?,
            }
        }
    }

    fn hear_have(&self, peer: &Peer, piece: u32) -> io::Result<()> {
        if piece >= self.metainfo.piece_count() {
            return Err(broken());
        }

        let is_wanted = {
            let mut board = self.board.lock();
            let mut has = peer.has.lock();

            if !has.has(piece) {
                has.set(piece);
                board.sees_one(piece);
            }

            board.wants(piece)
        };

        if is_wanted {
            self.show_interest(peer, true);
            self.ask_more(peer);
        }

        Ok(())
    }

    fn hear_bits(&self, peer: &Peer, bytes: &[u8]) -> io::Result<()> {
        let bits = Bits::read(bytes, self.metainfo.piece_count()).ok_or_else(broken)?;
        let is_interesting = {
            let mut board = self.board.lock();
            let mut has = peer.has.lock();

            board.loses(&has);
            board.sees(&bits);
            *has = bits;
            board.is_interesting(&has)
        };

        self.show_interest(peer, is_interesting);
        self.ask_more(peer);

        Ok(())
    }

    fn hear_request(&self, peer: &Peer, block: Block, length: u32) -> io::Result<()> {
        let fits = self.board.lock().have.has(block.0)
            && length <= LARGEST_SERVED
            && block
                .1
                .checked_add(length)
                .is_some_and(|end| end <= self.metainfo.piece_size(block.0));

        if !fits {
            return Err(broken());
        }

        if !peer.is_choked.load(Ordering::Relaxed)
            && peer.to_serve.load(Ordering::Relaxed) < MOST_TO_SERVE
        {
            peer.to_serve.fetch_add(1, Ordering::Relaxed);

            let _ = peer.orders.try_send(Say::Serve(block, length));
        }

        Ok(())
    }

    async fn take(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        block: Block,
        length: usize,
        reader: &mut Reader,
    ) -> io::Result<()> {
        let message = reader.need(PIECE_HEAD + length).await?;
        let was_asked = {
            let mut asked = peer.asked.lock();

            match asked.iter().position(|known| *known == block) {
                Some(place) => {
                    asked.swap_remove(place);
                    true
                }

                None => false,
            }
        };

        peer.down.fetch_add(length as u64, Ordering::Relaxed);
        self.progress
            .down
            .fetch_add(length as u64, Ordering::Relaxed);

        if !was_asked {
            return Ok(());
        }

        {
            let mut board = self.board.lock();

            if board.block_length(block) as usize != length {
                board.give_back(block);

                return Err(broken());
            }

            if !board.needs(block) {
                return Ok(());
            }
        }

        let at = u64::from(block.0) * u64::from(self.metainfo.piece_length) + u64::from(block.1);

        if let Err(reason) = self.files.write(at, &message[PIECE_HEAD..]) {
            self.broken.lock().get_or_insert(reason);
            self.tell_of_a_change();

            return Ok(());
        }

        peer.pace.lock().gave_at = Instant::now();

        let put = self.board.lock().put(block, Giver::Peer(peer.address));

        match put {
            Put::Unwanted => {}
            Put::Kept => self.cancel_elsewhere(peer, block, length),

            Put::PieceIsFull => {
                self.cancel_elsewhere(peer, block, length);
                self.check(block.0);
            }
        }

        Ok(())
    }

    fn cancel_elsewhere(&self, peer: &Arc<Peer>, block: Block, length: usize) {
        for other in self.peers.lock().iter() {
            if Arc::ptr_eq(other, peer) {
                continue;
            }

            let mut asked = other.asked.lock();

            if let Some(place) = asked.iter().position(|known| *known == block) {
                let mut words = Vec::new();

                asked.swap_remove(place);
                words::push_request(&mut words, 8, block, length as u32);
                other.say(words);
            }
        }
    }

    pub(crate) fn cancel_piece_elsewhere(&self, piece: u32) {
        let board = self.board.lock();

        for other in self.peers.lock().iter() {
            let mut asked = other.asked.lock();
            let mut words = Vec::new();
            let mut index = 0;

            while index < asked.len() {
                if asked[index].0 == piece {
                    let block = asked.swap_remove(index);

                    words::push_request(&mut words, 8, block, board.block_length(block));
                } else {
                    index += 1;
                }
            }

            if !words.is_empty() {
                other.say(words);
            }
        }
    }

    pub(crate) fn check(self: &Arc<Self>, piece: u32) {
        let swarm = self.clone();

        self.crew
            .spawn(async move {
                let looked_at = swarm.clone();
                let is_right = smol::unblock(move || looked_at.files.is_right(piece)).await;
                let givers = swarm.board.lock().checked(piece, is_right);

                if is_right {
                    for peer in swarm.peers.lock().iter() {
                        if !peer.has.lock().has(piece) {
                            peer.say(words::have(piece));
                        }
                    }
                } else {
                    swarm.blame(&givers);
                }

                swarm.tell_of_a_change();
            })
            .detach();
    }

    fn blame(&self, givers: &[Giver]) {
        for peer in self
            .peers
            .lock()
            .iter()
            .filter(|peer| givers.contains(&Giver::Peer(peer.address)))
        {
            let times = peer.broken_pieces.fetch_add(1, Ordering::Relaxed) + 1;

            if givers.len() == 1 || times >= MOST_BROKEN {
                self.crowd.ban(peer.address);
                peer.leave();
            }
        }
    }

    fn show_interest(&self, peer: &Peer, is_interested: bool) {
        if peer.is_interested.swap(is_interested, Ordering::Relaxed) != is_interested {
            peer.say(words::plain(if is_interested { 2 } else { 3 }));
        }
    }

    fn ask_more(&self, peer: &Peer) {
        const SECONDS_AHEAD: f64 = 1.5;

        if peer.chokes_us.load(Ordering::Relaxed) || self.broken.lock().is_some() {
            return;
        }

        let speed = peer.pace.lock().down_speed;
        let most = peer
            .ways
            .lock()
            .most_requests
            .unwrap_or(USUALLY_ASKED)
            .clamp(FEWEST_ASKED, MOST_ASKED);

        let depth = ((speed * SECONDS_AHEAD / f64::from(BLOCK)) as usize + FEWEST_ASKED).min(most);
        let mut chance = [0; 4];

        let _ = getrandom::fill(&mut chance);
        let mut board = self.board.lock();
        let mut asked = peer.asked.lock();

        if asked.len() > depth * 3 / 4 {
            return;
        }

        let picked = board.pick(
            &peer.has.lock(),
            &asked,
            depth - asked.len(),
            u32::from_ne_bytes(chance),
        );

        if picked.is_empty() {
            return;
        }

        let mut words = Vec::with_capacity(picked.len() * 17);

        for block in &picked {
            words::push_request(&mut words, 6, *block, board.block_length(*block));
        }

        if asked.is_empty() {
            peer.pace.lock().gave_at = Instant::now();
        }

        asked.extend(picked);
        peer.say(words);
    }

    fn hear_extended(&self, peer: &Peer, way: u8, body: &[u8]) -> io::Result<()> {
        match way {
            0 => *peer.ways.lock() = Ways::read(body).ok_or_else(broken)?,

            OUR_INFO => {
                let (value, _) = Value::read_first(body).ok_or_else(broken)?;
                let kind = value.get("msg_type").and_then(Value::number);
                let part = value
                    .get("piece")
                    .and_then(Value::amount)
                    .and_then(|part| usize::try_from(part).ok());
                let way = peer.ways.lock().info;

                if let (Some(0), Some(part), Some(way)) = (kind, part, way) {
                    let info = &self.metainfo.info;
                    let start = part.saturating_mul(INFO_PART);

                    peer.say(if start < info.len() {
                        let end = (start + INFO_PART).min(info.len());

                        words::info_message(way, 1, part, Some((info.len(), &info[start..end])))
                    } else {
                        words::info_message(way, 2, part, None)
                    });
                }
            }

            OUR_PEOPLE if self.shares_people => {
                let (value, _) = Value::read_first(body).ok_or_else(broken)?;
                let bytes = |name: &str| value.get(name).and_then(Value::bytes).unwrap_or_default();

                self.crowd
                    .add(compact_people(bytes("added")).take(MOST_HEARD));
                self.crowd
                    .add(compact_people_of_six(bytes("added6")).take(MOST_HEARD));
            }

            _ => {}
        }

        Ok(())
    }

    pub(crate) fn look_after(&self, now: Instant, is_whole: bool) {
        self.web_seeds.sample(now);

        let peers = self.peers.lock().clone();

        for peer in peers {
            peer.sample(now);

            let (silent, slack) = {
                let pace = peer.pace.lock();

                (
                    now.saturating_duration_since(pace.heard_at),
                    now.saturating_duration_since(pace.gave_at),
                )
            };

            if silent > IS_GONE {
                peer.leave();
                continue;
            }

            let (is_interesting, has_all) = {
                let mut board = self.board.lock();

                if slack > IS_SLACK {
                    for block in std::mem::take(&mut *peer.asked.lock()) {
                        board.give_back(block);
                    }
                }

                let has = peer.has.lock();

                (board.is_interesting(&has), has.is_full())
            };

            self.show_interest(&peer, is_interesting);

            if is_interesting {
                self.ask_more(&peer);
            } else if is_whole && has_all {
                peer.leave();
            }
        }
    }

    pub(crate) fn choose_whom_to_serve(&self, round: usize, is_whole: bool) {
        const ROUNDS_OF_LUCK: usize = 3;

        let peers = self.peers.lock();
        let speed = |peer: &Peer| {
            let pace = peer.pace.lock();

            if is_whole {
                pace.up_speed
            } else {
                pace.down_speed
            }
        };

        let mut interested: Vec<(f64, &Arc<Peer>)> = peers
            .iter()
            .filter(|peer| peer.interests_us.load(Ordering::Relaxed))
            .map(|peer| (speed(peer), peer))
            .collect();

        interested.sort_by(|(one, _), (other, _)| other.total_cmp(one));

        let lucky = interested
            .len()
            .checked_sub(SERVED_AT_ONCE)
            .filter(|others| *others > 0)
            .map(|others| SERVED_AT_ONCE + round / ROUNDS_OF_LUCK % others);

        for (place, (_, peer)) in interested.iter().enumerate() {
            let is_served = place < SERVED_AT_ONCE || Some(place) == lucky;

            if peer.is_choked.swap(!is_served, Ordering::Relaxed) == is_served {
                peer.say(words::plain(u8::from(is_served)));
            }
        }
    }

    pub(crate) fn pass_people_on(&self) {
        if !self.shares_people {
            return;
        }

        let peers = self.peers.lock();
        let known: Vec<u8> = peers
            .iter()
            .filter_map(|peer| {
                if peer.is_ours {
                    return compact(peer.address);
                }

                let port = peer.ways.lock().port?;

                compact(SocketAddr::new(peer.address.ip(), port))
            })
            .take(MOST_TOLD)
            .flatten()
            .collect();
        let mut writer = Bencode::default();

        writer.table().text("added").bytes(&known).end();

        for peer in peers.iter() {
            let way = peer.ways.lock().people;

            if let Some(way) = way {
                peer.say(words::extended(way, &writer.0));
            }
        }
    }
}

impl Seen for Swarm {
    fn sight(&self) -> Sight {
        let length = u64::from(self.metainfo.piece_length);
        let (have, worked) = {
            let board = self.board.lock();
            let worked = board
                .begun()
                .map(|(piece, got)| {
                    let start = u64::from(piece) * length;

                    WorkedPart {
                        at: start + got,
                        until: start + u64::from(self.metainfo.piece_size(piece)),
                    }
                })
                .collect();

            (board.have.clone(), worked)
        };
        let mut finished = Spans::default();

        for piece in (0..self.metainfo.piece_count()).filter(|piece| have.has(*piece)) {
            let start = u64::from(piece) * length;

            finished.add(start..start + u64::from(self.metainfo.piece_size(piece)));
        }

        let peers = self.peers.lock().clone();
        let mut connections: Vec<Connection> = peers
            .iter()
            .map(|peer| {
                let is_waiting = peer.asked.lock().is_empty();
                let pace = peer.pace.lock();

                Connection {
                    host: peer.address.ip().to_string(),
                    address: Some(peer.address),
                    via: Via::Torrent,
                    encrypted: peer.is_encrypted,
                    state: if is_waiting {
                        ConnectionState::Waiting
                    } else {
                        ConnectionState::Loading
                    },
                    down: pace.down_speed as u64,
                    up: pace.up_speed as u64,
                    loaded: peer.down.load(Ordering::Relaxed),
                }
            })
            .collect();

        connections.extend(self.web_seeds.connections());

        let with_everything = peers
            .iter()
            .filter(|peer| peer.has.lock().is_full())
            .count() as u32;

        Sight {
            finished: finished.ranges().to_vec(),
            worked,
            connections,
            files: Some(self.files.shown(&have, &self.priorities.lock())),
            swarm: Some(crate::Swarm {
                known_people: self.crowd.size(),
                people_with_everything: with_everything
                    .max(self.crowd.with_everything.load(Ordering::Relaxed)),
                sent: self.progress.up.load(Ordering::Relaxed),
            }),
        }
    }
}

fn broken() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

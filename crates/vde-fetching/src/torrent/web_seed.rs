use std::{
    fmt::Write,
    net::SocketAddr,
    path::Component,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use sha1::{Digest, Sha1};
use smol::Task;

use super::{
    board::Giver,
    metainfo::{MOST_WEB_SEEDS, Metainfo},
    swarm::Swarm,
};
use crate::{
    Address, Connection, ConnectionState, Reason, Via,
    http::{Ask, Bit, Client, Halt, Manners},
};

const CONNECTIONS_BY_SEED: usize = 2;
const MOST_CONNECTIONS: usize = 8;
const MOST_HELD_IN_MEMORY: u64 = 256 * 1024 * 1024;
const ROOM: usize = 64 * 1024;
const FIRST_PAUSE: Duration = Duration::from_secs(2);
const LONGEST_PAUSE: Duration = Duration::from_secs(300);

pub(crate) struct WebSeeds {
    seeds: Mutex<Vec<Seed>>,
    active: Mutex<Vec<Arc<ActiveSeed>>>,
    starts: Vec<u64>,
    max_by_seed: usize,
}

struct Seed {
    base: Address,
    in_flight: usize,
    failures: u32,
    rests_until: Option<Instant>,
    is_dead: bool,
}

struct ActiveSeed {
    host: String,
    address: Mutex<Option<SocketAddr>>,
    via: Mutex<Via>,
    encrypted: bool,
    state: Mutex<ConnectionState>,
    loaded: AtomicU64,
    pace: Mutex<SeedPace>,
}

struct SeedPace {
    sampled_at: Instant,
    loaded: u64,
    down_speed: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slice {
    file: usize,
    start: u64,
    end: u64,
}

enum SeedError {
    Permanent,
    Temporary(Option<Duration>),
    Cancelled,
}

struct Flight {
    swarm: Arc<Swarm>,
    seed: usize,
    piece: u32,
    active: Arc<ActiveSeed>,
    finished: bool,
}

impl Drop for Flight {
    fn drop(&mut self) {
        if !self.finished {
            self.swarm.board.lock().release_web_piece(self.piece);
        }

        if let Some(seed) = self.swarm.web_seeds.seeds.lock().get_mut(self.seed) {
            seed.in_flight = seed.in_flight.saturating_sub(1);
        }

        self.swarm
            .web_seeds
            .active
            .lock()
            .retain(|known| !Arc::ptr_eq(known, &self.active));
    }
}

impl ActiveSeed {
    fn new(base: &Address) -> Arc<Self> {
        Arc::new(Self {
            host: base.bare_host().to_owned(),
            address: Mutex::new(None),
            via: Mutex::new(Via::Http1),
            encrypted: base.is_secure(),
            state: Mutex::new(ConnectionState::Connecting),
            loaded: AtomicU64::new(0),
            pace: Mutex::new(SeedPace {
                sampled_at: Instant::now(),
                loaded: 0,
                down_speed: 0.0,
            }),
        })
    }

    fn sample(&self, now: Instant) {
        let loaded = self.loaded.load(Ordering::Relaxed);
        let mut pace = self.pace.lock();

        let seconds = now.saturating_duration_since(pace.sampled_at).as_secs_f64();

        if seconds > 0.1 {
            pace.down_speed = pace
                .down_speed
                .mul_add(0.6, (loaded - pace.loaded) as f64 / seconds * 0.4);
            pace.loaded = loaded;
            pace.sampled_at = now;
        }
    }
}

impl WebSeeds {
    pub(crate) fn new(metainfo: &Metainfo, by_server: u32) -> Self {
        let mut seeds: Vec<Seed> = Vec::new();

        for text in &metainfo.web_seeds {
            if seeds.len() >= MOST_WEB_SEEDS {
                break;
            }

            if let Ok(base) = Address::read(text)
                && !seeds.iter().any(|known| known.base == base)
            {
                seeds.push(Seed {
                    base,
                    in_flight: 0,
                    failures: 0,
                    rests_until: None,
                    is_dead: false,
                });
            }
        }

        let starts = metainfo
            .files
            .iter()
            .scan(0, |at, file| {
                let start = *at;

                *at += file.size;

                Some(start)
            })
            .collect();

        Self {
            seeds: Mutex::new(seeds),
            active: Mutex::default(),
            starts,
            max_by_seed: (by_server as usize).clamp(1, CONNECTIONS_BY_SEED),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.seeds.lock().is_empty()
    }

    pub(crate) fn sample(&self, now: Instant) {
        for active in self.active.lock().iter() {
            active.sample(now);
        }
    }

    pub(crate) fn connections(&self) -> Vec<Connection> {
        self.active
            .lock()
            .iter()
            .map(|active| Connection {
                host: active.host.clone(),
                address: *active.address.lock(),
                via: *active.via.lock(),
                encrypted: active.encrypted,
                state: *active.state.lock(),
                down: active.pace.lock().down_speed as u64,
                up: 0,
                loaded: active.loaded.load(Ordering::Relaxed),
            })
            .collect()
    }

    pub(crate) fn start_more(
        &self,
        swarm: &Arc<Swarm>,
        client: &Arc<Client>,
        now: Instant,
        tasks: &mut Vec<Task<()>>,
    ) {
        tasks.retain(|task| !task.is_finished());

        if self.is_empty() || swarm.broken.lock().is_some() {
            return;
        }

        loop {
            let total_in_flight: usize = self.seeds.lock().iter().map(|seed| seed.in_flight).sum();

            let held = (total_in_flight as u64 + 1) * u64::from(swarm.metainfo.piece_length);

            if total_in_flight >= MOST_CONNECTIONS
                || (total_in_flight > 0 && held > MOST_HELD_IN_MEMORY)
            {
                break;
            }

            let chosen = {
                let mut seeds = self.seeds.lock();

                let picked = seeds
                    .iter()
                    .enumerate()
                    .filter(|(_, seed)| {
                        !seed.is_dead
                            && seed.in_flight < self.max_by_seed
                            && seed.rests_until.is_none_or(|until| until <= now)
                    })
                    .min_by_key(|(_, seed)| (seed.in_flight, seed.failures))
                    .map(|(index, seed)| (index, seed.base.clone()));

                if let Some((index, _)) = &picked {
                    seeds[*index].in_flight += 1;
                }

                picked
            };

            let Some((seed_index, base)) = chosen else {
                break;
            };

            let mut chance = [0; 4];

            let _ = getrandom::fill(&mut chance);

            let piece = swarm.board.lock().pick_piece(u32::from_ne_bytes(chance));
            let Some(piece) = piece else {
                if let Some(seed) = self.seeds.lock().get_mut(seed_index) {
                    seed.in_flight = seed.in_flight.saturating_sub(1);
                }

                break;
            };

            let active = ActiveSeed::new(&base);

            self.active.lock().push(active.clone());

            let flight = Flight {
                swarm: swarm.clone(),
                seed: seed_index,
                piece,
                active,
                finished: false,
            };
            let client = client.clone();

            tasks.push(
                swarm
                    .crew
                    .spawn(async move { load_piece(flight, base, client).await }),
            );
        }
    }

    fn record_outcome(&self, index: usize, outcome: Result<(), SeedError>) {
        let mut seeds = self.seeds.lock();

        let Some(seed) = seeds.get_mut(index) else {
            return;
        };

        match outcome {
            Ok(()) => {
                seed.failures = 0;
                seed.rests_until = None;
            }

            Err(SeedError::Cancelled) => {}

            Err(SeedError::Permanent) => {
                seed.is_dead = true;
            }

            Err(SeedError::Temporary(wait)) => {
                seed.failures = seed.failures.saturating_add(1);

                let pause = wait.unwrap_or_else(|| {
                    (FIRST_PAUSE * (1_u32 << (seed.failures - 1).min(7))).min(LONGEST_PAUSE)
                });

                seed.rests_until = Some(Instant::now() + pause);
            }
        }
    }
}

async fn load_piece(mut flight: Flight, base: Address, client: Arc<Client>) {
    let outcome = fetch_piece(&flight.swarm, &client, &base, &flight.active, flight.piece).await;

    match outcome {
        Ok(Some(bytes)) => {
            let start = u64::from(flight.piece) * u64::from(flight.swarm.metainfo.piece_length);

            if flight.swarm.board.lock().have.has(flight.piece) {
                flight.finished = true;
                flight.swarm.web_seeds.record_outcome(flight.seed, Ok(()));
                flight.swarm.tell_of_a_change();

                return;
            }

            flight.swarm.cancel_piece_elsewhere(flight.piece);

            if let Err(reason) = flight.swarm.files.write(start, &bytes) {
                flight.swarm.broken.lock().get_or_insert(reason);
                flight.swarm.tell_of_a_change();

                return;
            }

            let ready = flight
                .swarm
                .board
                .lock()
                .put_piece(flight.piece, Giver::WebSeed(flight.seed));

            flight.finished = true;
            flight.swarm.web_seeds.record_outcome(flight.seed, Ok(()));

            if ready {
                flight.swarm.check(flight.piece);
            } else {
                flight.swarm.tell_of_a_change();
            }
        }

        Ok(None) => {
            flight.finished = true;
            flight.swarm.web_seeds.record_outcome(flight.seed, Ok(()));
            flight.swarm.tell_of_a_change();
        }

        Err(error) => {
            flight
                .swarm
                .web_seeds
                .record_outcome(flight.seed, Err(error));
            flight.swarm.tell_of_a_change();
        }
    }
}

async fn fetch_piece(
    swarm: &Swarm,
    client: &Client,
    base: &Address,
    active: &ActiveSeed,
    piece: u32,
) -> Result<Option<Vec<u8>>, SeedError> {
    let metainfo = &swarm.metainfo;
    let slices = piece_slices(metainfo, &swarm.web_seeds.starts, piece);
    let piece_size = metainfo.piece_size(piece) as usize;
    let mut bytes = Vec::with_capacity(piece_size);

    for slice in slices {
        if swarm.board.lock().have.has(piece) || swarm.broken.lock().is_some() {
            return Ok(None);
        }

        let expected = (slice.end - slice.start) as usize;

        if metainfo.files[slice.file].is_padding {
            bytes.resize(bytes.len() + expected, 0);
            continue;
        }

        let file_size = metainfo.files[slice.file].size;
        let url = file_url(base, metainfo, slice.file).ok_or(SeedError::Permanent)?;
        let manners = Manners::new(url.clone(), None, None, false);

        *active.state.lock() = ConnectionState::Connecting;

        let mut arrived = client
            .travel(
                Ask {
                    address: url,
                    range: Some((slice.start, Some(slice.end))),
                    if_range: None,
                    apart: false,
                },
                &manners,
            )
            .await
            .map_err(halt_error)?;

        *active.address.lock() = arrived.peer;
        *active.via.lock() = arrived.via;
        *active.state.lock() = ConnectionState::Loading;

        match arrived.head.status {
            206 => {
                let fits_part = arrived.head.part().is_some_and(|part| {
                    part.start == slice.start
                        && part.end == slice.end
                        && part.size.is_none_or(|found| found == file_size)
                });
                let fits_length = arrived
                    .head
                    .length()
                    .is_ok_and(|length| length.is_none_or(|length| length == expected as u64));

                if !fits_part || !fits_length {
                    return Err(SeedError::Permanent);
                }
            }

            200..=205 | 403 | 404 | 410 | 416 | 451 => return Err(SeedError::Permanent),

            408 | 425 | 429 | 500..=599 => {
                return Err(SeedError::Temporary(arrived.head.wait()));
            }

            _ => return Err(SeedError::Permanent),
        }

        let mut got = 0_usize;
        let mut room = vec![0; ROOM];

        loop {
            if swarm.board.lock().have.has(piece) || swarm.broken.lock().is_some() {
                return Err(SeedError::Cancelled);
            }

            let bite = swarm
                .down
                .iter()
                .fold(ROOM, |most, throttle| throttle.bite(most))
                .min(expected.saturating_sub(got).max(1));

            let bit = arrived
                .body
                .next(&mut room[..bite])
                .await
                .map_err(|_| SeedError::Temporary(None))?;

            let chunk = match bit {
                Bit::End => break,
                Bit::Filled(length) => &room[..length],
                Bit::Given(ref given) => given.as_ref(),
            };

            if chunk.is_empty() {
                continue;
            }

            if got + chunk.len() > expected {
                return Err(SeedError::Permanent);
            }

            bytes.extend_from_slice(chunk);
            got += chunk.len();
            active
                .loaded
                .fetch_add(chunk.len() as u64, Ordering::Relaxed);
            swarm
                .progress
                .down
                .fetch_add(chunk.len() as u64, Ordering::Relaxed);

            for throttle in &swarm.down {
                throttle.take(chunk.len()).await;
            }
        }

        if got != expected {
            return Err(SeedError::Temporary(None));
        }
    }

    if bytes.len() != piece_size {
        return Err(SeedError::Temporary(None));
    }

    let (bytes, sum) = smol::unblock(move || {
        let sum = Sha1::digest(&bytes);

        (bytes, sum)
    })
    .await;

    if sum.as_slice() != metainfo.piece_hash(piece) {
        return Err(SeedError::Permanent);
    }

    Ok(Some(bytes))
}

fn halt_error(halt: Halt) -> SeedError {
    match halt {
        Halt::NeedsSignIn { .. } => SeedError::Permanent,
        Halt::Failed { reason, wait } => match *reason {
            Reason::LeavesSecureConnection { .. }
            | Reason::RedirectUnreadable
            | Reason::TooManyRedirects { .. }
            | Reason::NotTrusted { .. }
            | Reason::NotThere { .. }
            | Reason::NotAllowed { .. }
            | Reason::UnexpectedStatus { .. }
            | Reason::LengthDiffers { .. } => SeedError::Permanent,
            _ => SeedError::Temporary(wait),
        },
    }
}

pub(crate) fn file_url(base: &Address, metainfo: &Metainfo, file_index: usize) -> Option<Address> {
    let (base_path, query) = base
        .path_and_query()
        .split_once('?')
        .map_or((base.path(), None), |(path, query)| (path, Some(query)));
    let scheme = if base.is_secure() { "https" } else { "http" };
    let path = if !metainfo.in_a_folder {
        if !base_path.ends_with('/') {
            return Some(base.clone());
        }

        format!("{base_path}{}", encode_segment(&metainfo.name))
    } else {
        let mut path = base_path.trim_end_matches('/').to_owned();

        path.push('/');
        path.push_str(&encode_segment(&metainfo.name));

        for step in metainfo.files.get(file_index)?.path.components() {
            if let Component::Normal(part) = step {
                path.push('/');
                path.push_str(&encode_segment(&part.to_string_lossy()));
            }
        }

        path
    };
    let full = match query {
        Some(query) => format!("{scheme}://{}{path}?{query}", base.authority()),
        None => format!("{scheme}://{}{path}", base.authority()),
    };

    Address::read(&full).ok()
}

fn encode_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());

    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }

    out
}

fn piece_slices(metainfo: &Metainfo, starts: &[u64], piece: u32) -> Vec<Slice> {
    let at = u64::from(piece) * u64::from(metainfo.piece_length);
    let end = at + u64::from(metainfo.piece_size(piece));
    let first = starts
        .partition_point(|start| *start <= at)
        .saturating_sub(1);
    let mut slices = Vec::new();

    for (file, start) in starts.iter().copied().enumerate().skip(first) {
        if start >= end {
            break;
        }

        let from = at.max(start);
        let until = end.min(start + metainfo.files[file].size);

        if from < until {
            slices.push(Slice {
                file,
                start: from - start,
                end: until - start,
            });
        }
    }

    slices
}

#[cfg(test)]
mod tests {
    use sha1::{Digest, Sha1};

    use super::*;
    use crate::torrent::{bencode::Writer, metainfo::example};

    fn single_file_metainfo(name: &str, content: &[u8]) -> Metainfo {
        let hash: [u8; 20] = Sha1::digest(content).into();
        let mut writer = Writer::default();

        writer
            .table()
            .text("info")
            .table()
            .text("length")
            .number(content.len() as i64)
            .text("name")
            .text(name)
            .text("piece length")
            .number(content.len().max(1) as i64)
            .text("pieces")
            .bytes(&hash)
            .end()
            .end();

        Metainfo::read(&writer.0).expect("a torrent")
    }

    #[test]
    fn single_file_seed_urls_append_name_only_after_a_slash() {
        let metainfo = single_file_metainfo("Atlas #1 (2027).iso", b"hello");
        let direct = Address::read("http://a.example/files/other.iso").expect("an address");
        let folder = Address::read("http://a.example/files/").expect("an address");

        assert_eq!(
            file_url(&direct, &metainfo, 0).expect("url").to_string(),
            "http://a.example/files/other.iso"
        );
        assert_eq!(
            file_url(&folder, &metainfo, 0).expect("url").to_string(),
            "http://a.example/files/Atlas%20%231%20%282027%29.iso"
        );
    }

    #[test]
    fn multi_file_seed_urls_encode_every_step_under_the_torrent_name() {
        let (bytes, _) = example(&[(&["Maps & Charts", "north #1?.bin"], b"hello")], 4);
        let metainfo = Metainfo::read(&bytes).expect("a torrent");
        let folder = Address::read("https://a.example/pub/").expect("an address");

        assert_eq!(
            file_url(&folder, &metainfo, 0).expect("url").to_string(),
            "https://a.example/pub/shared/Maps%20%26%20Charts/north%20%231%3F.bin"
        );
    }

    #[test]
    fn a_piece_spanning_files_splits_at_each_border() {
        let (bytes, _) = example(&[(&["a"], b"123"), (&["empty"], b""), (&["b"], b"4567")], 5);
        let metainfo = Metainfo::read(&bytes).expect("a torrent");
        let starts = vec![0, 3, 3];

        assert_eq!(
            piece_slices(&metainfo, &starts, 0),
            [
                Slice {
                    file: 0,
                    start: 0,
                    end: 3,
                },
                Slice {
                    file: 2,
                    start: 0,
                    end: 2,
                },
            ]
        );
        assert_eq!(
            piece_slices(&metainfo, &starts, 1),
            [Slice {
                file: 2,
                start: 2,
                end: 4,
            }]
        );
    }
}

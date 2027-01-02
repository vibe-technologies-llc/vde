use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::{Duration, Instant},
};

use sha1::{Digest, Sha1};
use smol::channel::Sender;

use crate::torrent::metainfo::InfoHash;

pub(super) const BUCKET: usize = 8;
pub(super) const MOST_TORRENTS: usize = 500;
pub(super) const MOST_PEOPLE: usize = 100;
pub(super) const MOST_PENDING: usize = 1024;
pub(super) const FORGOTTEN_AFTER: Duration = Duration::from_secs(1800);
pub(super) const MOST_PER_HOST_IN_BUCKET: usize = 4;
pub(super) const MOST_PER_HOST_IN_TABLE: usize = 8;
pub(super) const MOST_PER_HOST_SHARED: usize = 4;
pub(super) const RATE_WINDOW: Duration = Duration::from_secs(60);
pub(super) const MOST_QUERIES_PER_MINUTE: usize = 120;
const MOST_RATE_HOSTS: usize = 4096;
const TOKEN_LIFE: Duration = Duration::from_secs(300);
const MOST_FAILURES: u8 = 3;

pub(super) type NodeId = [u8; 20];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    V4,
    V6,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) enum HostKey {
    V4(Ipv4Addr),
    V6([u8; 8]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Node {
    pub(super) id: NodeId,
    pub(super) address: SocketAddr,
    pub(super) heard_at: Instant,
    pub(super) failures: u8,
}

pub(super) struct Table {
    family: Family,
    pub(super) buckets: Vec<Vec<Node>>,
    pub(super) pending: HashMap<u16, (SocketAddr, Sender<Vec<u8>>)>,
    pub(super) next: u16,
    pub(super) shared: HashMap<InfoHash, Vec<(SocketAddr, Instant)>>,
    rates: HashMap<HostKey, VecDeque<Instant>>,
}

pub(super) struct Secrets {
    current: [u8; 8],
    previous: [u8; 8],
    rotated_at: Instant,
}

impl Family {
    pub(super) const fn of(address: SocketAddr) -> Self {
        match address {
            SocketAddr::V4(_) => Self::V4,
            SocketAddr::V6(_) => Self::V6,
        }
    }

    pub(super) const fn matches(self, address: SocketAddr) -> bool {
        matches!(
            (self, address),
            (Self::V4, SocketAddr::V4(_)) | (Self::V6, SocketAddr::V6(_))
        )
    }
}

impl HostKey {
    pub(super) fn of(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(v4) => Self::V4(v4),

            IpAddr::V6(v6) => {
                let octets = v6.octets();

                Self::V6(std::array::from_fn(|place| octets[place]))
            }
        }
    }
}

impl Table {
    pub(super) fn new(family: Family, start: u16) -> Self {
        Self {
            family,
            buckets: vec![Vec::new(); 160],
            pending: HashMap::new(),
            next: start,
            shared: HashMap::new(),
            rates: HashMap::new(),
        }
    }

    pub(super) fn size(&self) -> usize {
        self.buckets.iter().map(Vec::len).sum()
    }

    pub(super) fn allow_query(&mut self, from: SocketAddr, now: Instant) -> bool {
        let host = HostKey::of(from.ip());

        if self.rates.len() >= MOST_RATE_HOSTS && !self.rates.contains_key(&host) {
            self.rates.retain(|_, times| {
                while times
                    .front()
                    .is_some_and(|at| now.saturating_duration_since(*at) >= RATE_WINDOW)
                {
                    times.pop_front();
                }

                !times.is_empty()
            });

            if self.rates.len() >= MOST_RATE_HOSTS {
                return false;
            }
        }

        let times = self.rates.entry(host).or_default();

        while times
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= RATE_WINDOW)
        {
            times.pop_front();
        }

        if times.len() >= MOST_QUERIES_PER_MINUTE {
            return false;
        }

        times.push_back(now);

        true
    }

    pub(super) fn know(&mut self, own: &NodeId, id: NodeId, address: SocketAddr) {
        if id == *own || !self.family.matches(address) || !is_usable(address) {
            return;
        }

        let bucket_index = bucket_of(&distance(&id, own));
        let host = HostKey::of(address.ip());
        let node = Node {
            id,
            address,
            heard_at: Instant::now(),
            failures: 0,
        };

        if let Some(known) = self.buckets[bucket_index]
            .iter_mut()
            .find(|known| known.id == id)
        {
            if known.address == address {
                *known = node;
            }

            return;
        }

        let in_bucket = self.buckets[bucket_index]
            .iter()
            .filter(|known| HostKey::of(known.address.ip()) == host)
            .count();

        if in_bucket >= MOST_PER_HOST_IN_BUCKET {
            return;
        }

        let in_table = self
            .buckets
            .iter()
            .flatten()
            .filter(|known| HostKey::of(known.address.ip()) == host)
            .count();

        if in_table >= MOST_PER_HOST_IN_TABLE {
            return;
        }

        let nodes = &mut self.buckets[bucket_index];

        if nodes.len() >= BUCKET {
            let Some(stale) = nodes.iter().position(|known| {
                known.failures > 0 || known.heard_at.elapsed() > FORGOTTEN_AFTER / 2
            }) else {
                return;
            };

            nodes.remove(stale);
        }

        nodes.push(node);
    }

    pub(super) fn was_silent(&mut self, address: SocketAddr) {
        for nodes in &mut self.buckets {
            for node in nodes.iter_mut().filter(|node| node.address == address) {
                node.failures += 1;
            }

            nodes.retain(|node| node.failures < MOST_FAILURES);
        }
    }

    pub(super) fn closest(&self, target: NodeId, count: usize) -> Vec<Node> {
        let mut nodes: Vec<Node> = self.buckets.iter().flatten().copied().collect();

        nodes.sort_by_key(|node| distance(&node.id, &target));
        nodes.truncate(count);
        nodes
    }

    pub(super) fn people_sharing(&mut self, info_hash: InfoHash) -> Vec<SocketAddr> {
        let Some(people) = self.shared.get_mut(&info_hash) else {
            return Vec::new();
        };

        people.retain(|(_, since)| since.elapsed() < FORGOTTEN_AFTER);
        people.iter().map(|(address, _)| *address).collect()
    }

    pub(super) fn shares(&mut self, info_hash: InfoHash, address: SocketAddr) {
        if !self.family.matches(address) || !is_usable(address) {
            return;
        }

        if self.shared.len() >= MOST_TORRENTS && !self.shared.contains_key(&info_hash) {
            return;
        }

        let people = self.shared.entry(info_hash).or_default();

        people.retain(|(_, since)| since.elapsed() < FORGOTTEN_AFTER);
        people.retain(|(known, _)| *known != address);

        let host = HostKey::of(address.ip());
        let from_host = people
            .iter()
            .filter(|(known, _)| HostKey::of(known.ip()) == host)
            .count();

        if people.len() < MOST_PEOPLE && from_host < MOST_PER_HOST_SHARED {
            people.push((address, Instant::now()));
        }
    }
}

impl Secrets {
    pub(super) fn new(secret: [u8; 8]) -> Self {
        Self {
            current: secret,
            previous: secret,
            rotated_at: Instant::now(),
        }
    }

    fn maybe_rotate(&mut self) {
        if self.rotated_at.elapsed() < TOKEN_LIFE {
            return;
        }

        let mut fresh = [0; 8];

        if getrandom::fill(&mut fresh).is_ok() {
            self.previous = self.current;
            self.current = fresh;
            self.rotated_at = Instant::now();
        }
    }

    pub(super) fn token(&mut self, ip: IpAddr) -> [u8; 8] {
        self.maybe_rotate();
        token_with(&self.current, ip)
    }

    pub(super) fn is_valid(&mut self, ip: IpAddr, candidate: &[u8]) -> bool {
        self.maybe_rotate();
        candidate == token_with(&self.current, ip) || candidate == token_with(&self.previous, ip)
    }
}

fn token_with(secret: &[u8; 8], ip: IpAddr) -> [u8; 8] {
    let mut sha = Sha1::new();

    sha.update(secret);

    match ip {
        IpAddr::V4(v4) => {
            sha.update([4]);
            sha.update(v4.octets());
        }

        IpAddr::V6(v6) => {
            sha.update([6]);
            sha.update(v6.octets());
        }
    }

    let hash: [u8; 20] = sha.finalize().into();

    std::array::from_fn(|place| hash[place])
}

pub(super) fn is_usable(address: SocketAddr) -> bool {
    if address.port() == 0 {
        return false;
    }

    match address.ip() {
        IpAddr::V4(v4) => {
            !v4.is_unspecified() && !v4.is_multicast() && !v4.is_broadcast() && !v4.is_link_local()
        }

        IpAddr::V6(v6) => {
            !v6.is_unspecified()
                && !v6.is_multicast()
                && !v6.is_unicast_link_local()
                && v6.to_ipv4_mapped().is_none()
        }
    }
}

pub(super) fn distance(one: &NodeId, other: &NodeId) -> NodeId {
    std::array::from_fn(|place| one[place] ^ other[place])
}

pub(super) fn bucket_of(distance: &NodeId) -> usize {
    distance
        .iter()
        .position(|byte| *byte != 0)
        .map_or(159, |place| {
            place * 8 + distance[place].leading_zeros() as usize
        })
}

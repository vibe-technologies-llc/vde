use std::{
    collections::HashMap,
    net::{SocketAddr, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use sha1::{Digest, Sha1};
use smol::{
    Async, Timer,
    channel::{Sender, bounded},
    future::FutureExt,
};

use super::{
    bencode::{Value, Writer},
    crowd::{Crowd, compact, compact_people},
    metainfo::InfoHash,
};
use crate::http::{Client, Crew};

const BUCKET: usize = 8;
const AT_ONCE: usize = 8;
const PATIENCE: Duration = Duration::from_millis(1500);
const MOST_ASKED: usize = 160;
const MOST_TORRENTS: usize = 500;
const MOST_PEOPLE: usize = 100;
const MOST_PENDING: usize = 1024;
const FORGOTTEN_AFTER: Duration = Duration::from_secs(1800);

type NodeId = [u8; 20];

pub(crate) struct Dht {
    socket: Async<UdpSocket>,
    own: NodeId,
    client: Arc<Client>,
    meeting_points: Vec<String>,
    inner: Mutex<Inner>,
    secret: [u8; 8],
}

struct Inner {
    buckets: Vec<Vec<Node>>,
    pending: HashMap<u16, (SocketAddr, Sender<Vec<u8>>)>,
    next: u16,
    shared: HashMap<InfoHash, Vec<(SocketAddr, Instant)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Node {
    id: NodeId,
    address: SocketAddr,
    heard_at: Instant,
    failures: u8,
}

struct Reply {
    id: NodeId,
    nodes: Vec<(NodeId, SocketAddr)>,
    people: Vec<SocketAddr>,
    token: Vec<u8>,
}

impl Dht {
    pub(crate) fn start(
        crew: &Crew,
        client: Arc<Client>,
        port: u16,
        meeting_points: Vec<String>,
    ) -> Option<Arc<Self>> {
        let socket = Async::<UdpSocket>::bind(SocketAddr::from(([0, 0, 0, 0], port)))
            .or_else(|_| Async::<UdpSocket>::bind(SocketAddr::from(([0, 0, 0, 0], 0))))
            .ok()?;
        let mut own = [0; 20];
        let mut secret = [0; 8];

        getrandom::fill(&mut own).ok()?;
        getrandom::fill(&mut secret).ok()?;

        let dht = Arc::new(Self {
            socket,
            own,
            client,
            meeting_points,
            inner: Mutex::new(Inner {
                buckets: vec![Vec::new(); 160],
                pending: HashMap::new(),
                next: u16::from_be_bytes([own[0], own[1]]),
                shared: HashMap::new(),
            }),
            secret,
        });
        let listening = Arc::downgrade(&dht);

        crew.spawn(async move {
            let mut room = vec![0; 8192];

            while let Some(dht) = listening.upgrade() {
                let heard = dht
                    .socket
                    .recv_from(&mut room)
                    .or(async {
                        Timer::after(Duration::from_secs(5)).await;

                        Err(std::io::ErrorKind::TimedOut.into())
                    })
                    .await;

                if let Ok((length, from)) = heard {
                    dht.hear(&room[..length], from);
                }
            }
        })
        .detach();

        Some(dht)
    }

    pub(crate) async fn find(
        self: &Arc<Self>,
        crew: &Crew,
        info_hash: InfoHash,
        crowd: &Crowd,
        own_port: Option<u16>,
    ) {
        if self.size() < BUCKET {
            self.look_for(crew, self.own, None).await;
        }

        let closest = self.look_for(crew, info_hash, Some(crowd)).await;

        if let Some(port) = own_port {
            for (address, token) in closest {
                self.announce(address, info_hash, port, &token).await;
            }
        }
    }

    fn size(&self) -> usize {
        self.inner.lock().buckets.iter().map(Vec::len).sum()
    }

    async fn first_contacts(&self, target: NodeId) -> Vec<(Option<NodeId>, SocketAddr)> {
        let mut contacts: Vec<_> = self
            .closest(target, BUCKET * 2)
            .into_iter()
            .map(|node| (Some(node.id), node.address))
            .collect();

        if contacts.len() >= BUCKET {
            return contacts;
        }

        for point in &self.meeting_points {
            if let Some((host, port)) = point.rsplit_once(':')
                && let Ok(port) = port.parse()
                && let Ok(addresses) = self.client.resolve(host, port).await
            {
                contacts.extend(
                    addresses
                        .into_iter()
                        .filter(SocketAddr::is_ipv4)
                        .map(|address| (None, address)),
                );
            }
        }

        contacts
    }

    async fn look_for(
        self: &Arc<Self>,
        crew: &Crew,
        target: NodeId,
        crowd: Option<&Crowd>,
    ) -> Vec<(SocketAddr, Vec<u8>)> {
        const MOST_AHEAD: usize = 500;

        let mut ahead = self.first_contacts(target).await;
        let mut asked: Vec<SocketAddr> = Vec::new();
        let mut answered: Vec<(NodeId, SocketAddr, Vec<u8>)> = Vec::new();
        let (told, heard) = smol::channel::unbounded();
        let mut working = 0;

        loop {
            ahead.sort_by_key(|(id, _)| id.map_or([0; 20], |id| distance(&id, &target)));
            answered.sort_by_key(|(id, _, _)| distance(id, &target));

            let good_enough = answered
                .get(BUCKET - 1)
                .map(|(id, _, _)| distance(id, &target));

            while working < AT_ONCE && asked.len() < MOST_ASKED {
                let place = ahead.iter().position(|(id, address)| {
                    let is_closer = match (id, good_enough) {
                        (Some(id), Some(limit)) => distance(id, &target) < limit,
                        _ => true,
                    };

                    is_closer && !asked.contains(address)
                });
                let Some(place) = place else {
                    break;
                };
                let (_, address) = ahead.remove(place);
                let (dht, told) = (self.clone(), told.clone());
                let wants_people = crowd.is_some();

                asked.push(address);
                working += 1;
                crew.spawn(async move {
                    let reply = dht.ask(address, target, wants_people).await;
                    let _ = told.send((address, reply)).await;
                })
                .detach();
            }

            if working == 0 {
                break;
            }

            let Ok((address, reply)) = heard.recv().await else {
                break;
            };

            working -= 1;

            if let Some(reply) = reply {
                if let Some(crowd) = crowd {
                    crowd.add(reply.people);
                }

                for (id, address) in reply.nodes {
                    if ahead.len() < MOST_AHEAD && id != self.own && !asked.contains(&address) {
                        ahead.push((Some(id), address));
                    }
                }

                answered.push((reply.id, address, reply.token));
            }
        }

        answered
            .into_iter()
            .take(BUCKET)
            .map(|(_, address, token)| (address, token))
            .collect()
    }

    async fn ask(&self, address: SocketAddr, target: NodeId, wants_people: bool) -> Option<Reply> {
        let (query, key) = if wants_people {
            ("get_peers", "info_hash")
        } else {
            ("find_node", "target")
        };

        let answer = self
            .query(address, query, |writer| {
                writer.text("id").bytes(&self.own).text(key).bytes(&target);
            })
            .await?;
        let value = Value::read_first(&answer)?.0;
        let reply = value.get("r")?;
        let bytes = |name: &str| reply.get(name).and_then(Value::bytes);

        Some(Reply {
            id: bytes("id")?.try_into().ok()?,
            nodes: bytes("nodes").map(nodes_of).unwrap_or_default(),
            people: reply
                .get("values")
                .and_then(Value::list)
                .unwrap_or_default()
                .iter()
                .filter_map(Value::bytes)
                .flat_map(compact_people)
                .collect(),
            token: bytes("token").map(<[u8]>::to_vec).unwrap_or_default(),
        })
    }

    async fn announce(&self, address: SocketAddr, info_hash: InfoHash, port: u16, token: &[u8]) {
        if token.is_empty() {
            return;
        }

        self.query(address, "announce_peer", |writer| {
            writer
                .text("id")
                .bytes(&self.own)
                .text("info_hash")
                .bytes(&info_hash)
                .text("port")
                .number(port.into())
                .text("token")
                .bytes(token);
        })
        .await;
    }

    async fn query(
        &self,
        address: SocketAddr,
        name: &str,
        arguments: impl FnOnce(&mut Writer),
    ) -> Option<Vec<u8>> {
        let (told, heard) = bounded(1);
        let number = {
            let mut inner = self.inner.lock();

            if inner.pending.len() >= MOST_PENDING {
                return None;
            }

            inner.next = inner.next.wrapping_add(1);

            let number = inner.next;

            inner.pending.insert(number, (address, told));
            number
        };
        let mut writer = Writer::default();

        writer.table().text("a").table();
        arguments(&mut writer);
        writer
            .end()
            .text("q")
            .text(name)
            .text("t")
            .bytes(&number.to_be_bytes())
            .text("y")
            .text("q")
            .end();

        let was_sent = self.socket.send_to(&writer.0, address).await.is_ok();
        let answer = async { heard.recv().await.ok() }
            .or(async {
                if was_sent {
                    Timer::after(PATIENCE).await;
                }

                None
            })
            .await;

        self.inner.lock().pending.remove(&number);

        if answer.is_none() {
            self.was_silent(address);
        }

        answer
    }

    fn hear(&self, bytes: &[u8], from: SocketAddr) {
        let Some((value, _)) = Value::read_first(bytes) else {
            return;
        };
        let Some(number) = value.get("t").and_then(Value::bytes) else {
            return;
        };

        match value.get("y").and_then(Value::bytes) {
            Some(b"r" | b"e") => {
                let Ok(number) = number.try_into().map(u16::from_be_bytes) else {
                    return;
                };
                let told = {
                    let mut inner = self.inner.lock();

                    match inner.pending.remove(&number) {
                        Some((asked, told)) if asked == from => told,

                        Some(other) => {
                            inner.pending.insert(number, other);
                            return;
                        }

                        None => return,
                    }
                };
                let _ = told.try_send(bytes.to_vec());
                let id = value
                    .get("r")
                    .and_then(|reply| reply.get("id"))
                    .and_then(Value::bytes)
                    .and_then(|id| id.try_into().ok());

                if let Some(id) = id {
                    self.know(id, from);
                }
            }

            Some(b"q") => {
                if let Some(answer) = self.answer(&value, number, from) {
                    let _ = self.socket.get_ref().send_to(&answer, from);
                }
            }

            _ => {}
        }
    }

    fn answer(&self, value: &Value<'_>, number: &[u8], from: SocketAddr) -> Option<Vec<u8>> {
        const LONGEST_NUMBER: usize = 16;
        const MOST_NAMED: usize = 50;

        if number.len() > LONGEST_NUMBER {
            return None;
        }

        let arguments = value.get("a")?;
        let twenty =
            |name: &str| -> Option<NodeId> { arguments.get(name)?.bytes()?.try_into().ok() };
        let asker = twenty("id")?;
        let mut writer = Writer::default();

        writer.table().text("r").table().text("id").bytes(&self.own);

        match value.get("q")?.bytes()? {
            b"ping" => {}

            b"find_node" => {
                writer
                    .text("nodes")
                    .bytes(&self.packed_closest(twenty("target")?));
            }

            b"get_peers" => {
                let info_hash = twenty("info_hash")?;

                writer
                    .text("nodes")
                    .bytes(&self.packed_closest(info_hash))
                    .text("token")
                    .bytes(&self.token(from));

                let people = self.people_sharing(info_hash);

                if !people.is_empty() {
                    writer.text("values").list();

                    for person in people.into_iter().filter_map(compact).take(MOST_NAMED) {
                        writer.bytes(&person);
                    }

                    writer.end();
                }
            }

            b"announce_peer" => {
                let info_hash = twenty("info_hash")?;
                let port = if arguments.get("implied_port").and_then(Value::number) == Some(1) {
                    from.port()
                } else {
                    u16::try_from(arguments.get("port")?.amount()?).ok()?
                };

                if arguments.get("token")?.bytes()? != self.token(from) {
                    return None;
                }

                self.shares(info_hash, SocketAddr::new(from.ip(), port));
            }

            _ => return None,
        }

        writer
            .end()
            .text("t")
            .bytes(number)
            .text("y")
            .text("r")
            .end();

        if value.get("ro").and_then(Value::number) != Some(1) {
            self.know(asker, from);
        }

        Some(writer.0)
    }

    fn token(&self, from: SocketAddr) -> [u8; 8] {
        let hash: [u8; 20] = Sha1::new()
            .chain_update(self.secret)
            .chain_update(from.ip().to_string())
            .finalize()
            .into();

        std::array::from_fn(|place| hash[place])
    }

    fn people_sharing(&self, info_hash: InfoHash) -> Vec<SocketAddr> {
        let mut inner = self.inner.lock();

        let Some(people) = inner.shared.get_mut(&info_hash) else {
            return Vec::new();
        };

        people.retain(|(_, since)| since.elapsed() < FORGOTTEN_AFTER);
        people.iter().map(|(address, _)| *address).collect()
    }

    fn shares(&self, info_hash: InfoHash, address: SocketAddr) {
        let mut inner = self.inner.lock();

        if inner.shared.len() >= MOST_TORRENTS && !inner.shared.contains_key(&info_hash) {
            return;
        }

        let people = inner.shared.entry(info_hash).or_default();

        people.retain(|(known, _)| *known != address);

        if people.len() < MOST_PEOPLE {
            people.push((address, Instant::now()));
        }
    }

    fn know(&self, id: NodeId, address: SocketAddr) {
        if id == self.own || !address.is_ipv4() {
            return;
        }

        let mut inner = self.inner.lock();

        let nodes = &mut inner.buckets[bucket_of(&distance(&id, &self.own))];
        let node = Node {
            id,
            address,
            heard_at: Instant::now(),
            failures: 0,
        };

        if let Some(known) = nodes.iter_mut().find(|known| known.id == id) {
            if known.address == address {
                *known = node;
            }

            return;
        }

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

    fn was_silent(&self, address: SocketAddr) {
        const MOST_FAILURES: u8 = 3;

        for nodes in &mut self.inner.lock().buckets {
            for node in nodes.iter_mut().filter(|node| node.address == address) {
                node.failures += 1;
            }

            nodes.retain(|node| node.failures < MOST_FAILURES);
        }
    }

    fn closest(&self, target: NodeId, count: usize) -> Vec<Node> {
        let mut nodes: Vec<Node> = self
            .inner
            .lock()
            .buckets
            .iter()
            .flatten()
            .copied()
            .collect();

        nodes.sort_by_key(|node| distance(&node.id, &target));
        nodes.truncate(count);
        nodes
    }

    fn packed_closest(&self, target: NodeId) -> Vec<u8> {
        self.closest(target, BUCKET)
            .into_iter()
            .filter_map(|node| Some((node.id, compact(node.address)?)))
            .flat_map(|(id, address)| id.into_iter().chain(address))
            .collect()
    }
}

fn distance(one: &NodeId, other: &NodeId) -> NodeId {
    std::array::from_fn(|place| one[place] ^ other[place])
}

fn bucket_of(distance: &NodeId) -> usize {
    distance
        .iter()
        .position(|byte| *byte != 0)
        .map_or(159, |place| {
            place * 8 + distance[place].leading_zeros() as usize
        })
}

fn nodes_of(bytes: &[u8]) -> Vec<(NodeId, SocketAddr)> {
    bytes
        .as_chunks::<26>()
        .0
        .iter()
        .filter_map(|node| {
            let address = compact_people(&node[20..]).next()?;
            let id = node[..20].try_into().ok()?;

            (address.port() != 0 && !address.ip().is_unspecified()).then_some((id, address))
        })
        .collect()
}

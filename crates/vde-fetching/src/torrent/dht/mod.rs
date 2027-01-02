mod table;
#[cfg(test)]
mod tests;

use std::{
    net::{Ipv6Addr, SocketAddr, SocketAddrV6, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::net::{
    AddressFamily, SocketFlags, SocketType, bind, socket_with, sockopt::set_ipv6_v6only,
};
use smol::{Async, Timer, channel::bounded, future::FutureExt};

use self::table::{
    BUCKET, Family, MOST_PENDING, Node, NodeId, Secrets, Table, distance, is_usable,
};
use super::{
    bencode::{Value, Writer},
    crowd::{Crowd, compact, compact_of_six, compact_people, compact_people_of_six},
    metainfo::InfoHash,
};
use crate::http::{Client, Crew};

const AT_ONCE: usize = 8;
const PATIENCE: Duration = Duration::from_millis(1500);
const MOST_ASKED: usize = 160;

pub(crate) struct Dht {
    v4: Option<Async<UdpSocket>>,
    v6: Option<Async<UdpSocket>>,
    own: NodeId,
    client: Arc<Client>,
    meeting_points: Vec<String>,
    inner: Mutex<Inner>,
}

struct Inner {
    v4: Table,
    v6: Table,
    secrets: Secrets,
}

struct Reply {
    id: NodeId,
    nodes: Vec<(NodeId, SocketAddr)>,
    people: Vec<SocketAddr>,
    token: Vec<u8>,
}

impl Inner {
    const fn table(&self, family: Family) -> &Table {
        match family {
            Family::V4 => &self.v4,
            Family::V6 => &self.v6,
        }
    }

    const fn table_mut(&mut self, family: Family) -> &mut Table {
        match family {
            Family::V4 => &mut self.v4,
            Family::V6 => &mut self.v6,
        }
    }
}

impl Dht {
    pub(crate) fn start(
        crew: &Crew,
        client: Arc<Client>,
        port: u16,
        meeting_points: Vec<String>,
        allow_v6: bool,
    ) -> Option<Arc<Self>> {
        let v4 = open_v4(port);
        let v6_port = v4
            .as_ref()
            .and_then(|socket| socket.get_ref().local_addr().ok())
            .map_or(port, |address| address.port());
        let v6 = allow_v6.then(|| open_v6(v6_port)).flatten();

        if v4.is_none() && v6.is_none() {
            return None;
        }

        let mut own = [0; 20];
        let mut secret = [0; 8];

        getrandom::fill(&mut own).ok()?;
        getrandom::fill(&mut secret).ok()?;

        let start_v4 = u16::from_be_bytes([own[0], own[1]]);
        let start_v6 = u16::from_be_bytes([own[2], own[3]]);

        let dht = Arc::new(Self {
            v4,
            v6,
            own,
            client,
            meeting_points,
            inner: Mutex::new(Inner {
                v4: Table::new(Family::V4, start_v4),
                v6: Table::new(Family::V6, start_v6),
                secrets: Secrets::new(secret),
            }),
        });

        if dht.v4.is_some() {
            listen_on(crew, &dht, Family::V4);
        }

        if dht.v6.is_some() {
            listen_on(crew, &dht, Family::V6);
        }

        Some(dht)
    }

    pub(crate) async fn find(
        self: &Arc<Self>,
        crew: &Crew,
        info_hash: InfoHash,
        crowd: &Crowd,
        own_port: Option<u16>,
    ) {
        let v4 = async {
            if self.v4.is_some() {
                self.find_in(crew, Family::V4, info_hash, crowd, own_port)
                    .await;
            }
        };
        let v6 = async {
            if self.v6.is_some() {
                self.find_in(crew, Family::V6, info_hash, crowd, own_port)
                    .await;
            }
        };

        smol::future::zip(v4, v6).await;
    }

    async fn find_in(
        self: &Arc<Self>,
        crew: &Crew,
        family: Family,
        info_hash: InfoHash,
        crowd: &Crowd,
        own_port: Option<u16>,
    ) {
        if self.size(family) < BUCKET {
            self.look_for(crew, family, self.own, None).await;
        }

        let closest = self.look_for(crew, family, info_hash, Some(crowd)).await;

        if let Some(port) = own_port {
            for (address, token) in closest {
                self.announce(family, address, info_hash, port, &token)
                    .await;
            }
        }
    }

    fn socket(&self, family: Family) -> Option<&Async<UdpSocket>> {
        match family {
            Family::V4 => self.v4.as_ref(),
            Family::V6 => self.v6.as_ref(),
        }
    }

    fn size(&self, family: Family) -> usize {
        self.inner.lock().table(family).size()
    }

    async fn first_contacts(
        &self,
        family: Family,
        target: NodeId,
    ) -> Vec<(Option<NodeId>, SocketAddr)> {
        let mut contacts: Vec<_> = self
            .closest(family, target, BUCKET * 2)
            .into_iter()
            .map(|node| (Some(node.id), node.address))
            .collect();

        if contacts.len() >= BUCKET {
            return contacts;
        }

        for point in &self.meeting_points {
            if let Some((host, port)) = split_host_port(point)
                && let Ok(addresses) = self.client.resolve(host, port).await
            {
                contacts.extend(
                    addresses
                        .into_iter()
                        .filter(|address| family.matches(*address) && is_usable(*address))
                        .map(|address| (None, address)),
                );
            }
        }

        contacts
    }

    async fn look_for(
        self: &Arc<Self>,
        crew: &Crew,
        family: Family,
        target: NodeId,
        crowd: Option<&Crowd>,
    ) -> Vec<(SocketAddr, Vec<u8>)> {
        const MOST_AHEAD: usize = 500;

        let mut ahead = self.first_contacts(family, target).await;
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
                    let reply = dht.ask(family, address, target, wants_people).await;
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

    async fn ask(
        &self,
        family: Family,
        address: SocketAddr,
        target: NodeId,
        wants_people: bool,
    ) -> Option<Reply> {
        let (query, key) = if wants_people {
            ("get_peers", "info_hash")
        } else {
            ("find_node", "target")
        };
        let want = match family {
            Family::V4 => "n4",
            Family::V6 => "n6",
        };

        let answer = self
            .query(family, address, query, |writer| {
                writer
                    .text("id")
                    .bytes(&self.own)
                    .text(key)
                    .bytes(&target)
                    .text("want")
                    .list()
                    .text(want)
                    .end();
            })
            .await?;
        let value = Value::read_first(&answer)?.0;
        let reply = value.get("r")?;
        let bytes = |name: &str| reply.get(name).and_then(Value::bytes);
        let nodes = match family {
            Family::V4 => bytes("nodes").map(nodes_of).unwrap_or_default(),
            Family::V6 => bytes("nodes6").map(nodes6_of).unwrap_or_default(),
        };
        let people = reply
            .get("values")
            .and_then(Value::list)
            .unwrap_or_default()
            .iter()
            .filter_map(Value::bytes)
            .filter_map(|entry| match family {
                Family::V4 if entry.len() == 6 => compact_people(entry).next(),
                Family::V6 if entry.len() == 18 => compact_people_of_six(entry).next(),
                _ => None,
            })
            .filter(|person| family.matches(*person) && is_usable(*person))
            .collect();

        Some(Reply {
            id: bytes("id")?.try_into().ok()?,
            nodes,
            people,
            token: bytes("token").map(<[u8]>::to_vec).unwrap_or_default(),
        })
    }

    async fn announce(
        &self,
        family: Family,
        address: SocketAddr,
        info_hash: InfoHash,
        port: u16,
        token: &[u8],
    ) {
        if token.is_empty() {
            return;
        }

        self.query(family, address, "announce_peer", |writer| {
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
        family: Family,
        address: SocketAddr,
        name: &str,
        arguments: impl FnOnce(&mut Writer),
    ) -> Option<Vec<u8>> {
        let socket = self.socket(family)?;
        let (told, heard) = bounded(1);
        let number = {
            let mut inner = self.inner.lock();

            let table = inner.table_mut(family);

            if table.pending.len() >= MOST_PENDING {
                return None;
            }

            table.next = table.next.wrapping_add(1);

            let number = table.next;

            table.pending.insert(number, (address, told));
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

        let was_sent = socket.send_to(&writer.0, address).await.is_ok();
        let answer = async { heard.recv().await.ok() }
            .or(async {
                if was_sent {
                    Timer::after(PATIENCE).await;
                }

                None
            })
            .await;

        self.inner.lock().table_mut(family).pending.remove(&number);

        if answer.is_none() {
            self.was_silent(family, address);
        }

        answer
    }

    fn hear(&self, family: Family, bytes: &[u8], from: SocketAddr) {
        if !family.matches(from) || !is_usable(from) {
            return;
        }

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

                    let table = inner.table_mut(family);

                    match table.pending.remove(&number) {
                        Some((asked, told)) if asked == from => told,

                        Some(other) => {
                            table.pending.insert(number, other);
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

                if let Some(id) = id
                    && value.get("ro").and_then(Value::number) != Some(1)
                {
                    self.know(id, from);
                }
            }

            Some(b"q") => {
                if let Some(answer) = self.answer(family, &value, number, from)
                    && let Some(socket) = self.socket(family)
                {
                    let _ = socket.get_ref().send_to(&answer, from);
                }
            }

            _ => {}
        }
    }

    fn answer(
        &self,
        family: Family,
        value: &Value<'_>,
        number: &[u8],
        from: SocketAddr,
    ) -> Option<Vec<u8>> {
        const LONGEST_NUMBER: usize = 16;
        const MOST_NAMED: usize = 50;

        if number.len() > LONGEST_NUMBER {
            return None;
        }

        if !self
            .inner
            .lock()
            .table_mut(family)
            .allow_query(from, Instant::now())
        {
            return None;
        }

        let arguments = value.get("a")?;
        let twenty =
            |name: &str| -> Option<NodeId> { arguments.get(name)?.bytes()?.try_into().ok() };
        let asker = twenty("id")?;
        let mut writer = Writer::default();

        writer.table();

        match family {
            Family::V4 => {
                if let Some(packed) = compact(from) {
                    writer.text("ip").bytes(&packed);
                }
            }

            Family::V6 => {
                if let Some(packed) = compact_of_six(from) {
                    writer.text("ip").bytes(&packed);
                }
            }
        }

        writer.text("r").table().text("id").bytes(&self.own);

        match value.get("q")?.bytes()? {
            b"ping" => {}

            b"find_node" => {
                let target = twenty("target")?;
                let (wants_v4, wants_v6) = wanted(arguments, from);

                if wants_v4 {
                    writer
                        .text("nodes")
                        .bytes(&self.packed_closest(Family::V4, target));
                }

                if wants_v6 {
                    writer
                        .text("nodes6")
                        .bytes(&self.packed_closest(Family::V6, target));
                }
            }

            b"get_peers" => {
                let info_hash = twenty("info_hash")?;
                let (wants_v4, wants_v6) = wanted(arguments, from);

                if wants_v4 {
                    writer
                        .text("nodes")
                        .bytes(&self.packed_closest(Family::V4, info_hash));
                }

                if wants_v6 {
                    writer
                        .text("nodes6")
                        .bytes(&self.packed_closest(Family::V6, info_hash));
                }

                writer
                    .text("token")
                    .bytes(&self.inner.lock().secrets.token(from.ip()));

                let people = self.people_sharing(family, info_hash);

                if !people.is_empty() {
                    writer.text("values").list();

                    match family {
                        Family::V4 => {
                            for person in people.into_iter().filter_map(compact).take(MOST_NAMED) {
                                writer.bytes(&person);
                            }
                        }

                        Family::V6 => {
                            for person in people
                                .into_iter()
                                .filter_map(compact_of_six)
                                .take(MOST_NAMED)
                            {
                                writer.bytes(&person);
                            }
                        }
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
                let token = arguments.get("token")?.bytes()?;

                if !self.inner.lock().secrets.is_valid(from.ip(), token) {
                    return None;
                }

                self.shares(family, info_hash, SocketAddr::new(from.ip(), port));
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

    fn people_sharing(&self, family: Family, info_hash: InfoHash) -> Vec<SocketAddr> {
        self.inner
            .lock()
            .table_mut(family)
            .people_sharing(info_hash)
    }

    fn shares(&self, family: Family, info_hash: InfoHash, address: SocketAddr) {
        self.inner
            .lock()
            .table_mut(family)
            .shares(info_hash, address);
    }

    fn know(&self, id: NodeId, address: SocketAddr) {
        let family = Family::of(address);

        self.inner
            .lock()
            .table_mut(family)
            .know(&self.own, id, address);
    }

    fn was_silent(&self, family: Family, address: SocketAddr) {
        self.inner.lock().table_mut(family).was_silent(address);
    }

    fn closest(&self, family: Family, target: NodeId, count: usize) -> Vec<Node> {
        self.inner.lock().table(family).closest(target, count)
    }

    fn packed_closest(&self, family: Family, target: NodeId) -> Vec<u8> {
        match family {
            Family::V4 => self
                .closest(Family::V4, target, BUCKET)
                .into_iter()
                .filter_map(|node| Some((node.id, compact(node.address)?)))
                .flat_map(|(id, address)| id.into_iter().chain(address))
                .collect(),

            Family::V6 => self
                .closest(Family::V6, target, BUCKET)
                .into_iter()
                .filter_map(|node| Some((node.id, compact_of_six(node.address)?)))
                .flat_map(|(id, address)| id.into_iter().chain(address))
                .collect(),
        }
    }
}

fn listen_on(crew: &Crew, dht: &Arc<Dht>, family: Family) {
    let listening = Arc::downgrade(dht);

    crew.spawn(async move {
        let mut room = vec![0; 8192];

        while let Some(dht) = listening.upgrade() {
            let Some(socket) = dht.socket(family) else {
                break;
            };
            let heard = socket
                .recv_from(&mut room)
                .or(async {
                    Timer::after(Duration::from_secs(5)).await;

                    Err(std::io::ErrorKind::TimedOut.into())
                })
                .await;

            if let Ok((length, from)) = heard {
                dht.hear(family, &room[..length], from);
            }
        }
    })
    .detach();
}

fn open_v4(port: u16) -> Option<Async<UdpSocket>> {
    Async::<UdpSocket>::bind(SocketAddr::from(([0, 0, 0, 0], port)))
        .or_else(|_| Async::<UdpSocket>::bind(SocketAddr::from(([0, 0, 0, 0], 0))))
        .ok()
}

fn open_v6(port: u16) -> Option<Async<UdpSocket>> {
    open_v6_on(port).or_else(|| (port != 0).then(|| open_v6_on(0)).flatten())
}

fn open_v6_on(port: u16) -> Option<Async<UdpSocket>> {
    let fd = socket_with(
        AddressFamily::INET6,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )
    .ok()?;

    set_ipv6_v6only(&fd, true).ok()?;
    bind(&fd, &SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, port, 0, 0)).ok()?;

    Async::new(UdpSocket::from(fd)).ok()
}

fn wanted(arguments: &Value<'_>, from: SocketAddr) -> (bool, bool) {
    match arguments.get("want").and_then(Value::list) {
        Some(list) => {
            let v4 = list.iter().any(|item| item.bytes() == Some(b"n4"));
            let v6 = list.iter().any(|item| item.bytes() == Some(b"n6"));

            (v4, v6)
        }

        None => (from.is_ipv4(), from.is_ipv6()),
    }
}

fn split_host_port(point: &str) -> Option<(&str, u16)> {
    let (raw_host, port) = point.rsplit_once(':')?;
    let port = port.parse().ok()?;
    let host = match raw_host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        Some(bracketed) => bracketed,
        None if !raw_host.contains(':') => raw_host,
        None => return None,
    };

    (!host.is_empty()).then_some((host, port))
}

fn nodes_of(bytes: &[u8]) -> Vec<(NodeId, SocketAddr)> {
    if !bytes.len().is_multiple_of(26) {
        return Vec::new();
    }

    bytes
        .as_chunks::<26>()
        .0
        .iter()
        .filter_map(|node| {
            let address = compact_people(&node[20..]).next()?;
            let id = node[..20].try_into().ok()?;

            (address.is_ipv4() && is_usable(address)).then_some((id, address))
        })
        .collect()
}

fn nodes6_of(bytes: &[u8]) -> Vec<(NodeId, SocketAddr)> {
    if !bytes.len().is_multiple_of(38) {
        return Vec::new();
    }

    bytes
        .as_chunks::<38>()
        .0
        .iter()
        .filter_map(|node| {
            let address = compact_people_of_six(&node[20..]).next()?;
            let id = node[..20].try_into().ok()?;

            (address.is_ipv6() && is_usable(address)).then_some((id, address))
        })
        .collect()
}

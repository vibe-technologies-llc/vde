use std::{
    collections::{HashMap, VecDeque},
    fmt::Write,
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::net::{
    AddressFamily, SocketFlags, SocketType, bind, socket_with,
    sockopt::{
        set_ip_add_membership_with_ifindex, set_ip_multicast_if, set_ip_multicast_if_with_ifindex,
        set_ip_multicast_loop, set_ip_multicast_ttl, set_ipv6_multicast_hops,
        set_ipv6_multicast_if, set_ipv6_multicast_loop, set_ipv6_v6only, set_socket_reuseaddr,
        set_socket_reuseport,
    },
};
use smol::{
    Async, Timer,
    channel::{Receiver, Sender},
    future::FutureExt,
};

use super::{crowd::Crowd, metainfo::InfoHash};
use crate::{
    checksum::{from_hex, to_hex},
    http::Crew,
};

const PORT: u16 = 6771;
const GROUP_V4: Ipv4Addr = Ipv4Addr::new(239, 192, 152, 143);
const GROUP_V6: Ipv6Addr = Ipv6Addr::new(0xff15, 0, 0, 0, 0, 0, 0xefc0, 0x988f);
const ANNOUNCE_EVERY: Duration = Duration::from_secs(300);
const MIN_GAP: Duration = Duration::from_secs(60);
const RATE_WINDOW: Duration = Duration::from_secs(60);
const MOST_HEARD_PER_MINUTE: usize = 60;
const MOST_PACKET_BYTES: usize = 2048;
const MOST_HASHES_PER_PACKET: usize = 5;
const MOST_ACCEPTED_HASHES: usize = 16;

pub(crate) struct LocalDiscovery {
    cookie: String,
    port: u16,
    state: Mutex<State>,
    nudge: Sender<()>,
}

pub(crate) struct LocalRegistration {
    local: Arc<LocalDiscovery>,
    info_hash: InfoHash,
}

struct State {
    torrents: HashMap<InfoHash, Registered>,
    pacer: Pacer,
    rate: RateLimit,
}

struct Registered {
    crowd: Arc<Crowd>,
    wake: Option<Sender<()>>,
}

#[derive(Default)]
struct Pacer {
    last_sent: Option<Instant>,
    torrents: HashMap<InfoHash, Option<Instant>>,
}

#[derive(Default)]
struct RateLimit {
    heard: VecDeque<Instant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Parsed {
    port: u16,
    info_hashes: Vec<InfoHash>,
    cookie: Option<String>,
}

enum Transport {
    Loopback {
        socket: Async<UdpSocket>,
        group: SocketAddrV4,
    },
    Lan {
        v4: Option<(Async<UdpSocket>, Vec<u32>)>,
        v6: Option<(Async<UdpSocket>, Vec<u32>)>,
    },
}

impl Drop for LocalRegistration {
    fn drop(&mut self) {
        self.local.unregister(self.info_hash);
    }
}

impl Pacer {
    fn add(&mut self, info_hash: InfoHash) {
        self.torrents.entry(info_hash).or_insert(None);
    }

    fn remove(&mut self, info_hash: &InfoHash) {
        self.torrents.remove(info_hash);
    }

    fn take_due(&mut self, now: Instant) -> Vec<InfoHash> {
        if self.torrents.is_empty() {
            return Vec::new();
        }

        if let Some(last) = self.last_sent
            && now.saturating_duration_since(last) < MIN_GAP
        {
            return Vec::new();
        }

        let mut due: Vec<(Option<Instant>, InfoHash)> = self
            .torrents
            .iter()
            .filter(|(_, last)| {
                last.is_none_or(|at| now.saturating_duration_since(at) >= ANNOUNCE_EVERY)
            })
            .map(|(hash, last)| (*last, *hash))
            .collect();

        if due.is_empty() {
            return Vec::new();
        }

        due.sort_by_key(|(last, hash)| (*last, *hash));

        let chosen: Vec<InfoHash> = due
            .into_iter()
            .take(MOST_HASHES_PER_PACKET)
            .map(|(_, hash)| hash)
            .collect();

        self.last_sent = Some(now);

        for hash in &chosen {
            if let Some(slot) = self.torrents.get_mut(hash) {
                *slot = Some(now);
            }
        }

        chosen
    }

    fn next_due(&self, now: Instant) -> Option<Instant> {
        if self.torrents.is_empty() {
            return None;
        }

        let earliest_torrent = self
            .torrents
            .values()
            .map(|last| match last {
                None => now,
                Some(at) => *at + ANNOUNCE_EVERY,
            })
            .min()?;

        Some(match self.last_sent {
            Some(last) => earliest_torrent.max(last + MIN_GAP),
            None => earliest_torrent,
        })
    }
}

impl RateLimit {
    fn allow(&mut self, now: Instant) -> bool {
        while self
            .heard
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= RATE_WINDOW)
        {
            self.heard.pop_front();
        }

        if self.heard.len() >= MOST_HEARD_PER_MINUTE {
            return false;
        }

        self.heard.push_back(now);

        true
    }
}

impl LocalDiscovery {
    pub(crate) fn start(crew: &Crew, port: u16, loopback_port: Option<u16>) -> Option<Arc<Self>> {
        if port == 0 {
            return None;
        }

        let transport = match loopback_port {
            Some(group_port) => open_loopback(group_port)?,
            None => open_lan()?,
        };
        let mut cookie_bytes = [0; 16];

        getrandom::fill(&mut cookie_bytes).ok()?;

        let (nudge, nudged) = smol::channel::bounded(1);
        let local = Arc::new(Self {
            cookie: to_hex(&cookie_bytes),
            port,
            state: Mutex::new(State {
                torrents: HashMap::new(),
                pacer: Pacer::default(),
                rate: RateLimit::default(),
            }),
            nudge,
        });
        let runner = Arc::downgrade(&local);

        crew.spawn(async move {
            run(runner, transport, nudged).await;
        })
        .detach();

        Some(local)
    }

    pub(crate) fn register(
        self: &Arc<Self>,
        info_hash: InfoHash,
        crowd: Arc<Crowd>,
        wake: Option<Sender<()>>,
    ) -> LocalRegistration {
        {
            let mut state = self.state.lock();

            state.torrents.insert(info_hash, Registered { crowd, wake });
            state.pacer.add(info_hash);
        }

        let _ = self.nudge.try_send(());

        LocalRegistration {
            local: self.clone(),
            info_hash,
        }
    }

    fn unregister(&self, info_hash: InfoHash) {
        let mut state = self.state.lock();

        state.torrents.remove(&info_hash);
        state.pacer.remove(&info_hash);
    }

    fn handle(&self, bytes: &[u8], from: SocketAddr, now: Instant) -> usize {
        if !usable_sender(from.ip()) {
            return 0;
        }

        let Some(parsed) = parse_packet(bytes) else {
            return 0;
        };

        if parsed.cookie.as_deref() == Some(self.cookie.as_str()) {
            return 0;
        }

        let mut state = self.state.lock();

        if !state.rate.allow(now) {
            return 0;
        }

        let mut peer = from;
        let mut added = 0;

        peer.set_port(parsed.port);

        for info_hash in parsed.info_hashes {
            if let Some(registered) = state.torrents.get(&info_hash) {
                registered.crowd.add([peer]);

                if let Some(wake) = &registered.wake {
                    let _ = wake.try_send(());
                }

                added += 1;
            }
        }

        added
    }

    fn take_due(&self, now: Instant) -> Vec<InfoHash> {
        self.state.lock().pacer.take_due(now)
    }

    fn next_due(&self, now: Instant) -> Option<Instant> {
        self.state.lock().pacer.next_due(now)
    }
}

async fn run(local: std::sync::Weak<LocalDiscovery>, transport: Transport, nudged: Receiver<()>) {
    let mut buf_v4 = vec![0; MOST_PACKET_BYTES + 1];
    let mut buf_v6 = vec![0; MOST_PACKET_BYTES + 1];

    while let Some(discovery) = local.upgrade() {
        let now = Instant::now();
        let due = discovery.take_due(now);

        if !due.is_empty() {
            send_all(&transport, discovery.port, &due, &discovery.cookie).await;
        }

        let wait = discovery
            .next_due(Instant::now())
            .map(|at| at.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::from_secs(5))
            .min(Duration::from_secs(5));

        drop(discovery);

        let event = async {
            let _ = nudged.recv().await;

            None
        }
        .or(async {
            Timer::after(wait).await;

            None
        })
        .or(recv_any(&transport, &mut buf_v4, &mut buf_v6))
        .await;

        if let Some((bytes, from)) = event
            && let Some(discovery) = local.upgrade()
        {
            discovery.handle(bytes, from, Instant::now());
        }
    }
}

async fn recv_any<'a>(
    transport: &Transport,
    buf_v4: &'a mut [u8],
    buf_v6: &'a mut [u8],
) -> Option<(&'a [u8], SocketAddr)> {
    match transport {
        Transport::Loopback { socket, .. } => socket
            .recv_from(buf_v4)
            .await
            .ok()
            .map(|(len, from)| (&buf_v4[..len], from)),

        Transport::Lan { v4, v6 } => match (v4, v6) {
            (Some((s4, _)), Some((s6, _))) => {
                let first = async {
                    s4.recv_from(buf_v4)
                        .await
                        .ok()
                        .map(|(len, from)| (&buf_v4[..len], from))
                };
                let second = async {
                    s6.recv_from(buf_v6)
                        .await
                        .ok()
                        .map(|(len, from)| (&buf_v6[..len], from))
                };

                first.or(second).await
            }

            (Some((s4, _)), None) => s4
                .recv_from(buf_v4)
                .await
                .ok()
                .map(|(len, from)| (&buf_v4[..len], from)),

            (None, Some((s6, _))) => s6
                .recv_from(buf_v6)
                .await
                .ok()
                .map(|(len, from)| (&buf_v6[..len], from)),

            (None, None) => std::future::pending().await,
        },
    }
}

async fn send_all(transport: &Transport, port: u16, hashes: &[InfoHash], cookie: &str) {
    match transport {
        Transport::Loopback { socket, group } => {
            let host = format!("{}:{}", group.ip(), group.port());
            let packet = format_packet(&host, port, hashes, cookie);

            let _ = socket
                .send_to(packet.as_bytes(), SocketAddr::V4(*group))
                .await;
        }

        Transport::Lan { v4, v6 } => {
            if let Some((socket, wires)) = v4 {
                let host = format!("{GROUP_V4}:{PORT}");
                let packet = format_packet(&host, port, hashes, cookie);
                let target = SocketAddr::V4(SocketAddrV4::new(GROUP_V4, PORT));

                for &wire in wires {
                    if set_ip_multicast_if_with_ifindex(
                        socket.get_ref(),
                        &Ipv4Addr::UNSPECIFIED,
                        &Ipv4Addr::UNSPECIFIED,
                        wire,
                    )
                    .is_ok()
                    {
                        let _ = socket.send_to(packet.as_bytes(), target).await;
                    }
                }
            }

            if let Some((socket, wires)) = v6 {
                let host = format!("[{GROUP_V6}]:{PORT}");
                let packet = format_packet(&host, port, hashes, cookie);

                for &wire in wires {
                    if set_ipv6_multicast_if(socket.get_ref(), wire).is_ok() {
                        let target = SocketAddr::V6(SocketAddrV6::new(GROUP_V6, PORT, 0, wire));
                        let _ = socket.send_to(packet.as_bytes(), target).await;
                    }
                }
            }
        }
    }
}

fn open_loopback(port: u16) -> Option<Transport> {
    let fd = socket_with(
        AddressFamily::INET,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )
    .ok()?;

    set_socket_reuseaddr(&fd, true).ok()?;

    let _ = set_socket_reuseport(&fd, true);

    bind(&fd, &SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port)).ok()?;
    set_ip_multicast_loop(&fd, true).ok()?;
    set_ip_multicast_ttl(&fd, 0).ok()?;
    set_ip_multicast_if(&fd, &Ipv4Addr::LOCALHOST).ok()?;

    let socket = UdpSocket::from(fd);

    socket
        .join_multicast_v4(&GROUP_V4, &Ipv4Addr::LOCALHOST)
        .ok()?;

    let socket = Async::new(socket).ok()?;

    Some(Transport::Loopback {
        socket,
        group: SocketAddrV4::new(GROUP_V4, port),
    })
}

fn open_lan() -> Option<Transport> {
    let wires = lan_wires();

    if wires.is_empty() {
        return None;
    }

    let v4 = open_lan_v4(&wires);
    let v6_list = v6_wires(&wires);
    let v6 = (!v6_list.is_empty())
        .then(|| open_lan_v6(&v6_list))
        .flatten();

    if v4.is_none() && v6.is_none() {
        return None;
    }

    Some(Transport::Lan { v4, v6 })
}

fn open_lan_v4(wires: &[u32]) -> Option<(Async<UdpSocket>, Vec<u32>)> {
    let fd = socket_with(
        AddressFamily::INET,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )
    .ok()?;

    set_socket_reuseaddr(&fd, true).ok()?;

    let _ = set_socket_reuseport(&fd, true);

    bind(&fd, &SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT)).ok()?;

    let _ = set_ip_multicast_loop(&fd, true);
    let _ = set_ip_multicast_ttl(&fd, 1);

    let mut joined = Vec::new();

    for &wire in wires {
        if set_ip_add_membership_with_ifindex(&fd, &GROUP_V4, &Ipv4Addr::UNSPECIFIED, wire).is_ok()
        {
            joined.push(wire);
        }
    }

    if joined.is_empty() {
        return None;
    }

    let socket = Async::new(UdpSocket::from(fd)).ok()?;

    Some((socket, joined))
}

fn open_lan_v6(wires: &[u32]) -> Option<(Async<UdpSocket>, Vec<u32>)> {
    let fd = socket_with(
        AddressFamily::INET6,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )
    .ok()?;

    set_socket_reuseaddr(&fd, true).ok()?;

    let _ = set_socket_reuseport(&fd, true);

    set_ipv6_v6only(&fd, true).ok()?;
    bind(&fd, &SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, PORT, 0, 0)).ok()?;

    let _ = set_ipv6_multicast_loop(&fd, true);
    let _ = set_ipv6_multicast_hops(&fd, 1);

    let socket = UdpSocket::from(fd);
    let mut joined = Vec::new();

    for &wire in wires {
        if socket.join_multicast_v6(&GROUP_V6, wire).is_ok() {
            joined.push(wire);
        }
    }

    if joined.is_empty() {
        return None;
    }

    let socket = Async::new(socket).ok()?;

    Some((socket, joined))
}

fn lan_wires() -> Vec<u32> {
    const IS_UP: u32 = 0x1;
    const IS_LOOPBACK: u32 = 0x8;
    const IS_POINT_TO_POINT: u32 = 0x10;
    const TAKES_MULTICAST: u32 = 0x1000;

    fs::read_dir("/sys/class/net")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|wire| {
            let told = |what: &str| fs::read_to_string(wire.path().join(what)).ok();
            let flags = told("flags")?;
            let flags = u32::from_str_radix(flags.trim().trim_start_matches("0x"), 16).ok()?;
            let is_one = flags & (IS_UP | TAKES_MULTICAST) == IS_UP | TAKES_MULTICAST
                && flags & (IS_LOOPBACK | IS_POINT_TO_POINT) == 0;

            is_one.then(|| told("ifindex")?.trim().parse().ok())?
        })
        .collect()
}

fn v6_wires(lan: &[u32]) -> Vec<u32> {
    let Ok(content) = fs::read_to_string("/proc/net/if_inet6") else {
        return Vec::new();
    };
    let mut found = Vec::new();

    for line in content.lines() {
        let mut fields = line.split_ascii_whitespace();

        let Some(address_hex) = fields.next() else {
            continue;
        };
        let Some(index_hex) = fields.next() else {
            continue;
        };
        let Ok(index) = u32::from_str_radix(index_hex, 16) else {
            continue;
        };

        if lan.contains(&index)
            && address_hex.len() == 32
            && !address_hex.eq_ignore_ascii_case("00000000000000000000000000000001")
            && !found.contains(&index)
        {
            found.push(index);
        }
    }

    found
}

fn usable_sender(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(ip) => !ip.is_unspecified() && !ip.is_multicast(),
    }
}

fn format_packet(host: &str, port: u16, hashes: &[InfoHash], cookie: &str) -> String {
    let mut out = format!("BT-SEARCH * HTTP/1.1\r\nHost: {host}\r\nPort: {port}\r\n");

    for hash in hashes.iter().take(MOST_HASHES_PER_PACKET) {
        let _ = write!(out, "Infohash: {}\r\n", to_hex(hash));
    }

    let _ = write!(out, "cookie: {cookie}\r\n\r\n\r\n");

    out
}

fn parse_packet(bytes: &[u8]) -> Option<Parsed> {
    if bytes.is_empty() || bytes.len() > MOST_PACKET_BYTES {
        return None;
    }

    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.split("\r\n");

    if lines.next()? != "BT-SEARCH * HTTP/1.1" {
        return None;
    }

    let mut has_host = false;
    let mut port: Option<u16> = None;
    let mut info_hashes = Vec::new();
    let mut cookie = None;
    let mut saw_blank = false;

    for line in lines {
        if line.is_empty() {
            saw_blank = true;
            continue;
        }

        if saw_blank {
            return None;
        }

        let (name, value) = line.split_once(':')?;
        let value = value.trim();

        match name.trim().to_ascii_lowercase().as_str() {
            "host" if !value.is_empty() => has_host = true,

            "port" => {
                let parsed = value.parse::<u16>().ok().filter(|number| *number != 0)?;

                if port.is_some() {
                    return None;
                }

                port = Some(parsed);
            }

            "infohash" => {
                if value.len() != 40 || info_hashes.len() >= MOST_ACCEPTED_HASHES {
                    return None;
                }

                let hash: InfoHash = from_hex(value).ok()?.try_into().ok()?;

                if !info_hashes.contains(&hash) {
                    info_hashes.push(hash);
                }
            }

            "cookie" if !value.is_empty() => {
                cookie = Some(value.to_owned());
            }

            _ => {}
        }
    }

    if !saw_blank || !has_host || info_hashes.is_empty() {
        return None;
    }

    Some(Parsed {
        port: port?,
        info_hashes,
        cookie,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn discovery(cookie: &str) -> LocalDiscovery {
        let (nudge, _) = smol::channel::bounded(1);

        LocalDiscovery {
            cookie: cookie.to_owned(),
            port: 6881,
            state: Mutex::new(State {
                torrents: HashMap::new(),
                pacer: Pacer::default(),
                rate: RateLimit::default(),
            }),
            nudge,
        }
    }

    #[test]
    fn a_packet_is_written_and_read_back() {
        let hash = [0xab; 20];
        let packet = format_packet("239.192.152.143:6771", 51413, &[hash], "deadbeef");
        let parsed = parse_packet(packet.as_bytes()).expect("a packet");

        assert_eq!(parsed.port, 51413);
        assert_eq!(parsed.info_hashes, [hash]);
        assert_eq!(parsed.cookie.as_deref(), Some("deadbeef"));
    }

    #[test]
    fn rubbish_and_overlong_packets_are_dropped() {
        let hash = to_hex(&[1; 20]);
        let overlong = format!(
            "BT-SEARCH * HTTP/1.1\r\nHost: 239.192.152.143:6771\r\nPort: 6881\r\nInfohash: {hash}\r\ncookie: {}\r\n\r\n\r\n",
            "a".repeat(MOST_PACKET_BYTES)
        );
        let cases = [
            b"".as_slice(),
            b"M-SEARCH * HTTP/1.1\r\nHost: 239.192.152.143:6771\r\nPort: 6881\r\n\r\n",
            b"BT-SEARCH * HTTP/1.1\r\nPort: 6881\r\nInfohash: 0101010101010101010101010101010101010101\r\n\r\n",
            b"BT-SEARCH * HTTP/1.1\r\nHost: 239.192.152.143:6771\r\nPort: 6881\r\nInfohash: tooshort\r\n\r\n",
            b"BT-SEARCH * HTTP/1.1\r\nHost: 239.192.152.143:6771\r\nPort: 6881\r\n\r\n",
            b"\xff\xfe\xfd",
            overlong.as_bytes(),
        ];

        for packet in cases {
            assert_eq!(parse_packet(packet), None);
        }
    }

    #[test]
    fn packets_with_wrong_ports_are_dropped() {
        let cases = [
            b"BT-SEARCH * HTTP/1.1\r\nHost: 239.192.152.143:6771\r\nPort: 0\r\nInfohash: 0101010101010101010101010101010101010101\r\n\r\n".as_slice(),
            b"BT-SEARCH * HTTP/1.1\r\nHost: 239.192.152.143:6771\r\nPort: 99999\r\nInfohash: 0101010101010101010101010101010101010101\r\n\r\n",
            b"BT-SEARCH * HTTP/1.1\r\nHost: 239.192.152.143:6771\r\nPort: -1\r\nInfohash: 0101010101010101010101010101010101010101\r\n\r\n",
            b"BT-SEARCH * HTTP/1.1\r\nHost: 239.192.152.143:6771\r\nPort: abc\r\nInfohash: 0101010101010101010101010101010101010101\r\n\r\n",
        ];

        for packet in cases {
            assert_eq!(parse_packet(packet), None);
        }
    }

    #[test]
    fn ones_own_word_is_passed_over_and_unloaded_torrents_are_ignored() {
        let local = Arc::new(discovery("owncookie"));
        let loaded = [2; 20];
        let unknown = [3; 20];
        let crowd = Arc::new(Crowd::default());

        let _registration = local.register(loaded, crowd.clone(), None);
        let now = Instant::now();
        let sender = SocketAddr::from(([192, 168, 1, 9], 40000));

        let own = format_packet("239.192.152.143:6771", 6881, &[loaded], "owncookie");
        let other_torrent = format_packet("239.192.152.143:6771", 6881, &[unknown], "other");
        let neighbour = format_packet("239.192.152.143:6771", 51413, &[loaded], "other");

        assert_eq!(local.handle(own.as_bytes(), sender, now), 0);
        assert_eq!(local.handle(other_torrent.as_bytes(), sender, now), 0);
        assert!(crowd.is_empty());

        assert_eq!(local.handle(neighbour.as_bytes(), sender, now), 1);
        assert_eq!(
            crowd.next(now),
            Some(SocketAddr::from(([192, 168, 1, 9], 51413)))
        );
    }

    #[test]
    fn a_sender_keeps_its_line_and_one_from_far_away_is_passed_over() {
        let local = Arc::new(discovery("own"));
        let loaded = [5; 20];
        let crowd = Arc::new(Crowd::default());

        let _registration = local.register(loaded, crowd.clone(), None);

        let now = Instant::now();
        let packet = format_packet("[ff15::efc0:988f]:6771", 51413, &[loaded], "other");
        let far_away = SocketAddr::from(([203, 0, 113, 7], 40000));
        let nearby = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 7);
        let on_a_line = |port| SocketAddr::V6(SocketAddrV6::new(nearby, port, 0, 3));

        assert_eq!(local.handle(packet.as_bytes(), far_away, now), 0);
        assert_eq!(local.handle(packet.as_bytes(), on_a_line(40000), now), 1);
        assert_eq!(crowd.next(now), Some(on_a_line(51413)));
    }

    #[test]
    fn a_flood_is_dropped_after_the_minute_allowance() {
        let local = Arc::new(discovery("own"));
        let loaded = [4; 20];
        let crowd = Arc::new(Crowd::default());

        let _registration = local.register(loaded, crowd.clone(), None);
        let now = Instant::now();

        for number in 0..MOST_HEARD_PER_MINUTE {
            let sender = SocketAddr::from(([10, 0, 0, (number as u8) + 1], 40000));
            let packet = format_packet("239.192.152.143:6771", 6881, &[loaded], "other");

            assert_eq!(local.handle(packet.as_bytes(), sender, now), 1);
        }

        let extra_sender = SocketAddr::from(([10, 0, 1, 1], 40000));
        let packet = format_packet("239.192.152.143:6771", 6881, &[loaded], "other");

        assert_eq!(local.handle(packet.as_bytes(), extra_sender, now), 0);
        assert_eq!(
            local.handle(packet.as_bytes(), extra_sender, now + RATE_WINDOW),
            1
        );
    }

    #[test]
    fn announcements_keep_to_the_minute_and_five_minute_spacing() {
        let mut pacer = Pacer::default();
        let first = [1; 20];
        let second = [2; 20];
        let t0 = Instant::now();

        pacer.add(first);

        assert_eq!(pacer.take_due(t0), [first]);
        assert!(pacer.take_due(t0 + Duration::from_secs(30)).is_empty());

        pacer.add(second);

        assert!(pacer.take_due(t0 + Duration::from_secs(59)).is_empty());
        assert_eq!(
            pacer.next_due(t0 + Duration::from_secs(30)),
            Some(t0 + MIN_GAP)
        );
        assert_eq!(pacer.take_due(t0 + MIN_GAP), [second]);

        assert!(pacer.take_due(t0 + Duration::from_secs(299)).is_empty());
        assert_eq!(pacer.take_due(t0 + ANNOUNCE_EVERY), [first]);
        assert!(
            pacer
                .take_due(t0 + ANNOUNCE_EVERY + Duration::from_secs(59))
                .is_empty()
        );
        assert_eq!(pacer.take_due(t0 + MIN_GAP + ANNOUNCE_EVERY), [second]);
    }
}

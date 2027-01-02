use std::{
    collections::HashMap,
    io,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use smol::{
    Timer,
    channel::{Receiver, Sender, bounded},
    future::FutureExt,
};

use super::{
    packet::{Kind, Packet},
    state::{Connection, Phase},
};
use crate::{
    http::Crew,
    torrent::datagrams::{Datagrams, Ports},
};

pub(crate) const MOST_HALF_OPEN: usize = 64;
pub(crate) const MOST_HALF_OPEN_PER_ADDR: usize = 4;
pub(crate) const MOST_CONNECTIONS: usize = 256;
const ACCEPT_QUEUE: usize = 64;
pub(crate) const LINGER_US: u64 = 30_000_000;

type Key = (SocketAddr, u16);

struct Slot {
    conn: Connection,
    is_half_open: bool,
    stream_alive: bool,
    released_at_us: Option<u64>,
    connected_tx: Option<Sender<io::Result<()>>>,
    read_wake: Sender<()>,
    write_wake: Sender<()>,
}

impl Slot {
    fn lingers_until_us(&self) -> Option<u64> {
        self.released_at_us
            .map(|released| released.saturating_add(LINGER_US))
    }
}

pub(crate) struct Dispatcher {
    slots: HashMap<Key, Slot>,
    half_open: usize,
    half_open_by_ip: HashMap<IpAddr, usize>,
    pending_accept: Vec<(Key, Receiver<()>, Receiver<()>)>,
}

impl Default for Dispatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Dispatcher {
    pub(crate) fn new() -> Self {
        Self {
            slots: HashMap::new(),
            half_open: 0,
            half_open_by_ip: HashMap::new(),
            pending_accept: Vec::new(),
        }
    }

    #[cfg(any(test, feature = "fuzzing"))]
    pub(crate) fn connection_count(&self) -> usize {
        self.slots.len()
    }

    #[cfg(any(test, feature = "fuzzing"))]
    pub(crate) const fn half_open_count(&self) -> usize {
        self.half_open
    }

    pub(crate) fn on_datagram(
        &mut self,
        bytes: &[u8],
        from: SocketAddr,
        now_us: u64,
    ) -> Vec<(SocketAddr, Vec<u8>)> {
        let Ok(packet) = Packet::decode(bytes) else {
            return Vec::new();
        };

        let mut replies = Vec::new();

        if packet.kind == Kind::Syn {
            let key = (from, packet.connection_id.wrapping_add(1));

            if let Some(slot) = self.slots.get_mut(&key) {
                slot.conn.on_packet(&packet, now_us);
                drain_bounded(&mut slot.conn, from, Some(bytes.len()), &mut replies);

                return replies;
            }

            if self.half_open >= MOST_HALF_OPEN
                || self.slots.len() >= MOST_CONNECTIONS
                || self.half_open_by_ip.get(&from.ip()).copied().unwrap_or(0)
                    >= MOST_HALF_OPEN_PER_ADDR
            {
                return Vec::new();
            }

            let initial_seq = random_u16();
            let mut conn = Connection::accept(&packet, initial_seq, now_us);

            drain_bounded(&mut conn, from, Some(bytes.len()), &mut replies);

            let (read_wake, _) = bounded(1);
            let (write_wake, _) = bounded(1);

            self.slots.insert(
                key,
                Slot {
                    conn,
                    is_half_open: true,
                    stream_alive: false,
                    released_at_us: None,
                    connected_tx: None,
                    read_wake,
                    write_wake,
                },
            );
            self.half_open += 1;
            *self.half_open_by_ip.entry(from.ip()).or_insert(0) += 1;

            return replies;
        }

        let key = (from, packet.connection_id);
        let target_key = if self.slots.contains_key(&key) {
            Some(key)
        } else if packet.kind == Kind::Reset {
            let alt = (from, packet.connection_id.wrapping_add(1));
            let alt2 = (from, packet.connection_id.wrapping_sub(1));

            if self
                .slots
                .get(&alt)
                .is_some_and(|slot| slot.conn.send_id() == packet.connection_id)
            {
                Some(alt)
            } else if self
                .slots
                .get(&alt2)
                .is_some_and(|slot| slot.conn.send_id() == packet.connection_id)
            {
                Some(alt2)
            } else {
                None
            }
        } else {
            None
        };

        let Some(key) = target_key else {
            return Vec::new();
        };

        let Some(slot) = self.slots.get_mut(&key) else {
            return Vec::new();
        };

        let was_half_open = slot.is_half_open;
        let prev_phase = slot.conn.phase();

        slot.conn.on_packet(&packet, now_us);

        let new_phase = slot.conn.phase();
        let became_connected = was_half_open && new_phase == Phase::Connected;

        let mut release_half_open = false;

        if became_connected {
            slot.is_half_open = false;
            slot.stream_alive = true;

            let (read_wake, read_rx) = bounded(1);
            let (write_wake, write_rx) = bounded(1);

            slot.read_wake = read_wake;
            slot.write_wake = write_wake;

            if slot.conn.has_readable() || slot.conn.is_eof() {
                let _ = slot.read_wake.try_send(());
            }

            let _ = slot.write_wake.try_send(());

            self.pending_accept.push((key, read_rx, write_rx));
            release_half_open = true;
        } else if prev_phase == Phase::SynSent && new_phase == Phase::Connected {
            if let Some(tx) = slot.connected_tx.take() {
                let _ = tx.try_send(Ok(()));
            }

            let _ = slot.write_wake.try_send(());
        } else if matches!(new_phase, Phase::Closed | Phase::Reset) {
            if was_half_open {
                slot.is_half_open = false;
                release_half_open = true;
            }

            if let Some(tx) = slot.connected_tx.take() {
                let _ = tx.try_send(Err(io::ErrorKind::ConnectionReset.into()));
            }

            let _ = slot.read_wake.try_send(());
            let _ = slot.write_wake.try_send(());
        } else {
            if slot.conn.has_readable() || slot.conn.is_eof() {
                let _ = slot.read_wake.try_send(());
            }

            if slot.conn.send_capacity() > 0 {
                let _ = slot.write_wake.try_send(());
            }
        }

        if release_half_open {
            self.decrement_half_open(from.ip());
        }

        let max_bytes = if matches!(new_phase, Phase::SynSent | Phase::SynReceived) {
            Some(bytes.len())
        } else {
            None
        };

        if let Some(slot) = self.slots.get_mut(&key) {
            drain_bounded(&mut slot.conn, from, max_bytes, &mut replies);
        }

        self.prune_dead();
        replies
    }

    pub(crate) fn tick(&mut self, now_us: u64) -> Vec<(SocketAddr, Vec<u8>)> {
        let mut replies = Vec::new();
        let mut expired_ips = Vec::new();

        self.slots.retain(|_, slot| {
            slot.lingers_until_us()
                .is_none_or(|deadline| now_us < deadline)
        });

        for (&(addr, _), slot) in &mut self.slots {
            if let Some(deadline) = slot.conn.next_timeout_us()
                && now_us >= deadline
            {
                let was_half_open = slot.is_half_open;

                slot.conn.handle_timeout(now_us);

                if matches!(slot.conn.phase(), Phase::Closed | Phase::Reset) {
                    if was_half_open {
                        slot.is_half_open = false;
                        expired_ips.push(addr.ip());
                    }

                    if let Some(tx) = slot.connected_tx.take() {
                        let _ = tx.try_send(Err(io::ErrorKind::TimedOut.into()));
                    }

                    let _ = slot.read_wake.try_send(());
                    let _ = slot.write_wake.try_send(());
                }
            }

            drain_bounded(&mut slot.conn, addr, None, &mut replies);
        }

        for ip in expired_ips {
            self.decrement_half_open(ip);
        }

        self.prune_dead();
        replies
    }

    fn next_timeout_us(&self) -> Option<u64> {
        self.slots
            .values()
            .flat_map(|slot| [slot.conn.next_timeout_us(), slot.lingers_until_us()])
            .flatten()
            .min()
    }

    pub(crate) fn release(&mut self, key: Key, now_us: u64) {
        let Some(slot) = self.slots.get_mut(&key) else {
            return;
        };

        if slot.conn.phase() == Phase::SynSent {
            self.slots.remove(&key);
            return;
        }

        slot.stream_alive = false;
        slot.connected_tx = None;
        slot.released_at_us = Some(now_us);
        slot.conn.close(now_us);
    }

    fn decrement_half_open(&mut self, ip: IpAddr) {
        self.half_open = self.half_open.saturating_sub(1);

        if let Some(count) = self.half_open_by_ip.get_mut(&ip) {
            *count = count.saturating_sub(1);

            if *count == 0 {
                self.half_open_by_ip.remove(&ip);
            }
        }
    }

    fn prune_dead(&mut self) {
        let mut removed_half_open = Vec::new();

        self.slots.retain(|&(addr, _), slot| {
            let dead = matches!(slot.conn.phase(), Phase::Closed | Phase::Reset)
                && !slot.stream_alive
                && slot.connected_tx.is_none();

            if dead && slot.is_half_open {
                removed_half_open.push(addr.ip());
            }

            !dead
        });

        for ip in removed_half_open {
            self.decrement_half_open(ip);
        }
    }
}

fn drain_bounded(
    conn: &mut Connection,
    to: SocketAddr,
    max_total_bytes: Option<usize>,
    out: &mut Vec<(SocketAddr, Vec<u8>)>,
) {
    let mut budget = max_total_bytes.unwrap_or(usize::MAX);

    while let Some(pkt) = conn.poll_transmit() {
        let len = pkt.encoded_len();

        if len > budget {
            break;
        }

        budget = budget.saturating_sub(len);
        out.push((to, pkt.encode()));
    }
}

fn random_u16() -> u16 {
    let mut bytes = [0; 2];

    let _ = getrandom::fill(&mut bytes);

    u16::from_ne_bytes(bytes)
}

pub(crate) struct UtpDriver {
    datagrams: Arc<Datagrams>,
    origin: Instant,
    dispatcher: Mutex<Dispatcher>,
    wake: Sender<()>,
    accept_tx: Sender<(UtpStream, SocketAddr)>,
}

impl UtpDriver {
    fn start(
        crew: &Crew,
        datagrams: Arc<Datagrams>,
        accept_tx: Sender<(UtpStream, SocketAddr)>,
    ) -> Arc<Self> {
        let (wake, wake_rx) = bounded(1);
        let driver = Arc::new(Self {
            datagrams,
            origin: Instant::now(),
            dispatcher: Mutex::new(Dispatcher::new()),
            wake,
            accept_tx,
        });
        let running = driver.clone();

        crew.spawn(async move {
            running.run(wake_rx).await;
        })
        .detach();

        driver
    }

    fn now_us(&self) -> u64 {
        Instant::now()
            .saturating_duration_since(self.origin)
            .as_micros() as u64
    }

    fn wake_driver(&self) {
        let _ = self.wake.try_send(());
    }

    pub(crate) async fn connect(self: &Arc<Self>, addr: SocketAddr) -> io::Result<UtpStream> {
        let now_us = self.now_us();
        let (connected_tx, connected_rx) = bounded(1);
        let (read_wake, read_rx) = bounded(1);
        let (write_wake, write_rx) = bounded(1);

        let key = {
            let mut disp = self.dispatcher.lock();

            if disp.slots.len() >= MOST_CONNECTIONS {
                return Err(io::ErrorKind::WouldBlock.into());
            }

            let mut chosen = None;

            for _ in 0..16 {
                let recv_id = random_u16();
                let candidate = (addr, recv_id);

                if !disp.slots.contains_key(&candidate) {
                    chosen = Some(candidate);
                    break;
                }
            }

            let key = chosen.ok_or_else(|| io::Error::from(io::ErrorKind::AddrInUse))?;
            let conn = Connection::initiate(key.1, 1, now_us);

            disp.slots.insert(
                key,
                Slot {
                    conn,
                    is_half_open: false,
                    stream_alive: true,
                    released_at_us: None,
                    connected_tx: Some(connected_tx),
                    read_wake,
                    write_wake,
                },
            );
            key
        };

        let stream = UtpStream {
            inner: Arc::new(StreamInner {
                driver: self.clone(),
                key,
                read_rx,
                write_rx,
            }),
        };

        self.wake_driver();

        connected_rx
            .recv()
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::ConnectionAborted.into()))?;

        Ok(stream)
    }

    fn release_stream(&self, key: Key) {
        let now_us = self.now_us();

        self.dispatcher.lock().release(key, now_us);
        self.wake_driver();
    }

    async fn run(self: Arc<Self>, wake_rx: Receiver<()>) {
        loop {
            let (outgoing, accepted, wait_dur) = {
                let now_us = self.now_us();
                let mut disp = self.dispatcher.lock();

                let outgoing = disp.tick(now_us);
                let accepted = std::mem::take(&mut disp.pending_accept);
                let wait_dur = disp
                    .next_timeout_us()
                    .map_or(Duration::from_secs(5), |deadline| {
                        Duration::from_micros(deadline.saturating_sub(now_us).max(1_000))
                    });

                (outgoing, accepted, wait_dur)
            };

            for (to, bytes) in outgoing {
                let _ = self.datagrams.socket().send_to(&bytes, to).await;
            }

            for (key, read_rx, write_rx) in accepted {
                let stream = UtpStream {
                    inner: Arc::new(StreamInner {
                        driver: self.clone(),
                        key,
                        read_rx,
                        write_rx,
                    }),
                };

                if self.accept_tx.try_send((stream, key.0)).is_err() {
                    self.release_stream(key);
                }
            }

            let heard = async { self.datagrams.for_utp().recv().await.ok() }
                .or(async {
                    let _ = wake_rx.recv().await;

                    None
                })
                .or(async {
                    Timer::after(wait_dur).await;

                    None
                })
                .await;

            if let Some((bytes, from)) = heard {
                let now_us = self.now_us();
                let replies = self.dispatcher.lock().on_datagram(&bytes, from, now_us);

                for (to, bytes) in replies {
                    let _ = self.datagrams.socket().send_to(&bytes, to).await;
                }
            }
        }
    }
}

struct StreamInner {
    driver: Arc<UtpDriver>,
    key: Key,
    read_rx: Receiver<()>,
    write_rx: Receiver<()>,
}

impl Drop for StreamInner {
    fn drop(&mut self) {
        self.driver.release_stream(self.key);
    }
}

#[derive(Clone)]
pub(crate) struct UtpStream {
    inner: Arc<StreamInner>,
}

impl UtpStream {
    pub(crate) async fn read(&self, dest: &mut [u8]) -> io::Result<usize> {
        if dest.is_empty() {
            return Ok(0);
        }

        loop {
            let result = {
                let now_us = self.inner.driver.now_us();
                let mut disp = self.inner.driver.dispatcher.lock();

                match disp.slots.get_mut(&self.inner.key) {
                    Some(slot) => {
                        let read = slot.conn.read(dest, now_us);

                        if read > 0 {
                            Some(Ok(read))
                        } else if slot.conn.is_eof() {
                            if slot.conn.phase() == Phase::Reset {
                                Some(Err(io::ErrorKind::ConnectionReset.into()))
                            } else {
                                Some(Ok(0))
                            }
                        } else {
                            None
                        }
                    }

                    None => Some(Ok(0)),
                }
            };

            if let Some(outcome) = result {
                self.inner.driver.wake_driver();

                return outcome;
            }

            if self.inner.read_rx.recv().await.is_err() {
                return Ok(0);
            }
        }
    }

    pub(crate) async fn write_all(&self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let wrote = {
                let now_us = self.inner.driver.now_us();
                let mut disp = self.inner.driver.dispatcher.lock();

                match disp.slots.get_mut(&self.inner.key) {
                    Some(slot) => {
                        if matches!(
                            slot.conn.phase(),
                            Phase::Closed | Phase::Reset | Phase::FinSent
                        ) {
                            return Err(io::ErrorKind::BrokenPipe.into());
                        }

                        slot.conn.write(bytes, now_us)
                    }

                    None => return Err(io::ErrorKind::BrokenPipe.into()),
                }
            };

            if wrote > 0 {
                bytes = &bytes[wrote..];
                self.inner.driver.wake_driver();
            } else if self.inner.write_rx.recv().await.is_err() {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
        }

        Ok(())
    }
}

pub(crate) struct Utp {
    v4: Option<Arc<UtpDriver>>,
    v6: Option<Arc<UtpDriver>>,
    accepted: Receiver<(UtpStream, SocketAddr)>,
}

impl Utp {
    pub(crate) fn start(crew: &Crew, ports: &Ports) -> Option<Arc<Self>> {
        let (accept_tx, accepted) = bounded(ACCEPT_QUEUE);
        let [v4, v6] = [&ports.v4, &ports.v6].map(|datagrams| {
            datagrams
                .clone()
                .map(|datagrams| UtpDriver::start(crew, datagrams, accept_tx.clone()))
        });

        if v4.is_none() && v6.is_none() {
            return None;
        }

        Some(Arc::new(Self { v4, v6, accepted }))
    }

    pub(crate) async fn connect(&self, addr: SocketAddr) -> io::Result<UtpStream> {
        let driver = match addr {
            SocketAddr::V4(_) => self.v4.as_ref(),
            SocketAddr::V6(_) => self.v6.as_ref(),
        };

        driver
            .ok_or_else(|| io::Error::from(io::ErrorKind::AddrNotAvailable))?
            .connect(addr)
            .await
    }

    #[cfg(test)]
    pub(crate) fn connection_count(&self) -> usize {
        [&self.v4, &self.v6]
            .into_iter()
            .flatten()
            .map(|driver| driver.dispatcher.lock().connection_count())
            .sum()
    }

    pub(crate) async fn accept(&self) -> Option<(UtpStream, SocketAddr)> {
        self.accepted.recv().await.ok()
    }
}

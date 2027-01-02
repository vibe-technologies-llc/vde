use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use serde_json::json;
use vde_core::Secret;

use super::{
    book::Notice,
    calls::{Answered, Calls},
    http::{self, CannotRead, Head, Wire},
    secret::{self, CannotKeep},
    websocket::{self, Broken, Gathering, Heard},
};
use crate::behind::Behind;

const PATH: &str = "/jsonrpc";
const MOST_CONNECTIONS: usize = 32;
const MOST_WAITING_GUESSES: usize = 8;
const MOST_UNSENT: usize = 256;
const WRITES_WITHIN: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug)]
pub struct Patience {
    pub idle: Duration,
    pub request: Duration,
    pub guess: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum CannotListen {
    #[error("port {0} is used by another program")]
    PortTaken(u16),
    #[error("nothing could listen")]
    Io(#[source] io::Error),
    #[error("there is no secret")]
    Secret(#[from] CannotKeep),
    #[error("no random bytes could be had for a session")]
    NoSession(getrandom::Error),
}

enum Out {
    Frame(u8, Vec<u8>),
    Last(u16),
}

struct Client {
    number: u64,
    says: SyncSender<Out>,
    stream: TcpStream,
}

struct Shared {
    calls: Calls,
    port: u16,
    patience: Patience,
    is_over: AtomicBool,
    open: AtomicUsize,
    guessing: AtomicUsize,
    numbers: AtomicU64,
    connections: Mutex<Vec<(u64, TcpStream)>>,
    clients: Arc<Mutex<Vec<Client>>>,
}

pub struct Server {
    shared: Arc<Shared>,
    addresses: Vec<SocketAddr>,
    accepting: Vec<JoinHandle<()>>,
    looks: Sender<()>,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(30),
            request: Duration::from_secs(10),
            guess: Duration::from_secs(1),
        }
    }
}

impl Server {
    pub fn begun(
        behind: Weak<Behind>,
        port: u16,
        secret: Secret,
        home: PathBuf,
        patience: Patience,
    ) -> Result<Self, CannotListen> {
        let listeners = listeners(port)?;
        let addresses = listeners
            .iter()
            .map(TcpListener::local_addr)
            .collect::<io::Result<Vec<_>>>()
            .map_err(CannotListen::Io)?;
        let port = addresses
            .first()
            .map(SocketAddr::port)
            .ok_or_else(|| CannotListen::Io(io::ErrorKind::AddrNotAvailable.into()))?;
        let session = secret::random_hex::<20>().map_err(CannotListen::NoSession)?;

        let clients = Arc::<Mutex<Vec<Client>>>::default();
        let told = Arc::clone(&clients);

        let shared = Arc::new(Shared {
            calls: Calls::new(behind, secret, home, session, move |notice, gid| {
                tells(&told, notice, &gid);
            }),
            port,
            patience,
            is_over: AtomicBool::new(false),
            open: AtomicUsize::new(0),
            guessing: AtomicUsize::new(0),
            numbers: AtomicU64::new(0),
            connections: Mutex::default(),
            clients,
        });
        let (looks, asked) = mpsc::channel();
        let watching = Arc::clone(&shared);

        shared.calls.looks();
        thread::spawn(move || watches(&watching, &asked));

        let accepting = listeners
            .into_iter()
            .map(|listener| {
                let shared = Arc::clone(&shared);

                thread::spawn(move || accepts(&shared, &listener))
            })
            .collect();

        Ok(Self {
            shared,
            addresses,
            accepting,
            looks,
        })
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }

    #[cfg(test)]
    pub fn addresses(&self) -> &[SocketAddr] {
        &self.addresses
    }

    pub fn changed(&self) {
        let _ = self.looks.send(());
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.is_over.store(true, Ordering::SeqCst);

        for address in &self.addresses {
            let _ = TcpStream::connect_timeout(address, Duration::from_secs(1));
        }

        for accepting in self.accepting.drain(..) {
            let _ = accepting.join();
        }

        for (_, stream) in self.shared.connections.lock().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }

        self.shared.clients.lock().clear();
    }
}

fn listeners(port: u16) -> Result<Vec<TcpListener>, CannotListen> {
    let refused = |error: io::Error, port| {
        if error.kind() == io::ErrorKind::AddrInUse {
            CannotListen::PortTaken(port)
        } else {
            CannotListen::Io(error)
        }
    };
    let four =
        TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|error| refused(error, port))?;
    let port = four.local_addr().map_err(CannotListen::Io)?.port();

    match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
        Ok(six) => Ok(vec![four, six]),

        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
            Err(CannotListen::PortTaken(port))
        }

        Err(_) => Ok(vec![four]),
    }
}

fn accepts(shared: &Arc<Shared>, listener: &TcpListener) {
    const AFTER_A_FAILURE: Duration = Duration::from_millis(100);

    for stream in listener.incoming() {
        if shared.is_over.load(Ordering::SeqCst) {
            return;
        }

        let Ok(stream) = stream else {
            thread::sleep(AFTER_A_FAILURE);
            continue;
        };

        if shared.open.fetch_add(1, Ordering::SeqCst) >= MOST_CONNECTIONS {
            shared.open.fetch_sub(1, Ordering::SeqCst);

            let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
            let _ = http::answers(&stream, 503, &[], &[], false);

            continue;
        }

        let number = shared.numbers.fetch_add(1, Ordering::Relaxed);

        if let Ok(kept) = stream.try_clone() {
            shared.connections.lock().push((number, kept));
        }

        let shared = Arc::clone(shared);

        thread::spawn(move || {
            if let Err(error) = serves(&shared, number, stream) {
                eprintln!("vde-fetch: a connection of another program broke off: {error}");
            }

            shared
                .connections
                .lock()
                .retain(|(known, _)| *known != number);
            shared
                .clients
                .lock()
                .retain(|client| client.number != number);
            shared.open.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

fn watches(shared: &Arc<Shared>, asked: &Receiver<()>) {
    while asked.recv().is_ok() {
        while asked.try_recv().is_ok() {}

        if shared.is_over.load(Ordering::SeqCst) {
            return;
        }

        shared.calls.looks();
    }
}

fn serves(shared: &Arc<Shared>, number: u64, stream: TcpStream) -> io::Result<()> {
    stream.set_write_timeout(Some(WRITES_WITHIN))?;

    let mut wire = Wire::new(stream);

    loop {
        if wire.waits_for_a_byte(Some(shared.patience.idle)).is_err() {
            return Ok(());
        }

        let until = Instant::now() + shared.patience.request;
        let head = match wire.head(until) {
            Ok(head) => head,
            Err(error) => return turns_away(&wire, &error),
        };

        let (origin, refused) = match trusted(shared, &head) {
            Ok(origin) => (origin, None),
            Err(status) => (None, Some(status)),
        };

        if let Some(status) = refused {
            return http::answers(wire.stream(), status, &[], &[], false);
        }

        if head.method == "GET" && head.path == PATH && head.lists("upgrade", "websocket") {
            return converses(shared, number, wire, &head);
        }

        let body = match wire.body(&head, until) {
            Ok(body) => body,
            Err(error) => return turns_away(&wire, &error),
        };
        let keeps_open = head.keeps_open();
        let mut fields = origin.map_or_else(Vec::new, |origin| {
            vec![
                ("Access-Control-Allow-Origin", origin),
                ("Vary", "Origin".to_owned()),
            ]
        });

        match (head.method.as_str(), head.path.as_str()) {
            ("OPTIONS", PATH) => {
                if !fields.is_empty() {
                    fields.extend([
                        ("Access-Control-Allow-Methods", "POST, OPTIONS".to_owned()),
                        (
                            "Access-Control-Allow-Headers",
                            "Content-Type, Accept".to_owned(),
                        ),
                        ("Access-Control-Max-Age", "600".to_owned()),
                    ]);

                    if head
                        .field("access-control-request-private-network")
                        .is_some()
                    {
                        fields.push(("Access-Control-Allow-Private-Network", "true".to_owned()));
                    }
                }

                http::answers(wire.stream(), 204, &fields, &[], keeps_open)?;
            }

            ("POST", PATH) => {
                let Answered {
                    status,
                    body,
                    was_guessed,
                } = shared.calls.answers(&body);

                if was_guessed && !waited_for_a_guess(shared) {
                    return http::answers(wire.stream(), 429, &[], &[], false);
                }

                fields.push(("Content-Type", "application/json-rpc".to_owned()));
                fields.push(("Cache-Control", "no-store".to_owned()));
                http::answers(wire.stream(), status, &fields, &body, keeps_open)?;
            }

            (_, PATH) => http::answers(wire.stream(), 405, &fields, &[], keeps_open)?,
            _ => http::answers(wire.stream(), 404, &fields, &[], keeps_open)?,
        }

        if !keeps_open {
            return Ok(());
        }
    }
}

fn turns_away(wire: &Wire, error: &CannotRead) -> io::Result<()> {
    error.status().map_or(Ok(()), |status| {
        http::answers(wire.stream(), status, &[], &[], false)
    })
}

fn trusted(shared: &Shared, head: &Head) -> Result<Option<String>, u16> {
    let host = head.only("host").map_err(|_| 400_u16)?.ok_or(400_u16)?;

    if !is_this_computer(host, shared.port) {
        return Err(403);
    }

    match head.only("origin").map_err(|_| 400_u16)? {
        None => Ok(None),
        Some(origin) if is_an_extension(origin) => Ok(Some(origin.to_owned())),
        Some(_) => Err(403),
    }
}

pub fn is_this_computer(host: &str, port: u16) -> bool {
    let (name, said) = match host.rfind(':') {
        Some(at) if !host[at..].contains(']') => (&host[..at], Some(&host[at + 1..])),
        _ => (host, None),
    };
    let is_our_port = said.map_or(port == 80, |said| said == port.to_string());

    is_our_port
        && (name.eq_ignore_ascii_case("localhost")
            || name == "[::1]"
            || name
                .parse::<Ipv4Addr>()
                .is_ok_and(|address| address.is_loopback()))
}

fn is_an_extension(origin: &str) -> bool {
    ["chrome-extension://", "moz-extension://"]
        .iter()
        .filter_map(|scheme| origin.strip_prefix(scheme))
        .any(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn waited_for_a_guess(shared: &Shared) -> bool {
    let may_wait = shared.guessing.fetch_add(1, Ordering::SeqCst) < MOST_WAITING_GUESSES;

    if may_wait {
        thread::sleep(shared.patience.guess);
    }

    shared.guessing.fetch_sub(1, Ordering::SeqCst);
    may_wait
}

fn converses(shared: &Arc<Shared>, number: u64, mut wire: Wire, head: &Head) -> io::Result<()> {
    let key = head
        .field("sec-websocket-key")
        .filter(|key| !key.is_empty() && head.field("sec-websocket-version") == Some("13"));

    let Some(key) = key else {
        let version = [("Sec-WebSocket-Version", "13".to_owned())];

        return http::answers(wire.stream(), 426, &version, &[], false);
    };

    http::answers(
        wire.stream(),
        101,
        &[
            ("Upgrade", "websocket".to_owned()),
            ("Connection", "Upgrade".to_owned()),
            ("Sec-WebSocket-Accept", websocket::accept_of(key)),
        ],
        &[],
        true,
    )?;

    let (says, said) = mpsc::sync_channel(MOST_UNSENT);
    let writes = wire.stream().try_clone()?;

    shared.clients.lock().push(Client {
        number,
        says: says.clone(),
        stream: wire.stream().try_clone()?,
    });

    let writer = thread::spawn(move || sends(&writes, &said));

    let mut gathering = Gathering::default();

    let last = loop {
        let heard = gathering.hears(&mut wire, shared.patience.request);
        let out = match heard {
            Ok(Heard::Message(text)) => {
                let answered = shared.calls.answers(text.as_bytes());

                if answered.was_guessed && !waited_for_a_guess(shared) {
                    break Some(websocket::PROTOCOL_ERROR);
                }

                Out::Frame(websocket::TEXT, answered.body)
            }

            Ok(Heard::Ping(payload)) => Out::Frame(websocket::PONG, payload),
            Ok(Heard::Closed) => break Some(websocket::GONE_NORMALLY),
            Err(Broken::Rules(code)) => break Some(code),
            Err(Broken::Read(_)) => break None,
        };

        if says.send(out).is_err() {
            break None;
        }
    };

    if let Some(code) = last {
        let _ = says.send(Out::Last(code));
    }

    shared
        .clients
        .lock()
        .retain(|client| client.number != number);
    drop(says);

    let _ = writer.join();

    Ok(())
}

fn sends(stream: &TcpStream, said: &Receiver<Out>) {
    for out in said {
        let sent = match out {
            Out::Frame(opcode, payload) => websocket::says(stream, opcode, &payload),

            Out::Last(code) => {
                let _ = websocket::says(stream, websocket::CLOSE, &code.to_be_bytes());

                break;
            }
        };

        if sent.is_err() {
            break;
        }
    }

    let _ = stream.shutdown(Shutdown::Both);
}

fn tells(clients: &Mutex<Vec<Client>>, notice: Notice, gid: &str) {
    let text = json!({
        "jsonrpc": "2.0",
        "method": notice.method(),
        "params": [{ "gid": gid }],
    })
    .to_string()
    .into_bytes();

    clients.lock().retain(|client| {
        let told = client
            .says
            .try_send(Out::Frame(websocket::TEXT, text.clone()))
            .is_ok();

        if !told {
            let _ = client.stream.shutdown(Shutdown::Both);
        }

        told
    });
}

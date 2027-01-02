use std::{
    borrow::Cow,
    collections::HashMap,
    future::poll_fn,
    net::SocketAddr,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use bytes::Bytes;
use h2::{RecvStream, SendStream, client::SendRequest};
use parking_lot::Mutex;
use smol::{Executor, Timer, future::FutureExt};

use super::{
    auth::{Challenge, basic},
    first::{FirstBody, exchange},
    head::Head,
    line::Line,
    manners::{Asked, Manners},
    proxy::{ProxyTable, Speaks},
    trust::Truster,
};
use crate::{Address, Garbled, Reason, SignIn, Trust, Via};

pub(crate) const AGENT: &str = concat!("vde-fetch/", env!("CARGO_PKG_VERSION"));
const MOST_REDIRECTS: u32 = 20;
const MOST_IDLE: usize = 16;
const KEPT_IDLE: Duration = Duration::from_secs(20);
const MOST_STREAMS: usize = 64;
const ANSWER_PATIENCE: Duration = Duration::from_secs(30);
const DRAINED: usize = 64 * 1024;

pub(crate) type Crew = Arc<Executor<'static>>;
pub(crate) type Field = (Cow<'static, str>, String);
type Names = HashMap<(String, u16), (Vec<SocketAddr>, Instant)>;

pub(crate) struct Client {
    pub(super) crew: Crew,
    pub(super) truster: Truster,
    pub(super) proxies: ProxyTable,
    pub(super) names: Mutex<Names>,
    idle: Mutex<HashMap<Server, Vec<(Line, Instant)>>>,
    second: Mutex<HashMap<Server, Vec<SecondLine>>>,
    places: Arc<Mutex<HashMap<String, u32>>>,
    myself: Weak<Self>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Server {
    secure: bool,
    host: String,
    port: u16,
}

pub(super) struct Home {
    client: Weak<Client>,
    server: Server,
}

#[derive(Clone)]
struct SecondLine {
    sender: SendRequest<Bytes>,
    streams: Arc<()>,
    peer: Option<SocketAddr>,
}

#[derive(Clone, Debug)]
pub(crate) struct Ask {
    pub(crate) address: Address,
    pub(crate) range: Option<(u64, Option<u64>)>,
    pub(crate) if_range: Option<String>,
    pub(crate) apart: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Load {
    pub(crate) method: &'static str,
    pub(crate) body: Option<Bytes>,
    pub(crate) sent: Arc<AtomicU64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Halt {
    Failed {
        reason: Box<Reason>,
        wait: Option<Duration>,
    },
    NeedsSignIn {
        server: Address,
        realm: String,
        refused: bool,
    },
}

pub(crate) struct Arrived {
    pub(crate) head: Head,
    pub(crate) body: Body,
    pub(crate) address: Address,
    pub(crate) peer: Option<SocketAddr>,
    pub(crate) via: Via,
}

pub(crate) enum Body {
    First(FirstBodyOf),
    Second(SecondBody),
}

pub(crate) struct FirstBodyOf(FirstBody);

pub(crate) struct SecondBody {
    stream: RecvStream,
    host: String,
    _counted: Arc<()>,
}

pub(crate) struct Place {
    host: String,
    all: Arc<Mutex<HashMap<String, u32>>>,
}

pub(crate) enum Bit {
    Filled(usize),
    Given(Bytes),
    End,
}

impl Default for Load {
    fn default() -> Self {
        Self {
            method: "GET",
            body: None,
            sent: Arc::default(),
        }
    }
}

impl From<Reason> for Halt {
    fn from(reason: Reason) -> Self {
        Self::Failed {
            reason: Box::new(reason),
            wait: None,
        }
    }
}

impl Server {
    fn of(address: &Address) -> Self {
        Self {
            secure: address.is_secure(),
            host: address.host().to_owned(),
            port: address.port(),
        }
    }
}

impl Home {
    pub(super) fn take_back(self, line: Line) {
        if let Some(client) = self.client.upgrade() {
            let mut idle = client.idle.lock();

            let lines = idle.entry(self.server).or_default();

            lines.retain(|(_, since)| since.elapsed() < KEPT_IDLE);

            if lines.len() < MOST_IDLE {
                lines.push((line, Instant::now()));
            }
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut all = self.all.lock();

        if let Some(count) = all.get_mut(&self.host) {
            *count -= 1;

            if *count == 0 {
                all.remove(&self.host);
            }
        }
    }
}

impl Body {
    pub(crate) async fn next(&mut self, room: &mut [u8]) -> Result<Bit, Reason> {
        match self {
            Self::First(body) => body.0.next(room).await.map(|read| {
                if read == 0 {
                    Bit::End
                } else {
                    Bit::Filled(read)
                }
            }),
            Self::Second(body) => match body.stream.data().await {
                None => Ok(Bit::End),

                Some(Ok(bytes)) => {
                    let _ = body.stream.flow_control().release_capacity(bytes.len());

                    Ok(Bit::Given(bytes))
                }

                Some(Err(trouble)) => Err(second_trouble(&body.host, &trouble)),
            },
        }
    }

    pub(crate) async fn collect(mut self, most: usize) -> Result<Option<Vec<u8>>, Reason> {
        let mut all = Vec::new();
        let mut room = vec![0; 16 * 1024];

        loop {
            match self.next(&mut room).await? {
                Bit::End => return Ok(Some(all)),
                Bit::Filled(length) => all.extend_from_slice(&room[..length]),
                Bit::Given(bytes) => all.extend_from_slice(&bytes),
            }

            if all.len() > most {
                return Ok(None);
            }
        }
    }
}

impl Arrived {
    async fn put_away(self) {
        let is_short = self
            .head
            .length()
            .ok()
            .flatten()
            .is_some_and(|length| length <= DRAINED as u64);

        if is_short {
            let _ = self.body.collect(DRAINED).await;
        }
    }
}

impl Client {
    pub(crate) fn new(crew: Crew, trust: Trust, proxies: ProxyTable) -> Arc<Self> {
        Arc::new_cyclic(|myself| Self {
            crew,
            truster: Truster::new(trust),
            proxies,
            names: Mutex::default(),
            idle: Mutex::default(),
            second: Mutex::default(),
            places: Arc::default(),
            myself: myself.clone(),
        })
    }

    pub(crate) fn has_proxy(&self) -> bool {
        self.proxies.has_proxy()
    }

    pub(crate) fn check_non_http_proxy(&self, address: &Address) -> Result<(), Reason> {
        self.proxies.check_non_http(address)
    }

    pub(crate) fn tls_config_without_alpn(
        &self,
        host: &str,
    ) -> Result<Arc<rustls::ClientConfig>, Reason> {
        self.truster.config_without_alpn(host)
    }

    pub(crate) async fn dial_tcp(
        &self,
        host: &str,
        port: u16,
    ) -> Result<smol::Async<std::net::TcpStream>, Reason> {
        self.dial(host, port).await
    }

    pub(crate) fn place(&self, host: &str, most: Option<u32>) -> Option<Place> {
        let mut all = self.places.lock();

        let count = all.entry(host.to_owned()).or_insert(0);

        if most.is_some_and(|most| *count >= most) {
            return None;
        }

        *count += 1;

        Some(Place {
            host: host.to_owned(),
            all: self.places.clone(),
        })
    }

    pub(crate) fn drop_idle(&self) {
        self.idle.lock().retain(|_, lines| {
            lines.retain(|(_, since)| since.elapsed() < KEPT_IDLE);

            !lines.is_empty()
        });
        self.second.lock().retain(|_, lines| {
            lines.retain(|line| Arc::strong_count(&line.streams) > 1);

            !lines.is_empty()
        });
    }

    pub(crate) async fn travel(&self, mut ask: Ask, manners: &Manners) -> Result<Arrived, Halt> {
        let mut redirects = 0;
        let mut answered = false;

        loop {
            let arrived = within(
                ANSWER_PATIENCE,
                ask.address.bare_host(),
                self.exchange(&ask, manners),
            )
            .await?;

            manners.keep_cookies(&ask.address, arrived.head.all("set-cookie"));

            match arrived.head.status {
                301 | 302 | 303 | 307 | 308 if arrived.head.get("location").is_some() => {
                    let next = arrived
                        .head
                        .get("location")
                        .and_then(|location| ask.address.led_to(location).ok())
                        .ok_or(Reason::RedirectUnreadable)?;

                    if !manners.may_go(&ask.address, &next) {
                        return Err(Reason::LeavesSecureConnection {
                            from: ask.address,
                            to: next,
                        }
                        .into());
                    }

                    redirects += 1;

                    if redirects > MOST_REDIRECTS {
                        return Err(Reason::TooManyRedirects {
                            limit: MOST_REDIRECTS,
                        }
                        .into());
                    }

                    arrived.put_away().await;
                    answered = false;
                    ask.address = next;
                }

                401 => {
                    let challenge = Challenge::best(arrived.head.all("www-authenticate"));

                    match manners.asked(&ask.address, challenge, answered) {
                        Asked::Answered => {
                            answered = true;
                            arrived.put_away().await;
                        }

                        Asked::Refused { realm } => {
                            return Err(Halt::NeedsSignIn {
                                server: ask.address,
                                realm,
                                refused: true,
                            });
                        }

                        Asked::Unknown { realm } => {
                            return Err(Halt::NeedsSignIn {
                                server: ask.address,
                                realm,
                                refused: false,
                            });
                        }
                    }
                }

                407 => {
                    return Err(Reason::ProxyRefused {
                        proxy: self
                            .proxies
                            .for_address(&ask.address)?
                            .map(|proxy| proxy.name())
                            .unwrap_or_default(),
                        status: 407,
                    }
                    .into());
                }

                _ => return Ok(arrived),
            }
        }
    }

    async fn exchange(&self, ask: &Ask, manners: &Manners) -> Result<Arrived, Reason> {
        let server = Server::of(&ask.address);
        let fields = fields(ask, manners);
        let load = Load::default();

        if let Some(line) = self.second_line(&server, ask.apart)
            && let Ok(arrived) = self.by_second(line, &ask.address, &fields, &load).await
        {
            return Ok(arrived);
        }

        let request = self.request(&ask.address, &fields, &load)?;

        while let Some(line) = self.idle_line(&server) {
            match self
                .by_first(line, &ask.address, (&request, &load), &server)
                .await
            {
                Err(lost) if lost.before_any_answer => {}
                other => return other.map_err(|lost| lost.reason),
            }
        }

        self.on_a_new_line(&ask.address, &fields, &load).await
    }

    pub(crate) async fn on_a_new_line(
        &self,
        address: &Address,
        fields: &[Field],
        load: &Load,
    ) -> Result<Arrived, Reason> {
        let server = Server::of(address);
        let line = self.open(address).await?;

        if line.speaks_second_version() {
            let line = self.greet_second(line, address, server).await?;

            self.by_second(line, address, fields, load).await
        } else {
            let request = self.request(address, fields, load)?;

            self.by_first(line, address, (&request, load), &server)
                .await
                .map_err(|lost| lost.reason)
        }
    }

    fn idle_line(&self, server: &Server) -> Option<Line> {
        let mut idle = self.idle.lock();

        let lines = idle.get_mut(server)?;

        while let Some((line, since)) = lines.pop() {
            if since.elapsed() < KEPT_IDLE && line.is_still_good() {
                return Some(line);
            }
        }

        None
    }

    fn second_line(&self, server: &Server, apart: bool) -> Option<SecondLine> {
        let most = if apart { 0 } else { MOST_STREAMS };

        self.second
            .lock()
            .get(server)?
            .iter()
            .filter(|line| Arc::strong_count(&line.streams) - 1 <= most)
            .min_by_key(|line| Arc::strong_count(&line.streams))
            .cloned()
    }

    async fn greet_second(
        &self,
        line: Line,
        address: &Address,
        server: Server,
    ) -> Result<SecondLine, Reason> {
        let peer = line.peer();
        let (sender, connection) = h2::client::Builder::new()
            .enable_push(false)
            .initial_window_size(8 * 1024 * 1024)
            .initial_connection_window_size(16 * 1024 * 1024)
            .max_frame_size(256 * 1024)
            .max_header_list_size(super::head::LONGEST as u32)
            .handshake(line)
            .await
            .map_err(|trouble| second_trouble(address.bare_host(), &trouble))?;
        let client = self.myself.clone();
        let streams = Arc::new(());
        let kept = Arc::downgrade(&streams);
        let forgotten = server.clone();

        self.crew
            .spawn(async move {
                let _ = connection.await;

                if let Some(client) = client.upgrade()
                    && let Some(lines) = client.second.lock().get_mut(&forgotten)
                {
                    lines.retain(|line| !std::ptr::eq(Arc::as_ptr(&line.streams), kept.as_ptr()));
                }
            })
            .detach();

        let line = SecondLine {
            sender,
            streams,
            peer,
        };

        self.second
            .lock()
            .entry(server)
            .or_default()
            .push(line.clone());

        Ok(line)
    }

    async fn by_second(
        &self,
        line: SecondLine,
        address: &Address,
        fields: &[Field],
        load: &Load,
    ) -> Result<Arrived, Reason> {
        let host = address.bare_host();
        let mut request = http::Request::builder()
            .method(load.method)
            .uri(address.to_string());

        for (name, value) in fields {
            request = request.header(&**name, value);
        }

        let request = request.body(()).map_err(|_| Reason::Garbled {
            host: host.to_owned(),
            what: Garbled::SecondVersion,
        })?;
        let trouble = |trouble: h2::Error| second_trouble(host, &trouble);
        let mut sender = line.sender.ready().await.map_err(trouble)?;

        let (answer, body) = sender
            .send_request(request, load.body.is_none())
            .map_err(trouble)?;

        let answer = match &load.body {
            None => answer.await,

            Some(bytes) => {
                let sends = async {
                    match pours(body, bytes.clone(), &load.sent).await {
                        Ok(()) => std::future::pending().await,
                        Err(trouble) => Err(trouble),
                    }
                };

                answer.or(sends).await
            }
        };
        let (parts, stream) = answer.map_err(trouble)?.into_parts();
        let mut head = Head::new(parts.status.as_u16());

        for (name, value) in &parts.headers {
            head.push(name.as_str(), value.as_bytes());
        }

        Ok(Arrived {
            head,
            body: Body::Second(SecondBody {
                stream,
                host: host.to_owned(),
                _counted: line.streams,
            }),
            address: address.clone(),
            peer: line.peer,
            via: Via::Http2,
        })
    }

    async fn by_first(
        &self,
        line: Line,
        address: &Address,
        (request, load): (&[u8], &Load),
        server: &Server,
    ) -> Result<Arrived, super::first::Lost> {
        let peer = line.peer();
        let home = Home {
            client: self.myself.clone(),
            server: server.clone(),
        };
        let (head, body) = exchange(line, (request, load), address.bare_host(), home).await?;

        Ok(Arrived {
            head,
            body: Body::First(FirstBodyOf(body)),
            address: address.clone(),
            peer,
            via: Via::Http1,
        })
    }

    fn request(&self, address: &Address, fields: &[Field], load: &Load) -> Result<Vec<u8>, Reason> {
        let proxy = self
            .proxies
            .for_address(address)?
            .filter(|proxy| proxy.speaks == Speaks::Http && !address.is_secure());
        let method = load.method;
        let mut request = match &proxy {
            Some(_) => format!("{method} {address} HTTP/1.1\r\n"),
            None => format!("{method} {} HTTP/1.1\r\n", address.path_and_query()),
        };

        request.push_str(&format!("host: {}\r\n", address.authority()));

        for (name, value) in fields {
            request.push_str(&format!("{name}: {value}\r\n"));
        }

        if let Some(body) = &load.body {
            request.push_str(&format!("content-length: {}\r\n", body.len()));
        }

        if let Some(SignIn::Password { user, password }) =
            proxy.as_ref().and_then(|proxy| proxy.sign_in.as_ref())
        {
            request.push_str(&format!(
                "proxy-authorization: {}\r\n",
                basic(user, password.reveal())
            ));
        }

        request.push_str("\r\n");

        Ok(request.into_bytes())
    }
}

async fn pours(
    mut stream: SendStream<Bytes>,
    mut left: Bytes,
    sent: &AtomicU64,
) -> Result<(), h2::Error> {
    const AT_ONCE: usize = 64 * 1024;

    while !left.is_empty() {
        stream.reserve_capacity(left.len().min(AT_ONCE));

        let Some(room) = poll_fn(|context| stream.poll_capacity(context)).await else {
            return Ok(());
        };

        let piece = left.split_to(room?.min(left.len()));
        let count = piece.len() as u64;

        stream.send_data(piece, false)?;
        sent.fetch_add(count, Ordering::Relaxed);
    }

    stream.send_data(Bytes::new(), true)
}

fn fields(ask: &Ask, manners: &Manners) -> Vec<Field> {
    let mut fields = vec![
        (
            "user-agent".into(),
            manners.agent().unwrap_or(AGENT).to_owned(),
        ),
        ("accept".into(), "*/*".to_owned()),
        ("accept-encoding".into(), "identity".to_owned()),
    ];

    if let Some((start, end)) = ask.range {
        let last = end
            .map(|end| end.saturating_sub(1).to_string())
            .unwrap_or_default();

        fields.push(("range".into(), format!("bytes={start}-{last}")));

        if let Some(tag) = &ask.if_range {
            fields.push(("if-range".into(), tag.clone()));
        }
    }

    if let Some(referrer) = manners.referrer(&ask.address) {
        fields.push(("referer".into(), referrer.to_owned()));
    }

    if let Some(authorization) = manners.authorization(&ask.address) {
        fields.push(("authorization".into(), authorization));
    }

    if let Some(cookies) = manners.cookies(&ask.address) {
        fields.push(("cookie".into(), cookies));
    }

    fields
}

fn second_trouble(host: &str, trouble: &h2::Error) -> Reason {
    let host = host.to_owned();

    if trouble.is_io() || trouble.is_go_away() || trouble.is_reset() {
        Reason::ConnectionLost { host }
    } else {
        Reason::Garbled {
            host,
            what: Garbled::SecondVersion,
        }
    }
}

pub(crate) async fn within<T>(
    patience: Duration,
    host: &str,
    work: impl Future<Output = Result<T, Reason>>,
) -> Result<T, Reason> {
    work.or(async {
        Timer::after(patience).await;

        Err(Reason::Silent {
            host: host.to_owned(),
            seconds: patience.as_secs(),
        })
    })
    .await
}

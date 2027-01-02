use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_fetching::{
    Download, Event, Fetcher, Id, Limits, Order, Proxies, Setup, Source, State, Trust,
};

pub const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Clone, Debug)]
pub struct Request {
    pub path: String,
    pub fields: HashMap<String, String>,
    pub on_connection: u32,
    pub number: u32,
    pub open_connections: u32,
}

#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub fields: Vec<(String, String)>,
    pub body: Arc<Vec<u8>>,
    pub part: Range<usize>,
    pub announces_length: bool,
    pub in_chunks: bool,
    pub cut_after: Option<usize>,
    pub by_second: Option<u64>,
    pub waits: Duration,
    pub closes: bool,
}

pub struct Site {
    pub address: SocketAddr,
    pub asked: Arc<Mutex<Vec<Request>>>,
    pub sent: Arc<AtomicU64>,
    pub most_open: Arc<AtomicU32>,
    stops: Arc<AtomicBool>,
}

pub struct World {
    pub folder: PathBuf,
    pub fetcher: Option<Fetcher>,
    pub events: Receiver<Event>,
    pub seen: Vec<Event>,
    setup: Setup,
}

impl Request {
    pub fn range(&self) -> Option<(usize, Option<usize>)> {
        let (start, last) = self
            .fields
            .get("range")?
            .strip_prefix("bytes=")?
            .split_once('-')?;

        Some((
            start.parse().ok()?,
            last.parse::<usize>().ok().map(|last| last + 1),
        ))
    }
}

impl Reply {
    pub fn status(status: u16) -> Self {
        Self::whole(Arc::new(Vec::new())).with_status(status)
    }

    pub fn whole(body: Arc<Vec<u8>>) -> Self {
        Self {
            status: 200,
            fields: Vec::new(),
            part: 0..body.len(),
            body,
            announces_length: true,
            in_chunks: false,
            cut_after: None,
            by_second: None,
            waits: Duration::ZERO,
            closes: false,
        }
    }

    pub fn of(request: &Request, body: &Arc<Vec<u8>>, tag: &str) -> Self {
        let whole = Self::whole(body.clone()).with("etag", tag);
        let is_other = request
            .fields
            .get("if-range")
            .is_some_and(|wanted| wanted != tag);
        let Some((start, end)) = request.range().filter(|_| !is_other) else {
            return whole;
        };

        if start >= body.len() {
            return Self::status(416).with("content-range", &format!("bytes */{}", body.len()));
        }

        let end = end.unwrap_or(body.len()).min(body.len());

        Self {
            status: 206,
            part: start..end,
            ..whole
        }
        .with(
            "content-range",
            &format!("bytes {start}-{}/{}", end - 1, body.len()),
        )
    }

    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.fields.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn with_status(self, status: u16) -> Self {
        Self { status, ..self }
    }
}

impl Site {
    pub fn start(answer: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let site = Self {
            address: listener.local_addr().expect("an address"),
            asked: Arc::default(),
            sent: Arc::default(),
            most_open: Arc::default(),
            stops: Arc::default(),
        };
        let answer = Arc::new(answer);
        let open = Arc::new(AtomicU32::new(0));
        let (asked, sent, most_open, stops) = (
            site.asked.clone(),
            site.sent.clone(),
            site.most_open.clone(),
            site.stops.clone(),
        );

        std::thread::spawn(move || {
            for (number, stream) in listener.incoming().enumerate() {
                if stops.load(Ordering::Relaxed) {
                    return;
                }

                let Ok(stream) = stream else { continue };
                let (answer, asked, sent, open) =
                    (answer.clone(), asked.clone(), sent.clone(), open.clone());

                most_open.fetch_max(open.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
                std::thread::spawn(move || {
                    let _ = converse(stream, number as u32, &*answer, &asked, &sent, &open);

                    open.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });

        site
    }

    pub fn link(&self, path: &str) -> Source {
        Source::read(&format!("http://{}{path}", self.address)).expect("a link")
    }

    pub fn requests(&self) -> Vec<Request> {
        self.asked.lock().clone()
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.stops.store(true, Ordering::Relaxed);

        let _ = TcpStream::connect(self.address);
    }
}

impl World {
    pub fn new() -> Self {
        Self::with(Limits::default(), |_| {})
    }

    pub fn with(limits: Limits, change: impl FnOnce(&mut Setup)) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);

        let folder = std::env::temp_dir().join(format!(
            "vde-fetching-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&folder);

        std::fs::create_dir_all(folder.join("got")).expect("a folder");

        let (told, events) = channel();
        let told = Mutex::new(told);
        let mut setup = Setup::new(folder.join("state"), move |event| {
            let _ = told.lock().send(event);
        });

        setup.limits = limits;
        setup.proxies = Proxies::None;
        setup.trust = Trust::These(vec![certificate(include_str!("trust/ca.pem"))]);
        setup.attempts = 3;
        setup.share_with_strangers = false;
        setup.find_local_peers = false;
        change(&mut setup);

        Self {
            fetcher: Some(Fetcher::start(setup.clone()).expect("a fetcher")),
            folder,
            events,
            seen: Vec::new(),
            setup,
        }
    }

    pub fn fetcher(&self) -> &Fetcher {
        self.fetcher.as_ref().expect("a fetcher that runs")
    }

    pub fn got(&self) -> PathBuf {
        self.folder.join("got")
    }

    pub fn order(&self, source: Source) -> Order {
        Order::new(source, self.got())
    }

    pub fn add(&self, source: Source) -> Id {
        self.fetcher().add(self.order(source)).expect("an order")
    }

    pub fn stop(&mut self) {
        if let Some(fetcher) = self.fetcher.take() {
            fetcher.stop();
        }
    }

    pub fn start_again(&mut self) {
        self.stop();
        self.fetcher = Some(Fetcher::start(self.setup.clone()).expect("a fetcher"));
    }

    pub fn event<T>(&mut self, wanted: impl Fn(&Event) -> Option<T>) -> T {
        let until = Instant::now() + PATIENCE;

        loop {
            if let Some(place) = self.seen.iter().position(|event| wanted(event).is_some()) {
                let event = self.seen.remove(place);

                return wanted(&event).expect("the event");
            }

            let event = self
                .events
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|_| {
                    panic!(
                        "nothing came; there are {:?} and {:?}",
                        self.seen,
                        self.fetcher.as_ref().map(Fetcher::snapshot)
                    )
                });

            if event != Event::Changed {
                self.seen.push(event);
            }
        }
    }

    pub fn finished(&mut self, id: Id) -> PathBuf {
        self.event(|event| match event {
            Event::Finished { id: found, path } if *found == id => Some(Ok(path.clone())),
            Event::Failed { id: found, reason } if *found == id => Some(Err(reason.clone())),

            Event::NeedsSignIn { id: found, .. } | Event::NameTaken { id: found, .. }
                if *found == id =>
            {
                panic!("{event:?}")
            }

            _ => None,
        })
        .unwrap_or_else(|reason| panic!("it failed: {reason}"))
    }

    pub fn failed(&mut self, id: Id) -> vde_fetching::Reason {
        self.event(|event| match event {
            Event::Failed { id: found, reason } if *found == id => Some(reason.clone()),
            Event::Finished { id: found, .. } if *found == id => panic!("it finished"),
            _ => None,
        })
    }

    pub fn until(&self, id: Id, holds: impl Fn(&Download) -> bool) -> Arc<Download> {
        let until = Instant::now() + PATIENCE;

        loop {
            if let Some(download) = self
                .fetcher()
                .snapshot()
                .get(id)
                .filter(|download| holds(download))
            {
                return download.clone();
            }

            assert!(
                Instant::now() < until,
                "it never came to that: {:?}",
                self.fetcher().snapshot()
            );

            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn state(&self, id: Id) -> Option<State> {
        self.fetcher()
            .snapshot()
            .get(id)
            .map(|download| download.state.clone())
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.got())
            .expect("the folder")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();

        names.sort();
        names
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.stop();

        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

pub fn noise(length: usize, seed: u64) -> Arc<Vec<u8>> {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut bytes = Vec::with_capacity(length + 8);

    while bytes.len() < length {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        bytes.extend_from_slice(&state.to_le_bytes());
    }

    bytes.truncate(length);
    Arc::new(bytes)
}

pub fn assert_same(path: &Path, expected: &[u8]) {
    let found = std::fs::read(path).expect("the file");

    assert_eq!(found.len(), expected.len());

    if let Some(place) = found
        .iter()
        .zip(expected)
        .position(|(one, other)| one != other)
    {
        panic!("the files differ from byte {place} on");
    }
}

pub fn certificate(pem: &str) -> Vec<u8> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};

    CertificateDer::from_pem_slice(pem.as_bytes())
        .expect("a certificate")
        .to_vec()
}

pub fn read_request(stream: &mut TcpStream) -> Option<(String, String, HashMap<String, String>)> {
    let mut head = Vec::new();
    let mut byte = [0; 1024];

    while !head.ends_with(b"\r\n\r\n") {
        let read = stream.read(&mut byte).ok().filter(|read| *read > 0)?;

        head.extend_from_slice(&byte[..read]);
    }

    let text = String::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");

    let mut first = lines.next()?.split(' ');

    let method = first.next()?.to_owned();
    let path = first.next()?.to_owned();
    let fields = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
        .collect();

    Some((method, path, fields))
}

fn converse(
    mut stream: TcpStream,
    on_connection: u32,
    answer: &(impl Fn(&Request) -> Reply + ?Sized),
    asked: &Mutex<Vec<Request>>,
    sent: &AtomicU64,
    open: &AtomicU32,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;

    while let Some((_, path, fields)) = read_request(&mut stream) {
        let request = {
            let mut asked = asked.lock();

            let request = Request {
                path,
                fields,
                on_connection,
                number: asked.len() as u32,
                open_connections: open.load(Ordering::Relaxed),
            };

            asked.push(request.clone());
            request
        };
        let reply = answer(&request);

        std::thread::sleep(reply.waits);

        let closes = reply.closes
            || reply.cut_after.is_some()
            || !(reply.announces_length || reply.in_chunks);

        send(&mut stream, &reply, sent)?;

        if closes {
            break;
        }
    }

    Ok(())
}

fn send(stream: &mut TcpStream, reply: &Reply, sent: &AtomicU64) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {} Answer\r\n", reply.status);

    for (name, value) in &reply.fields {
        head.push_str(&format!("{name}: {value}\r\n"));
    }

    if reply.in_chunks {
        head.push_str("transfer-encoding: chunked\r\n");
    } else if reply.announces_length {
        head.push_str(&format!("content-length: {}\r\n", reply.part.len()));
    }

    head.push_str("\r\n");

    let body = &reply.body[reply.part.clone()];
    let body = &body[..reply.cut_after.unwrap_or(body.len()).min(body.len())];

    if body.len() <= 16 * 1024 && !reply.in_chunks && reply.by_second.is_none() {
        let mut all = head.into_bytes();

        all.extend_from_slice(body);
        stream.write_all(&all)?;
        sent.fetch_add(body.len() as u64, Ordering::Relaxed);

        return Ok(());
    }

    stream.write_all(head.as_bytes())?;

    let bite = reply.by_second.map_or(256 * 1024, |rate| {
        (rate / 50).clamp(256, 256 * 1024) as usize
    });
    let began = Instant::now();
    let mut gone = 0;

    for piece in body.chunks(bite) {
        if reply.in_chunks {
            write!(stream, "{:x};x=y\r\n", piece.len())?;
        }

        stream.write_all(piece)?;

        if reply.in_chunks {
            stream.write_all(b"\r\n")?;
        }

        gone += piece.len();
        sent.fetch_add(piece.len() as u64, Ordering::Relaxed);

        if let Some(rate) = reply.by_second {
            let due = Duration::from_secs_f64(gone as f64 / rate as f64);

            std::thread::sleep(due.saturating_sub(began.elapsed()));
        }
    }

    if reply.in_chunks && reply.cut_after.is_none() {
        stream.write_all(b"0\r\ntrailer: x\r\n\r\n")?;
    }

    Ok(())
}

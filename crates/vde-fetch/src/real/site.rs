use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub type Bytes = Arc<Vec<u8>>;

pub struct Request {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
    fields: HashMap<String, String>,
}

pub enum Answer {
    Status(u16),
    MovedTo(String),
    AsksForASignIn,
    Announces(u64),
    Whole(Vec<u8>),
    Says(u16, String),
    File {
        bytes: Bytes,
        by_second: Option<u64>,
        cut_after: Option<usize>,
    },
}

#[derive(Default)]
struct Counted {
    sent: AtomicU64,
    open: AtomicU32,
    most_open: AtomicU32,
    is_over: AtomicBool,
}

pub struct Site {
    address: SocketAddr,
    counted: Arc<Counted>,
}

impl Request {
    fn read(stream: &mut TcpStream) -> Option<Self> {
        let mut head = Vec::new();
        let mut byte = [0; 1];

        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).ok()?;
            head.push(byte[0]);
        }

        let text = String::from_utf8(head).ok()?;
        let mut lines = text.lines();

        let mut first = lines.next()?.split(' ');

        let (method, path) = (first.next()?.to_owned(), first.next()?.to_owned());

        let fields: HashMap<String, String> = lines
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
            .collect();
        let length = fields
            .get("content-length")
            .and_then(|length| length.parse().ok())
            .unwrap_or(0);
        let mut body = vec![0; length];

        stream.read_exact(&mut body).ok()?;

        Some(Self {
            method,
            path,
            body,
            fields,
        })
    }

    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    pub fn is_signed_in(&self) -> bool {
        self.fields
            .get("authorization")
            .is_some_and(|said| said == "Basic aW5lczpib2F0")
    }

    fn part_of(&self, length: usize) -> Option<Range<usize>> {
        let (from, until) = self
            .fields
            .get("range")?
            .strip_prefix("bytes=")?
            .split_once('-')?;
        let until = until.parse::<usize>().map_or(length, |last| last + 1);

        Some(from.parse().ok()?..until.min(length))
    }
}

impl Answer {
    pub fn file(bytes: &Bytes) -> Self {
        Self::File {
            bytes: Arc::clone(bytes),
            by_second: None,
            cut_after: None,
        }
    }
}

impl Site {
    pub fn answering(answers: impl Fn(&Request) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let counted = Arc::<Counted>::default();

        let (answers, counts) = (Arc::new(answers), Arc::clone(&counted));

        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if counts.is_over.load(Ordering::Relaxed) {
                    return;
                }

                let (answers, counts) = (Arc::clone(&answers), Arc::clone(&counts));

                thread::spawn(move || {
                    let open = counts.open.fetch_add(1, Ordering::Relaxed) + 1;

                    counts.most_open.fetch_max(open, Ordering::Relaxed);
                    converses(stream, &*answers, &counts);
                    counts.open.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });

        Self { address, counted }
    }

    pub fn link(&self, path: &str) -> String {
        format!("http://{}/{path}", self.address)
    }

    pub fn sent(&self) -> u64 {
        self.counted.sent.load(Ordering::Relaxed)
    }

    pub fn most_open(&self) -> u32 {
        self.counted.most_open.load(Ordering::Relaxed)
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.counted.is_over.store(true, Ordering::Relaxed);

        let _ = TcpStream::connect(self.address);
    }
}

fn converses(mut stream: TcpStream, answers: &dyn Fn(&Request) -> Answer, counted: &Counted) {
    while let Some(request) = Request::read(&mut stream) {
        if !says(&mut stream, &request, answers(&request), counted) {
            return;
        }
    }
}

fn says(stream: &mut TcpStream, request: &Request, answer: Answer, counted: &Counted) -> bool {
    let (bytes, by_second, cut_after) = match answer {
        Answer::Status(status) => {
            let head = format!("HTTP/1.1 {status} Answer\r\ncontent-length: 0\r\n\r\n");

            return stream.write_all(head.as_bytes()).is_ok();
        }

        Answer::Says(status, said) => {
            let head = format!(
                "HTTP/1.1 {status} Answer\r\ncontent-length: {}\r\n\r\n{said}",
                said.len()
            );

            return stream.write_all(head.as_bytes()).is_ok();
        }

        Answer::MovedTo(place) => {
            let head =
                format!("HTTP/1.1 302 Answer\r\nlocation: {place}\r\ncontent-length: 0\r\n\r\n");

            return stream.write_all(head.as_bytes()).is_ok();
        }

        Answer::AsksForASignIn => {
            let head = "HTTP/1.1 401 Answer\r\nwww-authenticate: Basic realm=\"Members\"\r\ncontent-length: 0\r\n\r\n";

            return stream.write_all(head.as_bytes()).is_ok();
        }

        Answer::Announces(length) => {
            let head = format!("HTTP/1.1 200 Answer\r\ncontent-length: {length}\r\n\r\n");
            let _ = stream.write_all(head.as_bytes());

            return false;
        }

        Answer::Whole(bytes) => (Arc::new(bytes), None, None),

        Answer::File {
            bytes,
            by_second,
            cut_after,
        } => (bytes, by_second, cut_after),
    };

    let part = request.part_of(bytes.len());
    let (status, place) = part.as_ref().map_or((200, String::new()), |part| {
        let place = format!(
            "content-range: bytes {}-{}/{}\r\n",
            part.start,
            part.end.saturating_sub(1),
            bytes.len()
        );

        (206, place)
    });
    let part = part.unwrap_or(0..bytes.len());
    let head = format!(
        "HTTP/1.1 {status} Answer\r\netag: \"one\"\r\naccept-ranges: bytes\r\n{place}content-length: {}\r\n\r\n",
        part.len()
    );

    let body = &bytes[part];
    let body = &body[..cut_after.unwrap_or(body.len()).min(body.len())];

    stream.write_all(head.as_bytes()).is_ok()
        && sends(stream, body, by_second, counted)
        && cut_after.is_none()
}

fn sends(stream: &mut TcpStream, body: &[u8], by_second: Option<u64>, counted: &Counted) -> bool {
    const BITE: usize = 16 * 1024;

    let begun = Instant::now();
    let mut gone = 0;

    for bite in body.chunks(BITE) {
        if stream.write_all(bite).is_err() {
            return false;
        }

        gone += bite.len();
        counted.sent.fetch_add(bite.len() as u64, Ordering::Relaxed);

        if let Some(by_second) = by_second {
            let due = Duration::from_secs_f64(gone as f64 / by_second as f64);

            thread::sleep(due.saturating_sub(begun.elapsed()));
        }
    }

    true
}

pub fn noise(length: usize, seed: u64) -> Bytes {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;

    let bytes = std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    })
    .flatten()
    .take(length)
    .collect();

    Arc::new(bytes)
}

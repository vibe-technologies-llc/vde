mod network;

use std::{
    fs,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Receiver, channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use parking_lot::Mutex;

pub use self::network::{CABLE, Network, WIRE};
use crate::{Listening, Place, Printing, Told};

pub const PERSON: &str = "person";
pub const FINE: u16 = 0x0000;

type Handler = Arc<dyn Fn(&Asked) -> Vec<Step> + Send + Sync>;

#[derive(Clone, Debug)]
pub struct Asked {
    pub head: String,
    pub operation: u16,
    pub number: [u8; 4],
    pub said: Vec<(u8, String, Vec<String>)>,
    pub document: Vec<u8>,
}

#[derive(Clone)]
pub enum Step {
    Send(Vec<u8>),
    SendForEver(Vec<u8>),
    Wait(Duration),
    Hang,
}

pub struct Folder(PathBuf);

pub struct Cups {
    pub asked: Arc<Mutex<Vec<Asked>>>,
    handler: Handler,
    open: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
    pub folder: Folder,
}

impl Default for Folder {
    fn default() -> Self {
        Self::new()
    }
}

impl Folder {
    pub fn new() -> Self {
        static MADE: AtomicUsize = AtomicUsize::new(0);

        let path = std::env::temp_dir().join(format!(
            "vde-printing-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        ));

        let _ = fs::remove_dir_all(&path);

        fs::create_dir_all(&path).expect("a folder for the test");

        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn place(&self) -> Place {
        let within = |name: &str| self.0.join(name);

        Place {
            socket: within("s"),
            certificate: within("certificate"),
            person: Some(PERSON.to_owned()),
            own_options: Some(within("home/.cups/lpoptions")),
            options_of_everyone: within("lpoptions"),
            programs: vec![within("bin")],
            units: vec![within("units")],
            bus: Some(format!("unix:path={}", within("bus").display())),
            patience: Duration::from_secs(5),
            patience_with_a_printer: Duration::from_secs(5),
            pause_at_rest: Duration::from_millis(100),
            lease_of_news: Duration::from_secs(3600),
        }
    }

    pub fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);

        fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        fs::write(path, text).expect("a file for the test");
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Asked {
    fn read(head: String, body: &[u8]) -> Self {
        if head.starts_with("GET ") {
            return Self {
                head,
                operation: GET_FILE,
                number: [0; 4],
                said: Vec::new(),
                document: Vec::new(),
            };
        }

        let mut asked = Self {
            head,
            operation: u16::from_be_bytes([body[2], body[3]]),
            number: body[4..8].try_into().expect("a number"),
            said: Vec::new(),
            document: Vec::new(),
        };

        let mut left = &body[8..];
        let mut group = 0;

        loop {
            let tag = left[0];

            left = &left[1..];

            if tag == 3 {
                asked.document = left.to_vec();
                return asked;
            }

            if tag < 0x10 {
                group = tag;
                continue;
            }

            let mut part = || {
                let length = usize::from(u16::from_be_bytes([left[0], left[1]]));
                let (part, rest) = left[2..].split_at(length);

                left = rest;
                part
            };

            let name = String::from_utf8(part().to_vec()).expect("a name");
            let value = part();

            let text = match tag {
                0x21 | 0x23 => i32::from_be_bytes(value.try_into().expect("four")).to_string(),
                0x22 => (value == [1]).to_string(),
                0x34 => "{".to_owned(),
                0x37 => "}".to_owned(),
                _ => String::from_utf8(value.to_vec()).expect("text"),
            };

            if name.is_empty() {
                asked.said.last_mut().expect("a name before").2.push(text);
            } else {
                asked.said.push((group, name, vec![text]));
            }
        }
    }

    pub fn all(&self, name: &str) -> Vec<&str> {
        self.said
            .iter()
            .filter(|(_, one, _)| one == name)
            .flat_map(|(_, _, values)| values.iter().map(String::as_str))
            .collect()
    }

    pub fn one(&self, name: &str) -> &str {
        self.all(name).first().copied().unwrap_or_default()
    }

    pub fn in_group(&self, group: u8) -> Vec<String> {
        self.said
            .iter()
            .filter(|(one, ..)| *one == group)
            .map(|(_, name, values)| format!("{name}={}", values.join(" ")))
            .collect()
    }

    pub fn is_signed(&self) -> bool {
        self.head
            .contains(&format!("\r\nAuthorization: PeerCred {PERSON}\r\n"))
    }
}

impl Cups {
    pub fn raw(handler: impl Fn(&Asked) -> Vec<Step> + Send + Sync + 'static) -> Self {
        let mut cups = Self {
            asked: Arc::default(),
            handler: Arc::new(handler),
            open: None,
            folder: Folder::new(),
        };

        cups.come_back();
        cups
    }

    pub fn answering(handler: impl Fn(&Asked) -> (u16, String) + Send + Sync + 'static) -> Self {
        Self::raw(move |asked| {
            let (status, text) = handler(asked);

            vec![Step::Send(fine(&message(asked, status, &text)))]
        })
    }

    pub fn having(printers: &'static str) -> Self {
        Self::answering(move |asked| match asked.operation {
            GET_PRINTERS => (FINE, printers.to_owned()),
            _ => (FINE, String::new()),
        })
    }

    pub fn come_back(&mut self) {
        let listener = UnixListener::bind(self.socket()).expect("a socket for the test");
        let is_over = Arc::new(AtomicBool::new(false));

        let of_the_thread = Arc::clone(&is_over);
        let handler = Arc::clone(&self.handler);
        let asked = Arc::clone(&self.asked);

        let thread = thread::spawn(move || {
            for stream in listener.incoming() {
                if of_the_thread.load(Ordering::SeqCst) {
                    return;
                }

                let Ok(stream) = stream else {
                    return;
                };
                let (handler, asked) = (Arc::clone(&handler), Arc::clone(&asked));

                thread::spawn(move || serve(stream, &*handler, &asked));
            }
        });

        self.open = Some((is_over, thread));
    }

    pub fn go_away(&mut self) {
        if let Some((is_over, thread)) = self.open.take() {
            is_over.store(true, Ordering::SeqCst);

            if UnixStream::connect(self.socket()).is_ok() {
                let _ = thread.join();
            }

            let _ = fs::remove_file(self.socket());
        }
    }

    pub fn socket(&self) -> PathBuf {
        self.folder.path().join("s")
    }

    pub fn printing(&self) -> Printing {
        Printing::at(self.folder.place())
    }

    pub fn last(&self, operation: u16) -> Asked {
        self.asked
            .lock()
            .iter()
            .rev()
            .find(|asked| asked.operation == operation)
            .cloned()
            .expect("it was asked")
    }

    pub fn was_asked(&self, operation: u16) -> bool {
        self.asked
            .lock()
            .iter()
            .any(|asked| asked.operation == operation)
    }
}

impl Drop for Cups {
    fn drop(&mut self) {
        self.go_away();
    }
}

pub const GET_FILE: u16 = 0;
pub const PRINT_JOB: u16 = 0x0002;
pub const CANCEL_JOB: u16 = 0x0008;
pub const GET_JOBS: u16 = 0x000a;
pub const HOLD_JOB: u16 = 0x000c;
pub const RELEASE_JOB: u16 = 0x000d;
pub const RESTART_JOB: u16 = 0x000e;
pub const PAUSE_PRINTER: u16 = 0x0010;
pub const RESUME_PRINTER: u16 = 0x0011;
pub const SUBSCRIBE: u16 = 0x0016;
pub const RENEW: u16 = 0x001a;
pub const UNSUBSCRIBE: u16 = 0x001b;
pub const GET_NOTIFICATIONS: u16 = 0x001c;
pub const GET_PRINTERS: u16 = 0x4002;
pub const ADD_PRINTER: u16 = 0x4003;
pub const DELETE_PRINTER: u16 = 0x4004;
pub const ADD_CLASS: u16 = 0x4006;
pub const DELETE_CLASS: u16 = 0x4007;
pub const ACCEPT_JOBS: u16 = 0x4008;
pub const REJECT_JOBS: u16 = 0x4009;
pub const SET_DEFAULT: u16 = 0x400a;
pub const GET_DEVICES: u16 = 0x400b;

fn serve(
    mut stream: UnixStream,
    handler: &(dyn Fn(&Asked) -> Vec<Step> + Send + Sync),
    asked: &Mutex<Vec<Asked>>,
) {
    let mut held = Vec::new();
    let mut room = [0; 4096];

    let end = loop {
        if let Some(at) = held.windows(4).position(|four| four == b"\r\n\r\n") {
            break at + 4;
        }

        match stream.read(&mut room) {
            Ok(0) | Err(_) => return,
            Ok(read) => held.extend_from_slice(&room[..read]),
        }
    };

    let head = String::from_utf8(held[..end].to_vec()).expect("a head in text");
    let length: usize = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .and_then(|length| length.parse().ok())
        .unwrap_or_default();

    while held.len() < end + length {
        match stream.read(&mut room) {
            Ok(0) | Err(_) => return,
            Ok(read) => held.extend_from_slice(&room[..read]),
        }
    }

    let request = Asked::read(head, &held[end..]);

    asked.lock().push(request.clone());

    for step in handler(&request) {
        match step {
            Step::Send(bytes) => {
                if stream.write_all(&bytes).is_err() {
                    return;
                }
            }

            Step::SendForEver(bytes) => while stream.write_all(&bytes).is_ok() {},
            Step::Wait(time) => thread::sleep(time),
            Step::Hang => while matches!(stream.read(&mut room), Ok(1..)) {},
        }
    }
}

pub fn http(status: u16, more: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 {status} Said\r\n{more}Content-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();

    out.extend_from_slice(body);
    out
}

pub fn fine(body: &[u8]) -> Vec<u8> {
    http(200, "Content-Type: application/ipp\r\n", body)
}

pub fn field(tag: u8, name: &str, value: &[u8]) -> Vec<u8> {
    let length = |part: &[u8]| u16::try_from(part.len()).expect("a length").to_be_bytes();

    [
        &[tag][..],
        &length(name.as_bytes()),
        name.as_bytes(),
        &length(value),
        value,
    ]
    .concat()
}

fn valued(kind: &str, name: &str, value: &str) -> Vec<u8> {
    let tag = match kind {
        "integer" => 0x21,
        "boolean" => 0x22,
        "enum" => 0x23,
        "text" => 0x41,
        "name" => 0x42,
        "keyword" => 0x44,
        "uri" => 0x45,
        "no-value" => 0x13,
        "text-in-a-language" => 0x35,
        _ => panic!("no kind {kind}"),
    };

    match tag {
        0x21 | 0x23 => field(
            tag,
            name,
            &value.parse::<i32>().expect("a number").to_be_bytes(),
        ),
        0x22 => field(tag, name, &[u8::from(value == "true")]),
        0x13 => field(tag, name, b""),

        0x35 => {
            let both = [field(0, "pl", value.as_bytes())].concat();

            field(tag, name, &both[1..])
        }

        _ => field(tag, name, value.as_bytes()),
    }
}

pub fn encoded(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut depth = 0;

    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let mut words = line.splitn(3, ' ');

        let (name, kind, all) = (
            words.next().unwrap_or_default(),
            words.next().unwrap_or_default(),
            words.next().unwrap_or_default(),
        );

        let group = match line {
            "[operation]" => 0x01,
            "[job]" => 0x02,
            "[printer]" => 0x04,
            "[unsupported]" => 0x05,
            "[subscription]" => 0x06,
            "[event]" => 0x07,

            "end" => {
                depth -= 1;
                out.extend(field(0x37, "", b""));
                continue;
            }

            _ => 0,
        };

        if group != 0 {
            out.push(group);
            continue;
        }

        let called = if depth > 0 {
            out.extend(field(0x4a, "", name.as_bytes()));
            ""
        } else {
            name
        };

        if kind == "begin" {
            depth += 1;
            out.extend(field(0x34, called, b""));
            continue;
        }

        for (at, value) in all.split(" | ").enumerate() {
            out.extend(valued(kind, if at == 0 { called } else { "" }, value));
        }
    }

    out
}

pub fn message(asked: &Asked, status: u16, text: &str) -> Vec<u8> {
    let mut out = vec![2, 0];

    out.extend_from_slice(&status.to_be_bytes());
    out.extend_from_slice(&asked.number);
    out.push(1);
    out.extend(field(0x47, "attributes-charset", b"utf-8"));
    out.extend(field(0x48, "attributes-natural-language", b"en"));
    out.extend(encoded(text));
    out.push(3);
    out
}

pub fn recorded(asked: &Asked, name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/bytes");
    let mut bytes = fs::read(path.join(format!("{name}.bytes"))).expect("a recorded answer");

    let head = bytes
        .windows(4)
        .position(|four| four == b"\r\n\r\n")
        .expect("a head")
        + 4;
    let is_chunked = bytes[..head].windows(7).any(|seven| seven == b"chunked");

    let body = if is_chunked {
        head + bytes[head..]
            .windows(2)
            .position(|two| two == b"\r\n")
            .expect("a chunk")
            + 2
    } else {
        head
    };

    if matches!(bytes[body], 1 | 2) {
        bytes[body + 4..body + 8].copy_from_slice(&asked.number);
    }

    bytes
}

pub fn heard<T: Send + 'static>(
    begin: impl FnOnce(Box<dyn FnMut(Told<T>) -> bool + Send>) -> Listening,
) -> (Listening, Receiver<Told<T>>) {
    let (sender, receiver) = channel();

    (
        begin(Box::new(move |told| sender.send(told).is_ok())),
        receiver,
    )
}

pub fn next<T>(receiver: &Receiver<T>) -> T {
    receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("something told in time")
}

pub fn until(mut is_so: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if is_so() {
            return;
        }

        thread::sleep(Duration::from_millis(10));
    }

    panic!("it never came to be");
}

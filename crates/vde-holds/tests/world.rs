use std::{
    fs,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, channel},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use serde_json::{Value, json};
use vde_holds::{Client, Listening, Patience, Told};

pub const ID: &str = "d60fb7b90f019872398969e0eeb9ea0a94bb45e5179507aea7519e459ac79186";

#[derive(Clone, Debug)]
pub struct Asked {
    pub method: String,
    pub target: String,
    pub head: String,
    pub body: Vec<u8>,
}

#[derive(Clone)]
pub enum Step {
    Send(Vec<u8>),
    Wait(Duration),
    Hang,
    Hear,
}

pub struct Folder(PathBuf);

#[derive(Clone, Copy)]
pub enum Daemonised {
    Docker,
    Podman,
}

pub struct Daemon {
    pub socket: PathBuf,
    pub asked: Arc<Mutex<Vec<Asked>>>,
    pub typed: Arc<Mutex<Vec<u8>>>,
    pub closed: Arc<AtomicUsize>,
    _folder: Folder,
}

impl Folder {
    pub fn new() -> Self {
        static MADE: AtomicUsize = AtomicUsize::new(0);

        let path = std::env::temp_dir().join(format!(
            "vde-holds-{}-{}",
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
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Asked {
    pub fn path(&self) -> &str {
        match self.target.strip_prefix("/v") {
            Some(rest) => &rest[rest.find('/').unwrap_or(0)..],
            None => &self.target,
        }
    }

    pub fn line(&self) -> String {
        format!("{} {}", self.method, self.path())
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("a body in JSON")
    }
}

impl Daemon {
    pub fn raw(handler: impl Fn(&Asked) -> Vec<Step> + Send + Sync + 'static) -> Self {
        let folder = Folder::new();
        let socket = folder.path().join("s");
        let listener = UnixListener::bind(&socket).expect("a socket for the test");
        let asked = Arc::new(Mutex::new(Vec::new()));
        let typed = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(AtomicUsize::new(0));
        let handler = Arc::new(handler);

        let (of_asked, of_typed, of_closed) =
            (Arc::clone(&asked), Arc::clone(&typed), Arc::clone(&closed));

        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    return;
                };
                let (asked, typed, closed) = (
                    Arc::clone(&of_asked),
                    Arc::clone(&of_typed),
                    Arc::clone(&of_closed),
                );
                let handler = Arc::clone(&handler);

                thread::spawn(move || serve(stream, &*handler, &asked, &typed, &closed));
            }
        });

        Self {
            socket,
            asked,
            typed,
            closed,
            _folder: folder,
        }
    }

    pub fn of(
        engine: Daemonised,
        handler: impl Fn(&Asked) -> Vec<Step> + Send + Sync + 'static,
    ) -> Self {
        Self::speaking(version(engine), handler)
    }

    pub fn speaking(
        version: Value,
        handler: impl Fn(&Asked) -> Vec<Step> + Send + Sync + 'static,
    ) -> Self {
        Self::raw(move |asked| {
            if asked.target == "/version" {
                answer(200, &version)
            } else {
                handler(asked)
            }
        })
    }

    pub fn client(&self) -> Client {
        Client::connect_with(&self.socket, patient()).expect("the stand-in answers")
    }

    pub fn lines(&self) -> Vec<String> {
        self.asked
            .lock()
            .iter()
            .filter(|asked| asked.target != "/version")
            .map(Asked::line)
            .collect()
    }

    pub fn last(&self) -> Asked {
        self.asked.lock().last().cloned().expect("something asked")
    }
}

pub fn patient() -> Patience {
    Patience {
        answer: Duration::from_secs(5),
        long_work: Duration::from_secs(5),
    }
}

pub fn version(engine: Daemonised) -> Value {
    match engine {
        Daemonised::Docker => json!({
            "ApiVersion": "1.52",
            "MinAPIVersion": "1.44",
            "Version": "29.1.0",
            "Components": [{"Name": "Engine", "Version": "29.1.0"}],
        }),
        Daemonised::Podman => json!({
            "ApiVersion": "1.44",
            "MinAPIVersion": "1.24",
            "Version": "6.2.1",
            "Components": [{"Name": "Podman Engine", "Version": "6.2.1"}],
        }),
    }
}

fn serve(
    mut stream: UnixStream,
    handler: &(dyn Fn(&Asked) -> Vec<Step> + Send + Sync),
    asked: &Mutex<Vec<Asked>>,
    typed: &Mutex<Vec<u8>>,
    closed: &AtomicUsize,
) {
    let mut held = Vec::new();
    let mut room = [0; 4096];

    let head_end = loop {
        if let Some(at) = held.windows(4).position(|four| four == b"\r\n\r\n") {
            break at + 4;
        }

        match stream.read(&mut room) {
            Ok(0) | Err(_) => return,
            Ok(read) => held.extend_from_slice(&room[..read]),
        }
    };

    let head = String::from_utf8_lossy(&held[..head_end]).into_owned();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .and_then(|length| length.parse::<usize>().ok())
        .unwrap_or(0);

    while held.len() < head_end + length {
        match stream.read(&mut room) {
            Ok(0) | Err(_) => return,
            Ok(read) => held.extend_from_slice(&room[..read]),
        }
    }

    let mut words = head.split(' ');

    let request = Asked {
        method: words.next().unwrap_or_default().to_owned(),
        target: words.next().unwrap_or_default().to_owned(),
        body: held[head_end..head_end + length].to_vec(),
        head: head.clone(),
    };

    asked.lock().push(request.clone());

    for step in handler(&request) {
        match step {
            Step::Send(bytes) => {
                if stream.write_all(&bytes).is_err() {
                    break;
                }
            }

            Step::Wait(time) => thread::sleep(time),

            Step::Hang => {
                while matches!(stream.read(&mut room), Ok(1..)) {}
                closed.fetch_add(1, Ordering::SeqCst);

                return;
            }

            Step::Hear => {
                while let Ok(read @ 1..) = stream.read(&mut room) {
                    typed.lock().extend_from_slice(&room[..read]);
                }
            }
        }
    }
}

pub fn response(status: u16, extra: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status} Said\r\n{extra}\r\n").into_bytes();

    out.extend_from_slice(body);
    out
}

pub fn bytes(status: u16, body: &[u8]) -> Vec<u8> {
    response(status, &format!("Content-Length: {}\r\n", body.len()), body)
}

pub fn answer(status: u16, body: &Value) -> Vec<Step> {
    vec![Step::Send(bytes(status, body.to_string().as_bytes()))]
}

pub fn empty(status: u16) -> Vec<Step> {
    vec![Step::Send(response(status, "", b""))]
}

pub fn refusal(status: u16, said: &str) -> Vec<Step> {
    answer(
        status,
        &json!({"message": said, "cause": "x", "response": status}),
    )
}

pub fn chunk(bytes: &[u8]) -> Vec<u8> {
    let mut out = format!("{:x}\r\n", bytes.len()).into_bytes();

    out.extend_from_slice(bytes);
    out.extend_from_slice(b"\r\n");
    out
}

pub fn chunked(pieces: &[&[u8]]) -> Vec<u8> {
    let mut out = response(200, "Transfer-Encoding: chunked\r\n", b"");

    for piece in pieces {
        out.extend(chunk(piece));
    }

    out.extend_from_slice(b"0\r\n\r\n");
    out
}

pub fn frame(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![kind, 0, 0, 0];

    out.extend_from_slice(&u32::try_from(payload.len()).expect("a frame").to_be_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn gathered<T: Send + 'static>(
    begin: impl FnOnce(Box<dyn FnMut(Told<T>) -> bool + Send>) -> Listening,
) -> (Vec<T>, Result<(), vde_holds::Error>) {
    let (sender, receiver) = channel();
    let listening = begin(Box::new(move |told| sender.send(told).is_ok()));
    let mut heard = Vec::new();

    let ended = loop {
        match next(&receiver) {
            Told::Now(now) => heard.push(now),
            Told::Ended(ended) => break ended,
        }
    };

    drop(listening);
    (heard, ended)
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

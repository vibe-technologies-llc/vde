use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};

use crate::{
    behind::{Behind, Listening},
    fetches::{Event, Fetches, Told},
    made_up::MadeUp,
    prefs::{OtherPrograms, Prefs},
    rpc::{Patience, Row, SecretFile},
};

pub struct Served {
    pub behind: Arc<Behind>,
    pub engine: Arc<MadeUp>,
    pub folder: PathBuf,
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

pub fn fresh_folder(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);

    let folder = std::env::temp_dir().join(format!(
        "vde-fetch-rpc-{name}-{}-{}",
        process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&folder);

    fs::create_dir_all(folder.join("home/Downloads")).unwrap();
    fs::canonicalize(&folder).unwrap()
}

pub fn home(served: &Served) -> PathBuf {
    served.folder.join("home")
}

pub fn quick() -> Patience {
    Patience {
        idle: Duration::from_secs(5),
        request: Duration::from_secs(1),
        guess: Duration::from_millis(200),
    }
}

impl Served {
    pub fn new(name: &str) -> Self {
        let served = Self::switched_off(name);

        served.prefers(|wanted| wanted.may_add = true);

        assert!(matches!(served.behind.listening(), Listening::On(_)));
        served
    }

    pub fn switched_off(name: &str) -> Self {
        let folder = fresh_folder(name);
        let engine = Arc::new(MadeUp::default());
        let given = Arc::clone(&engine);
        let behind =
            Behind::begun(|_| Ok::<_, std::convert::Infallible>(given as Arc<dyn Fetches>))
                .unwrap();

        behind.knows(&Prefs {
            folder: Some(folder.join("home/Downloads")),
            other_programs: OtherPrograms {
                may_add: false,
                port: 0,
            },
            ..Prefs::default()
        });
        behind.lives_in(
            SecretFile::at(folder.join("state/secret")),
            folder.join("home"),
        );
        behind.waits(quick());
        behind.serves();

        Self {
            behind,
            engine,
            folder,
        }
    }

    pub fn prefers(&self, change: impl FnOnce(&mut OtherPrograms)) {
        let mut prefs = self.behind.prefs();

        change(&mut prefs.other_programs);
        self.behind.knows(&prefs);
        self.behind.serves();
    }

    pub fn has(&self, rows: Vec<Row>) {
        *self.engine.served.lock() = rows;
        self.behind.hears(Event::Told(Told::default()));
    }

    pub fn port(&self) -> u16 {
        match self.behind.listening() {
            Listening::On(port) => port,
            other => panic!("not listening: {other:?}"),
        }
    }

    pub fn address(&self) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], self.port()))
    }

    pub fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port())
    }

    pub fn secret(&self) -> String {
        self.behind.secret().unwrap().reveal().to_owned()
    }

    pub fn token(&self) -> String {
        format!("token:{}", self.secret())
    }

    pub fn connects(&self) -> TcpStream {
        let stream = TcpStream::connect(self.address()).unwrap();

        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream
    }

    pub fn sends(&self, request: &[u8]) -> Reply {
        let mut stream = self.connects();

        stream.write_all(request).unwrap();
        Reply::read(&mut stream)
    }

    pub fn asks(&self, method: &str, headers: &[(&str, &str)], body: &[u8]) -> Reply {
        let mut request = format!("{method} /jsonrpc HTTP/1.1\r\n");

        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("host"))
        {
            request.push_str(&format!("Host: {}\r\n", self.host()));
        }

        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }

        request.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ));

        let mut all = request.into_bytes();

        all.extend_from_slice(body);
        self.sends(&all)
    }

    pub fn post_json(&self, body: &Value) -> Value {
        self.asks("POST", &[], body.to_string().as_bytes()).json()
    }

    pub fn bare(&self, method: &str, params: Value) -> Value {
        self.post_json(
            &json!({ "jsonrpc": "2.0", "id": "qwer", "method": method, "params": params }),
        )
    }

    pub fn call(&self, method: &str, params: Value) -> Value {
        let mut all = vec![Value::String(self.token())];

        all.extend(params.as_array().unwrap().iter().cloned());
        self.bare(method, Value::Array(all))
    }

    pub fn path(&self, below: &str) -> PathBuf {
        self.folder.join("home").join(below)
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.behind.ends();

        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Reply {
    pub fn read(stream: &mut TcpStream) -> Self {
        let mut all = Vec::new();
        let mut byte = [0; 1];

        while !all.ends_with(b"\r\n\r\n") {
            if stream.read_exact(&mut byte).is_err() {
                return Self {
                    status: 0,
                    head: String::new(),
                    body: Vec::new(),
                };
            }

            all.push(byte[0]);
        }

        let head = String::from_utf8(all).unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .map_or(0, |length| length.parse().unwrap());
        let mut body = vec![0; length];

        stream.read_exact(&mut body).unwrap();

        Self { status, head, body }
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| panic!("{self:?}"))
    }

    pub fn allows(&self) -> Option<&str> {
        self.head
            .lines()
            .find_map(|line| line.strip_prefix("Access-Control-Allow-Origin: "))
    }
}

pub fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

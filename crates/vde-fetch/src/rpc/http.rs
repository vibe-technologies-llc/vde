use std::{
    io::{self, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

pub const MOST_HEAD: usize = 16 * 1024;
pub const MOST_BODY: usize = 8 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum CannotRead {
    #[error("the other end closed the connection")]
    Closed,
    #[error("the request did not arrive in time")]
    TooSlow,
    #[error("the head is longer than it may be")]
    HeadTooLong,
    #[error("the body is longer than it may be")]
    BodyTooLong,
    #[error("the request is not HTTP")]
    Malformed,
    #[error("the body has no length told")]
    NeedsLength,
    #[error("the connection failed")]
    Io(#[from] io::Error),
}

impl CannotRead {
    pub const fn status(&self) -> Option<u16> {
        match self {
            Self::Closed | Self::Io(_) => None,
            Self::TooSlow => Some(408),
            Self::HeadTooLong => Some(431),
            Self::BodyTooLong => Some(413),
            Self::Malformed => Some(400),
            Self::NeedsLength => Some(411),
        }
    }
}

pub struct Wire {
    stream: TcpStream,
    held: Vec<u8>,
}

pub struct Head {
    pub method: String,
    pub path: String,
    pub version_one_one: bool,
    fields: Vec<(String, String)>,
}

impl Wire {
    pub const fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            held: Vec::new(),
        }
    }

    pub const fn stream(&self) -> &TcpStream {
        &self.stream
    }

    pub fn waits_for_a_byte(&mut self, patience: Option<Duration>) -> Result<(), CannotRead> {
        if !self.held.is_empty() {
            return Ok(());
        }

        self.stream.set_read_timeout(patience)?;
        self.fill()
    }

    fn fill(&mut self) -> Result<(), CannotRead> {
        let mut bite = [0; 16 * 1024];

        match self.stream.read(&mut bite) {
            Ok(0) => Err(CannotRead::Closed),

            Ok(read) => {
                self.held.extend_from_slice(&bite[..read]);
                Ok(())
            }

            Err(error) if is_a_timeout(&error) => Err(CannotRead::TooSlow),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn fill_before(&mut self, until: Instant) -> Result<(), CannotRead> {
        let left = until.saturating_duration_since(Instant::now());

        if left.is_zero() {
            return Err(CannotRead::TooSlow);
        }

        self.stream.set_read_timeout(Some(left))?;
        self.fill()
    }

    pub fn exactly(&mut self, length: usize, until: Instant) -> Result<Vec<u8>, CannotRead> {
        while self.held.len() < length {
            self.fill_before(until)?;
        }

        let rest = self.held.split_off(length);

        Ok(std::mem::replace(&mut self.held, rest))
    }

    pub fn head(&mut self, until: Instant) -> Result<Head, CannotRead> {
        const END: &[u8] = b"\r\n\r\n";

        let end = loop {
            if let Some(at) = self.held.windows(END.len()).position(|part| part == END) {
                break at;
            }

            if self.held.len() > MOST_HEAD {
                return Err(CannotRead::HeadTooLong);
            }

            self.fill_before(until)?;
        };

        if end > MOST_HEAD {
            return Err(CannotRead::HeadTooLong);
        }

        let text = self.exactly(end + END.len(), until)?;

        Head::read(&text[..end]).ok_or(CannotRead::Malformed)
    }

    pub fn body(&mut self, head: &Head, until: Instant) -> Result<Vec<u8>, CannotRead> {
        if head.field("transfer-encoding").is_some() {
            return Err(CannotRead::NeedsLength);
        }

        let length = match head.only("content-length")? {
            Some(said) => said
                .bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| said.parse::<usize>().ok())
                .flatten()
                .ok_or(CannotRead::Malformed)?,
            None if head.method == "POST" => return Err(CannotRead::NeedsLength),
            None => 0,
        };

        if length > MOST_BODY {
            return Err(CannotRead::BodyTooLong);
        }

        if head
            .field("expect")
            .is_some_and(|said| said.eq_ignore_ascii_case("100-continue"))
            && self.held.len() < length
        {
            (&self.stream).write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }

        self.exactly(length, until)
    }
}

impl Head {
    fn read(bytes: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(bytes).ok()?;
        let mut lines = text.split("\r\n");

        let mut first = lines.next()?.split(' ');

        let (method, target, version) = (first.next()?, first.next()?, first.next()?);

        if first.next().is_some() || !version.starts_with("HTTP/1.") || method.is_empty() {
            return None;
        }

        let fields = lines
            .map(|line| {
                let (name, value) = line.split_once(':')?;
                let is_a_name =
                    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_graphic());

                is_a_name.then(|| (name.to_ascii_lowercase(), value.trim().to_owned()))
            })
            .collect::<Option<Vec<_>>>()?;

        Some(Self {
            method: method.to_owned(),
            path: target.split('?').next().unwrap_or_default().to_owned(),
            version_one_one: version == "HTTP/1.1",
            fields,
        })
    }

    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn only(&self, name: &str) -> Result<Option<&str>, CannotRead> {
        let mut said = self
            .fields
            .iter()
            .filter(|(known, _)| known == name)
            .map(|(_, value)| value.as_str());

        let first = said.next();

        said.next()
            .map_or(Ok(first), |_| Err(CannotRead::Malformed))
    }

    pub fn lists(&self, name: &str, wanted: &str) -> bool {
        self.fields
            .iter()
            .filter(|(known, _)| known == name)
            .flat_map(|(_, value)| value.split(','))
            .any(|part| part.trim().eq_ignore_ascii_case(wanted))
    }

    pub fn keeps_open(&self) -> bool {
        self.version_one_one && !self.lists("connection", "close")
    }
}

pub fn answers(
    mut stream: &TcpStream,
    status: u16,
    fields: &[(&str, String)],
    body: &[u8],
    keeps_open: bool,
) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {status} {}\r\n", reason_of(status));

    for (name, value) in fields {
        head.push_str(&format!("{name}: {value}\r\n"));
    }

    if status != 101 {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));

        if !keeps_open {
            head.push_str("Connection: close\r\n");
        }
    }

    head.push_str("\r\n");

    let mut all = head.into_bytes();

    all.extend_from_slice(body);
    stream.write_all(&all)
}

pub fn is_a_timeout(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

const fn reason_of(status: u16) -> &'static str {
    match status {
        101 => "Switching Protocols",
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Content Too Large",
        426 => "Upgrade Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

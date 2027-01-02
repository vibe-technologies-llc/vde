use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use rustix::{
    io::Errno,
    net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType, connect, socket_with},
};

use crate::{
    error::{Bound, Error, Garbled},
    limits,
};

const AGENT: &str = concat!("vde-printing/", env!("CARGO_PKG_VERSION"));
const BUFFER: usize = 16 * 1024;

pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) may_show_a_certificate: bool,
    pub(crate) body: Vec<u8>,
}

struct Head {
    status: u16,
    may_show_a_certificate: bool,
    framing: Framing,
}

#[derive(Clone, Copy)]
enum Framing {
    Length(u64),
    Chunked,
    UntilClosed,
}

struct Line {
    stream: UnixStream,
    held: Vec<u8>,
    start: usize,
    end: usize,
    deadline: Instant,
}

pub(crate) fn connected(socket: &Path, deadline: Instant) -> Result<UnixStream, Error> {
    let absent = |error: Errno| match error {
        Errno::ACCESS | Errno::PERM => Error::NotAllowed {
            socket: socket.to_owned(),
        },
        _ => Error::NotThere {
            socket: socket.to_owned(),
            source: error.into(),
        },
    };

    let address = SocketAddrUnix::new(socket).map_err(absent)?;
    let ours = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )
    .map_err(|error| Error::Io(error.into()))?;

    loop {
        match connect(&ours, &address) {
            Ok(()) => break,
            Err(Errno::INTR) => {}

            Err(Errno::AGAIN) => {
                if Instant::now() >= deadline {
                    return Err(Error::TooSlow);
                }

                thread::sleep(limits::DOOR_IS_CROWDED);
            }

            Err(error) => return Err(absent(error)),
        }
    }

    let stream = UnixStream::from(ours);

    stream.set_nonblocking(false).map_err(Error::Io)?;

    Ok(stream)
}

#[derive(Clone, Copy)]
pub(crate) enum Asked<'a> {
    File(&'a str),
    Ipp(&'a [u8]),
}

pub(crate) fn asked(
    socket: &Path,
    authorization: Option<&str>,
    what: Asked<'_>,
    patience: Duration,
) -> Result<Answer, Error> {
    let deadline = Instant::now() + patience;
    let stream = connected(socket, deadline)?;

    let signed = authorization
        .map(|words| format!("Authorization: {words}\r\n"))
        .unwrap_or_default();
    let (line, more, body) = match what {
        Asked::File(path) => (format!("GET {path}"), String::new(), &[][..]),

        Asked::Ipp(body) => (
            "POST /".to_owned(),
            format!(
                "Content-Type: application/ipp\r\nContent-Length: {}\r\n",
                body.len()
            ),
            body,
        ),
    };
    let mut whole = format!(
        "{line} HTTP/1.1\r\nHost: localhost\r\nUser-Agent: {AGENT}\r\nConnection: close\r\n\
         {signed}{more}\r\n"
    )
    .into_bytes();

    whole.extend_from_slice(body);

    let mut line = Line {
        stream,
        held: vec![0; BUFFER],
        start: 0,
        end: 0,
        deadline,
    };

    let sent = line.send(&whole);

    match (line.answer(), sent) {
        (Ok(answer), _) => Ok(answer),
        (Err(_), Err(not_sent)) => Err(not_sent),
        (Err(error), Ok(())) => Err(error),
    }
}

fn status_of(line: &str) -> Result<u16, Error> {
    let mut words = line.split(' ');

    let version = words.next().unwrap_or_default();
    let code = words.next().unwrap_or_default();

    if !version.starts_with("HTTP/1.") || code.len() != 3 {
        return Err(Error::NotUnderstood(Garbled::StatusLine));
    }

    code.parse()
        .map_err(|_| Error::NotUnderstood(Garbled::StatusLine))
}

fn decimal(text: &str) -> Result<u64, Error> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Error::NotUnderstood(Garbled::Length));
    }

    text.parse()
        .map_err(|_| Error::NotUnderstood(Garbled::Length))
}

fn offers_certificates(challenge: &str) -> bool {
    challenge
        .split([',', ' '])
        .any(|word| word.eq_ignore_ascii_case("local"))
}

impl Line {
    fn left(&self) -> Result<Duration, Error> {
        let left = self.deadline.saturating_duration_since(Instant::now());

        if left.is_zero() {
            Err(Error::TooSlow)
        } else {
            Ok(left)
        }
    }

    fn send(&mut self, mut whole: &[u8]) -> Result<(), Error> {
        while !whole.is_empty() {
            self.stream
                .set_write_timeout(Some(self.left()?))
                .map_err(Error::Io)?;

            match self.stream.write(whole) {
                Ok(0) => return Err(Error::CutOff),
                Ok(written) => whole = &whole[written..],
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(Error::from_io(error)),
            }
        }

        Ok(())
    }

    fn fill(&mut self) -> Result<usize, Error> {
        if self.start < self.end {
            return Ok(self.end - self.start);
        }

        loop {
            self.stream
                .set_read_timeout(Some(self.left()?))
                .map_err(Error::Io)?;

            match self.stream.read(&mut self.held) {
                Ok(read) => {
                    self.start = 0;
                    self.end = read;

                    return Ok(read);
                }

                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(Error::from_io(error)),
            }
        }
    }

    fn text_line(&mut self, most: usize, bound: Bound) -> Result<String, Error> {
        let mut line = Vec::new();

        loop {
            if self.fill()? == 0 {
                return Err(Error::CutOff);
            }

            let byte = self.held[self.start];

            self.start += 1;

            if byte == b'\n' {
                break;
            }

            line.push(byte);

            if line.len() > most {
                return Err(Error::TooMuch(bound));
            }
        }

        if line.last() == Some(&b'\r') {
            line.pop();
        }

        Ok(String::from_utf8_lossy(&line).into_owned())
    }

    fn head(&mut self) -> Result<Head, Error> {
        loop {
            let status = status_of(&self.text_line(limits::HEAD_LINE, Bound::HeadLine)?)?;

            let mut length = None;
            let mut is_chunked = false;
            let mut may_show_a_certificate = false;
            let mut count = 0;

            loop {
                let header = self.text_line(limits::HEAD_LINE, Bound::HeadLine)?;

                if header.is_empty() {
                    break;
                }

                count += 1;

                if count > limits::HEAD_LINES {
                    return Err(Error::TooMuch(Bound::HeadLines));
                }

                let (name, value) = header
                    .split_once(':')
                    .ok_or(Error::NotUnderstood(Garbled::Header))?;
                let value = value.trim();

                if name.eq_ignore_ascii_case("content-length") {
                    let told = decimal(value)?;

                    if length.is_some_and(|before| before != told) {
                        return Err(Error::NotUnderstood(Garbled::Length));
                    }

                    length = Some(told);
                } else if name.eq_ignore_ascii_case("transfer-encoding") {
                    is_chunked = value.to_ascii_lowercase().ends_with("chunked");
                } else if name.eq_ignore_ascii_case("www-authenticate") {
                    may_show_a_certificate |= offers_certificates(value);
                }
            }

            if status == 100 {
                continue;
            }

            let framing = match (is_chunked, length) {
                (true, _) => Framing::Chunked,
                (false, Some(length)) => Framing::Length(length),
                (false, None) => Framing::UntilClosed,
            };

            return Ok(Head {
                status,
                may_show_a_certificate,
                framing,
            });
        }
    }

    fn answer(&mut self) -> Result<Answer, Error> {
        let head = self.head()?;

        let mut body = Vec::new();

        if head.status == 200 {
            match head.framing {
                Framing::Length(length) => self.piece(length, &mut body)?,
                Framing::Chunked => self.chunks(&mut body)?,
                Framing::UntilClosed => self.rest(&mut body)?,
            }
        }

        Ok(Answer {
            status: head.status,
            may_show_a_certificate: head.may_show_a_certificate,
            body,
        })
    }

    fn piece(&mut self, length: u64, body: &mut Vec<u8>) -> Result<(), Error> {
        let mut left = usize::try_from(length)
            .ok()
            .filter(|length| *length <= limits::BODY - body.len())
            .ok_or(Error::TooMuch(Bound::Body))?;

        while left > 0 {
            let held = self.fill()?;

            if held == 0 {
                return Err(Error::CutOff);
            }

            let taken = held.min(left);

            body.extend_from_slice(&self.held[self.start..self.start + taken]);
            self.start += taken;
            left -= taken;
        }

        Ok(())
    }

    fn rest(&mut self, body: &mut Vec<u8>) -> Result<(), Error> {
        loop {
            let held = self.fill()?;

            if held == 0 {
                return Ok(());
            }

            if body.len() + held > limits::BODY {
                return Err(Error::TooMuch(Bound::Body));
            }

            body.extend_from_slice(&self.held[self.start..self.end]);
            self.start = self.end;
        }
    }

    fn chunks(&mut self, body: &mut Vec<u8>) -> Result<(), Error> {
        loop {
            let line = self.text_line(limits::CHUNK_LINE, Bound::ChunkLine)?;
            let digits = line.split(';').next().unwrap_or_default().trim();

            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(Error::NotUnderstood(Garbled::Chunk));
            }

            let size = u64::from_str_radix(digits, 16)
                .map_err(|_| Error::NotUnderstood(Garbled::Chunk))?;

            if size == 0 {
                return self.trailer();
            }

            self.piece(size, body)?;

            if !self
                .text_line(limits::CHUNK_LINE, Bound::ChunkLine)?
                .is_empty()
            {
                return Err(Error::NotUnderstood(Garbled::Chunk));
            }
        }
    }

    fn trailer(&mut self) -> Result<(), Error> {
        for _ in 0..=limits::HEAD_LINES {
            if self
                .text_line(limits::HEAD_LINE, Bound::HeadLine)?
                .is_empty()
            {
                return Ok(());
            }
        }

        Err(Error::TooMuch(Bound::HeadLines))
    }
}

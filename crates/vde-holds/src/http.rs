use std::{
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, Instant},
};

use crate::{
    error::{Bound, Error, Garbled},
    limits,
};

const AGENT: &str = concat!("vde-holds/", env!("CARGO_PKG_VERSION"));
const BUFFER: usize = 16 * 1024;

pub(crate) struct Request<'a> {
    pub(crate) method: &'a str,
    pub(crate) target: &'a str,
    pub(crate) body: Option<&'a [u8]>,
    pub(crate) upgrade: bool,
}

pub(crate) struct Line {
    stream: UnixStream,
    held: Vec<u8>,
    start: usize,
    end: usize,
    deadline: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
enum Framing {
    Length(u64),
    Chunked(u64),
    UntilClosed,
    Done,
}

pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) line: Line,
    framing: Framing,
}

pub(crate) fn connected(socket: &Path) -> Result<UnixStream, Error> {
    UnixStream::connect(socket).map_err(|source| match source.kind() {
        io::ErrorKind::PermissionDenied => Error::NotAllowed {
            socket: socket.to_owned(),
        },
        _ => Error::NotThere {
            socket: socket.to_owned(),
            source,
        },
    })
}

pub(crate) fn asked(
    stream: UnixStream,
    request: &Request<'_>,
    patience: Duration,
) -> Result<Answer, Error> {
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: localhost\r\nUser-Agent: {AGENT}\r\n",
        request.method, request.target
    );

    if request.upgrade {
        head.push_str("Connection: Upgrade\r\nUpgrade: tcp\r\n");
    } else {
        head.push_str("Connection: close\r\n");
    }

    if let Some(body) = request.body {
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    } else if request.method != "GET" {
        head.push_str("Content-Length: 0\r\n");
    }

    head.push_str("\r\n");

    let mut whole = head.into_bytes();

    whole.extend_from_slice(request.body.unwrap_or_default());

    stream
        .set_write_timeout(Some(patience))
        .map_err(Error::Io)?;
    (&stream).write_all(&whole).map_err(Error::from_io)?;

    let line = Line {
        stream,
        held: vec![0; BUFFER],
        start: 0,
        end: 0,
        deadline: Some(Instant::now() + patience),
    };

    answered(line)
}

fn answered(mut line: Line) -> Result<Answer, Error> {
    loop {
        let status_line = line.text_line(limits::HEAD_LINE, Bound::HeadLine)?;
        let status = status_of(&status_line)?;

        let mut length = None;
        let mut chunked = false;
        let mut count = 0;

        loop {
            let header = line.text_line(limits::HEAD_LINE, Bound::HeadLine)?;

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
                chunked = value.to_ascii_lowercase().ends_with("chunked");
            }
        }

        if status == 100 {
            continue;
        }

        let framing = match (status, chunked, length) {
            (101, ..) => Framing::UntilClosed,
            (204 | 304, ..) => Framing::Done,
            (_, true, _) => Framing::Chunked(0),
            (_, false, Some(0)) => Framing::Done,
            (_, false, Some(length)) => Framing::Length(length),
            (_, false, None) => Framing::UntilClosed,
        };

        return Ok(Answer {
            status,
            line,
            framing,
        });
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

impl Line {
    pub(crate) fn forever(&mut self) {
        self.deadline = None;
    }

    pub(crate) fn within(&mut self, time: Duration) {
        self.deadline = Some(Instant::now() + time);
    }

    pub(crate) fn stream(&self) -> &UnixStream {
        &self.stream
    }

    fn fill(&mut self) -> Result<usize, Error> {
        if self.start < self.end {
            return Ok(self.end - self.start);
        }

        let wait = match self.deadline {
            Some(deadline) => {
                let left = deadline.saturating_duration_since(Instant::now());

                if left.is_zero() {
                    return Err(Error::TooSlow);
                }

                Some(left)
            }

            None => None,
        };

        self.stream.set_read_timeout(wait).map_err(Error::Io)?;

        loop {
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

    fn take(&mut self, room: &mut [u8], most: u64) -> Result<usize, Error> {
        let held = self.fill()?;
        let count = held
            .min(room.len())
            .min(usize::try_from(most).unwrap_or(usize::MAX));

        room[..count].copy_from_slice(&self.held[self.start..self.start + count]);
        self.start += count;

        Ok(count)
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
}

impl Answer {
    pub(crate) fn read(&mut self, room: &mut [u8]) -> Result<usize, Error> {
        loop {
            match self.framing {
                Framing::Done => return Ok(0),
                Framing::UntilClosed => return self.line.take(room, u64::MAX),

                Framing::Length(left) => {
                    let read = self.line.take(room, left)?;

                    if read == 0 {
                        return Err(Error::CutOff);
                    }

                    let left = left - read as u64;

                    self.framing = if left == 0 {
                        Framing::Done
                    } else {
                        Framing::Length(left)
                    };

                    return Ok(read);
                }

                Framing::Chunked(0) => self.begin_chunk()?,

                Framing::Chunked(left) => {
                    let read = self.line.take(room, left)?;

                    if read == 0 {
                        return Err(Error::CutOff);
                    }

                    let left = left - read as u64;

                    if left == 0 {
                        self.end_chunk()?;
                    }

                    self.framing = Framing::Chunked(left);

                    return Ok(read);
                }
            }
        }
    }

    fn begin_chunk(&mut self) -> Result<(), Error> {
        let line = self.line.text_line(limits::CHUNK_LINE, Bound::ChunkLine)?;
        let digits = line.split(';').next().unwrap_or_default().trim();

        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(Error::NotUnderstood(Garbled::Chunk));
        }

        let size =
            u64::from_str_radix(digits, 16).map_err(|_| Error::NotUnderstood(Garbled::Chunk))?;

        if size > 0 {
            self.framing = Framing::Chunked(size);

            return Ok(());
        }

        for _ in 0..=limits::HEAD_LINES {
            if self
                .line
                .text_line(limits::HEAD_LINE, Bound::HeadLine)?
                .is_empty()
            {
                self.framing = Framing::Done;

                return Ok(());
            }
        }

        Err(Error::TooMuch(Bound::HeadLines))
    }

    fn end_chunk(&mut self) -> Result<(), Error> {
        if self
            .line
            .text_line(limits::CHUNK_LINE, Bound::ChunkLine)?
            .is_empty()
        {
            Ok(())
        } else {
            Err(Error::NotUnderstood(Garbled::Chunk))
        }
    }

    pub(crate) fn collect(mut self, most: usize) -> Result<Vec<u8>, Error> {
        if let Framing::Length(length) = self.framing
            && length > most as u64
        {
            return Err(Error::TooMuch(Bound::Body));
        }

        let mut body = Vec::new();
        let mut room = [0; BUFFER];

        loop {
            let read = self.read(&mut room)?;

            if read == 0 {
                break;
            }

            if body.len() + read > most {
                return Err(Error::TooMuch(Bound::Body));
            }

            body.extend_from_slice(&room[..read]);
        }

        let _ = self.line.stream.shutdown(Shutdown::Both);

        Ok(body)
    }

    pub(crate) fn each_line(
        mut self,
        mut heard: impl FnMut(&[u8]) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        let mut line = Vec::new();
        let mut room = [0; BUFFER];

        loop {
            let read = self.read(&mut room)?;

            if read == 0 {
                break;
            }

            for piece in room[..read].split_inclusive(|byte| *byte == b'\n') {
                line.extend_from_slice(piece);

                if line.len() > limits::STREAMED_LINE {
                    return Err(Error::TooMuch(Bound::StreamedLine));
                }

                if line.last() == Some(&b'\n') {
                    if !line.trim_ascii().is_empty() && !heard(line.trim_ascii())? {
                        return Ok(());
                    }

                    line.clear();
                }
            }
        }

        if !line.trim_ascii().is_empty() {
            heard(line.trim_ascii()).map_err(|error| match error {
                Error::NotUnderstood(_) => Error::CutOff,
                other => other,
            })?;
        }

        Ok(())
    }
}

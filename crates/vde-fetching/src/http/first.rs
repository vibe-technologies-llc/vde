use std::{io, ops::ControlFlow, sync::atomic::Ordering};

use super::{
    client::{Home, Load},
    head::{Head, LONGEST, end_of_head},
    line::Line,
};
use crate::{Garbled, Reason};

const CARRIED: usize = 16 * 1024;

pub(super) struct FirstBody {
    line: Option<Line>,
    home: Option<Home>,
    host: String,
    carry: Vec<u8>,
    at: usize,
    way: Way,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Length(u64),
    UntilClosed,
    Chunk(Chunk),
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chunk {
    Size,
    Data(u64),
    AfterData,
    Trailer,
}

pub(super) struct Lost {
    pub(super) reason: Reason,
    pub(super) before_any_answer: bool,
}

pub(super) async fn exchange(
    mut line: Line,
    (request, load): (&[u8], &Load),
    host: &str,
    home: Home,
) -> Result<(Head, FirstBody), Lost> {
    let lost = |trouble: &io::Error, before_any_answer| Lost {
        reason: reason_of(host, trouble),
        before_any_answer,
    };
    let garbled = |what| Lost {
        reason: Reason::Garbled {
            host: host.to_owned(),
            what,
        },
        before_any_answer: false,
    };

    line.write_all(request)
        .await
        .map_err(|trouble| lost(&trouble, true))?;

    let _ = pours(&mut line, load).await;

    let mut carry = Vec::new();

    loop {
        let (head, end) = read_head(&mut line, &mut carry).await.map_err(|trouble| {
            let nothing_came = carry.is_empty();

            match trouble {
                HeadTrouble::Line(trouble) => lost(&trouble, nothing_came),
                HeadTrouble::Garbled(what) => garbled(what),
            }
        })?;

        if (100..200).contains(&head.status) {
            if head.status == 101 {
                return Err(garbled(Garbled::Head));
            }

            carry.drain(..end);
            continue;
        }

        let chunked = head
            .get("transfer-encoding")
            .map(|way| way.trim().eq_ignore_ascii_case("chunked"));
        let way = match chunked {
            _ if matches!(head.status, 204 | 304) => Way::Length(0),
            Some(true) => Way::Chunk(Chunk::Size),
            Some(false) => return Err(garbled(Garbled::Head)),
            None => match head.length().map_err(garbled)? {
                Some(length) => Way::Length(length),
                None => Way::UntilClosed,
            },
        };
        let keeps_open = head.keeps_open && way != Way::UntilClosed;

        let body = FirstBody {
            line: Some(line),
            home: keeps_open.then_some(home),
            host: host.to_owned(),
            carry,
            at: end,
            way,
        };

        return Ok((head, body));
    }
}

async fn pours(line: &mut Line, load: &Load) -> io::Result<()> {
    const AT_ONCE: usize = 64 * 1024;

    for piece in load.body.iter().flat_map(|body| body.chunks(AT_ONCE)) {
        line.write_all(piece).await?;
        load.sent.fetch_add(piece.len() as u64, Ordering::Relaxed);
    }

    Ok(())
}

pub(super) enum HeadTrouble {
    Line(io::Error),
    Garbled(Garbled),
}

pub(super) async fn read_head(
    line: &mut Line,
    carry: &mut Vec<u8>,
) -> Result<(Head, usize), HeadTrouble> {
    let mut looked = 0;

    loop {
        if let Some(end) = end_of_head(carry, looked) {
            return Head::read(&carry[..end])
                .map(|head| (head, end))
                .map_err(HeadTrouble::Garbled);
        }

        looked = carry.len();

        if looked > LONGEST {
            return Err(HeadTrouble::Garbled(Garbled::HeadTooLong));
        }

        carry.resize(looked + CARRIED, 0);

        let read = line.read(&mut carry[looked..]).await;

        carry.truncate(looked + read.as_ref().copied().unwrap_or(0));

        match read {
            Ok(0) => return Err(HeadTrouble::Line(io::ErrorKind::UnexpectedEof.into())),
            Ok(_) => {}
            Err(trouble) => return Err(HeadTrouble::Line(trouble)),
        }
    }
}

pub(super) fn reason_of(host: &str, trouble: &io::Error) -> Reason {
    match trouble
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
    {
        Some(trouble) => super::trust::why_not(host, trouble),
        None => Reason::ConnectionLost {
            host: host.to_owned(),
        },
    }
}

impl FirstBody {
    pub(super) async fn next(&mut self, room: &mut [u8]) -> Result<usize, Reason> {
        loop {
            match self.way {
                Way::Done => return Ok(0),
                Way::Length(0) => self.finish(),

                Way::Length(left) => {
                    let read = self.some(room, left).await?;

                    self.way = Way::Length(left - read as u64);

                    return Ok(read);
                }

                Way::UntilClosed => {
                    if self.at < self.carry.len() {
                        return Ok(self.carried(room, u64::MAX));
                    }

                    let read = self.receive(room).await?;

                    if read == 0 {
                        self.finish();
                    }

                    return Ok(read);
                }

                Way::Chunk(Chunk::Data(0)) => self.way = Way::Chunk(Chunk::AfterData),

                Way::Chunk(Chunk::Data(left)) => {
                    let read = self.some(room, left).await?;

                    self.way = Way::Chunk(Chunk::Data(left - read as u64));

                    return Ok(read);
                }

                Way::Chunk(chunk) => {
                    let row = self.row().await?;

                    self.way = match next_chunk(chunk, &row) {
                        ControlFlow::Continue(chunk) => Way::Chunk(chunk),
                        ControlFlow::Break(true) => Way::Length(0),
                        ControlFlow::Break(false) => return Err(self.garbled(Garbled::Chunks)),
                    };
                }
            }
        }
    }

    fn garbled(&self, what: Garbled) -> Reason {
        Reason::Garbled {
            host: self.host.clone(),
            what,
        }
    }

    fn finish(&mut self) {
        self.way = Way::Done;

        if let (Some(line), Some(home)) = (self.line.take(), self.home.take())
            && self.at == self.carry.len()
        {
            home.take_back(line);
        }
    }

    fn carried(&mut self, room: &mut [u8], most: u64) -> usize {
        let carried = &self.carry[self.at..];
        let count = carried
            .len()
            .min(room.len())
            .min(usize::try_from(most).unwrap_or(usize::MAX));

        room[..count].copy_from_slice(&carried[..count]);
        self.at += count;

        count
    }

    async fn some(&mut self, room: &mut [u8], most: u64) -> Result<usize, Reason> {
        if self.at < self.carry.len() {
            return Ok(self.carried(room, most));
        }

        let most = room.len().min(usize::try_from(most).unwrap_or(usize::MAX));
        let read = self.receive(&mut room[..most]).await?;

        if read == 0 {
            Err(Reason::ConnectionLost {
                host: self.host.clone(),
            })
        } else {
            Ok(read)
        }
    }

    async fn receive(&mut self, room: &mut [u8]) -> Result<usize, Reason> {
        let Some(line) = &mut self.line else {
            return Ok(0);
        };

        line.read(room)
            .await
            .map_err(|trouble| reason_of(&self.host, &trouble))
    }

    async fn row(&mut self) -> Result<Vec<u8>, Reason> {
        const LONGEST_ROW: usize = 8 * 1024;

        loop {
            if let Some(length) = self.carry[self.at..].iter().position(|byte| *byte == b'\n') {
                let row = self.carry[self.at..self.at + length].to_vec();

                self.at += length + 1;

                return Ok(row);
            }

            if self.carry.len() - self.at > LONGEST_ROW {
                return Err(self.garbled(Garbled::Chunks));
            }

            self.carry.drain(..self.at);
            self.at = 0;

            let start = self.carry.len();
            let mut carry = std::mem::take(&mut self.carry);

            carry.resize(start + CARRIED, 0);

            let read = self.receive(&mut carry[start..]).await;

            carry.truncate(start + read.as_ref().copied().unwrap_or(0));
            self.carry = carry;

            if read? == 0 {
                return Err(Reason::ConnectionLost {
                    host: self.host.clone(),
                });
            }
        }
    }
}

fn next_chunk(chunk: Chunk, row: &[u8]) -> ControlFlow<bool, Chunk> {
    let row = row.strip_suffix(b"\r").unwrap_or(row);

    match chunk {
        Chunk::Size => {
            let digits = row.split(|byte| *byte == b';').next().unwrap_or_default();
            let size = std::str::from_utf8(digits)
                .ok()
                .map(str::trim)
                .filter(|digits| {
                    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
                .and_then(|digits| u64::from_str_radix(digits, 16).ok());

            match size {
                None => ControlFlow::Break(false),
                Some(0) => ControlFlow::Continue(Chunk::Trailer),
                Some(size) => ControlFlow::Continue(Chunk::Data(size)),
            }
        }

        Chunk::AfterData if row.is_empty() => ControlFlow::Continue(Chunk::Size),
        Chunk::Trailer if row.is_empty() => ControlFlow::Break(true),
        Chunk::Trailer => ControlFlow::Continue(Chunk::Trailer),
        Chunk::AfterData | Chunk::Data(_) => ControlFlow::Break(false),
    }
}

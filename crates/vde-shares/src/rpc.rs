use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    str,
    time::{Duration, Instant},
};

const CALL: u32 = 0;
const REPLY: u32 = 1;
const RPC_VERSION: u32 = 2;
const AUTH_NONE: u32 = 0;
const AUTH_SYS: u32 = 1;
const MSG_ACCEPTED: u32 = 0;
const MSG_DENIED: u32 = 1;
const SUCCESS: u32 = 0;
const PROG_UNAVAIL: u32 = 1;
const PROG_MISMATCH: u32 = 2;
const PROC_UNAVAIL: u32 = 3;
const GARBAGE_ARGS: u32 = 4;
const SYSTEM_ERR: u32 = 5;
const RPC_MISMATCH: u32 = 0;
const AUTH_ERROR: u32 = 1;
const LAST_FRAGMENT: u32 = 0x8000_0000;
const LENGTH_MASK: u32 = 0x7fff_ffff;
const MAX_VERIFIER: usize = 400;
pub(crate) const MAX_MESSAGE: usize = 1 << 20;
const MAX_FRAGMENTS: usize = 1024;

#[derive(Debug, thiserror::Error)]
pub(crate) enum RpcError {
    #[error("network call failed")]
    Io {
        #[source]
        source: io::Error,
    },
    #[error("server took too long to answer")]
    TimedOut,
    #[error("no random transaction id")]
    NoChance {
        #[source]
        source: getrandom::Error,
    },
    #[error("reply ended early")]
    Truncated,
    #[error("reply was too large ({size} bytes)")]
    TooLarge { size: usize },
    #[error("reply had too many fragments")]
    TooManyFragments,
    #[error("length {length} exceeded limit {limit}")]
    TooLong { length: usize, limit: usize },
    #[error("boolean value {value} was neither 0 nor 1")]
    BadBool { value: u32 },
    #[error("string was not valid UTF-8")]
    BadUtf8,
    #[error("string contained a control character")]
    ControlCharacter,
    #[error("transaction id {got} did not match {expected}")]
    WrongTransaction { expected: u32, got: u32 },
    #[error("malformed RPC reply")]
    BadReply,
    #[error("RPC program unavailable")]
    ProgramUnavailable,
    #[error("RPC version mismatch ({low}..={high})")]
    VersionMismatch { low: u32, high: u32 },
    #[error("RPC procedure unavailable")]
    ProcedureUnavailable,
    #[error("RPC arguments rejected")]
    GarbageArgs,
    #[error("RPC server system error")]
    SystemError,
    #[error("RPC version rejected")]
    RpcMismatch,
    #[error("RPC authentication rejected ({code})")]
    AuthRejected { code: u32 },
    #[error("server returned too many items")]
    TooManyItems,
    #[error("server returned an invalid export path")]
    InvalidPath,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Auth {
    None,
    Sys { uid: u32, gid: u32 },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RpcCall {
    pub program: u32,
    pub version: u32,
    pub procedure: u32,
    pub auth: Auth,
}

#[derive(Default)]
pub(crate) struct XdrWriter {
    bytes: Vec<u8>,
}

pub(crate) struct XdrReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl XdrWriter {
    pub(crate) fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_be_bytes());
    }

    pub(crate) fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_be_bytes());
    }

    pub(crate) fn fixed(&mut self, data: &[u8]) {
        self.bytes.extend_from_slice(data);

        let pad = (4 - (data.len() % 4)) % 4;

        self.bytes.extend(std::iter::repeat_n(0_u8, pad));
    }

    pub(crate) fn bytes(&mut self, data: &[u8]) {
        self.u32(data.len() as u32);
        self.fixed(data);
    }

    pub(crate) fn string(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl<'a> XdrReader<'a> {
    pub(crate) const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    pub(crate) fn rest(&self) -> &'a [u8] {
        &self.bytes[self.at..]
    }

    pub(crate) fn u32(&mut self) -> Result<u32, RpcError> {
        let slice = self.take(4)?;

        Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    pub(crate) fn u64(&mut self) -> Result<u64, RpcError> {
        let slice = self.take(8)?;

        Ok(u64::from_be_bytes([
            slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
        ]))
    }

    pub(crate) fn bool(&mut self) -> Result<bool, RpcError> {
        match self.u32()? {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(RpcError::BadBool { value }),
        }
    }

    pub(crate) fn fixed(&mut self, len: usize) -> Result<&'a [u8], RpcError> {
        let pad = (4 - (len % 4)) % 4;
        let padded = len.checked_add(pad).ok_or(RpcError::Truncated)?;
        let slice = self.take(padded)?;

        Ok(&slice[..len])
    }

    pub(crate) fn bytes(&mut self, limit: usize) -> Result<&'a [u8], RpcError> {
        let length = self.u32()? as usize;

        if length > limit {
            return Err(RpcError::TooLong { length, limit });
        }

        self.fixed(length)
    }

    pub(crate) fn string(&mut self, limit: usize) -> Result<String, RpcError> {
        let raw = self.bytes(limit)?;
        let text = str::from_utf8(raw).map_err(|_| RpcError::BadUtf8)?;

        if text.chars().any(char::is_control) {
            return Err(RpcError::ControlCharacter);
        }

        Ok(text.to_owned())
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], RpcError> {
        let end = self.at.checked_add(count).ok_or(RpcError::Truncated)?;

        if end > self.bytes.len() {
            return Err(RpcError::Truncated);
        }

        let slice = &self.bytes[self.at..end];

        self.at = end;
        Ok(slice)
    }
}

pub(crate) fn call(
    address: SocketAddr,
    call: RpcCall,
    args: &[u8],
    patience: Duration,
) -> Result<Vec<u8>, RpcError> {
    let deadline = Instant::now() + patience;
    let mut xid_bytes = [0_u8; 4];

    getrandom::fill(&mut xid_bytes).map_err(|source| RpcError::NoChance { source })?;

    let xid = u32::from_be_bytes(xid_bytes);
    let mut stream = TcpStream::connect_timeout(&address, left(deadline)?).map_err(mapped_io)?;

    send_record(&mut stream, &encoded_call(xid, call, args), deadline)?;

    let reply = receive_record(&mut stream, deadline)?;

    parse_reply(&reply, xid)
}

fn encoded_call(xid: u32, call: RpcCall, args: &[u8]) -> Vec<u8> {
    let mut out = XdrWriter::default();

    out.u32(xid);
    out.u32(CALL);
    out.u32(RPC_VERSION);
    out.u32(call.program);
    out.u32(call.version);
    out.u32(call.procedure);

    match call.auth {
        Auth::None => {
            out.u32(AUTH_NONE);
            out.u32(0);
        }

        Auth::Sys { uid, gid } => {
            let mut body = XdrWriter::default();

            body.u32(0);
            body.string("");
            body.u32(uid);
            body.u32(gid);
            body.u32(0);

            out.u32(AUTH_SYS);
            out.bytes(&body.into_bytes());
        }
    }

    out.u32(AUTH_NONE);
    out.u32(0);

    let mut message = out.into_bytes();

    message.extend_from_slice(args);
    message
}

fn send_record(stream: &mut TcpStream, payload: &[u8], deadline: Instant) -> Result<(), RpcError> {
    if payload.len() > MAX_MESSAGE {
        return Err(RpcError::TooLarge {
            size: payload.len(),
        });
    }

    stream
        .set_write_timeout(Some(left(deadline)?))
        .map_err(mapped_io)?;

    let header = LAST_FRAGMENT | (payload.len() as u32);

    stream
        .write_all(&header.to_be_bytes())
        .and_then(|()| stream.write_all(payload))
        .and_then(|()| stream.flush())
        .map_err(mapped_io)
}

fn receive_record(stream: &mut TcpStream, deadline: Instant) -> Result<Vec<u8>, RpcError> {
    let mut whole = Vec::new();

    for _ in 0..MAX_FRAGMENTS {
        let mut head = [0_u8; 4];

        read_exact_by(stream, &mut head, deadline)?;

        let mark = u32::from_be_bytes(head);
        let is_last = mark & LAST_FRAGMENT != 0;
        let length = (mark & LENGTH_MASK) as usize;
        let total = whole
            .len()
            .checked_add(length)
            .ok_or(RpcError::TooLarge { size: usize::MAX })?;

        if total > MAX_MESSAGE {
            return Err(RpcError::TooLarge { size: total });
        }

        let start = whole.len();

        whole.resize(total, 0);
        read_exact_by(stream, &mut whole[start..], deadline)?;

        if is_last {
            return Ok(whole);
        }
    }

    Err(RpcError::TooManyFragments)
}

fn read_exact_by(
    stream: &mut TcpStream,
    mut into: &mut [u8],
    deadline: Instant,
) -> Result<(), RpcError> {
    while !into.is_empty() {
        stream
            .set_read_timeout(Some(left(deadline)?))
            .map_err(mapped_io)?;

        match stream.read(into) {
            Ok(0) => return Err(RpcError::Truncated),
            Ok(read) => into = &mut into[read..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(mapped_io(error)),
        }
    }

    Ok(())
}

fn left(deadline: Instant) -> Result<Duration, RpcError> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or(RpcError::TimedOut)
}

fn mapped_io(error: io::Error) -> RpcError {
    match error.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => RpcError::TimedOut,
        io::ErrorKind::UnexpectedEof => RpcError::Truncated,
        _ => RpcError::Io { source: error },
    }
}

fn parse_reply(reply: &[u8], expected_xid: u32) -> Result<Vec<u8>, RpcError> {
    let mut reader = XdrReader::new(reply);

    let xid = reader.u32()?;

    if xid != expected_xid {
        return Err(RpcError::WrongTransaction {
            expected: expected_xid,
            got: xid,
        });
    }

    if reader.u32()? != REPLY {
        return Err(RpcError::BadReply);
    }

    match reader.u32()? {
        MSG_ACCEPTED => {
            let _flavor = reader.u32()?;
            let _verifier = reader.bytes(MAX_VERIFIER)?;

            match reader.u32()? {
                SUCCESS => Ok(reader.rest().to_vec()),
                PROG_UNAVAIL => Err(RpcError::ProgramUnavailable),

                PROG_MISMATCH => {
                    let low = reader.u32()?;
                    let high = reader.u32()?;

                    Err(RpcError::VersionMismatch { low, high })
                }

                PROC_UNAVAIL => Err(RpcError::ProcedureUnavailable),
                GARBAGE_ARGS => Err(RpcError::GarbageArgs),
                SYSTEM_ERR => Err(RpcError::SystemError),
                _ => Err(RpcError::BadReply),
            }
        }

        MSG_DENIED => match reader.u32()? {
            RPC_MISMATCH => Err(RpcError::RpcMismatch),

            AUTH_ERROR => {
                let code = reader.u32()?;

                Err(RpcError::AuthRejected { code })
            }

            _ => Err(RpcError::BadReply),
        },

        _ => Err(RpcError::BadReply),
    }
}

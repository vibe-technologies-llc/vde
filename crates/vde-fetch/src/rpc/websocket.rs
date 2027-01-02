use std::{
    io::{self, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use sha1::{Digest, Sha1};

use super::http::{CannotRead, Wire};

const MOST_MESSAGE: usize = super::http::MOST_BODY;
const MOST_FRAGMENTS: usize = 4096;
const FINAL: u8 = 0x80;
const RESERVED: u8 = 0x70;
const MASKED: u8 = 0x80;

pub const CONTINUES: u8 = 0x0;
pub const TEXT: u8 = 0x1;
pub const BINARY: u8 = 0x2;
pub const CLOSE: u8 = 0x8;
pub const PING: u8 = 0x9;
pub const PONG: u8 = 0xa;

pub const GONE_NORMALLY: u16 = 1000;
pub const PROTOCOL_ERROR: u16 = 1002;
pub const UNSUPPORTED: u16 = 1003;
pub const NOT_UTF8: u16 = 1007;
pub const TOO_BIG: u16 = 1009;

#[derive(Debug, PartialEq, Eq)]
pub enum Heard {
    Message(String),
    Ping(Vec<u8>),
    Closed,
}

#[derive(Debug, thiserror::Error)]
pub enum Broken {
    #[error("the connection failed")]
    Read(#[from] CannotRead),
    #[error("the other end broke the rules of WebSocket")]
    Rules(u16),
}

struct Frame {
    is_final: bool,
    opcode: u8,
    payload: Vec<u8>,
}

#[derive(Default)]
pub struct Gathering {
    begun: Option<(Instant, Vec<u8>, usize)>,
}

pub fn accept_of(key: &str) -> String {
    const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

    let mut hasher = Sha1::new();

    hasher.update(key.as_bytes());
    hasher.update(GUID.as_bytes());
    STANDARD.encode(hasher.finalize())
}

impl Gathering {
    pub fn hears(&mut self, wire: &mut Wire, patience: Duration) -> Result<Heard, Broken> {
        loop {
            if self.begun.is_none() {
                wire.waits_for_a_byte(None)?;
            }

            let until = self
                .begun
                .as_ref()
                .map_or_else(|| Instant::now() + patience, |(until, ..)| *until);
            let frame = frame(wire, until)?;

            match frame.opcode {
                PING => return Ok(Heard::Ping(frame.payload)),
                PONG => {}
                CLOSE => return Ok(Heard::Closed),

                TEXT if self.begun.is_none() => {
                    self.begun = Some((until, frame.payload, 1));
                }

                CONTINUES if self.begun.is_some() => {
                    if let Some((_, held, fragments)) = &mut self.begun {
                        *fragments += 1;

                        if held.len() + frame.payload.len() > MOST_MESSAGE
                            || *fragments > MOST_FRAGMENTS
                        {
                            return Err(Broken::Rules(TOO_BIG));
                        }

                        held.extend_from_slice(&frame.payload);
                    }
                }

                BINARY => return Err(Broken::Rules(UNSUPPORTED)),
                _ => return Err(Broken::Rules(PROTOCOL_ERROR)),
            }

            if frame.is_final
                && matches!(frame.opcode, TEXT | CONTINUES)
                && let Some((_, held, _)) = self.begun.take()
            {
                return String::from_utf8(held)
                    .map(Heard::Message)
                    .map_err(|_| Broken::Rules(NOT_UTF8));
            }
        }
    }
}

fn frame(wire: &mut Wire, until: Instant) -> Result<Frame, Broken> {
    let head = wire.exactly(2, until)?;
    let (first, second) = (head[0], head[1]);
    let opcode = first & 0x0f;
    let is_final = first & FINAL != 0;

    if first & RESERVED != 0 || second & MASKED == 0 {
        return Err(Broken::Rules(PROTOCOL_ERROR));
    }

    let length = match second & 0x7f {
        126 => {
            let bytes = wire.exactly(2, until)?;

            u64::from(u16::from_be_bytes([bytes[0], bytes[1]]))
        }

        127 => {
            let bytes = wire.exactly(8, until)?;
            let mut eight = [0; 8];

            eight.copy_from_slice(&bytes);
            u64::from_be_bytes(eight)
        }

        short => u64::from(short),
    };

    if opcode >= CLOSE && (!is_final || length > 125) {
        return Err(Broken::Rules(PROTOCOL_ERROR));
    }

    let length = usize::try_from(length)
        .ok()
        .filter(|length| *length <= MOST_MESSAGE)
        .ok_or(Broken::Rules(TOO_BIG))?;
    let mask = wire.exactly(4, until)?;
    let mut payload = wire.exactly(length, until)?;

    for (place, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[place % 4];
    }

    Ok(Frame {
        is_final,
        opcode,
        payload,
    })
}

pub fn says(mut stream: &TcpStream, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut frame = vec![FINAL | opcode];

    match payload.len() {
        short @ 0..126 => frame.push(short as u8),

        middle @ 126..=0xffff => {
            frame.push(126);
            frame.extend_from_slice(&(middle as u16).to_be_bytes());
        }

        long => {
            frame.push(127);
            frame.extend_from_slice(&(long as u64).to_be_bytes());
        }
    }

    frame.extend_from_slice(payload);
    stream.write_all(&frame)
}

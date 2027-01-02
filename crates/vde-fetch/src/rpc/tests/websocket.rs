use std::{
    io::{Read, Write},
    net::TcpStream,
    time::SystemTime,
};

use serde_json::{Value, json};

use super::wire::{Reply, Served};
use crate::{
    fetches::Stand,
    made_up::{failed, row},
    rpc::websocket::{CLOSE, CONTINUES, PING, PONG, TEXT, accept_of},
};

const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";

struct Socket(TcpStream);

impl Socket {
    fn opened(served: &Served, origin: Option<&str>) -> Result<Self, Reply> {
        let mut stream = served.connects();
        let origin = origin.map_or_else(String::new, |origin| format!("Origin: {origin}\r\n"));

        write!(
            stream,
            "GET /jsonrpc HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {KEY}\r\nSec-WebSocket-Version: 13\r\n{origin}\r\n",
            served.host()
        )
        .unwrap();

        let reply = Reply::read(&mut stream);

        if reply.status != 101 {
            return Err(reply);
        }

        assert!(
            reply
                .head
                .contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n")
        );
        Ok(Self(stream))
    }

    fn sends(&mut self, first: u8, payload: &[u8]) {
        let mask = [7, 11, 13, 17];
        let mut frame = vec![first, 0x80];

        match payload.len() {
            short @ 0..126 => frame[1] |= short as u8,

            long => {
                frame[1] |= 126;
                frame.extend_from_slice(&(long as u16).to_be_bytes());
            }
        }

        frame.extend_from_slice(&mask);
        frame.extend(
            payload
                .iter()
                .enumerate()
                .map(|(at, byte)| byte ^ mask[at % 4]),
        );
        self.0.write_all(&frame).unwrap();
    }

    fn hears(&mut self) -> (u8, Vec<u8>) {
        let mut head = [0; 2];

        self.0.read_exact(&mut head).unwrap();

        let length = match head[1] {
            126 => {
                let mut bytes = [0; 2];

                self.0.read_exact(&mut bytes).unwrap();
                usize::from(u16::from_be_bytes(bytes))
            }

            short => usize::from(short),
        };
        let mut payload = vec![0; length];

        self.0.read_exact(&mut payload).unwrap();
        (head[0] & 0x0f, payload)
    }

    fn hears_json(&mut self) -> Value {
        let (opcode, payload) = self.hears();

        assert_eq!(opcode, TEXT, "{payload:?}");
        serde_json::from_slice(&payload).unwrap()
    }

    fn call(&mut self, served: &Served, method: &str) -> Value {
        let call =
            json!({ "jsonrpc": "2.0", "id": method, "method": method, "params": [served.token()] });

        self.sends(0x80 | TEXT, call.to_string().as_bytes());
        self.hears_json()
    }

    fn is_told(&mut self, method: &str, gid: u64) {
        assert_eq!(
            self.hears_json(),
            json!({
                "jsonrpc": "2.0",
                "method": method,
                "params": [{ "gid": format!("2089b05e0000{gid:02x}{gid:02x}") }],
            })
        );
    }
}

#[test]
fn a_message_in_pieces_with_a_ping_between_them_is_answered_whole() {
    let served = Served::new("fragments");
    let mut socket = Socket::opened(&served, Some("moz-extension://abc"))
        .ok()
        .unwrap();
    let call =
        json!({ "id": 7, "method": "aria2.getVersion", "params": [served.token()] }).to_string();
    let (first, rest) = call.as_bytes().split_at(11);
    let (second, third) = rest.split_at(5);

    socket.sends(TEXT, first);
    socket.sends(0x80 | PING, b"there?");

    assert_eq!(socket.hears(), (PONG, b"there?".to_vec()));

    socket.sends(CONTINUES, second);
    socket.sends(0x80 | CONTINUES, third);

    assert_eq!(socket.hears_json()["result"]["version"], "1.37.0");

    socket.sends(0x80 | CLOSE, &1000_u16.to_be_bytes());

    assert_eq!(socket.hears(), (CLOSE, 1000_u16.to_be_bytes().to_vec()));
    assert_eq!(accept_of(KEY), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
}

#[test]
fn every_notification_is_sent_over_the_socket() {
    let served = Served::new("notices");
    let mut socket = Socket::opened(&served, None).ok().unwrap();

    assert_eq!(
        socket.call(&served, "aria2.tellActive")["result"],
        json!([])
    );

    served.has(vec![row(1, "a", Stand::Downloading)]);
    socket.is_told("aria2.onDownloadStart", 1);

    served.has(vec![row(1, "a", Stand::Paused)]);
    socket.is_told("aria2.onDownloadPause", 1);

    served.has(vec![row(1, "a", Stand::Downloading)]);
    socket.is_told("aria2.onDownloadStart", 1);

    served.has(vec![row(
        1,
        "a",
        Stand::Finished {
            at: SystemTime::now(),
        },
    )]);
    socket.is_told("aria2.onDownloadComplete", 1);

    served.has(vec![
        row(
            1,
            "a",
            Stand::Finished {
                at: SystemTime::now(),
            },
        ),
        row(2, "b", Stand::Downloading),
    ]);
    socket.is_told("aria2.onDownloadStart", 2);
    served.has(vec![row(2, "b", failed("Server error", ""))]);
    socket.is_told("aria2.onDownloadError", 2);

    served.has(vec![
        row(2, "b", failed("Server error", "")),
        row(3, "c", Stand::Downloading),
    ]);
    socket.is_told("aria2.onDownloadStart", 3);
    served.has(vec![]);
    socket.is_told("aria2.onDownloadStop", 3);

    served.has(vec![row(4, "d", Stand::Downloading)]);
    socket.is_told("aria2.onDownloadStart", 4);
    served.has(vec![row(4, "d", Stand::Sharing)]);
    socket.is_told("aria2.onBtDownloadComplete", 4);
}

#[test]
fn a_web_page_gets_no_socket_and_a_socket_without_the_secret_does_nothing() {
    let served = Served::new("socket-origin");

    for origin in ["http://evil.example", "null"] {
        let refused = Socket::opened(&served, Some(origin)).err().unwrap();

        assert_eq!(refused.status, 403);
        assert!(refused.allows().is_none());
    }

    let mut socket = Socket::opened(&served, None).ok().unwrap();

    socket.sends(0x80 | TEXT, br#"{"id":1,"method":"aria2.getVersion"}"#);

    assert_eq!(socket.hears_json()["error"]["message"], "Unauthorized");
}

#[test]
fn a_frame_that_breaks_the_rules_ends_that_socket_alone() {
    let served = Served::new("rules");

    for (first, payload, code) in [
        (0x80 | 0x2, &b"binary"[..], 1003),
        (0x80 | CONTINUES, b"never begun", 1002),
        (0x80 | TEXT, b"\xff", 1007),
        (0xc0 | TEXT, b"reserved", 1002),
    ] {
        let mut socket = Socket::opened(&served, None).ok().unwrap();

        socket.sends(first, payload);

        assert_eq!(socket.hears(), (CLOSE, u16::to_be_bytes(code).to_vec()));
    }

    let mut unmasked = Socket::opened(&served, None).ok().unwrap();

    unmasked.0.write_all(&[0x81, 1, b'a']).unwrap();

    assert_eq!(unmasked.hears(), (CLOSE, 1002_u16.to_be_bytes().to_vec()));

    let mut huge = Socket::opened(&served, None).ok().unwrap();

    huge.0
        .write_all(&[0x81, 0xff, 0x7f, 0, 0, 0, 0, 0, 0, 0])
        .unwrap();

    assert_eq!(huge.hears(), (CLOSE, 1009_u16.to_be_bytes().to_vec()));

    let mut still = Socket::opened(&served, None).ok().unwrap();

    assert!(still.call(&served, "aria2.getVersion")["result"].is_object());
}

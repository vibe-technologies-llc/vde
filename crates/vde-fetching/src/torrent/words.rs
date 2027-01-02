use std::io;

use super::{
    bencode::{Value, Writer},
    board::Block,
    merkle::Sum,
    pipe::Reader,
};

pub(crate) const INFO_PART: usize = 16 * 1024;
pub(crate) const OUR_INFO: u8 = 1;
pub(crate) const OUR_PEOPLE: u8 = 2;
pub(crate) const PIECE_HEAD: usize = 9;
const LONGEST: usize = 2 * 1024 * 1024;
const HASH_ASK: usize = size_of::<Sum>() + 4 * 4;
const HASH_REQUEST: u8 = 21;
const HASHES: u8 = 22;
const HASH_REJECT: u8 = 23;

pub(crate) enum Word {
    Silence,
    Choke,
    Unchoke,
    Interested,
    NotInterested,
    Have(u32),
    Bits(Vec<u8>),
    Request(Block, u32),
    Piece(Block, usize),
    Cancel(Block),
    Reject(Block),
    Extended(u8, Vec<u8>),
    HashRequest(HashAsk),
    Hashes(HashAsk, Vec<Sum>),
    HashReject(HashAsk),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HashAsk {
    pub(crate) root: Sum,
    pub(crate) base: u32,
    pub(crate) index: u32,
    pub(crate) count: u32,
    pub(crate) proofs: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ways {
    pub(crate) info: Option<u8>,
    pub(crate) people: Option<u8>,
    pub(crate) info_size: Option<usize>,
    pub(crate) most_requests: Option<usize>,
    pub(crate) port: Option<u16>,
    pub(crate) program: Option<String>,
}

impl Word {
    pub(crate) async fn hear(reader: &mut Reader) -> io::Result<Self> {
        let length = number(reader.need(4).await?, 0) as usize;

        reader.used(4);

        if length == 0 {
            return Ok(Self::Silence);
        }

        if length > LONGEST {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let message = reader.need(length).await?;
        let rest = &message[1..];
        let block = || (number(rest, 0), number(rest, 4));

        let word = match (message[0], rest.len()) {
            (0, 0) => Self::Choke,
            (1, 0) => Self::Unchoke,
            (2, 0) => Self::Interested,
            (3, 0) => Self::NotInterested,
            (4, 4) => Self::Have(number(rest, 0)),
            (5, _) => Self::Bits(rest.to_vec()),
            (6, 12) => Self::Request(block(), number(rest, 8)),
            (7, 9..) => return Ok(Self::Piece(block(), length - PIECE_HEAD)),
            (8, 12) => Self::Cancel(block()),
            (16, 12) => Self::Reject(block()),
            (20, 1..) => Self::Extended(rest[0], rest[1..].to_vec()),
            (HASH_REQUEST, HASH_ASK) => Self::HashRequest(HashAsk::read(rest)),
            (HASH_REJECT, HASH_ASK) => Self::HashReject(HashAsk::read(rest)),

            (HASHES, HASH_ASK..) if rest[HASH_ASK..].as_chunks::<32>().1.is_empty() => {
                Self::Hashes(HashAsk::read(rest), rest[HASH_ASK..].as_chunks().0.to_vec())
            }

            (0..=8 | 20..=23, _) => return Err(io::ErrorKind::InvalidData.into()),
            _ => Self::Unknown,
        };

        reader.used(length);

        Ok(word)
    }
}

impl HashAsk {
    fn read(bytes: &[u8]) -> Self {
        let numbers = size_of::<Sum>();

        Self {
            root: std::array::from_fn(|place| bytes[place]),
            base: number(bytes, numbers),
            index: number(bytes, numbers + 4),
            count: number(bytes, numbers + 8),
            proofs: number(bytes, numbers + 12),
        }
    }

    pub(crate) fn uncles(&self) -> u32 {
        self.proofs
            .saturating_add(1)
            .saturating_sub(self.count.trailing_zeros())
    }

    pub(crate) fn asked(&self) -> Vec<u8> {
        self.written(HASH_REQUEST, &[])
    }

    pub(crate) fn rejected(&self) -> Vec<u8> {
        self.written(HASH_REJECT, &[])
    }

    pub(crate) fn answered(&self, sums: &[Sum]) -> Vec<u8> {
        self.written(HASHES, sums)
    }

    fn written(&self, kind: u8, sums: &[Sum]) -> Vec<u8> {
        let length = 1 + HASH_ASK + size_of_val(sums);
        let mut message = Vec::with_capacity(4 + length);

        message.extend_from_slice(&(length as u32).to_be_bytes());
        message.push(kind);
        message.extend_from_slice(&self.root);

        for number in [self.base, self.index, self.count, self.proofs] {
            message.extend_from_slice(&number.to_be_bytes());
        }

        message.extend_from_slice(sums.as_flattened());
        message
    }
}

impl Ways {
    pub(crate) fn read(bytes: &[u8]) -> Option<Self> {
        let value = Value::read_first(bytes)?.0;
        let way = |name: &str| {
            value
                .get("m")?
                .get(name)?
                .amount()
                .and_then(|way| u8::try_from(way).ok())
                .filter(|way| *way != 0)
        };
        let amount = |name: &str| value.get(name).and_then(Value::amount);

        Some(Self {
            info: way("ut_metadata"),
            people: way("ut_pex"),
            info_size: amount("metadata_size").and_then(|size| usize::try_from(size).ok()),
            most_requests: amount("reqq").and_then(|most| usize::try_from(most).ok()),
            port: amount("p").and_then(|port| u16::try_from(port).ok()),
            program: value.get("v").and_then(Value::text).map(str::to_owned),
        })
    }

    pub(crate) fn ours(
        info_size: Option<usize>,
        port: Option<u16>,
        shares_people: bool,
    ) -> Vec<u8> {
        let mut writer = Writer::default();

        writer
            .table()
            .text("m")
            .table()
            .text("ut_metadata")
            .number(OUR_INFO.into());

        if shares_people {
            writer.text("ut_pex").number(OUR_PEOPLE.into());
        }

        writer.end();

        if let Some(size) = info_size {
            writer.text("metadata_size").number(size as i64);
        }

        if let Some(port) = port {
            writer.text("p").number(port.into());
        }

        writer.text("reqq").number(500).end();

        extended(0, &writer.0)
    }
}

pub(crate) fn plain(kind: u8) -> Vec<u8> {
    vec![0, 0, 0, 1, kind]
}

pub(crate) fn have(piece: u32) -> Vec<u8> {
    let mut message = vec![0, 0, 0, 5, 4];

    message.extend_from_slice(&piece.to_be_bytes());
    message
}

pub(crate) fn bits(bytes: &[u8]) -> Vec<u8> {
    let mut message = (bytes.len() as u32 + 1).to_be_bytes().to_vec();

    message.push(5);
    message.extend_from_slice(bytes);
    message
}

pub(crate) fn push_request(onto: &mut Vec<u8>, kind: u8, (piece, begin): Block, length: u32) {
    onto.extend_from_slice(&[0, 0, 0, 13, kind]);

    for number in [piece, begin, length] {
        onto.extend_from_slice(&number.to_be_bytes());
    }
}

pub(crate) fn extended(way: u8, body: &[u8]) -> Vec<u8> {
    let mut message = (body.len() as u32 + 2).to_be_bytes().to_vec();

    message.extend_from_slice(&[20, way]);
    message.extend_from_slice(body);
    message
}

pub(crate) fn info_message(
    way: u8,
    kind: i64,
    part: usize,
    whole: Option<(usize, &[u8])>,
) -> Vec<u8> {
    let mut writer = Writer::default();

    writer
        .table()
        .text("msg_type")
        .number(kind)
        .text("piece")
        .number(part as i64);

    if let Some((size, _)) = whole {
        writer.text("total_size").number(size as i64);
    }

    writer.end();

    if let Some((_, bytes)) = whole {
        writer.0.extend_from_slice(bytes);
    }

    extended(way, &writer.0)
}

fn number(bytes: &[u8], from: usize) -> u32 {
    bytes[from..from + 4]
        .iter()
        .fold(0, |number, byte| (number << 8) | u32::from(*byte))
}

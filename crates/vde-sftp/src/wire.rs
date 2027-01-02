use std::io::{self, Read};

pub const LONGEST_PACKET: usize = 1 << 20;
pub const VERSION: u32 = 3;

const SIZE: u32 = 0x1;
const OWNER: u32 = 0x2;
const PERMISSIONS: u32 = 0x4;
const TIMES: u32 = 0x8;
const MORE: u32 = 0x8000_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Init = 1,
    Open = 3,
    Close = 4,
    Read = 5,
    Write = 6,
    Lstat = 7,
    Fstat = 8,
    Setstat = 9,
    Fsetstat = 10,
    Opendir = 11,
    Readdir = 12,
    Remove = 13,
    Mkdir = 14,
    Rmdir = 15,
    Realpath = 16,
    Stat = 17,
    Rename = 18,
    Readlink = 19,
    Symlink = 20,
    Extended = 200,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Garbled {
    #[error("a packet ends before what it tells of does")]
    Short,
    #[error("a packet says it is {length} bytes long")]
    Length { length: usize },
    #[error("a packet of the unknown kind {kind}")]
    Unknown { kind: u8 },
    #[error("a handle of {length} bytes")]
    Handle { length: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Eof,
    NoSuchFile,
    PermissionDenied,
    Failure,
    Unsupported,
    Other(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attrs {
    pub size: Option<u64>,
    pub owner: Option<(u32, u32)>,
    pub permissions: Option<u32>,
    pub times: Option<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub name: Vec<u8>,
    pub attrs: Attrs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Status(Status),
    Handle(Vec<u8>),
    Data(Vec<u8>),
    Names(Vec<Named>),
    Attrs(Attrs),
    Extended(Vec<u8>),
}

#[derive(Debug)]
pub struct Request {
    bytes: Vec<u8>,
}

#[derive(Debug)]
pub struct Parts<'a> {
    left: &'a [u8],
}

impl Status {
    const fn of(code: u32) -> Self {
        match code {
            0 => Self::Ok,
            1 => Self::Eof,
            2 => Self::NoSuchFile,
            3 => Self::PermissionDenied,
            4 => Self::Failure,
            8 => Self::Unsupported,
            other => Self::Other(other),
        }
    }
}

impl Request {
    pub fn new(kind: Kind) -> Self {
        let mut bytes = Vec::with_capacity(64);

        bytes.extend_from_slice(&[0; 4]);
        bytes.push(kind as u8);
        bytes.extend_from_slice(&[0; 4]);

        Self { bytes }
    }

    pub fn number(mut self, number: u32) -> Self {
        self.bytes.extend_from_slice(&number.to_be_bytes());
        self
    }

    pub fn long(mut self, number: u64) -> Self {
        self.bytes.extend_from_slice(&number.to_be_bytes());
        self
    }

    pub fn string(mut self, string: &[u8]) -> Self {
        self.bytes
            .extend_from_slice(&(string.len() as u32).to_be_bytes());
        self.bytes.extend_from_slice(string);
        self
    }

    pub fn attrs(mut self, attrs: Attrs) -> Self {
        let flags = [
            (attrs.size.is_some(), SIZE),
            (attrs.owner.is_some(), OWNER),
            (attrs.permissions.is_some(), PERMISSIONS),
            (attrs.times.is_some(), TIMES),
        ]
        .into_iter()
        .filter_map(|(is_told, flag)| is_told.then_some(flag))
        .fold(0, |flags, flag| flags | flag);

        self = self.number(flags);

        if let Some(size) = attrs.size {
            self = self.long(size);
        }

        if let Some((person, group)) = attrs.owner {
            self = self.number(person).number(group);
        }

        if let Some(permissions) = attrs.permissions {
            self = self.number(permissions);
        }

        if let Some((read, changed)) = attrs.times {
            self = self.number(read).number(changed);
        }

        self
    }

    pub fn numbered(mut self, number: u32) -> Vec<u8> {
        let length = (self.bytes.len() - 4) as u32;

        self.bytes[..4].copy_from_slice(&length.to_be_bytes());
        self.bytes[5..9].copy_from_slice(&number.to_be_bytes());
        self.bytes
    }
}

impl<'a> Parts<'a> {
    pub const fn of(bytes: &'a [u8]) -> Self {
        Self { left: bytes }
    }

    pub const fn is_empty(&self) -> bool {
        self.left.is_empty()
    }

    pub fn number(&mut self) -> Result<u32, Garbled> {
        let (number, left) = self.left.split_first_chunk().ok_or(Garbled::Short)?;

        self.left = left;
        Ok(u32::from_be_bytes(*number))
    }

    pub fn long(&mut self) -> Result<u64, Garbled> {
        let (number, left) = self.left.split_first_chunk().ok_or(Garbled::Short)?;

        self.left = left;
        Ok(u64::from_be_bytes(*number))
    }

    pub fn string(&mut self) -> Result<&'a [u8], Garbled> {
        let length = self.number()? as usize;
        let (string, left) = self.left.split_at_checked(length).ok_or(Garbled::Short)?;

        self.left = left;
        Ok(string)
    }

    fn attrs(&mut self) -> Result<Attrs, Garbled> {
        let flags = self.number()?;
        let mut attrs = Attrs::default();

        if flags & SIZE != 0 {
            attrs.size = Some(self.long()?);
        }

        if flags & OWNER != 0 {
            attrs.owner = Some((self.number()?, self.number()?));
        }

        if flags & PERMISSIONS != 0 {
            attrs.permissions = Some(self.number()?);
        }

        if flags & TIMES != 0 {
            attrs.times = Some((self.number()?, self.number()?));
        }

        if flags & MORE != 0 {
            for _ in 0..self.number()? {
                self.string()?;
                self.string()?;
            }
        }

        Ok(attrs)
    }

    fn names(&mut self) -> Result<Vec<Named>, Garbled> {
        let mut names = Vec::new();

        for _ in 0..self.number()? {
            let name = self.string()?.to_vec();

            self.string()?;

            names.push(Named {
                name,
                attrs: self.attrs()?,
            });
        }

        Ok(names)
    }
}

pub fn packet(from: &mut impl Read) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0; 5];

    from.read_exact(&mut head)?;

    let [first, second, third, fourth, kind] = head;

    let length = u32::from_be_bytes([first, second, third, fourth]) as usize;

    if length == 0 || length > LONGEST_PACKET {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            Garbled::Length { length },
        ));
    }

    let mut body = vec![0; length - 1];

    from.read_exact(&mut body)?;
    Ok((kind, body))
}

pub fn reply(kind: u8, mut body: Vec<u8>) -> Result<(u32, Reply), Garbled> {
    const STATUS: u8 = 101;
    const HANDLE: u8 = 102;
    const DATA: u8 = 103;
    const NAME: u8 = 104;
    const ATTRS: u8 = 105;
    const EXTENDED_REPLY: u8 = 201;
    const LONGEST_HANDLE: usize = 256;

    let mut parts = Parts::of(&body);

    let number = parts.number()?;

    let reply = match kind {
        STATUS => Reply::Status(Status::of(parts.number()?)),

        HANDLE => {
            let handle = parts.string()?;

            if handle.len() > LONGEST_HANDLE {
                return Err(Garbled::Handle {
                    length: handle.len(),
                });
            }

            Reply::Handle(handle.to_vec())
        }

        DATA => {
            let length = parts.string()?.len();

            body.drain(..8);
            body.truncate(length);
            Reply::Data(body)
        }

        NAME => Reply::Names(parts.names()?),
        ATTRS => Reply::Attrs(parts.attrs()?),

        EXTENDED_REPLY => {
            body.drain(..4);
            Reply::Extended(body)
        }

        kind => return Err(Garbled::Unknown { kind }),
    };

    Ok((number, reply))
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::{Attrs, Garbled, Kind, Named, Parts, Reply, Request, Status, packet, reply};

    fn answer(number: u32) -> Request {
        Request::new(Kind::Init).number(number)
    }

    fn body_of(request: Request) -> Vec<u8> {
        request.numbered(7)[9..].to_vec()
    }

    #[test]
    fn a_request_says_how_long_it_is_and_carries_its_number() {
        let bytes = Request::new(Kind::Lstat)
            .string(b"/a")
            .numbered(0x0102_0304);

        assert_eq!(bytes, [0, 0, 0, 11, 7, 1, 2, 3, 4, 0, 0, 0, 2, b'/', b'a']);
    }

    #[test]
    fn what_is_told_of_a_file_is_read_as_it_was_written() {
        let attrs = Attrs {
            size: Some(1 << 40),
            owner: Some((1, 2)),
            permissions: Some(0o100_644),
            times: Some((3, 4)),
        };
        let written = body_of(Request::new(Kind::Init).attrs(attrs));

        assert_eq!(Parts::of(&written).attrs(), Ok(attrs));
    }

    #[test]
    fn a_packet_longer_than_any_answer_is_refused_before_room_is_made_for_it() {
        for length in [0_u32, 1 << 30, u32::MAX] {
            let mut bytes = length.to_be_bytes().to_vec();

            bytes.push(101);

            let refused = packet(&mut bytes.as_slice()).unwrap_err();

            assert_eq!(refused.kind(), io::ErrorKind::InvalidData, "{length}");
        }
    }

    #[test]
    fn counts_and_lengths_that_are_not_borne_out_are_refused() {
        let many_names = body_of(answer(u32::MAX));
        let long_name = body_of(answer(1).number(u32::MAX));
        let many_more = body_of(
            answer(1)
                .string(b"a")
                .string(b"a")
                .number(0x8000_0000)
                .number(u32::MAX),
        );
        let long_data = body_of(answer(1000));
        let long_handle = body_of(Request::new(Kind::Init).string(&[b'h'; 257]));

        for names in [many_names, long_name, many_more] {
            assert_eq!(reply(104, numbered(names)), Err(Garbled::Short));
        }

        assert_eq!(reply(103, numbered(long_data)), Err(Garbled::Short));
        assert_eq!(
            reply(102, numbered(long_handle)),
            Err(Garbled::Handle { length: 257 })
        );
        assert_eq!(
            reply(77, numbered(Vec::new())),
            Err(Garbled::Unknown { kind: 77 })
        );
        assert_eq!(reply(101, vec![0, 0]), Err(Garbled::Short));
    }

    fn numbered(mut rest: Vec<u8>) -> Vec<u8> {
        rest.splice(0..0, 9_u32.to_be_bytes());
        rest
    }

    #[test]
    fn each_kind_of_answer_is_read() {
        let names = body_of(answer(1).string(b"a").string(b"long a").number(1).long(5));
        let data = body_of(Request::new(Kind::Init).string(b"held"));
        let status = body_of(answer(3).string(b"no").string(b""));

        assert_eq!(
            reply(104, numbered(names)),
            Ok((
                9,
                Reply::Names(vec![Named {
                    name: b"a".to_vec(),
                    attrs: Attrs {
                        size: Some(5),
                        ..Attrs::default()
                    },
                }])
            ))
        );
        assert_eq!(
            reply(103, numbered(data)),
            Ok((9, Reply::Data(b"held".to_vec())))
        );
        assert_eq!(
            reply(101, numbered(status)),
            Ok((9, Reply::Status(Status::PermissionDenied)))
        );
    }
}

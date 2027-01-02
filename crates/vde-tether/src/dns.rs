use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

pub const LONGEST: usize = 9000;
const MOST_RECORDS: u16 = 128;
const MOST_NAME: usize = 255;
const MOST_LABEL: usize = 63;
const MOST_JUMPS: usize = 32;

const IS_AN_ANSWER: u16 = 0x8000;
const IS_THE_LAST_WORD: u16 = 0x0400;
const INTERNET: u16 = 1;
const ANY_CLASS: u16 = 255;
const FLAG_OF_A_CLASS: u16 = 0x8000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    Address4,
    Pointer,
    Text,
    Address6,
    Service,
    Anything,
    Other(u16),
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct Name(Vec<Box<[u8]>>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub name: Name,
    pub wanted: Wanted,
    pub answers_to_one: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Address(IpAddr),
    Pointer(Name),
    Service { port: u16, host: Name },
    Empty,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: Name,
    pub data: Data,
    pub lives: u32,
    pub is_the_only_one: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packet {
    pub id: u16,
    pub is_an_answer: bool,
    pub questions: Vec<Question>,
    pub records: Vec<Record>,
}

impl Name {
    pub fn new(written: &str) -> Self {
        Self(
            written
                .split('.')
                .filter(|label| !label.is_empty())
                .map(|label| label.as_bytes()[..label.len().min(MOST_LABEL)].into())
                .collect(),
        )
    }

    pub fn below(label: &str, above: &Self) -> Self {
        let mut labels = vec![label.as_bytes()[..label.len().min(MOST_LABEL)].into()];

        labels.extend_from_slice(&above.0);
        Self(labels)
    }

    pub fn first_label(&self) -> Option<&str> {
        str::from_utf8(self.0.first()?).ok()
    }

    pub fn is(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .zip(&other.0)
                .all(|(one, two)| one.eq_ignore_ascii_case(two))
    }

    pub fn is_below(&self, above: &Self) -> bool {
        self.0.len() == above.0.len() + 1
            && self.0[1..]
                .iter()
                .zip(&above.0)
                .all(|(one, two)| one.eq_ignore_ascii_case(two))
    }

    fn write(&self, out: &mut Vec<u8>) {
        for label in &self.0 {
            out.push(label.len() as u8);
            out.extend_from_slice(label);
        }

        out.push(0);
    }
}

impl fmt::Display for Name {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|label| write!(formatter, "{}.", String::from_utf8_lossy(label)))
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl Wanted {
    const fn coded(code: u16) -> Self {
        match code {
            1 => Self::Address4,
            12 => Self::Pointer,
            16 => Self::Text,
            28 => Self::Address6,
            33 => Self::Service,
            255 => Self::Anything,
            other => Self::Other(other),
        }
    }

    const fn code(self) -> u16 {
        match self {
            Self::Address4 => 1,
            Self::Pointer => 12,
            Self::Text => 16,
            Self::Address6 => 28,
            Self::Service => 33,
            Self::Anything => 255,
            Self::Other(other) => other,
        }
    }
}

impl Record {
    pub const fn kind(&self) -> Wanted {
        match self.data {
            Data::Address(IpAddr::V4(_)) => Wanted::Address4,
            Data::Address(IpAddr::V6(_)) => Wanted::Address6,
            Data::Pointer(_) => Wanted::Pointer,
            Data::Service { .. } => Wanted::Service,
            Data::Empty => Wanted::Text,
            Data::Other => Wanted::Other(0),
        }
    }

    pub fn answers(&self, question: &Question) -> bool {
        (question.wanted == Wanted::Anything || question.wanted == self.kind())
            && question.name.is(&self.name)
    }

    fn write(&self, out: &mut Vec<u8>) {
        let class = if self.is_the_only_one {
            INTERNET | FLAG_OF_A_CLASS
        } else {
            INTERNET
        };
        let mut data = Vec::new();

        match &self.data {
            Data::Address(IpAddr::V4(address)) => data.extend(address.octets()),
            Data::Address(IpAddr::V6(address)) => data.extend(address.octets()),
            Data::Pointer(name) => name.write(&mut data),

            Data::Service { port, host } => {
                data.extend([0; 4]);
                data.extend(port.to_be_bytes());
                host.write(&mut data);
            }

            Data::Empty => data.push(0),
            Data::Other => {}
        }

        self.name.write(out);
        out.extend(self.kind().code().to_be_bytes());
        out.extend(class.to_be_bytes());
        out.extend(self.lives.to_be_bytes());
        out.extend((data.len() as u16).to_be_bytes());
        out.extend(data);
    }
}

impl Packet {
    pub fn written(&self) -> Vec<u8> {
        let flags = if self.is_an_answer {
            IS_AN_ANSWER | IS_THE_LAST_WORD
        } else {
            0
        };
        let mut out = Vec::new();

        for number in [
            self.id,
            flags,
            self.questions.len() as u16,
            self.records.len() as u16,
            0,
            0,
        ] {
            out.extend(number.to_be_bytes());
        }

        for question in &self.questions {
            let class = if question.answers_to_one {
                INTERNET | FLAG_OF_A_CLASS
            } else {
                INTERNET
            };

            question.name.write(&mut out);
            out.extend(question.wanted.code().to_be_bytes());
            out.extend(class.to_be_bytes());
        }

        for record in &self.records {
            record.write(&mut out);
        }

        out
    }

    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut at = At { bytes, at: 0 };

        let id = at.short()?;
        let flags = at.short()?;
        let questions = at.short()?;
        let records = [at.short()?, at.short()?, at.short()?];

        let records = records
            .into_iter()
            .try_fold(0_u16, u16::checked_add)
            .filter(|records| *records <= MOST_RECORDS)?;

        if questions > MOST_RECORDS {
            return None;
        }

        let mut packet = Self {
            id,
            is_an_answer: flags & IS_AN_ANSWER != 0,
            ..Self::default()
        };

        for _ in 0..questions {
            let name = at.name()?;
            let wanted = Wanted::coded(at.short()?);
            let class = at.short()?;

            if matches!(class & !FLAG_OF_A_CLASS, INTERNET | ANY_CLASS) {
                packet.questions.push(Question {
                    name,
                    wanted,
                    answers_to_one: class & FLAG_OF_A_CLASS != 0,
                });
            }
        }

        for _ in 0..records {
            packet.records.extend(at.record()?);
        }

        Some(packet)
    }
}

struct At<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl At<'_> {
    fn byte(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.at)?;

        self.at += 1;
        Some(byte)
    }

    fn short(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes([self.byte()?, self.byte()?]))
    }

    fn name(&mut self) -> Option<Name> {
        const IS_A_JUMP: u8 = 0xc0;

        let mut labels = Vec::new();
        let mut length = 0;
        let mut jumps = 0;
        let mut after = None;

        loop {
            let count = self.byte()?;

            if count == 0 {
                break;
            }

            if count & IS_A_JUMP == IS_A_JUMP {
                let to = u16::from_be_bytes([count & !IS_A_JUMP, self.byte()?]);

                after.get_or_insert(self.at);
                jumps += 1;

                if jumps > MOST_JUMPS {
                    return None;
                }

                self.at = to.into();
                continue;
            }

            if usize::from(count) > MOST_LABEL {
                return None;
            }

            let end = self.at + usize::from(count);
            let label = self.bytes.get(self.at..end)?;

            length += label.len() + 1;

            if length > MOST_NAME {
                return None;
            }

            labels.push(label.into());
            self.at = end;
        }

        self.at = after.unwrap_or(self.at);
        Some(Name(labels))
    }

    fn record(&mut self) -> Option<Option<Record>> {
        let name = self.name()?;
        let kind = Wanted::coded(self.short()?);
        let class = self.short()?;
        let lives = u32::from(self.short()?) << 16 | u32::from(self.short()?);
        let length = usize::from(self.short()?);
        let begins = self.at;

        let end = begins + length;
        let bytes = self.bytes.get(begins..end)?;

        let data = match kind {
            Wanted::Address4 => <[u8; 4]>::try_from(bytes).map_or(Data::Other, |octets| {
                Data::Address(Ipv4Addr::from(octets).into())
            }),

            Wanted::Address6 => <[u8; 16]>::try_from(bytes).map_or(Data::Other, |octets| {
                Data::Address(Ipv6Addr::from(octets).into())
            }),

            Wanted::Pointer => Data::Pointer(self.name()?),

            Wanted::Service => {
                self.at += 4;

                Data::Service {
                    port: self.short()?,
                    host: self.name()?,
                }
            }

            Wanted::Text => Data::Empty,
            _ => Data::Other,
        };

        self.at = end;

        if class & !FLAG_OF_A_CLASS != INTERNET || data == Data::Other {
            return Some(None);
        }

        Some(Some(Record {
            name,
            data,
            lives,
            is_the_only_one: class & FLAG_OF_A_CLASS != 0,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{Data, Name, Packet, Question, Record, Wanted};

    fn packet() -> Packet {
        let service = Name::new("_vde-phone._tcp.local");
        let one = Name::below("0a1b", &service);
        let host = Name::new("0a1b.local");

        let record = |name: &Name, data| Record {
            name: name.clone(),
            data,
            lives: 120,
            is_the_only_one: true,
        };

        Packet {
            id: 0,
            is_an_answer: true,
            questions: vec![Question {
                name: service.clone(),
                wanted: Wanted::Pointer,
                answers_to_one: true,
            }],
            records: vec![
                record(&service, Data::Pointer(one.clone())),
                record(
                    &one,
                    Data::Service {
                        port: 23833,
                        host: host.clone(),
                    },
                ),
                record(&one, Data::Empty),
                record(&host, Data::Address(IpAddr::from([10, 0, 0, 2]))),
                record(
                    &host,
                    Data::Address(IpAddr::from([0xfd00, 0, 0, 0, 0, 0, 0, 1])),
                ),
            ],
        }
    }

    #[test]
    fn a_packet_is_read_back_as_it_was_written() {
        assert_eq!(Packet::read(&packet().written()), Some(packet()));
    }

    #[test]
    fn a_packet_cut_off_or_spoilt_anywhere_never_panics() {
        let whole = packet().written();

        for length in 0..whole.len() {
            assert_eq!(Packet::read(&whole[..length]), None, "{length}");
        }

        for at in 0..whole.len() {
            for with in 1..=u8::MAX {
                let mut spoilt = whole.clone();

                spoilt[at] ^= with;

                let _ = Packet::read(&spoilt);
            }
        }
    }

    #[test]
    fn a_name_may_jump_back_and_never_in_circles() {
        let mut jumps = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];

        jumps.extend(b"\x01a\x05local\x00");
        jumps.extend([0, 12, 0, 1, 0, 0, 0, 9, 0, 4]);
        jumps.extend([1, b'b', 0xc0, 14]);

        let read = Packet::read(&jumps).unwrap();

        assert_eq!(read.records[0].data, Data::Pointer(Name::new("b.local")));

        let mut circle = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];

        circle.extend([0xc0, 12, 0, 12, 0, 1]);

        assert_eq!(Packet::read(&circle), None);
    }

    #[test]
    fn names_are_compared_without_their_case() {
        let service = Name::new("_vde-phone._tcp.local");

        assert!(Name::new("_VDE-Phone._tcp.LOCAL.").is(&service));
        assert!(Name::below("x.y", &service).is_below(&service));
        assert!(!service.is_below(&service));
    }
}

use std::sync::atomic::{AtomicU32, Ordering};

use crate::{
    error::{Bound, Error, Garbled},
    limits, text,
};

const END: u8 = 0x03;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    PrintJob,
    CancelJob,
    GetJobs,
    HoldJob,
    ReleaseJob,
    RestartJob,
    PausePrinter,
    ResumePrinter,
    CreatePrinterSubscriptions,
    RenewSubscription,
    CancelSubscription,
    GetNotifications,
    GetPrinters,
    AddModifyPrinter,
    DeletePrinter,
    AddModifyClass,
    DeleteClass,
    AcceptJobs,
    RejectJobs,
    SetDefault,
    GetDevices,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Operation,
    Job,
    Printer,
    Subscription,
    Event,
    Other(u8),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Said<'a> {
    Integer(i32),
    Enum(i32),
    Boolean(bool),
    Text(&'a str),
    Name(&'a str),
    Keyword(&'a str),
    Uri(&'a str),
    Mime(&'a str),
    Source(&'a str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Value {
    Integer(i32),
    Boolean(bool),
    Text(String),
    Collection(Vec<Attribute>),
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Attribute {
    pub(crate) name: String,
    pub(crate) values: Vec<Value>,
}

#[derive(Clone, Debug)]
pub(crate) struct Attributes {
    pub(crate) group: Group,
    pub(crate) all: Vec<Attribute>,
}

#[derive(Clone, Debug)]
pub(crate) struct Answer {
    pub(crate) status: Status,
    pub(crate) groups: Vec<Attributes>,
}

pub(crate) struct Request {
    number: u32,
    bytes: Vec<u8>,
}

struct Reader<'a> {
    left: &'a [u8],
    values: usize,
}

struct Field<'a> {
    tag: u8,
    name: &'a [u8],
    value: &'a [u8],
}

impl Status {
    pub(crate) const FORBIDDEN: Self = Self(0x0401);
    pub(crate) const NOT_AUTHENTICATED: Self = Self(0x0402);
    pub(crate) const NOT_AUTHORIZED: Self = Self(0x0403);
    pub(crate) const NOT_POSSIBLE: Self = Self(0x0404);
    pub(crate) const NOT_FOUND: Self = Self(0x0406);
    pub(crate) const DEVICE_ERROR: Self = Self(0x0504);
    pub(crate) const NOT_ACCEPTING_JOBS: Self = Self(0x0506);

    pub(crate) fn is_good(self) -> bool {
        self.0 < 0x0100
    }
}

impl Operation {
    fn number(self) -> u16 {
        match self {
            Self::PrintJob => 0x0002,
            Self::CancelJob => 0x0008,
            Self::GetJobs => 0x000a,
            Self::HoldJob => 0x000c,
            Self::ReleaseJob => 0x000d,
            Self::RestartJob => 0x000e,
            Self::PausePrinter => 0x0010,
            Self::ResumePrinter => 0x0011,
            Self::CreatePrinterSubscriptions => 0x0016,
            Self::RenewSubscription => 0x001a,
            Self::CancelSubscription => 0x001b,
            Self::GetNotifications => 0x001c,
            Self::GetPrinters => 0x4002,
            Self::AddModifyPrinter => 0x4003,
            Self::DeletePrinter => 0x4004,
            Self::AddModifyClass => 0x4006,
            Self::DeleteClass => 0x4007,
            Self::AcceptJobs => 0x4008,
            Self::RejectJobs => 0x4009,
            Self::SetDefault => 0x400a,
            Self::GetDevices => 0x400b,
        }
    }
}

impl Group {
    fn tag(self) -> u8 {
        match self {
            Self::Operation => 0x01,
            Self::Job => 0x02,
            Self::Printer => 0x04,
            Self::Subscription => 0x06,
            Self::Event => 0x07,
            Self::Other(tag) => tag,
        }
    }

    fn of(tag: u8) -> Self {
        match tag {
            0x01 => Self::Operation,
            0x02 => Self::Job,
            0x04 => Self::Printer,
            0x06 => Self::Subscription,
            0x07 => Self::Event,
            other => Self::Other(other),
        }
    }
}

impl Request {
    pub(crate) fn new(operation: Operation) -> Self {
        static ASKED: AtomicU32 = AtomicU32::new(0);

        let number = (ASKED.fetch_add(1, Ordering::Relaxed) & 0x7fff_fffe) + 1;
        let mut bytes = vec![2, 0];

        bytes.extend_from_slice(&operation.number().to_be_bytes());
        bytes.extend_from_slice(&number.to_be_bytes());

        let mut request = Self { number, bytes };

        request.bytes.push(Group::Operation.tag());
        request.field(0x47, "attributes-charset", b"utf-8");
        request.field(0x48, "attributes-natural-language", b"en");
        request
    }

    pub(crate) fn begin(mut self, group: Group) -> Self {
        self.bytes.push(group.tag());
        self
    }

    pub(crate) fn with(self, name: &str, value: Said<'_>) -> Self {
        self.with_all(name, [value])
    }

    pub(crate) fn with_all<'a>(
        mut self,
        name: &str,
        values: impl IntoIterator<Item = Said<'a>>,
    ) -> Self {
        let mut name = name;

        for value in values {
            match value {
                Said::Integer(number) => self.field(0x21, name, &number.to_be_bytes()),
                Said::Boolean(is_so) => self.field(0x22, name, &[u8::from(is_so)]),
                Said::Enum(number) => self.field(0x23, name, &number.to_be_bytes()),
                Said::Text(words) => self.field(0x41, name, words.as_bytes()),
                Said::Name(words) => self.field(0x42, name, words.as_bytes()),
                Said::Keyword(words) => self.field(0x44, name, words.as_bytes()),
                Said::Uri(words) => self.field(0x45, name, words.as_bytes()),
                Said::Mime(words) => self.field(0x49, name, words.as_bytes()),

                Said::Source(words) => {
                    self.field(0x34, name, b"");
                    self.field(0x4a, "", b"media-source");
                    self.field(0x44, "", words.as_bytes());
                    self.field(0x37, "", b"");
                }
            }

            name = "";
        }

        self
    }

    pub(crate) fn asking_for(self, names: &[&str]) -> Self {
        self.with_all(
            "requested-attributes",
            names.iter().map(|name| Said::Keyword(name)),
        )
    }

    fn field(&mut self, tag: u8, name: &str, value: &[u8]) {
        let value = &value[..value.len().min(usize::from(i16::MAX as u16))];

        self.bytes.push(tag);

        for part in [name.as_bytes(), value] {
            self.bytes
                .extend_from_slice(&(part.len() as u16).to_be_bytes());
            self.bytes.extend_from_slice(part);
        }
    }

    pub(crate) fn number(&self) -> u32 {
        self.number
    }

    pub(crate) fn finished(mut self, document: &[u8]) -> Vec<u8> {
        self.bytes.push(END);
        self.bytes.extend_from_slice(document);
        self.bytes
    }
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], Error> {
        let (taken, left) = self.left.split_at_checked(length).ok_or(Error::CutOff)?;

        self.left = left;

        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }

    fn short(&mut self) -> Result<u16, Error> {
        let taken = self.take(2)?;

        Ok(u16::from_be_bytes([taken[0], taken[1]]))
    }

    fn long(&mut self) -> Result<u32, Error> {
        let taken = self.take(4)?;

        Ok(u32::from_be_bytes([taken[0], taken[1], taken[2], taken[3]]))
    }

    fn sized(&mut self) -> Result<&'a [u8], Error> {
        let length = self.short()?;

        self.take(usize::from(length))
    }

    fn field(&mut self, tag: u8) -> Result<Field<'a>, Error> {
        self.values += 1;

        if self.values > limits::VALUES {
            return Err(Error::TooMuch(Bound::Values));
        }

        Ok(Field {
            tag,
            name: self.sized()?,
            value: self.sized()?,
        })
    }

    fn value(&mut self, field: &Field<'_>, depth: usize) -> Result<Value, Error> {
        if field.tag == 0x34 {
            return self.collection(depth + 1);
        }

        Ok(match (field.tag, field.value) {
            (0x21 | 0x23, &[a, b, c, d]) => Value::Integer(i32::from_be_bytes([a, b, c, d])),
            (0x22, &[is_so]) => Value::Boolean(is_so != 0),
            (0x35 | 0x36, both) => without_its_language(both).map_or(Value::Nothing, words),
            (0x41 | 0x42 | 0x44..=0x49, raw) => words(raw),
            _ => Value::Nothing,
        })
    }

    fn collection(&mut self, depth: usize) -> Result<Value, Error> {
        if depth > limits::DEPTH {
            return Err(Error::TooMuch(Bound::Depth));
        }

        let mut members: Vec<Attribute> = Vec::new();

        loop {
            let tag = self.byte()?;

            if tag < 0x10 {
                return Err(Error::NotUnderstood(Garbled::Structure));
            }

            let field = self.field(tag)?;

            match field.tag {
                0x37 => return Ok(Value::Collection(members)),

                0x4a => members.push(Attribute {
                    name: text::clean_bytes(field.value),
                    values: Vec::new(),
                }),

                _ => {
                    let value = self.value(&field, depth)?;

                    members
                        .last_mut()
                        .ok_or(Error::NotUnderstood(Garbled::Structure))?
                        .values
                        .push(value);
                }
            }
        }
    }
}

fn words(raw: &[u8]) -> Value {
    Value::Text(text::clean_bytes(raw))
}

fn without_its_language(both: &[u8]) -> Option<&[u8]> {
    let (length, rest) = both.split_first_chunk::<2>()?;

    let after = rest.get(usize::from(u16::from_be_bytes(*length))..)?;
    let (length, words) = after.split_first_chunk::<2>()?;

    words.get(..usize::from(u16::from_be_bytes(*length)))
}

pub(crate) fn answer(bytes: &[u8], number: u32) -> Result<Answer, Error> {
    let mut reader = Reader {
        left: bytes,
        values: 0,
    };

    let version = reader.short()?;
    let status = Status(reader.short()?);

    if !matches!(version >> 8, 1 | 2) {
        return Err(Error::NotUnderstood(Garbled::Version));
    }

    if reader.long()? != number {
        return Err(Error::NotUnderstood(Garbled::AnotherAnswer));
    }

    let mut groups: Vec<Attributes> = Vec::new();

    loop {
        let tag = reader.byte()?;

        if tag == END {
            return Ok(Answer { status, groups });
        }

        if tag < 0x10 {
            reader.values += 1;
            groups.push(Attributes {
                group: Group::of(tag),
                all: Vec::new(),
            });

            if reader.values > limits::VALUES {
                return Err(Error::TooMuch(Bound::Values));
            }

            continue;
        }

        if matches!(tag, 0x37 | 0x4a) {
            return Err(Error::NotUnderstood(Garbled::Structure));
        }

        let field = reader.field(tag)?;
        let value = reader.value(&field, 0)?;

        let all = &mut groups
            .last_mut()
            .ok_or(Error::NotUnderstood(Garbled::Structure))?
            .all;

        if field.name.is_empty() {
            all.last_mut()
                .ok_or(Error::NotUnderstood(Garbled::Structure))?
                .values
                .push(value);
        } else {
            all.push(Attribute {
                name: text::clean_bytes(field.name),
                values: vec![value],
            });
        }
    }
}

impl Value {
    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Text(words) => Some(words),
            _ => None,
        }
    }

    pub(crate) fn integer(&self) -> Option<i32> {
        match self {
            Self::Integer(number) => Some(*number),
            _ => None,
        }
    }
}

pub(crate) trait Named {
    fn values(&self, name: &str) -> &[Value];

    fn text(&self, name: &str) -> Option<String> {
        self.values(name)
            .first()?
            .text()
            .filter(|words| !words.is_empty())
            .map(str::to_owned)
    }

    fn texts(&self, name: &str) -> Vec<String> {
        self.values(name)
            .iter()
            .filter_map(|value| value.text().map(str::to_owned))
            .collect()
    }

    fn integer(&self, name: &str) -> Option<i32> {
        self.values(name).first()?.integer()
    }

    fn integers(&self, name: &str) -> Vec<Option<i32>> {
        self.values(name).iter().map(Value::integer).collect()
    }

    fn count(&self, name: &str) -> Option<u32> {
        self.integer(name)
            .and_then(|number| u32::try_from(number).ok())
    }

    fn is_so(&self, name: &str) -> Option<bool> {
        match self.values(name).first()? {
            Value::Boolean(is_so) => Some(*is_so),
            _ => None,
        }
    }
}

impl Named for [Attribute] {
    fn values(&self, name: &str) -> &[Value] {
        self.iter()
            .find(|attribute| attribute.name == name)
            .map_or(&[], |attribute| &attribute.values)
    }
}

impl Answer {
    pub(crate) fn each(&self, group: Group) -> impl Iterator<Item = &[Attribute]> {
        self.groups
            .iter()
            .filter(move |one| one.group == group)
            .map(|one| one.all.as_slice())
    }

    pub(crate) fn first(&self, group: Group) -> &[Attribute] {
        self.each(group).next().unwrap_or(&[])
    }

    pub(crate) fn said(&self) -> String {
        self.first(Group::Operation)
            .text("status-message")
            .unwrap_or_default()
    }
}

use std::{collections::BTreeMap, ops::Range};

const DEEPEST: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Value<'a> {
    Number(i64),
    Bytes(&'a [u8]),
    List(Vec<Value<'a>>),
    Table(BTreeMap<&'a [u8], Value<'a>>, Range<usize>),
}

#[derive(Default)]
pub(crate) struct Writer(pub(crate) Vec<u8>);

struct Reader<'a> {
    all: &'a [u8],
    at: usize,
}

impl<'a> Value<'a> {
    pub(crate) fn read(all: &'a [u8]) -> Option<Self> {
        Self::read_first(all)
            .filter(|(_, used)| *used == all.len())
            .map(|(value, _)| value)
    }

    pub(crate) fn read_first(all: &'a [u8]) -> Option<(Self, usize)> {
        let mut reader = Reader { all, at: 0 };

        let value = reader.value(0)?;

        Some((value, reader.at))
    }

    pub(crate) fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Table(table, _) => table.get(key.as_bytes()),
            _ => None,
        }
    }

    pub(crate) const fn bytes(&self) -> Option<&'a [u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub(crate) fn text(&self) -> Option<&'a str> {
        self.bytes()
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
    }

    pub(crate) const fn number(&self) -> Option<i64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub(crate) fn amount(&self) -> Option<u64> {
        self.number().and_then(|number| u64::try_from(number).ok())
    }

    pub(crate) fn list(&self) -> Option<&[Self]> {
        match self {
            Self::List(list) => Some(list),
            _ => None,
        }
    }

    pub(crate) fn place(&self) -> Option<Range<usize>> {
        match self {
            Self::Table(_, place) => Some(place.clone()),
            _ => None,
        }
    }
}

impl<'a> Reader<'a> {
    fn value(&mut self, depth: usize) -> Option<Value<'a>> {
        if depth > DEEPEST {
            return None;
        }

        match *self.all.get(self.at)? {
            b'i' => {
                self.at += 1;

                let number = self.until(b'e')?;

                std::str::from_utf8(number)
                    .ok()?
                    .parse()
                    .ok()
                    .map(Value::Number)
            }

            b'l' => {
                let mut list = Vec::new();

                self.at += 1;

                while !self.ends()? {
                    list.push(self.value(depth + 1)?);
                }

                Some(Value::List(list))
            }

            b'd' => {
                let start = self.at;
                let mut table = BTreeMap::new();

                self.at += 1;

                while !self.ends()? {
                    let key = self.string()?;
                    let value = self.value(depth + 1)?;

                    table.insert(key, value);
                }

                Some(Value::Table(table, start..self.at))
            }

            _ => self.string().map(Value::Bytes),
        }
    }

    fn ends(&mut self) -> Option<bool> {
        let ends = *self.all.get(self.at)? == b'e';

        self.at += usize::from(ends);

        Some(ends)
    }

    fn until(&mut self, mark: u8) -> Option<&'a [u8]> {
        let rest = &self.all[self.at..];
        let length = rest.iter().take(24).position(|byte| *byte == mark)?;

        self.at += length + 1;

        Some(&rest[..length])
    }

    fn string(&mut self) -> Option<&'a [u8]> {
        let length = self.until(b':')?;

        if !length.iter().all(u8::is_ascii_digit) {
            return None;
        }

        let length: usize = std::str::from_utf8(length).ok()?.parse().ok()?;
        let end = self.at.checked_add(length)?;
        let bytes = self.all.get(self.at..end)?;

        self.at = end;

        Some(bytes)
    }
}

impl Writer {
    pub(crate) fn number(&mut self, number: i64) -> &mut Self {
        self.0.extend_from_slice(format!("i{number}e").as_bytes());
        self
    }

    pub(crate) fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        self.0
            .extend_from_slice(format!("{}:", bytes.len()).as_bytes());
        self.0.extend_from_slice(bytes);
        self
    }

    pub(crate) fn text(&mut self, text: &str) -> &mut Self {
        self.bytes(text.as_bytes())
    }

    pub(crate) fn table(&mut self) -> &mut Self {
        self.0.push(b'd');
        self
    }

    pub(crate) fn list(&mut self) -> &mut Self {
        self.0.push(b'l');
        self
    }

    pub(crate) fn end(&mut self) -> &mut Self {
        self.0.push(b'e');
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_again() {
        let mut writer = Writer::default();

        writer
            .table()
            .text("a")
            .number(-3)
            .text("b")
            .list()
            .text("x")
            .end()
            .end();

        let value = Value::read(&writer.0).expect("a value");

        assert_eq!(value.get("a").and_then(Value::number), Some(-3));
        assert_eq!(
            value.get("b").and_then(Value::list),
            Some(&[Value::Bytes(b"x")][..])
        );
        assert_eq!(value.place(), Some(0..writer.0.len()));
    }

    #[test]
    fn broken_or_endless_values_are_refused() {
        for broken in [
            &b"i3"[..],
            b"5:abc",
            b"99999999999999999999:a",
            b"d1:a",
            b"l",
            b"-1:a",
            b"",
            b"i3ee",
        ] {
            assert_eq!(Value::read(broken), None, "{broken:?}");
        }

        assert_eq!(Value::read(&[b'l'; 100_000]), None);
    }
}

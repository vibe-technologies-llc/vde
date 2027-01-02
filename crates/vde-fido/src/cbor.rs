const DEEPEST: usize = 8;

const UNSIGNED: u8 = 0;
const NEGATIVE: u8 = 1;
const BYTES: u8 = 2;
const TEXT: u8 = 3;
const ARRAY: u8 = 4;
const MAP: u8 = 5;
const SIMPLE: u8 = 7;
const FALSE: u8 = 20;
const TRUE: u8 = 21;
const NULL: u8 = 22;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Unsigned(u64),
    Negative(u64),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Value>),
    Map(Vec<(Value, Value)>),
    Bool(bool),
    Null,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Broken {
    #[error("it ends in the middle")]
    CutShort,
    #[error("it lies deeper than is read")]
    TooDeep,
    #[error("a value begins with {head}, which is not read")]
    NotRead { head: u8 },
    #[error("a text is not UTF-8")]
    NotText,
}

struct Reader<'a> {
    left: &'a [u8],
}

impl Value {
    pub fn signed(number: i64) -> Self {
        if number < 0 {
            Self::Negative(number.unsigned_abs() - 1)
        } else {
            Self::Unsigned(number.unsigned_abs())
        }
    }

    pub fn text(text: &str) -> Self {
        Self::Text(text.to_owned())
    }

    pub fn encoded(&self) -> Vec<u8> {
        let mut into = Vec::new();

        self.write(&mut into);
        into
    }

    pub fn decoded(bytes: &[u8]) -> Result<(Self, &[u8]), Broken> {
        let mut reader = Reader { left: bytes };

        let value = reader.value(0)?;

        Ok((value, reader.left))
    }

    pub fn at(&self, number: i64) -> Option<&Self> {
        self.under(&Self::signed(number))
    }

    pub fn named(&self, name: &str) -> Option<&Self> {
        self.under(&Self::text(name))
    }

    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub fn words(&self) -> Option<&str> {
        match self {
            Self::Text(words) => Some(words),
            _ => None,
        }
    }

    pub fn unsigned(&self) -> Option<u64> {
        match self {
            Self::Unsigned(number) => Some(*number),
            _ => None,
        }
    }

    pub fn truth(&self) -> Option<bool> {
        match self {
            Self::Bool(truth) => Some(*truth),
            _ => None,
        }
    }

    pub fn items(&self) -> &[Self] {
        match self {
            Self::Array(items) => items,
            _ => &[],
        }
    }

    fn under(&self, key: &Self) -> Option<&Self> {
        match self {
            Self::Map(pairs) => pairs
                .iter()
                .find(|(known, _)| known == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    fn write(&self, into: &mut Vec<u8>) {
        match self {
            Self::Unsigned(number) => head(UNSIGNED, *number, into),
            Self::Negative(number) => head(NEGATIVE, *number, into),

            Self::Bytes(bytes) => {
                head(BYTES, bytes.len() as u64, into);
                into.extend_from_slice(bytes);
            }

            Self::Text(text) => {
                head(TEXT, text.len() as u64, into);
                into.extend_from_slice(text.as_bytes());
            }

            Self::Array(items) => {
                head(ARRAY, items.len() as u64, into);

                for item in items {
                    item.write(into);
                }
            }

            Self::Map(pairs) => {
                head(MAP, pairs.len() as u64, into);

                for (key, value) in pairs {
                    key.write(into);
                    value.write(into);
                }
            }

            Self::Bool(truth) => into.push(SIMPLE << 5 | if *truth { TRUE } else { FALSE }),
            Self::Null => into.push(SIMPLE << 5 | NULL),
        }
    }
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: u64) -> Result<&'a [u8], Broken> {
        let length = usize::try_from(length).map_err(|_| Broken::CutShort)?;
        let (taken, left) = self.left.split_at_checked(length).ok_or(Broken::CutShort)?;

        self.left = left;
        Ok(taken)
    }

    fn head(&mut self) -> Result<(u8, u8, u64), Broken> {
        let first = self.take(1)?[0];
        let (major, short) = (first >> 5, first & 0x1f);

        let length = match short {
            0..=23 => return Ok((major, short, u64::from(short))),
            24 => 1,
            25 => 2,
            26 => 4,
            27 => 8,
            _ => return Err(Broken::NotRead { head: first }),
        };

        let number = self
            .take(length)?
            .iter()
            .fold(0, |number, byte| number << 8 | u64::from(*byte));

        Ok((major, short, number))
    }

    fn value(&mut self, depth: usize) -> Result<Value, Broken> {
        if depth > DEEPEST {
            return Err(Broken::TooDeep);
        }

        let (major, short, number) = self.head()?;

        match major {
            UNSIGNED => Ok(Value::Unsigned(number)),
            NEGATIVE => Ok(Value::Negative(number)),
            BYTES => Ok(Value::Bytes(self.take(number)?.to_vec())),

            TEXT => String::from_utf8(self.take(number)?.to_vec())
                .map(Value::Text)
                .map_err(|_| Broken::NotText),

            ARRAY => {
                let mut items = Vec::new();

                for _ in 0..number {
                    items.push(self.value(depth + 1)?);
                }

                Ok(Value::Array(items))
            }

            MAP => {
                let mut pairs = Vec::new();

                for _ in 0..number {
                    pairs.push((self.value(depth + 1)?, self.value(depth + 1)?));
                }

                Ok(Value::Map(pairs))
            }

            SIMPLE if short == FALSE => Ok(Value::Bool(false)),
            SIMPLE if short == TRUE => Ok(Value::Bool(true)),
            SIMPLE if short == NULL => Ok(Value::Null),
            _ => Err(Broken::NotRead {
                head: major << 5 | short,
            }),
        }
    }
}

fn head(major: u8, number: u64, into: &mut Vec<u8>) {
    let bytes = number.to_be_bytes();
    let (short, length) = match number {
        0..=23 => (bytes[7], 0),
        24..=0xff => (24, 1),
        0x100..=0xffff => (25, 2),
        0x1_0000..=0xffff_ffff => (26, 4),
        _ => (27, 8),
    };

    into.push(major << 5 | short);
    into.extend_from_slice(&bytes[8 - length..]);
}

#[cfg(test)]
mod tests {
    use super::{Broken, Value};

    fn whole() -> Value {
        Value::Map(vec![
            (Value::Unsigned(1), Value::Bytes(vec![7; 40])),
            (Value::signed(-2), Value::text("words")),
            (
                Value::Unsigned(3),
                Value::Array(vec![
                    Value::Bool(true),
                    Value::Bool(false),
                    Value::Null,
                    Value::Unsigned(70_000),
                    Value::Unsigned(u64::MAX),
                ]),
            ),
        ])
    }

    #[test]
    fn what_is_written_is_read_back_and_what_follows_is_left() {
        let mut bytes = whole().encoded();

        bytes.extend([1, 2]);

        let (read, left) = Value::decoded(&bytes).unwrap();

        assert_eq!(read, whole());
        assert_eq!(left, [1, 2]);
        assert_eq!(read.at(-2), Some(&Value::text("words")));
        assert_eq!(read.at(4), None);
    }

    #[test]
    fn numbers_are_written_as_short_as_they_can_be() {
        for (number, written) in [
            (0, vec![0x00]),
            (23, vec![0x17]),
            (24, vec![0x18, 24]),
            (500, vec![0x19, 1, 244]),
            (-7, vec![0x26]),
        ] {
            assert_eq!(Value::signed(number).encoded(), written);
        }
    }

    #[test]
    fn what_is_cut_short_anywhere_is_refused() {
        let bytes = whole().encoded();

        for length in 0..bytes.len() {
            assert_eq!(Value::decoded(&bytes[..length]), Err(Broken::CutShort));
        }
    }

    #[test]
    fn a_length_that_is_only_claimed_takes_no_room() {
        for claimed in [0x5b, 0x7b, 0x9b, 0xbb] {
            let mut bytes = vec![claimed];

            bytes.extend(u64::MAX.to_be_bytes());

            assert_eq!(Value::decoded(&bytes), Err(Broken::CutShort));
        }
    }

    #[test]
    fn what_goes_ever_deeper_is_refused() {
        assert_eq!(Value::decoded(&[0x81; 5000]), Err(Broken::TooDeep));
        assert_eq!(Value::decoded(&[0xa1; 5000]), Err(Broken::TooDeep));
    }

    #[test]
    fn what_no_security_key_may_say_is_refused() {
        for bytes in [
            &[0x9f][..],
            &[0xff],
            &[0xc0, 0x00],
            &[0xf9, 0, 0],
            &[0xf7],
            &[0x1c],
        ] {
            assert!(matches!(Value::decoded(bytes), Err(Broken::NotRead { .. })));
        }

        assert_eq!(Value::decoded(&[0x62, 0xc3, 0x28]), Err(Broken::NotText));
    }

    #[test]
    fn no_two_bytes_and_no_noise_bring_it_down() {
        for first in 0..=u8::MAX {
            for second in 0..=u8::MAX {
                let _ = Value::decoded(&[first, second, 0x81, 0xff, first]);
            }
        }

        let mut noise = 0x2545_f491_4f6c_dd1d_u64;

        for _ in 0..4000 {
            let bytes: Vec<u8> = (0..96)
                .map(|_| {
                    noise ^= noise << 13;
                    noise ^= noise >> 7;
                    noise ^= noise << 17;
                    noise.to_le_bytes()[3]
                })
                .collect();

            let _ = Value::decoded(&bytes);
        }
    }
}

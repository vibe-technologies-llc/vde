use std::{net::IpAddr, ops::Deref};

use crate::Garbled;

const MOST_BYTES_OF_A_NUMBER: u32 = 10;
const CONTINUES: u8 = 0x80;

#[derive(Debug, Default)]
pub(crate) struct Writer {
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Reader<'a> {
    left: &'a [u8],
}

pub(crate) trait Field: Sized {
    type Held: Default;

    fn put(&self, field: u32, out: &mut Writer);

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled>;

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled>;
}

pub(crate) trait Message: Sized {
    fn put_into(&self, out: &mut Writer);

    fn read_from(reader: Reader<'_>) -> Result<Self, Garbled>;

    fn written(&self) -> Vec<u8> {
        let mut out = Writer::default();

        self.put_into(&mut out);
        out.done()
    }
}

impl Writer {
    pub(crate) fn plain(&mut self, mut number: u64) {
        loop {
            let low = (number & 0x7f) as u8;

            number >>= 7;

            if number == 0 {
                self.bytes.push(low);
                return;
            }

            self.bytes.push(low | CONTINUES);
        }
    }

    pub(crate) fn number(&mut self, field: u32, number: u64) {
        self.plain(u64::from(field) << 1);
        self.plain(number);
    }

    pub(crate) fn bytes(&mut self, field: u32, bytes: &[u8]) {
        self.plain(u64::from(field) << 1 | 1);
        self.plain(bytes.len() as u64);
        self.bytes.extend_from_slice(bytes);
    }

    pub(crate) fn done(self) -> Vec<u8> {
        self.bytes
    }
}

impl<'a> Reader<'a> {
    pub(crate) const fn new(bytes: &'a [u8]) -> Self {
        Self { left: bytes }
    }

    pub(crate) fn plain(&mut self) -> Result<u64, Garbled> {
        let mut number = 0_u64;

        for place in 0..MOST_BYTES_OF_A_NUMBER {
            let (&byte, rest) = self.left.split_first().ok_or(Garbled::CutOff)?;
            let part = u64::from(byte & !CONTINUES);
            let shifted = part << (7 * place);

            if shifted >> (7 * place) != part {
                return Err(Garbled::NumberTooLong);
            }

            self.left = rest;
            number |= shifted;

            if byte & CONTINUES == 0 {
                return Ok(number);
            }
        }

        Err(Garbled::NumberTooLong)
    }

    pub(crate) fn next(&mut self) -> Result<Option<(u32, Value<'a>)>, Garbled> {
        if self.left.is_empty() {
            return Ok(None);
        }

        let key = self.plain()?;
        let field = u32::try_from(key >> 1).map_err(|_| Garbled::NumberTooLong)?;

        if key & 1 == 0 {
            return Ok(Some((field, Value::Number(self.plain()?))));
        }

        let length = usize::try_from(self.plain()?).map_err(|_| Garbled::CutOff)?;
        let (bytes, rest) = self.left.split_at_checked(length).ok_or(Garbled::CutOff)?;

        self.left = rest;
        Ok(Some((field, Value::Bytes(bytes))))
    }
}

impl<'a> Value<'a> {
    pub(crate) const fn number(self, field: u32) -> Result<u64, Garbled> {
        match self {
            Self::Number(number) => Ok(number),
            Self::Bytes(_) => Err(Garbled::OtherKind { field }),
        }
    }

    pub(crate) const fn bytes(self, field: u32) -> Result<&'a [u8], Garbled> {
        match self {
            Self::Bytes(bytes) => Ok(bytes),
            Self::Number(_) => Err(Garbled::OtherKind { field }),
        }
    }
}

macro_rules! numbers {
    ($($kind:ty),*) => {
        $(
            impl Field for $kind {
                type Held = Option<Self>;

                fn put(&self, field: u32, out: &mut Writer) {
                    out.number(field, u64::from(*self));
                }

                fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
                    let number = value.number(field)?;

                    *held = Some(Self::try_from(number).map_err(|_| Garbled::NumberTooLarge { field })?);
                    Ok(())
                }

                fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
                    held.ok_or(Garbled::Missing { field })
                }
            }
        )*
    };
}

numbers!(u8, u16, u32, u64);

impl Field for i32 {
    type Held = Option<Self>;

    fn put(&self, field: u32, out: &mut Writer) {
        out.number(field, u64::from((self << 1 ^ self >> 31).cast_unsigned()));
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        let folded =
            u32::try_from(value.number(field)?).map_err(|_| Garbled::NumberTooLarge { field })?;

        *held = Some((folded >> 1).cast_signed() ^ -(folded & 1).cast_signed());
        Ok(())
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.ok_or(Garbled::Missing { field })
    }
}

impl Field for bool {
    type Held = Option<Self>;

    fn put(&self, field: u32, out: &mut Writer) {
        out.number(field, u64::from(*self));
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        *held = Some(value.number(field)? != 0);
        Ok(())
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.ok_or(Garbled::Missing { field })
    }
}

impl<const LENGTH: usize> Field for [u8; LENGTH] {
    type Held = Option<Self>;

    fn put(&self, field: u32, out: &mut Writer) {
        out.bytes(field, self);
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        let bytes = value.bytes(field)?;

        *held = Some(bytes.try_into().map_err(|_| Garbled::OtherLength {
            field,
            found: bytes.len(),
            expected: LENGTH,
        })?);
        Ok(())
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.ok_or(Garbled::Missing { field })
    }
}

impl<T: Field> Field for Option<T> {
    type Held = Option<T::Held>;

    fn put(&self, field: u32, out: &mut Writer) {
        if let Some(said) = self {
            said.put(field, out);
        }
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        T::take(held.get_or_insert_default(), field, value)
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.map(|held| T::whole(held, field)).transpose()
    }
}

impl Field for IpAddr {
    type Held = Option<Self>;

    fn put(&self, field: u32, out: &mut Writer) {
        match self {
            Self::V4(address) => out.bytes(field, &address.octets()),
            Self::V6(address) => out.bytes(field, &address.octets()),
        }
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        let bytes = value.bytes(field)?;

        *held = Some(if let Ok(octets) = <[u8; 4]>::try_from(bytes) {
            Self::from(octets)
        } else {
            let octets = <[u8; 16]>::try_from(bytes).map_err(|_| Garbled::OtherLength {
                field,
                found: bytes.len(),
                expected: 16,
            })?;

            Self::from(octets)
        });
        Ok(())
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.ok_or(Garbled::Missing { field })
    }
}

#[derive(Clone, Default, Hash, PartialEq, Eq)]
pub struct Text<const MOST: usize>(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{length} bytes where {most} are allowed")]
pub struct TooLong {
    pub length: usize,
    pub most: usize,
}

impl<const MOST: usize> Text<MOST> {
    pub const MOST: usize = MOST;

    pub fn new(text: impl Into<String>) -> Result<Self, TooLong> {
        let text = text.into();

        if text.len() > MOST {
            return Err(TooLong {
                length: text.len(),
                most: MOST,
            });
        }

        Ok(Self(text))
    }

    pub fn cut(text: &str) -> Self {
        Self(text[..text.floor_char_boundary(MOST)].to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl<const MOST: usize> Deref for Text<MOST> {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl<const MOST: usize> std::fmt::Debug for Text<MOST> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Text({} of {MOST} bytes)", self.0.len())
    }
}

impl<const MOST: usize> Field for Text<MOST> {
    type Held = Option<Self>;

    fn put(&self, field: u32, out: &mut Writer) {
        out.bytes(field, self.0.as_bytes());
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        let bytes = bounded(field, value, MOST)?;
        let text = std::str::from_utf8(bytes).map_err(|_| Garbled::NotText { field })?;

        *held = Some(Self(text.to_owned()));
        Ok(())
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.ok_or(Garbled::Missing { field })
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Blob<const MOST: usize>(Vec<u8>);

impl<const MOST: usize> Blob<MOST> {
    pub const MOST: usize = MOST;

    pub fn new(bytes: impl Into<Vec<u8>>) -> Result<Self, TooLong> {
        let bytes = bytes.into();

        if bytes.len() > MOST {
            return Err(TooLong {
                length: bytes.len(),
                most: MOST,
            });
        }

        Ok(Self(bytes))
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

impl<const MOST: usize> Deref for Blob<MOST> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl<const MOST: usize> std::fmt::Debug for Blob<MOST> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Blob({} of {MOST} bytes)", self.0.len())
    }
}

impl<const MOST: usize> Field for Blob<MOST> {
    type Held = Option<Self>;

    fn put(&self, field: u32, out: &mut Writer) {
        out.bytes(field, &self.0);
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        *held = Some(Self(bounded(field, value, MOST)?.to_vec()));
        Ok(())
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.ok_or(Garbled::Missing { field })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Few<T, const MOST: usize>(Vec<T>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{count} where {most} are allowed")]
pub struct TooMany {
    pub count: usize,
    pub most: usize,
}

impl<T, const MOST: usize> Few<T, MOST> {
    pub const MOST: usize = MOST;

    pub fn new(all: impl Into<Vec<T>>) -> Result<Self, TooMany> {
        let all = all.into();

        if all.len() > MOST {
            return Err(TooMany {
                count: all.len(),
                most: MOST,
            });
        }

        Ok(Self(all))
    }

    pub fn first(all: impl IntoIterator<Item = T>) -> Self {
        Self(all.into_iter().take(MOST).collect())
    }

    pub fn into_vec(self) -> Vec<T> {
        self.0
    }

    pub(crate) fn each_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.0.iter_mut()
    }
}

impl<T, const MOST: usize> Default for Few<T, MOST> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T, const MOST: usize> Deref for Few<T, MOST> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T: Field, const MOST: usize> Field for Few<T, MOST> {
    type Held = Vec<T>;

    fn put(&self, field: u32, out: &mut Writer) {
        for one in &self.0 {
            one.put(field, out);
        }
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        if held.len() >= MOST {
            return Err(Garbled::TooMany { field, most: MOST });
        }

        let mut one = T::Held::default();

        T::take(&mut one, field, value)?;
        held.push(T::whole(one, field)?);
        Ok(())
    }

    fn whole(held: Self::Held, _: u32) -> Result<Self, Garbled> {
        Ok(Self(held))
    }
}

fn bounded(field: u32, value: Value<'_>, most: usize) -> Result<&[u8], Garbled> {
    let bytes = value.bytes(field)?;

    if bytes.len() > most {
        return Err(Garbled::TooLong {
            field,
            length: bytes.len(),
            most,
        });
    }

    Ok(bytes)
}

macro_rules! said {
    (
        $(#[$meta:meta])*
        $seen:vis struct $name:ident {
            $($number:literal $field:ident: $kind:ty),* $(,)?
        }
    ) => {
        $(#[$meta])*
        $seen struct $name {
            $(pub $field: $kind,)*
        }

        impl $crate::coding::Message for $name {
            fn put_into(&self, out: &mut $crate::coding::Writer) {
                $($crate::coding::Field::put(&self.$field, $number, out);)*
            }

            fn read_from(
                mut reader: $crate::coding::Reader<'_>,
            ) -> Result<Self, $crate::Garbled> {
                $(let mut $field = <$kind as $crate::coding::Field>::Held::default();)*

                while let Some((field, value)) = reader.next()? {
                    match field {
                        $($number => <$kind as $crate::coding::Field>::take(
                            &mut $field,
                            field,
                            value,
                        )?,)*
                        _ => {}
                    }
                }

                Ok(Self {
                    $($field: <$kind as $crate::coding::Field>::whole($field, $number)?,)*
                })
            }
        }

        $crate::coding::nested!($name);
    };
}

macro_rules! nested {
    ($name:ident) => {
        impl $crate::coding::Field for $name {
            type Held = Option<Self>;

            fn put(&self, field: u32, out: &mut $crate::coding::Writer) {
                out.bytes(field, &$crate::coding::Message::written(self));
            }

            fn take(
                held: &mut Self::Held,
                field: u32,
                value: $crate::coding::Value<'_>,
            ) -> Result<(), $crate::Garbled> {
                let bytes = value.bytes(field)?;

                *held = Some($crate::coding::Message::read_from(
                    $crate::coding::Reader::new(bytes),
                )?);
                Ok(())
            }

            fn whole(held: Self::Held, field: u32) -> Result<Self, $crate::Garbled> {
                held.ok_or($crate::Garbled::Missing { field })
            }
        }
    };
}

macro_rules! picked {
    (
        $(#[$meta:meta])*
        $seen:vis enum $name:ident {
            $($number:literal $choice:ident),+ $(,)?
        } else $other:ident
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        $seen enum $name {
            $($choice,)+
            $other,
        }

        impl $name {
            const fn code(self) -> u64 {
                match self {
                    $(Self::$choice => $number,)+
                    Self::$other => 0,
                }
            }

            const fn coded(code: u64) -> Self {
                match code {
                    $($number => Self::$choice,)+
                    _ => Self::$other,
                }
            }
        }

        impl $crate::coding::Field for $name {
            type Held = Option<Self>;

            fn put(&self, field: u32, out: &mut $crate::coding::Writer) {
                out.number(field, self.code());
            }

            fn take(
                held: &mut Self::Held,
                field: u32,
                value: $crate::coding::Value<'_>,
            ) -> Result<(), $crate::Garbled> {
                *held = Some(Self::coded(value.number(field)?));
                Ok(())
            }

            fn whole(held: Self::Held, field: u32) -> Result<Self, $crate::Garbled> {
                held.ok_or($crate::Garbled::Missing { field })
            }
        }
    };
}

pub(crate) use nested;
pub(crate) use picked;
pub(crate) use said;

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{Few, Message, Reader, Text, Value, Writer};
    use crate::Garbled;

    said! {
        #[derive(Clone, Debug, PartialEq, Eq)]
        struct Older {
            1 name: Text<8>,
            2 count: u16,
        }
    }

    said! {
        #[derive(Clone, Debug, PartialEq, Eq)]
        struct Newer {
            1 name: Text<8>,
            2 count: u16,
            3 drift: Option<i32>,
            4 homes: Few<IpAddr, 2>,
            9 older: Option<Older>,
        }
    }

    fn newer() -> Newer {
        Newer {
            name: Text::new("häuser").unwrap(),
            count: 700,
            drift: Some(-3),
            homes: Few::new([
                IpAddr::from([10, 0, 0, 2]),
                IpAddr::from([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]),
            ])
            .unwrap(),
            older: Some(Older {
                name: Text::new("old").unwrap(),
                count: 1,
            }),
        }
    }

    fn read<M: Message>(bytes: &[u8]) -> Result<M, Garbled> {
        M::read_from(Reader::new(bytes))
    }

    #[test]
    fn what_is_written_is_read_back_as_it_was() {
        assert_eq!(read(&newer().written()), Ok(newer()));

        for number in [0, 1, 127, 128, 300, u64::from(u32::MAX), u64::MAX] {
            let mut out = Writer::default();

            out.number(5, number);

            let bytes = out.done();

            assert_eq!(
                Reader::new(&bytes).next(),
                Ok(Some((5, Value::Number(number))))
            );
        }

        for drift in [0, 1, -1, 70_000, i32::MAX, i32::MIN] {
            let said = Newer {
                drift: Some(drift),
                ..newer()
            };

            assert_eq!(read(&said.written()), Ok(said));
        }
    }

    #[test]
    fn an_older_reader_passes_over_what_it_does_not_know_and_a_newer_one_misses_nothing_it_needs() {
        let older = Older {
            name: Text::new("häuser").unwrap(),
            count: 700,
        };

        assert_eq!(read(&newer().written()), Ok(older.clone()));

        let from_older: Newer = read(&older.written()).unwrap();

        assert_eq!(from_older.name, older.name);
        assert_eq!(from_older.drift, None);
        assert!(from_older.homes.is_empty());
    }

    #[test]
    fn what_goes_over_a_bound_is_refused_and_never_cut() {
        let mut out = Writer::default();

        out.bytes(1, b"nine bytes");
        out.number(2, 1);

        assert_eq!(
            read::<Older>(&out.done()),
            Err(Garbled::TooLong {
                field: 1,
                length: 10,
                most: 8,
            })
        );

        let mut out = Writer::default();

        out.bytes(1, b"ok");
        out.number(2, 70_000);

        assert_eq!(
            read::<Older>(&out.done()),
            Err(Garbled::NumberTooLarge { field: 2 })
        );

        let mut out = Writer::default();

        for _ in 0..3 {
            out.bytes(4, &[10, 0, 0, 1]);
        }

        assert_eq!(
            read::<Newer>(&out.done()),
            Err(Garbled::TooMany { field: 4, most: 2 })
        );
    }

    #[test]
    fn a_missing_field_a_field_of_another_kind_and_a_text_that_is_none_are_refused() {
        let mut nameless = Writer::default();
        let mut numbered = Writer::default();
        let mut torn = Writer::default();

        nameless.number(2, 1);
        numbered.number(1, 1);
        torn.bytes(1, &[0xff]);

        assert_eq!(
            read::<Older>(&nameless.done()),
            Err(Garbled::Missing { field: 1 })
        );
        assert_eq!(
            read::<Older>(&numbered.done()),
            Err(Garbled::OtherKind { field: 1 })
        );
        assert_eq!(
            read::<Older>(&torn.done()),
            Err(Garbled::NotText { field: 1 })
        );
    }

    #[test]
    fn a_length_that_lies_and_a_number_without_an_end_are_refused() {
        assert_eq!(read::<Older>(&[3, 0xff, 0xff, 3, 1]), Err(Garbled::CutOff));
        assert_eq!(read::<Older>(&[0xff; 12]), Err(Garbled::NumberTooLong));
        assert_eq!(read::<Older>(&[0x80]), Err(Garbled::CutOff));
    }

    #[test]
    fn a_text_is_cut_between_letters() {
        assert_eq!(Text::<4>::cut("aäöü").as_str(), "aä");
        assert!(Text::<4>::new("aäöü").is_err());
    }
}

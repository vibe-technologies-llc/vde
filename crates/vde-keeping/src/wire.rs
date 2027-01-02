use crate::error::{Error, Fault, Object, Result};

#[derive(Default)]
pub struct Writer(Vec<u8>);

pub struct Reader<'a> {
    bytes: &'a [u8],
    object: Object,
}

impl Writer {
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    pub const fn len(&self) -> usize {
        self.0.len()
    }

    pub fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    pub fn u16(&mut self, value: u16) {
        self.0.extend(value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.0.extend(value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.0.extend(value.to_le_bytes());
    }

    pub fn i64(&mut self, value: i64) {
        self.0.extend(value.to_le_bytes());
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }

    pub fn count(&mut self, length: usize) {
        self.u32(u32::try_from(length).unwrap_or(u32::MAX));
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.count(bytes.len());
        self.raw(bytes);
    }
}

impl<'a> Reader<'a> {
    pub const fn new(bytes: &'a [u8], object: Object) -> Self {
        Self { bytes, object }
    }

    pub const fn is(&self, fault: Fault) -> Error {
        self.object.is(fault)
    }

    pub const fn is_at_the_end(&self) -> bool {
        self.bytes.is_empty()
    }

    pub const fn rest(&self) -> &'a [u8] {
        self.bytes
    }

    pub const fn ends(&self) -> Result<()> {
        if self.bytes.is_empty() {
            Ok(())
        } else {
            Err(self.is(Fault::Trailing {
                bytes: self.bytes.len(),
            }))
        }
    }

    pub fn raw(&mut self, length: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self
            .bytes
            .split_at_checked(length)
            .ok_or_else(|| self.is(Fault::CutShort))?;

        self.bytes = rest;
        Ok(taken)
    }

    pub fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (taken, rest) = self
            .bytes
            .split_first_chunk::<N>()
            .ok_or_else(|| self.is(Fault::CutShort))?;

        self.bytes = rest;
        Ok(*taken)
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(u8::from_le_bytes(self.fixed()?))
    }

    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.fixed()?))
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.fixed()?))
    }

    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.fixed()?))
    }

    pub fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.fixed()?))
    }

    pub fn flag(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            found => Err(self.is(Fault::Tag { found })),
        }
    }

    pub fn count(&mut self, least_of_each: usize, most: usize) -> Result<usize> {
        let count = self.u32()? as usize;

        if count > most {
            return Err(self.is(Fault::Limit {
                found: count as u64,
                limit: most as u64,
            }));
        }

        if count.saturating_mul(least_of_each) > self.bytes.len() {
            return Err(self.is(Fault::CutShort));
        }

        Ok(count)
    }

    pub fn bytes(&mut self, most: usize) -> Result<&'a [u8]> {
        let length = self.count(1, most)?;

        self.raw(length)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Bits {
    bytes: Vec<u8>,
    count: u32,
}

impl Bits {
    pub(crate) fn new(count: u32) -> Self {
        Self {
            bytes: vec![0; (count as usize).div_ceil(8)],
            count,
        }
    }

    pub(crate) fn read(bytes: &[u8], count: u32) -> Option<Self> {
        if bytes.len() != (count as usize).div_ceil(8) {
            return None;
        }

        let spare = bytes.len() * 8 - count as usize;
        let is_clean = bytes
            .last()
            .is_none_or(|last| last & ((1_u16 << spare) - 1) as u8 == 0);

        is_clean.then(|| Self {
            bytes: bytes.to_vec(),
            count,
        })
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn has(&self, place: u32) -> bool {
        place < self.count && self.bytes[place as usize / 8] & (0x80 >> (place % 8)) != 0
    }

    pub(crate) fn set(&mut self, place: u32) {
        if place < self.count {
            self.bytes[place as usize / 8] |= 0x80 >> (place % 8);
        }
    }

    pub(crate) fn ones(&self) -> u32 {
        self.bytes.iter().map(|byte| byte.count_ones()).sum()
    }

    pub(crate) fn is_full(&self) -> bool {
        self.ones() == self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_beyond_the_last_piece_are_refused() {
        let mut bits = Bits::new(10);

        bits.set(0);
        bits.set(9);
        bits.set(10);

        assert_eq!(bits.bytes(), [0b1000_0000, 0b0100_0000]);
        assert_eq!(Bits::read(&[0x80, 0x40], 10), Some(bits));
        assert_eq!(Bits::read(&[0x80, 0x20], 10), None);
        assert_eq!(Bits::read(&[0x80], 10), None);
        assert!(Bits::read(&[0xff, 0xc0], 10).expect("bits").is_full());
    }
}

#[derive(Debug, Default)]
pub struct Bits {
    bytes: Vec<u8>,
    held: u64,
    count: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Mark {
    bytes: usize,
    held: u64,
    count: u32,
}

impl Bits {
    pub fn put(&mut self, value: u32, length: u32) {
        self.held = self.held << length | u64::from(value);
        self.count += length;

        if self.count >= 32 {
            self.count -= 32;
            self.bytes
                .extend(((self.held >> self.count) as u32).to_be_bytes());
        }
    }

    pub fn flag(&mut self, is_set: bool) {
        self.put(is_set.into(), 1);
    }

    pub fn unsigned(&mut self, value: u32) {
        let coded = value + 1;
        let length = u32::BITS - coded.leading_zeros();

        self.put(0, length - 1);
        self.put(coded, length);
    }

    pub fn signed(&mut self, value: i32) {
        let coded = if value > 0 {
            value.unsigned_abs() * 2 - 1
        } else {
            value.unsigned_abs() * 2
        };

        self.unsigned(coded);
    }

    pub fn length(&self) -> usize {
        self.bytes.len() * 8 + self.count as usize
    }

    #[cfg(test)]
    pub const fn capacity(&self) -> usize {
        self.bytes.capacity()
    }

    pub const fn mark(&self) -> Mark {
        Mark {
            bytes: self.bytes.len(),
            held: self.held,
            count: self.count,
        }
    }

    pub fn back_to(&mut self, mark: Mark) {
        self.bytes.truncate(mark.bytes);
        self.held = mark.held;
        self.count = mark.count;
    }

    pub fn aligns(&mut self) {
        let past = self.count % 8;

        if past > 0 {
            self.put(0, 8 - past);
        }
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.put(u32::from(*byte), 8);
        }
    }

    pub fn clear(&mut self) {
        self.bytes.clear();
        self.held = 0;
        self.count = 0;
    }

    pub fn ends_into(&mut self, header: u8, into: &mut Vec<u8>) {
        const START: [u8; 4] = [0, 0, 0, 1];
        const KEEPS_APART: u8 = 3;

        self.flag(true);
        self.aligns();

        while self.count > 0 {
            self.count -= 8;
            self.bytes.push((self.held >> self.count) as u8);
        }

        into.extend(START);
        into.push(header);

        let mut zeros = 0;

        for &byte in &self.bytes {
            if zeros >= 2 && byte <= KEEPS_APART {
                into.push(KEEPS_APART);
                zeros = 0;
            }

            into.push(byte);
            zeros = if byte == 0 { zeros + 1 } else { 0 };
        }

        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::Bits;

    #[test]
    fn numbers_are_written_as_the_standard_counts_them_and_never_look_like_a_start() {
        let mut bits = Bits::default();
        let mut unit = Vec::new();

        bits.unsigned(0);
        bits.unsigned(3);
        bits.signed(-1);
        bits.signed(2);
        bits.ends_into(0x41, &mut unit);

        assert_eq!(unit, [0, 0, 0, 1, 0x41, 0b1001_0001, 0b1001_0010]);

        unit.clear();
        bits.raw(&[0, 0, 1, 0, 0, 0]);
        bits.ends_into(0x41, &mut unit);

        assert_eq!(unit[5..], [0, 0, 3, 1, 0, 0, 3, 0, 0x80]);
    }

    #[test]
    fn what_was_written_after_a_mark_is_taken_back() {
        let mut bits = Bits::default();

        bits.put(0b101, 3);

        let mark = bits.mark();

        bits.put(u32::MAX, 32);
        bits.put(u32::MAX, 30);
        bits.back_to(mark);

        assert_eq!(bits.length(), 3);
    }
}

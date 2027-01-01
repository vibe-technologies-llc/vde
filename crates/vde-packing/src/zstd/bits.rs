#[derive(Debug, Default)]
pub struct Bits {
    held: u64,
    count: u32,
    into: Vec<u8>,
}

impl Bits {
    pub fn put(&mut self, value: u32, count: u32) {
        let kept = u64::from(value) & ((1 << count) - 1);

        self.held |= kept << self.count;
        self.count += count;

        while self.count >= 8 {
            self.into.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    pub fn filled_up(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.into.push(self.held as u8);
        }

        self.into
    }

    pub fn closed(mut self) -> Vec<u8> {
        self.put(1, 1);
        self.filled_up()
    }
}

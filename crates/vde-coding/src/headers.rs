use crate::bits::Bits;

const NUMBER_BITS: u32 = 8;
pub const NUMBERS: u32 = 1 << NUMBER_BITS;

#[derive(Clone, Copy, Debug)]
pub struct Sequence {
    pub width: u32,
    pub height: u32,
    pub level: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Head {
    pub first: u32,
    pub number: u32,
    pub key: Option<u32>,
    pub quantiser: u8,
}

impl Sequence {
    pub fn written(&self) -> Vec<u8> {
        const SEQUENCE: u8 = 0x67;
        const PICTURE: u8 = 0x68;

        let mut into = Vec::new();
        let mut bits = Bits::default();

        self.sequence_set(&mut bits);
        bits.ends_into(SEQUENCE, &mut into);
        picture_set(&mut bits);
        bits.ends_into(PICTURE, &mut into);
        into
    }

    fn sequence_set(&self, bits: &mut Bits) {
        const CONSTRAINED_BASELINE: [u8; 2] = [66, 0b1100_0000];
        const ORDER_OF_DECODING: u32 = 2;
        const PIXELS_OF_A_CUT: u32 = 2;

        let [across, down] = [self.width, self.height].map(|side| side.div_ceil(16));
        let right = (across * 16 - self.width) / PIXELS_OF_A_CUT;
        let bottom = (down * 16 - self.height) / PIXELS_OF_A_CUT;

        bits.raw(&CONSTRAINED_BASELINE);
        bits.raw(&[self.level]);
        bits.unsigned(0);
        bits.unsigned(NUMBER_BITS - 4);
        bits.unsigned(ORDER_OF_DECODING);
        bits.unsigned(1);
        bits.flag(false);
        bits.unsigned(across - 1);
        bits.unsigned(down - 1);
        bits.flag(true);
        bits.flag(true);
        bits.flag(right > 0 || bottom > 0);

        if right > 0 || bottom > 0 {
            for cut in [0, right, 0, bottom] {
                bits.unsigned(cut);
            }
        }

        bits.flag(true);
        colours_and_order(bits);
    }
}

fn colours_and_order(bits: &mut Bits) {
    const NOT_SAID: u32 = 5;
    const BT_709: u8 = 1;
    const LONGEST_VECTOR_BITS: u32 = 13;

    bits.flag(false);
    bits.flag(false);
    bits.flag(true);
    bits.put(NOT_SAID, 3);
    bits.flag(false);
    bits.flag(true);
    bits.raw(&[BT_709; 3]);

    for _ in 0..5 {
        bits.flag(false);
    }

    bits.flag(true);
    bits.flag(true);
    bits.unsigned(0);
    bits.unsigned(0);
    bits.unsigned(LONGEST_VECTOR_BITS);
    bits.unsigned(LONGEST_VECTOR_BITS);
    bits.unsigned(0);
    bits.unsigned(1);
}

fn picture_set(bits: &mut Bits) {
    bits.unsigned(0);
    bits.unsigned(0);
    bits.flag(false);
    bits.flag(false);
    bits.unsigned(0);
    bits.unsigned(0);
    bits.unsigned(0);
    bits.flag(false);
    bits.put(0, 2);
    bits.signed(0);
    bits.signed(0);
    bits.signed(0);
    bits.flag(true);
    bits.flag(false);
    bits.flag(false);
}

pub fn slice_head(bits: &mut Bits, head: Head) {
    const STARTING_QUANTISER: i32 = 26;
    const ALL_PREDICTED: u32 = 5;
    const ALL_ALONE: u32 = 7;
    const NEVER_SMOOTHED: u32 = 1;

    bits.unsigned(head.first);
    bits.unsigned(if head.key.is_some() {
        ALL_ALONE
    } else {
        ALL_PREDICTED
    });
    bits.unsigned(0);
    bits.put(head.number % NUMBERS, NUMBER_BITS);

    if let Some(key) = head.key {
        bits.unsigned(key);
        bits.flag(false);
        bits.flag(false);
    } else {
        bits.flag(false);
        bits.flag(false);
        bits.flag(false);
    }

    bits.signed(i32::from(head.quantiser) - STARTING_QUANTISER);
    bits.unsigned(NEVER_SMOOTHED);
}

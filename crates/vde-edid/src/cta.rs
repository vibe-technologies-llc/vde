use crate::{
    bits::USUAL_BITS,
    edid::{BLOCK, HdrLight, Refreshes},
};

const DATA_BLOCKS: usize = 4;
const VENDOR: u8 = 3;
const EXTENDED: u8 = 7;
const HDR_STATIC_METADATA: u8 = 6;
const HDMI_FORUM_SINK_CAPABILITY: u8 = 0x79;
const HDMI_OUI: [u8; 3] = [0x03, 0x0c, 0x00];
const AMD_OUI: [u8; 3] = [0x1a, 0x00, 0x00];
const HDMI_FORUM_OUI: [u8; 3] = [0xd8, 0x5d, 0xc4];

#[derive(Default)]
pub(crate) struct Parsed {
    pub hdr: Option<HdrLight>,
    pub amd: Option<Refreshes>,
    pub hdmi_forum: Option<Refreshes>,
    pub hdmi_bits: Option<u8>,
}

impl Parsed {
    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            hdr: self.hdr.or(other.hdr),
            amd: self.amd.or(other.amd),
            hdmi_forum: self.hdmi_forum.or(other.hdmi_forum),
            hdmi_bits: self.hdmi_bits.or(other.hdmi_bits),
        }
    }

    pub(crate) fn read(&mut self, mut left: &[u8]) {
        while let Some((header, rest)) = left.split_first() {
            let Some((data, after)) = rest.split_at_checked(usize::from(header & 0b1_1111)) else {
                break;
            };

            match header >> 5 {
                VENDOR => {
                    if let Some(payload) = data.strip_prefix(&AMD_OUI) {
                        self.amd = self.amd.or_else(|| amd_in(payload));
                    } else if let Some(payload) = data.strip_prefix(&HDMI_FORUM_OUI) {
                        self.hdmi_forum = self.hdmi_forum.or_else(|| hdmi_forum_in(payload));
                    } else if let Some(payload) = data.strip_prefix(&HDMI_OUI) {
                        self.hdmi_bits = self.hdmi_bits.or_else(|| Some(hdmi_bits_in(payload)));
                    }
                }

                EXTENDED => match data.split_first() {
                    Some((&HDR_STATIC_METADATA, payload)) => {
                        self.hdr = self.hdr.or_else(|| light_in(payload));
                    }

                    Some((&HDMI_FORUM_SINK_CAPABILITY, payload)) => {
                        self.hdmi_forum = self
                            .hdmi_forum
                            .or_else(|| payload.get(2..).and_then(hdmi_forum_in));
                    }

                    _ => {}
                },
                _ => {}
            }

            left = after;
        }
    }
}

pub(crate) fn parsed(block: &[u8; BLOCK]) -> Parsed {
    let mut found = Parsed::default();
    let end = usize::from(block[2]);

    if let Some(data_blocks) = block[..BLOCK - 1].get(DATA_BLOCKS..end) {
        found.read(data_blocks);
    }

    found
}

fn light_in(data: &[u8]) -> Option<HdrLight> {
    const PQ: u8 = 0b100;

    let stored = |index: usize| data.get(index).copied().filter(|stored| *stored != 0);
    let nits_at = |index| stored(index).map(|stored| 50.0 * 2_f64.powf(f64::from(stored) / 32.0));
    let most_nits = nits_at(2);
    let average_nits = nits_at(3);
    let least_nits = most_nits
        .zip(stored(4))
        .map(|(most, stored)| most * (f64::from(stored) / 255.0).powi(2) / 100.0);

    Some(HdrLight {
        takes_pq: data.first()? & PQ != 0,
        most_nits,
        average_nits,
        least_nits,
    })
}

fn hdmi_bits_in(payload: &[u8]) -> u8 {
    const DEEP_COLOURS: usize = 2;
    const TEN: u8 = 1 << 4;
    const TWELVE: u8 = 1 << 5;
    const SIXTEEN: u8 = 1 << 6;

    let said = payload.get(DEEP_COLOURS).copied().unwrap_or_default();
    let takes = |bits: u8| said & bits == bits;

    if takes(TEN | TWELVE | SIXTEEN) {
        16
    } else if takes(TEN | TWELVE) {
        12
    } else if takes(TEN) {
        10
    } else {
        USUAL_BITS
    }
}

fn hdmi_forum_in(payload: &[u8]) -> Option<Refreshes> {
    const LEAST_MASK: u8 = 0x3f;
    const MOST_HIGH_MASK: u8 = 0xc0;

    let vrr_min_and_high = *payload.get(5)?;
    let vrr_max_low = *payload.get(6)?;

    let least = u16::from(vrr_min_and_high & LEAST_MASK);
    let most = (u16::from(vrr_min_and_high & MOST_HIGH_MASK) << 2) | u16::from(vrr_max_low);

    if least == 0 {
        return None;
    }

    if most == 0 {
        return Some(Refreshes { least, most: None });
    }

    Refreshes::between(least, most)
}

fn amd_in(payload: &[u8]) -> Option<Refreshes> {
    let version = *payload.first()?;

    if version == 0 || payload.len() < 5 {
        return None;
    }

    let least = u16::from(payload[2]);
    let most = if version >= 3 {
        let low = u16::from(*payload.get(10)?);
        let high = u16::from(*payload.get(11)? & 0b11) << 8;
        let extra = payload
            .get(17)
            .map_or(0, |byte| u16::from(byte & 0b11) << 10);

        low | high | extra
    } else {
        u16::from(payload[3])
    };

    Refreshes::between(least, most)
}

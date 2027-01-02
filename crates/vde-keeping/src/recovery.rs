use std::fmt;

use zeroize::Zeroizing;

use crate::{
    error::{Error, RecoveryKeyFault, Result},
    keys::{KEY_LEN, random},
};

const CROCKFORD_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const RECOVERY_CHARS: usize = 56;
const RECOVERY_DATA_CHARS: usize = 52;
const RECOVERY_GROUP_LEN: usize = 4;

#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryKey(Zeroizing<[u8; KEY_LEN]>);

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryKey")
    }
}

impl RecoveryKey {
    pub(crate) fn random() -> Result<Self> {
        random().map(|bytes| Self(Zeroizing::new(bytes)))
    }

    pub(crate) fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    pub fn printable(&self) -> Zeroizing<String> {
        let check = recovery_checksum(&self.0);

        let mut raw = Zeroizing::new(String::with_capacity(RECOVERY_CHARS + 14));
        let mut bit_pos = 0_usize;

        for idx in 0..RECOVERY_CHARS {
            if idx > 0 && idx % RECOVERY_GROUP_LEN == 0 {
                raw.push('-');
            }

            let val = if idx < RECOVERY_DATA_CHARS {
                read_5_bits(&self.0, bit_pos)
            } else {
                let shift = (RECOVERY_CHARS - 1 - idx) * 5;

                ((check >> shift) & 0x1f) as u8
            };

            bit_pos += 5;
            raw.push(CROCKFORD_ALPHABET[usize::from(val)] as char);
        }

        raw
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut values = Zeroizing::new(Vec::with_capacity(RECOVERY_CHARS));

        for byte in text.bytes() {
            if byte == b'-' || byte.is_ascii_whitespace() {
                continue;
            }

            let val = decode_crockford(byte).ok_or(Error::InvalidRecoveryKey {
                reason: RecoveryKeyFault::InvalidCharacter { byte },
            })?;

            values.push(val);
        }

        if values.len() != RECOVERY_CHARS {
            return Err(Error::InvalidRecoveryKey {
                reason: RecoveryKeyFault::WrongLength {
                    found: values.len(),
                    expected: RECOVERY_CHARS,
                },
            });
        }

        let mut bytes = Zeroizing::new([0_u8; KEY_LEN]);
        let mut acc: u16 = 0;
        let mut bits: u32 = 0;
        let mut out_idx = 0_usize;

        for &val in &values[..RECOVERY_DATA_CHARS] {
            acc = (acc << 5) | u16::from(val);
            bits += 5;

            while bits >= 8 && out_idx < KEY_LEN {
                bits -= 8;
                bytes[out_idx] = (acc >> bits) as u8;
                acc &= (1_u16 << bits) - 1;
                out_idx += 1;
            }
        }

        if acc != 0 {
            return Err(Error::InvalidRecoveryKey {
                reason: RecoveryKeyFault::NonZeroPaddingBits,
            });
        }

        let mut parsed_check: u32 = 0;

        for &val in &values[RECOVERY_DATA_CHARS..] {
            parsed_check = (parsed_check << 5) | u32::from(val);
        }

        let expected = recovery_checksum(&bytes);

        if parsed_check != expected {
            return Err(Error::InvalidRecoveryKey {
                reason: RecoveryKeyFault::ChecksumMismatch,
            });
        }

        Ok(Self(bytes))
    }
}

fn read_5_bits(bytes: &[u8; KEY_LEN], bit_pos: usize) -> u8 {
    let mut out = 0_u8;

    for offset in 0..5 {
        let bit_idx = bit_pos + offset;
        let bit = if bit_idx < KEY_LEN * 8 {
            let byte = bytes[bit_idx / 8];
            let shift = 7 - (bit_idx % 8);

            (byte >> shift) & 1
        } else {
            0
        };

        out = (out << 1) | bit;
    }

    out
}

fn recovery_checksum(bytes: &[u8; KEY_LEN]) -> u32 {
    let digest = Zeroizing::new(blake3::derive_key("vde-keeping v1 recovery check", bytes));
    let raw = u32::from_be_bytes([0, digest[0], digest[1], digest[2]]);

    raw & 0x000f_ffff
}

const fn decode_crockford(byte: u8) -> Option<u8> {
    match byte.to_ascii_uppercase() {
        b'0' | b'O' => Some(0),
        b'1' | b'I' | b'L' => Some(1),
        b'2' => Some(2),
        b'3' => Some(3),
        b'4' => Some(4),
        b'5' => Some(5),
        b'6' => Some(6),
        b'7' => Some(7),
        b'8' => Some(8),
        b'9' => Some(9),
        b'A' => Some(10),
        b'B' => Some(11),
        b'C' => Some(12),
        b'D' => Some(13),
        b'E' => Some(14),
        b'F' => Some(15),
        b'G' => Some(16),
        b'H' => Some(17),
        b'J' => Some(18),
        b'K' => Some(19),
        b'M' => Some(20),
        b'N' => Some(21),
        b'P' => Some(22),
        b'Q' => Some(23),
        b'R' => Some(24),
        b'S' => Some(25),
        b'T' => Some(26),
        b'V' => Some(27),
        b'W' => Some(28),
        b'X' => Some(29),
        b'Y' => Some(30),
        b'Z' => Some(31),
        _ => None,
    }
}

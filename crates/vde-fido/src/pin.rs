use aes::Aes256;
use cbc::{
    Decryptor, Encryptor,
    cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit, block_padding::NoPadding},
};
use hmac::{Hmac, KeyInit, Mac};
use p256::{PublicKey, SecretKey, elliptic_curve::sec1::ToSec1Point};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use vde_core::Secret;
use vde_proof::POINT;
use zeroize::Zeroizing;

use crate::{
    cbor::Value,
    error::{Error, Result},
};

pub const LONG: usize = 32;

const BLOCK: usize = 16;
const PADDED: usize = 64;
const SHORTEST: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    One,
    Two,
}

pub struct Shared {
    protocol: Protocol,
    seals: Zeroizing<[u8; LONG]>,
    proves: Zeroizing<[u8; LONG]>,
}

impl Protocol {
    pub const fn number(self) -> u64 {
        match self {
            Self::One => 1,
            Self::Two => 2,
        }
    }

    pub const fn of(number: u64) -> Option<Self> {
        match number {
            1 => Some(Self::One),
            2 => Some(Self::Two),
            _ => None,
        }
    }

    pub fn proves(self, key: &[u8], message: &[u8]) -> Vec<u8> {
        const OF_THE_FIRST: usize = 16;

        let mut proof = hmac(key, &[message]).to_vec();

        if self == Self::One {
            proof.truncate(OF_THE_FIRST);
        }

        proof
    }
}

impl Shared {
    pub fn agreed(protocol: Protocol, theirs: &[u8; POINT]) -> Result<(Self, [u8; POINT])> {
        let theirs = PublicKey::from_sec1_bytes(theirs).map_err(|_| Error::BadPoint)?;
        let own = drawn_key()?;

        let met = own.diffie_hellman(&theirs);

        Ok((
            Self::of(protocol, met.raw_secret_bytes()),
            point_of_key(&own.public_key())?,
        ))
    }

    pub fn of(protocol: Protocol, met: &[u8]) -> Self {
        let (seals, proves) = match protocol {
            Protocol::One => {
                let met: [u8; LONG] = Sha256::digest(met).into();

                (met, met)
            }

            Protocol::Two => {
                let extracted = Zeroizing::new(hmac(&[0; LONG], &[met]));

                (
                    hmac(extracted.as_slice(), &[b"CTAP2 AES key", &[1]]),
                    hmac(extracted.as_slice(), &[b"CTAP2 HMAC key", &[1]]),
                )
            }
        };

        Self {
            protocol,
            seals: Zeroizing::new(seals),
            proves: Zeroizing::new(proves),
        }
    }

    pub fn proves(&self, message: &[u8]) -> Vec<u8> {
        self.protocol.proves(self.proves.as_slice(), message)
    }

    pub fn sealed(&self, plain: &[u8]) -> Result<Vec<u8>> {
        let mut begins = [0; BLOCK];

        if self.protocol == Protocol::Two {
            fill(&mut begins)?;
        }

        let sealed = Encryptor::<Aes256>::new(&(*self.seals).into(), &begins.into())
            .encrypt_padded_vec::<NoPadding>(plain);

        Ok(match self.protocol {
            Protocol::One => sealed,
            Protocol::Two => [begins.as_slice(), &sealed].concat(),
        })
    }

    pub fn opened(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let bad = Error::BadSeal {
            length: sealed.len(),
        };
        let (begins, sealed) = match self.protocol {
            Protocol::One => ([0; BLOCK], sealed),
            Protocol::Two => match sealed.split_first_chunk::<BLOCK>() {
                Some((begins, rest)) => (*begins, rest),
                None => return Err(bad),
            },
        };

        if sealed.is_empty() || !sealed.len().is_multiple_of(BLOCK) {
            return Err(bad);
        }

        Decryptor::<Aes256>::new(&(*self.seals).into(), &begins.into())
            .decrypt_padded_vec::<NoPadding>(sealed)
            .map(Zeroizing::new)
            .map_err(|_| bad)
    }
}

pub fn fill(bytes: &mut [u8]) -> Result<()> {
    getrandom::fill(bytes).map_err(|source| Error::NoChance { source })
}

pub fn drawn() -> Result<[u8; LONG]> {
    let mut drawn = [0; LONG];

    fill(&mut drawn)?;
    Ok(drawn)
}

pub fn drawn_key() -> Result<SecretKey> {
    loop {
        if let Ok(key) = SecretKey::from_slice(&Zeroizing::new(drawn()?)[..]) {
            return Ok(key);
        }
    }
}

pub fn point_of_key(key: &PublicKey) -> Result<[u8; POINT]> {
    key.to_sec1_point(false)
        .as_bytes()
        .try_into()
        .map_err(|_| Error::BadPoint)
}

pub fn pin_hashed(pin: &Secret) -> Result<Zeroizing<[u8; BLOCK]>> {
    const LONGEST: usize = PADDED - 1;

    let pin = Zeroizing::new(pin.reveal().nfc().collect::<String>());

    if !(SHORTEST..=LONGEST).contains(&pin.len()) {
        return Err(Error::PinOfNoLength { length: pin.len() });
    }

    let hashed = Zeroizing::new(<[u8; LONG]>::from(Sha256::digest(pin.as_bytes())));
    let mut front = Zeroizing::new([0; BLOCK]);

    front.copy_from_slice(&hashed[..BLOCK]);
    Ok(front)
}

pub fn new_pin_padded(pin: &Secret, shortest: usize) -> Result<Zeroizing<[u8; PADDED]>> {
    const LONGEST: usize = PADDED - 1;

    let pin = Zeroizing::new(pin.reveal().nfc().collect::<String>());
    let length = pin.chars().count();

    if length < shortest.max(SHORTEST) || pin.len() > LONGEST {
        return Err(Error::PinOfNoLength { length });
    }

    let mut padded = Zeroizing::new([0; PADDED]);

    padded[..pin.len()].copy_from_slice(pin.as_bytes());
    Ok(padded)
}

pub fn offered(point: &[u8; POINT], algorithm: i64) -> Value {
    const ELLIPTIC_WITH_BOTH: u64 = 2;
    const P256: u64 = 1;

    Value::Map(vec![
        (Value::signed(1), Value::Unsigned(ELLIPTIC_WITH_BOTH)),
        (Value::signed(3), Value::signed(algorithm)),
        (Value::signed(-1), Value::Unsigned(P256)),
        (Value::signed(-2), Value::Bytes(point[1..33].to_vec())),
        (Value::signed(-3), Value::Bytes(point[33..].to_vec())),
    ])
}

pub fn point_offered(key: &Value) -> Option<[u8; POINT]> {
    let is_of_this_kind = key.at(1)?.unsigned()? == 2 && key.at(-1)?.unsigned()? == 1;
    let (across, up) = (key.at(-2)?.bytes()?, key.at(-3)?.bytes()?);
    let mut point = [4; POINT];

    if !is_of_this_kind || across.len() != LONG || up.len() != LONG {
        return None;
    }

    point[1..33].copy_from_slice(across);
    point[33..].copy_from_slice(up);
    Some(point)
}

fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; LONG] {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes any key");

    for part in parts {
        mac.update(part);
    }

    mac.finalize().into_bytes().into()
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;

    use super::{
        Protocol, Shared, drawn_key, new_pin_padded, offered, pin_hashed, point_of_key,
        point_offered,
    };
    use crate::error::Error;

    #[test]
    fn both_protocols_open_what_they_sealed_and_nothing_cut_short() {
        for protocol in [Protocol::One, Protocol::Two] {
            let shared = Shared::of(protocol, &[7; 32]);
            let sealed = shared.sealed(&[9; 32]).unwrap();

            assert_eq!(shared.opened(&sealed).unwrap().as_slice(), [9; 32]);

            for length in [0, 1, 15, 17] {
                assert!(matches!(
                    shared.opened(&sealed[..length]),
                    Err(Error::BadSeal { .. })
                ));
            }
        }
    }

    #[test]
    fn two_sides_that_met_seal_for_each_other() {
        let own = drawn_key().unwrap();
        let theirs = point_of_key(&own.public_key()).unwrap();

        let (ours, offer) = Shared::agreed(Protocol::Two, &theirs).unwrap();

        let offer = p256::PublicKey::from_sec1_bytes(&offer).unwrap();
        let met = Shared::of(Protocol::Two, own.diffie_hellman(&offer).raw_secret_bytes());

        assert_eq!(
            met.opened(&ours.sealed(&[3; 16]).unwrap())
                .unwrap()
                .as_slice(),
            [3; 16]
        );
    }

    #[test]
    fn a_point_on_no_curve_is_refused() {
        let mut nowhere = [1; 65];

        nowhere[0] = 4;

        assert!(matches!(
            Shared::agreed(Protocol::One, &nowhere),
            Err(Error::BadPoint)
        ));
    }

    #[test]
    fn what_is_derived_is_what_the_standard_says() {
        const FIRST_OF_ELEVENS: [u8; 32] = [
            0x02, 0xd4, 0x49, 0xa3, 0x1f, 0xbb, 0x26, 0x7c, 0x8f, 0x35, 0x2e, 0x99, 0x68, 0xa7,
            0x9e, 0x3e, 0x5f, 0xc9, 0x5c, 0x1b, 0xbe, 0xaa, 0x50, 0x2f, 0xd6, 0x45, 0x4e, 0xbd,
            0xe5, 0xa4, 0xbe, 0xdc,
        ];
        const SEALS_OF_ELEVENS: [u8; 32] = [
            0xe4, 0x04, 0xad, 0x14, 0x71, 0xd0, 0xf1, 0x3e, 0x5e, 0x72, 0xc5, 0x34, 0x54, 0xdb,
            0x9a, 0xa7, 0x72, 0x6f, 0x45, 0x18, 0x26, 0xc5, 0x4c, 0x56, 0x5d, 0x4a, 0x2b, 0xf9,
            0x5c, 0x59, 0x52, 0x16,
        ];

        let first = Shared::of(Protocol::One, &[0x11; 32]);
        let second = Shared::of(Protocol::Two, &[0x11; 32]);

        assert_eq!(first.seals.as_slice(), FIRST_OF_ELEVENS);
        assert_eq!(second.seals.as_slice(), SEALS_OF_ELEVENS);
        assert_eq!(Protocol::One.proves(&[1; 32], b"message").len(), 16);
        assert_eq!(Protocol::Two.proves(&[1; 32], b"message").len(), 32);
    }

    #[test]
    fn a_pin_of_no_length_is_not_sent_and_one_written_in_parts_is_the_same() {
        assert!(matches!(
            pin_hashed(&Secret::of("123")),
            Err(Error::PinOfNoLength { length: 3 })
        ));
        assert!(matches!(
            pin_hashed(&Secret::of(&"1".repeat(64))),
            Err(Error::PinOfNoLength { length: 64 })
        ));
        assert_eq!(
            pin_hashed(&Secret::of("ze\u{301}ro")).unwrap(),
            pin_hashed(&Secret::of("z\u{e9}ro")).unwrap()
        );
    }

    #[test]
    fn a_new_pin_is_as_long_as_the_key_wants_it_counted_in_letters_and_padded_to_one_length() {
        let padded = |pin: &str, shortest| new_pin_padded(&Secret::of(pin), shortest);

        assert_eq!(padded("1234", 4).unwrap()[..5], *b"1234\0");
        assert!(padded(&"1".repeat(63), 4).is_ok());

        for (pin, shortest) in [("123", 4), ("öö", 4), ("12345", 6), (&"1".repeat(64), 4)] {
            assert!(
                matches!(padded(pin, shortest), Err(Error::PinOfNoLength { .. })),
                "{pin}"
            );
        }
    }

    #[test]
    fn a_point_goes_into_its_map_and_back_and_a_short_half_does_not() {
        let point = point_of_key(&drawn_key().unwrap().public_key()).unwrap();

        assert_eq!(point_offered(&offered(&point, -7)), Some(point));
        assert_eq!(point_offered(&crate::cbor::Value::Null), None);
    }
}

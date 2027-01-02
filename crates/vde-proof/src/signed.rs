use p256::ecdsa::{DerSignature, VerifyingKey, signature::hazmat::PrehashVerifier};
use sha2::{Digest, Sha256};
use vde_password::SecurityKey;

use crate::error::{Error, Result};

pub const THE_LOCK: &str = "vde-lock";
pub const TOUCHED: u8 = 0x01;
pub const VERIFIED: u8 = 0x04;
pub const WITH_A_CREDENTIAL: u8 = 0x40;
pub const HASH: usize = 32;
pub const POINT: usize = 65;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    pub credential: Option<Vec<u8>>,
    pub data: Vec<u8>,
    pub signature: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Seen<'a> {
    pub count: u32,
    pub rest: &'a [u8],
    pub flags: u8,
}

pub fn verified(signed: &Signed, kept: &SecurityKey, to_be_signed: &[u8]) -> Result<u32> {
    if signed
        .credential
        .as_ref()
        .is_some_and(|credential| *credential != kept.credential)
    {
        return Err(Error::OtherKey);
    }

    let seen = seen(&signed.data, kept.asks_who)?;
    let key = VerifyingKey::from_sec1_bytes(&kept.point).map_err(|_| Error::BadPoint)?;
    let signature =
        DerSignature::try_from(signed.signature.as_slice()).map_err(|_| Error::NotSigned)?;
    let hashed = Sha256::new()
        .chain_update(&signed.data)
        .chain_update(to_be_signed)
        .finalize();

    key.verify_prehash(&hashed, &signature)
        .map_err(|_| Error::NotSigned)?;

    let is_counted = kept.count > 0 || seen.count > 0;

    if is_counted && seen.count <= kept.count {
        return Err(Error::OldCount {
            kept: kept.count,
            told: seen.count,
        });
    }

    Ok(seen.count)
}

pub fn seen(data: &[u8], asks_who: bool) -> Result<Seen<'_>> {
    let missing = || Error::Missing {
        what: "part of what it saw",
    };
    let (place, rest) = data.split_first_chunk::<HASH>().ok_or_else(missing)?;

    let (&flags, rest) = rest.split_first().ok_or_else(missing)?;
    let (count, rest) = rest.split_first_chunk::<4>().ok_or_else(missing)?;

    if place[..] != Sha256::digest(THE_LOCK)[..] {
        return Err(Error::OtherPlace);
    }

    if flags & TOUCHED == 0 {
        return Err(Error::NobodyThere);
    }

    if asks_who && flags & VERIFIED == 0 {
        return Err(Error::NotVerified);
    }

    Ok(Seen {
        count: u32::from_be_bytes(*count),
        rest,
        flags,
    })
}

#[cfg(test)]
mod tests {
    use p256::{
        SecretKey,
        ecdsa::{DerSignature, SigningKey, signature::hazmat::PrehashSigner},
        elliptic_curve::sec1::ToSec1Point,
    };
    use sha2::{Digest, Sha256};
    use vde_password::SecurityKey;

    use super::{Signed, THE_LOCK, TOUCHED, VERIFIED, verified};
    use crate::{challenge::Challenge, error::Error};

    struct Signer {
        key: SigningKey,
        kept: SecurityKey,
    }

    impl Signer {
        fn new() -> Self {
            let secret = loop {
                let drawn = Challenge::drawn().unwrap().bytes();

                if let Ok(secret) = SecretKey::from_slice(&drawn) {
                    break secret;
                }
            };

            Self {
                kept: SecurityKey {
                    credential: vec![5; 32],
                    point: secret
                        .public_key()
                        .to_sec1_point(false)
                        .as_bytes()
                        .try_into()
                        .unwrap(),
                    asks_who: true,
                    count: 10,
                    added: 0,
                    name: String::new(),
                },
                key: SigningKey::from(secret),
            }
        }

        fn signs(&self, data: Vec<u8>, challenge: &[u8]) -> Signed {
            let signed = Sha256::new()
                .chain_update(&data)
                .chain_update(challenge)
                .finalize();
            let signature: DerSignature = self.key.sign_prehash(&signed).unwrap();

            Signed {
                credential: Some(self.kept.credential.clone()),
                data,
                signature: signature.as_bytes().to_vec(),
            }
        }
    }

    fn saw(place: &str, flags: u8, count: u32) -> Vec<u8> {
        let mut data = Sha256::digest(place).to_vec();

        data.push(flags);
        data.extend(count.to_be_bytes());
        data
    }

    #[test]
    fn only_a_fresh_answer_signed_by_the_kept_key_for_the_lock_by_a_known_person_counts() {
        let signer = Signer::new();
        let all = TOUCHED | VERIFIED;
        let good = saw(THE_LOCK, all, 11);
        let check = |data, challenge: &[u8]| {
            verified(&signer.signs(data, challenge), &signer.kept, b"fresh")
        };

        assert_eq!(check(good.clone(), b"fresh").unwrap(), 11);
        assert!(matches!(
            check(good.clone(), b"stale"),
            Err(Error::NotSigned)
        ));
        assert!(matches!(
            check(saw("another.place", all, 11), b"fresh"),
            Err(Error::OtherPlace)
        ));
        assert!(matches!(
            check(saw(THE_LOCK, VERIFIED, 11), b"fresh"),
            Err(Error::NobodyThere)
        ));
        assert!(matches!(
            check(saw(THE_LOCK, TOUCHED, 11), b"fresh"),
            Err(Error::NotVerified)
        ));

        for old in [0, 9, 10] {
            assert!(matches!(
                check(saw(THE_LOCK, all, old), b"fresh"),
                Err(Error::OldCount { kept: 10, told }) if told == old
            ));
        }

        let other = Signer::new();
        let forged = other.signs(good.clone(), b"fresh");

        assert!(matches!(
            verified(&forged, &signer.kept, b"fresh"),
            Err(Error::NotSigned)
        ));

        let mut named_otherwise = signer.signs(good.clone(), b"fresh");

        named_otherwise.credential = Some(vec![6; 32]);

        assert!(matches!(
            verified(&named_otherwise, &signer.kept, b"fresh"),
            Err(Error::OtherKey)
        ));

        for length in 0..good.len() {
            assert!(check(good[..length].to_vec(), b"fresh").is_err());
        }

        let mut garbled = signer.signs(good, b"fresh");

        garbled.signature.truncate(20);

        assert!(matches!(
            verified(&garbled, &signer.kept, b"fresh"),
            Err(Error::NotSigned)
        ));
    }

    #[test]
    fn a_key_that_counts_nothing_is_taken_at_nothing_every_time() {
        let mut signer = Signer::new();

        signer.kept.count = 0;
        signer.kept.asks_who = false;

        let answer = signer.signs(saw(THE_LOCK, TOUCHED, 0), b"fresh");

        assert_eq!(verified(&answer, &signer.kept, b"fresh").unwrap(), 0);
    }
}

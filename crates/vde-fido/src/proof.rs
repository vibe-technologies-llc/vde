use p256::ecdsa::{DerSignature, VerifyingKey, signature::hazmat::PrehashVerifier};
use sha2::{Digest, Sha256};
use vde_password::SecurityKey;

use crate::{
    cbor::Value,
    ctap::{Assertion, ES256, Key, Proof, THE_LOCK},
    error::{Error, Result},
    hid::Wait,
    pin::{self, POINT},
};

pub const TOUCHED: u8 = 0x01;
pub const VERIFIED: u8 = 0x04;
pub const WITH_A_CREDENTIAL: u8 = 0x40;

const HASH: usize = 32;

#[derive(Debug, PartialEq, Eq)]
struct Seen<'a> {
    count: u32,
    rest: &'a [u8],
    flags: u8,
}

impl Key {
    pub fn unlocks(
        &mut self,
        kept: &SecurityKey,
        proof: Proof<'_>,
        wait: &mut Wait<'_>,
    ) -> Result<u32> {
        let challenge = pin::drawn()?;

        let assertion = self.asserted(&kept.credential, &challenge, Some(proof), wait)?;

        verified(&assertion, kept, &challenge)
    }

    pub fn enrolled(
        &mut self,
        person: &str,
        proof: Proof<'_>,
        wait: &mut Wait<'_>,
    ) -> Result<SecurityKey> {
        let challenge = pin::drawn()?;

        let data = self.made(person, &challenge, proof, wait)?;

        credential_in(&data, !matches!(proof, Proof::Touch))
    }
}

pub fn verified(assertion: &Assertion, kept: &SecurityKey, challenge: &[u8]) -> Result<u32> {
    if assertion
        .credential
        .as_ref()
        .is_some_and(|credential| *credential != kept.credential)
    {
        return Err(Error::OtherKey);
    }

    let seen = seen(&assertion.data, kept.asks_who)?;
    let key = VerifyingKey::from_sec1_bytes(&kept.point).map_err(|_| Error::BadPoint)?;
    let signature =
        DerSignature::try_from(assertion.signature.as_slice()).map_err(|_| Error::NotSigned)?;
    let signed = Sha256::new()
        .chain_update(&assertion.data)
        .chain_update(challenge)
        .finalize();

    key.verify_prehash(&signed, &signature)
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

fn seen(data: &[u8], asks_who: bool) -> Result<Seen<'_>> {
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

fn credential_in(data: &[u8], asks_who: bool) -> Result<SecurityKey> {
    const MODEL: usize = 16;
    const LONGEST_CREDENTIAL: usize = 1023;

    let missing = || Error::Missing {
        what: "the key it made",
    };
    let seen = seen(data, asks_who)?;

    if seen.flags & WITH_A_CREDENTIAL == 0 {
        return Err(missing());
    }

    let (_, rest) = seen.rest.split_first_chunk::<MODEL>().ok_or_else(missing)?;
    let (length, rest) = rest.split_first_chunk::<2>().ok_or_else(missing)?;
    let length = usize::from(u16::from_be_bytes(*length));

    let (credential, rest) = rest
        .split_at_checked(length)
        .filter(|_| (1..=LONGEST_CREDENTIAL).contains(&length))
        .ok_or_else(missing)?;

    let (offered, _) = Value::decoded(rest)?;

    let is_of_our_kind = offered.at(3) == Some(&Value::signed(ES256));
    let point: [u8; POINT] = pin::point_offered(&offered)
        .filter(|_| is_of_our_kind)
        .ok_or_else(missing)?;

    VerifyingKey::from_sec1_bytes(&point).map_err(|_| Error::BadPoint)?;

    Ok(SecurityKey {
        credential: credential.to_vec(),
        point,
        asks_who,
        count: seen.count,
        added: 0,
        name: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::{DerSignature, SigningKey, signature::hazmat::PrehashSigner};
    use sha2::{Digest, Sha256};
    use vde_password::SecurityKey;

    use super::{TOUCHED, VERIFIED, WITH_A_CREDENTIAL, credential_in, verified};
    use crate::{
        ctap::{Assertion, THE_LOCK},
        error::Error,
        pin::{drawn_key, point_of_key},
    };

    struct Signer {
        key: SigningKey,
        kept: SecurityKey,
    }

    impl Signer {
        fn new() -> Self {
            let secret = drawn_key().unwrap();

            Self {
                kept: SecurityKey {
                    credential: vec![5; 32],
                    point: point_of_key(&secret.public_key()).unwrap(),
                    asks_who: true,
                    count: 10,
                    added: 0,
                    name: String::new(),
                },
                key: SigningKey::from(secret),
            }
        }

        fn signs(&self, data: Vec<u8>, challenge: &[u8]) -> Assertion {
            let signed = Sha256::new()
                .chain_update(&data)
                .chain_update(challenge)
                .finalize();
            let signature: DerSignature = self.key.sign_prehash(&signed).unwrap();

            Assertion {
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

    #[test]
    fn a_made_key_cut_short_or_claiming_more_than_it_brings_is_refused() {
        let mut data = saw(THE_LOCK, TOUCHED | WITH_A_CREDENTIAL, 0);

        data.extend([0; 16]);
        data.extend(u16::MAX.to_be_bytes());
        data.extend([1; 40]);

        for length in 0..=data.len() {
            assert!(credential_in(&data[..length], false).is_err());
        }

        assert!(matches!(
            credential_in(&saw(THE_LOCK, TOUCHED, 0), false),
            Err(Error::Missing { .. })
        ));
    }
}

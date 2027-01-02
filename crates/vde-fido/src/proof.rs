use p256::ecdsa::VerifyingKey;
use vde_proof::{
    Challenge, POINT, Purpose, SecurityKey, Signed, WITH_A_CREDENTIAL, seen, verified,
};

use crate::{
    cbor::Value,
    ctap::{ES256, Key, Proof},
    error::{Error, Result},
    hid::Wait,
    pin,
};

impl Key {
    pub fn unlocks(
        &mut self,
        kept: &SecurityKey,
        proof: Proof<'_>,
        wait: &mut Wait<'_>,
    ) -> Result<u32> {
        let to_be_signed = Challenge::drawn()?.to_be_signed(Purpose::Lock);

        self.signs(kept, &to_be_signed, proof, wait)
            .map(|(count, _)| count)
    }

    pub fn signs(
        &mut self,
        kept: &SecurityKey,
        to_be_signed: &[u8],
        proof: Proof<'_>,
        wait: &mut Wait<'_>,
    ) -> Result<(u32, Signed)> {
        let signed = self.asserted(&kept.credential, to_be_signed, Some(proof), wait)?;
        let count = verified(&signed, kept, to_be_signed)?;

        Ok((count, signed))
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
    use sha2::{Digest, Sha256};
    use vde_proof::{THE_LOCK, TOUCHED, WITH_A_CREDENTIAL};

    use super::credential_in;
    use crate::error::Error;

    fn saw(flags: u8) -> Vec<u8> {
        let mut data = Sha256::digest(THE_LOCK).to_vec();

        data.push(flags);
        data.extend(0_u32.to_be_bytes());
        data
    }

    #[test]
    fn a_made_key_cut_short_or_claiming_more_than_it_brings_is_refused() {
        let mut data = saw(TOUCHED | WITH_A_CREDENTIAL);

        data.extend([0; 16]);
        data.extend(u16::MAX.to_be_bytes());
        data.extend([1; 40]);

        for length in 0..=data.len() {
            assert!(credential_in(&data[..length], false).is_err());
        }

        assert!(matches!(
            credential_in(&saw(TOUCHED), false),
            Err(Error::Missing { .. })
        ));
    }
}

use std::fmt;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize};
use vde_core::Secret;
use zeroize::Zeroizing;

use crate::{
    bytes::Bytes,
    error::{Error, Result},
};

const LONG: usize = 32;
const NONCE: usize = 24;
const MEMORY: u32 = 64 * 1024;
const PASSES: u32 = 3;

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "Bytes", into = "Bytes")]
pub struct Key(Zeroizing<[u8; LONG]>);

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct Recipe {
    salt: [u8; 16],
    memory: u32,
    passes: u32,
    lanes: u32,
}

impl Key {
    pub fn random() -> Result<Self> {
        let mut key = Zeroizing::new([0; LONG]);

        fill(key.as_mut_slice())?;
        Ok(Self(key))
    }

    pub fn seals(&self, plain: &[u8], beside: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0; NONCE];

        fill(&mut nonce)?;

        let sealed = self
            .cipher()
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: plain,
                    aad: beside,
                },
            )
            .map_err(|_| Error::Damaged)?;

        Ok([nonce.as_slice(), &sealed].concat())
    }

    pub fn opens(&self, sealed: &[u8], beside: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        let (nonce, sealed) = sealed.split_first_chunk::<NONCE>()?;

        self.cipher()
            .decrypt(
                &XNonce::from(*nonce),
                Payload {
                    msg: sealed,
                    aad: beside,
                },
            )
            .ok()
            .map(Zeroizing::new)
    }

    pub(crate) fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut key = Zeroizing::new([0; LONG]);

        if bytes.len() != LONG {
            return None;
        }

        key.copy_from_slice(bytes);
        Some(Self(key))
    }

    pub(crate) fn reveal(&self) -> &[u8] {
        self.0.as_slice()
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(self.0.as_slice().try_into().expect("a key is this long"))
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Key")
    }
}

impl From<Key> for Bytes {
    fn from(key: Key) -> Self {
        Self::of(key.reveal())
    }
}

impl TryFrom<Bytes> for Key {
    type Error = &'static str;

    fn try_from(bytes: Bytes) -> std::result::Result<Self, Self::Error> {
        Self::from_bytes(bytes.reveal()).ok_or("a key has another length")
    }
}

impl Recipe {
    pub fn fresh() -> Result<Self> {
        let mut salt = [0; 16];

        fill(&mut salt)?;

        Ok(Self {
            salt,
            memory: MEMORY,
            passes: PASSES,
            lanes: 1,
        })
    }

    pub fn makes(&self, of: &Secret) -> Result<Key> {
        const MOST_MEMORY: u32 = 256 * 1024;
        const MOST_PASSES: u32 = 10;
        const MOST_LANES: u32 = 4;

        let Self {
            salt,
            memory,
            passes,
            lanes,
        } = *self;

        let is_cheap = memory < MEMORY || passes < PASSES;
        let is_dear = memory > MOST_MEMORY || passes > MOST_PASSES || lanes > MOST_LANES;

        if is_cheap || is_dear {
            return Err(Error::OddRecipe {
                memory,
                passes,
                lanes,
            });
        }

        let mut key = Zeroizing::new([0; LONG]);

        Params::new(memory, passes, lanes, Some(LONG))
            .and_then(|costs| {
                Argon2::new(Algorithm::Argon2id, Version::V0x13, costs).hash_password_into(
                    of.reveal().as_bytes(),
                    &salt,
                    key.as_mut_slice(),
                )
            })
            .map_err(|source| Error::KeyNotMade { source })?;

        Ok(Key(key))
    }
}

pub fn fill(bytes: &mut [u8]) -> Result<()> {
    getrandom::fill(bytes).map_err(|source| Error::NoRandomness { source })
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;

    use super::{Key, Recipe};
    use crate::error::Error;

    #[test]
    fn only_the_same_password_and_salt_make_the_same_key() {
        let (recipe, other) = (Recipe::fresh().unwrap(), Recipe::fresh().unwrap());
        let key = recipe.makes(&Secret::of("open")).unwrap();

        assert_eq!(recipe.makes(&Secret::of("open")).unwrap(), key);
        assert_ne!(recipe.makes(&Secret::of("Open")).unwrap(), key);
        assert_ne!(other.makes(&Secret::of("open")).unwrap(), key);
    }

    #[test]
    fn a_recipe_that_would_take_all_the_memory_or_make_guessing_cheap_is_refused() {
        let usual = Recipe::fresh().unwrap();
        let odd_ones = [
            Recipe {
                memory: u32::MAX,
                ..usual
            },
            Recipe { memory: 8, ..usual },
            Recipe { passes: 1, ..usual },
        ];

        for odd in odd_ones {
            assert!(matches!(
                odd.makes(&Secret::of("open")),
                Err(Error::OddRecipe { .. })
            ));
        }
    }

    #[test]
    fn what_is_sealed_opens_only_whole_with_its_key_and_what_lay_beside_it() {
        let (key, other) = (Key::random().unwrap(), Key::random().unwrap());
        let sealed = key.seals(b"secret", b"beside").unwrap();

        assert_eq!(key.opens(&sealed, b"beside").unwrap().as_slice(), b"secret");
        assert!(other.opens(&sealed, b"beside").is_none());
        assert!(key.opens(&sealed, b"besides").is_none());
        assert!(key.opens(&sealed[..sealed.len() - 1], b"beside").is_none());
        assert!(key.opens(b"short", b"beside").is_none());

        for at in 0..sealed.len() {
            let mut changed = sealed.clone();

            changed[at] ^= 1;

            assert!(key.opens(&changed, b"beside").is_none(), "byte {at}");
        }
    }
}

use std::fmt::{self, Write};

use md5::Md5;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};
use thiserror::Error;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum Algorithm {
    Md5,
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Checksum {
    algorithm: Algorithm,
    value: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum NotAChecksum {
    #[error("{length} letters fit no known checksum")]
    Length { length: usize },
    #[error("{letter:?} does not belong in a checksum")]
    Letter { letter: char },
}

pub(crate) enum Hasher {
    Md5(Md5),
    Sha1(Sha1),
    Sha256(Sha256),
    Sha384(Sha384),
    Sha512(Sha512),
}

impl Algorithm {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha256 => "SHA-256",
            Self::Sha384 => "SHA-384",
            Self::Sha512 => "SHA-512",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().replace(['-', '_'], "").as_str() {
            "md5" => Some(Self::Md5),
            "sha" | "sha1" => Some(Self::Sha1),
            "sha256" => Some(Self::Sha256),
            "sha384" => Some(Self::Sha384),
            "sha512" => Some(Self::Sha512),
            _ => None,
        }
    }

    pub(crate) const fn length(self) -> usize {
        match self {
            Self::Md5 => 16,
            Self::Sha1 => 20,
            Self::Sha256 => 32,
            Self::Sha384 => 48,
            Self::Sha512 => 64,
        }
    }

    pub(crate) fn hasher(self) -> Hasher {
        match self {
            Self::Md5 => Hasher::Md5(Md5::default()),
            Self::Sha1 => Hasher::Sha1(Sha1::default()),
            Self::Sha256 => Hasher::Sha256(Sha256::default()),
            Self::Sha384 => Hasher::Sha384(Sha384::default()),
            Self::Sha512 => Hasher::Sha512(Sha512::default()),
        }
    }
}

impl fmt::Display for Algorithm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl Checksum {
    pub fn read(text: &str) -> Result<Self, NotAChecksum> {
        let text = text.trim();
        let (named, digits) = text
            .split_once([':', '='])
            .map_or((None, text), |(name, digits)| {
                (Algorithm::named(name.trim()), digits.trim())
            });

        let value = from_hex(digits)?;
        let algorithm = [
            Algorithm::Md5,
            Algorithm::Sha1,
            Algorithm::Sha256,
            Algorithm::Sha384,
            Algorithm::Sha512,
        ]
        .into_iter()
        .find(|algorithm| algorithm.length() == value.len())
        .filter(|algorithm| named.is_none_or(|named| named == *algorithm))
        .ok_or(NotAChecksum::Length {
            length: digits.len(),
        })?;

        Ok(Self { algorithm, value })
    }

    pub(crate) fn of_bytes(algorithm: Algorithm, value: Vec<u8>) -> Option<Self> {
        (value.len() == algorithm.length()).then_some(Self { algorithm, value })
    }

    pub const fn algorithm(&self) -> Algorithm {
        self.algorithm
    }

    pub fn digits(&self) -> String {
        to_hex(&self.value)
    }
}

impl fmt::Debug for Checksum {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.algorithm, self.digits())
    }
}

impl Hasher {
    pub(crate) fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Md5(hasher) => hasher.update(bytes),
            Self::Sha1(hasher) => hasher.update(bytes),
            Self::Sha256(hasher) => hasher.update(bytes),
            Self::Sha384(hasher) => hasher.update(bytes),
            Self::Sha512(hasher) => hasher.update(bytes),
        }
    }

    pub(crate) fn finish(self) -> Vec<u8> {
        match self {
            Self::Md5(hasher) => hasher.finalize().to_vec(),
            Self::Sha1(hasher) => hasher.finalize().to_vec(),
            Self::Sha256(hasher) => hasher.finalize().to_vec(),
            Self::Sha384(hasher) => hasher.finalize().to_vec(),
            Self::Sha512(hasher) => hasher.finalize().to_vec(),
        }
    }
}

pub(crate) fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");

        text
    })
}

pub(crate) fn from_hex(text: &str) -> Result<Vec<u8>, NotAChecksum> {
    let digits = text
        .chars()
        .map(|letter| letter.to_digit(16).ok_or(NotAChecksum::Letter { letter }))
        .collect::<Result<Vec<u32>, _>>()?;

    if digits.len() % 2 != 0 {
        return Err(NotAChecksum::Length {
            length: digits.len(),
        });
    }

    Ok(digits
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|pair| u8::try_from(pair[0] * 16 + pair[1]).ok())
        .collect())
}

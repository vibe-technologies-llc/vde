use std::fmt;

use curve25519_dalek::MontgomeryPoint;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::{
    Garbled,
    coding::{Field, Value, Writer},
};

pub(crate) const KEY: usize = 32;

#[derive(Debug, Error)]
#[error("the system gives no random bytes")]
pub struct NoChance(#[from] getrandom::Error);

pub(crate) fn by_chance<const LENGTH: usize>() -> Result<[u8; LENGTH], NoChance> {
    let mut bytes = [0; LENGTH];

    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

macro_rules! fixed {
    ($(#[$meta:meta])* $name:ident, $length:expr) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name([u8; $length]);

        impl $name {
            pub const LENGTH: usize = $length;

            pub const fn new(bytes: [u8; $length]) -> Self {
                Self(bytes)
            }

            pub const fn bytes(&self) -> &[u8; $length] {
                &self.0
            }

            pub fn of_slice(bytes: &[u8]) -> Option<Self> {
                bytes.try_into().ok().map(Self)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0
                    .iter()
                    .try_for_each(|byte| write!(formatter, "{byte:02x}"))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(formatter, "{}(", stringify!($name))?;
                self.0[..4]
                    .iter()
                    .try_for_each(|byte| write!(formatter, "{byte:02x}"))?;
                formatter.write_str("…)")
            }
        }

        impl Field for $name {
            type Held = Option<Self>;

            fn put(&self, field: u32, out: &mut Writer) {
                self.0.put(field, out);
            }

            fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
                let mut bytes = None;

                <[u8; $length]>::take(&mut bytes, field, value)?;
                *held = bytes.map(Self);
                Ok(())
            }

            fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
                held.ok_or(Garbled::Missing { field })
            }
        }
    };
}

fixed!(PublicKey, KEY);
fixed!(TransferId, 16);
fixed!(PictureId, 16);

impl TransferId {
    pub fn by_chance() -> Result<Self, NoChance> {
        by_chance().map(Self)
    }
}

impl PictureId {
    pub fn of(picture: &[u8]) -> Self {
        let mut short = [0; Self::LENGTH];

        short.copy_from_slice(&blake3::hash(picture).as_bytes()[..Self::LENGTH]);
        Self(short)
    }
}

#[derive(Clone)]
pub struct Identity {
    private: Zeroizing<[u8; KEY]>,
    public: PublicKey,
}

impl Identity {
    pub fn by_chance() -> Result<Self, NoChance> {
        by_chance().map(|bytes| Self::of(Zeroizing::new(bytes)))
    }

    pub(crate) fn of(private: Zeroizing<[u8; KEY]>) -> Self {
        let public = PublicKey(MontgomeryPoint::mul_base_clamped(*private).to_bytes());

        Self { private, public }
    }

    pub const fn public(&self) -> PublicKey {
        self.public
    }

    pub(crate) fn private(&self) -> &[u8; KEY] {
        &self.private
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Identity")
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct OneTimeSecret(Zeroizing<[u8; Self::LENGTH]>);

impl OneTimeSecret {
    pub(crate) const LENGTH: usize = 16;

    pub fn by_chance() -> Result<Self, NoChance> {
        by_chance().map(Self::new)
    }

    pub(crate) fn new(bytes: [u8; Self::LENGTH]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub(crate) fn bytes(&self) -> &[u8; Self::LENGTH] {
        &self.0
    }

    pub(crate) fn stretched(&self) -> Zeroizing<[u8; KEY]> {
        const MEANT_FOR: &str = "vde-tether 2027-01 one-time secret of a pairing";

        Zeroizing::new(blake3::derive_key(MEANT_FOR, self.0.as_slice()))
    }
}

impl fmt::Debug for OneTimeSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("OneTimeSecret(…)")
    }
}

#[cfg(test)]
mod tests {
    use super::{Identity, OneTimeSecret, PictureId};

    #[test]
    fn what_is_secret_is_never_written_out() {
        let identity = Identity::by_chance().unwrap();
        let secret = OneTimeSecret::new([0xab; 16]);

        let hex = identity.private()[..4]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();

        assert!(!format!("{identity:?}").contains(&hex));
        assert_eq!(format!("{secret:?}"), "OneTimeSecret(…)");
    }

    #[test]
    fn two_identities_and_two_pictures_are_told_apart() {
        assert_ne!(
            Identity::by_chance().unwrap().public(),
            Identity::by_chance().unwrap().public()
        );
        assert_ne!(PictureId::of(b"one"), PictureId::of(b"two"));
        assert_eq!(PictureId::of(b"one"), PictureId::of(b"one"));
    }
}

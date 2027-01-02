use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

pub const CHALLENGE: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Challenge([u8; CHALLENGE]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose<'a> {
    Lock,
    SignIn { person: &'a str },
    Polkit { person: &'a str },
}

impl Challenge {
    pub fn drawn() -> Result<Self> {
        let mut drawn = [0; CHALLENGE];

        getrandom::fill(&mut drawn).map_err(|source| Error::NoChance { source })?;
        Ok(Self(drawn))
    }

    pub const fn of(bytes: [u8; CHALLENGE]) -> Self {
        Self(bytes)
    }

    pub const fn bytes(self) -> [u8; CHALLENGE] {
        self.0
    }

    pub fn to_be_signed(self, purpose: Purpose<'_>) -> [u8; CHALLENGE] {
        let (name, person) = match purpose {
            Purpose::Lock => return self.0,
            Purpose::SignIn { person } => (&b"vde sign in\0"[..], person),
            Purpose::Polkit { person } => (&b"vde polkit\0"[..], person),
        };

        Sha256::new()
            .chain_update(name)
            .chain_update(self.0)
            .chain_update(person)
            .finalize()
            .into()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{Challenge, Purpose};

    #[test]
    fn what_is_signed_for_one_purpose_or_person_is_worth_nothing_for_another() {
        let challenge = Challenge::of([7; 32]);

        let signed: HashSet<[u8; 32]> = [
            Purpose::Lock,
            Purpose::SignIn { person: "ada" },
            Purpose::SignIn { person: "bea" },
            Purpose::Polkit { person: "ada" },
            Purpose::Polkit { person: "bea" },
        ]
        .into_iter()
        .map(|purpose| challenge.to_be_signed(purpose))
        .collect();

        assert_eq!(signed.len(), 5);
    }

    #[test]
    fn no_challenge_is_drawn_twice() {
        assert_ne!(Challenge::drawn().unwrap(), Challenge::drawn().unwrap());
    }
}

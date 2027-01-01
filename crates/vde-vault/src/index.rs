use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::{
    bytes::Bytes,
    content::{Content, Rule},
    error::Result,
    item::{Attributes, Id},
    key::fill,
};

const NEVER: &str = "may never read";

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Index {
    salt: Bytes,
    pub rings: Vec<String>,
    pub usual: String,
    pub known: Vec<Known>,
    never: Vec<Bytes>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Known {
    pub id: Id,
    pub ring: String,
    marks: Vec<Bytes>,
}

impl Index {
    pub fn of(content: &Content) -> Result<Self> {
        let mut salt = [0; 32];

        fill(&mut salt)?;

        let known = content
            .items()
            .map(|(ring, item)| Known {
                id: item.id,
                ring: ring.id.clone(),
                marks: marks(&salt, &item.attributes),
            })
            .collect();

        let never = content
            .rules
            .iter()
            .filter(|(_, rule)| **rule == Rule::Never)
            .map(|(program, _)| mark(&salt, NEVER, program))
            .collect();

        Ok(Self {
            salt: Bytes::of(&salt),
            rings: content.rings.iter().map(|ring| ring.id.clone()).collect(),
            usual: content.usual.clone(),
            known,
            never,
        })
    }

    pub fn is_never_read_by(&self, program: &str) -> bool {
        self.never
            .contains(&mark(self.salt.reveal(), NEVER, program))
    }

    pub fn with_all(&self, wanted: &Attributes) -> impl Iterator<Item = &Known> {
        let wanted = marks(self.salt.reveal(), wanted);

        self.known
            .iter()
            .filter(move |known| wanted.iter().all(|mark| known.marks.contains(mark)))
    }
}

fn marks(salt: &[u8], attributes: &Attributes) -> Vec<Bytes> {
    attributes
        .iter()
        .map(|(name, value)| mark(salt, name, value))
        .collect()
}

fn mark(salt: &[u8], name: &str, value: &str) -> Bytes {
    const LONG: usize = 16;

    let mut mark = Hmac::<Sha256>::new_from_slice(salt).expect("any length is taken");

    mark.update(&(name.len() as u64).to_le_bytes());
    mark.update(name.as_bytes());
    mark.update(value.as_bytes());
    Bytes::of(&mark.finalize().into_bytes()[..LONG])
}

#[cfg(test)]
mod tests {
    use super::Index;
    use crate::{
        content::{Content, Rule, USUAL},
        item::{Attributes, Item},
    };

    fn attributes<const MANY: usize>(told: [(&str, &str); MANY]) -> Attributes {
        told.map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into()
    }

    #[test]
    fn what_is_kept_is_found_without_being_opened_and_says_nothing_of_itself() {
        let mut content = Content::default();

        let id = content
            .keeps(
                USUAL,
                Item {
                    attributes: attributes([("server", "example.org"), ("user", "nora")]),
                    ..Item::default()
                },
                true,
                1,
            )
            .unwrap();
        let index = Index::of(&content).unwrap();
        let found = |wanted: &Attributes| {
            index
                .with_all(wanted)
                .map(|known| known.id)
                .collect::<Vec<_>>()
        };

        assert_eq!(found(&attributes([("user", "nora")])), [id]);
        assert_eq!(found(&Attributes::new()), [id]);
        assert_eq!(found(&attributes([("user", "ben")])), []);
        assert_eq!(found(&attributes([("usern", "ora")])), []);

        let told = serde_json::to_string(&index).unwrap();

        assert!(!told.contains("example") && !told.contains("nora"));
    }

    #[test]
    fn who_may_never_read_is_known_without_being_opened_and_is_not_named() {
        let mut content = Content::default();

        content.is_ruled("/usr/bin/gh".to_owned(), Rule::Never);
        content.is_ruled("/usr/bin/git".to_owned(), Rule::Always);

        let index = Index::of(&content).unwrap();
        let told = serde_json::to_string(&index).unwrap();

        assert!(index.is_never_read_by("/usr/bin/gh"));
        assert!(!index.is_never_read_by("/usr/bin/git"));
        assert!(!Index::default().is_never_read_by("/usr/bin/gh"));
        assert!(!told.contains("/usr/bin"));
    }
}

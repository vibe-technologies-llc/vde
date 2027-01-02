use std::path::PathBuf;

use thiserror::Error;
use vde_tether::words::Kind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wishes {
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) is_on_the_network: bool,
    pub(crate) is_an_errand: bool,
    pub(crate) keep: Option<PathBuf>,
    pub(crate) into: Option<PathBuf>,
    pub(crate) pair: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub(crate) enum NoWish {
    #[error("`{word}` is no wish; --help lists them")]
    Unknown { word: String },
    #[error("`{word}` needs something after it")]
    NothingSaid { word: String },
    #[error("`{said}` cannot be read after `{word}`")]
    NotUnderstood { word: String, said: String },
}

impl Default for Wishes {
    fn default() -> Self {
        Self {
            name: "A phone".to_owned(),
            kind: Kind::Phone,
            is_on_the_network: false,
            is_an_errand: false,
            keep: None,
            into: None,
            pair: None,
        }
    }
}

impl Wishes {
    pub(crate) fn read(words: &[String]) -> Result<Self, NoWish> {
        let mut wishes = Self::default();
        let mut words = words.iter();

        while let Some(word) = words.next() {
            if word == "--network" {
                wishes.is_on_the_network = true;
                continue;
            }

            if word == "--errand" {
                wishes.is_an_errand = true;
                continue;
            }

            let is_known = matches!(
                word.as_str(),
                "--name" | "--kind" | "--keep" | "--into" | "--pair"
            );

            if !is_known {
                return Err(NoWish::Unknown { word: word.clone() });
            }

            let said = words
                .next()
                .ok_or_else(|| NoWish::NothingSaid { word: word.clone() })?;
            let not_understood = || NoWish::NotUnderstood {
                word: word.clone(),
                said: said.clone(),
            };

            match word.as_str() {
                "--name" => wishes.name.clone_from(said),
                "--kind" => wishes.kind = read_kind(said).ok_or_else(not_understood)?,
                "--keep" => wishes.keep = Some(said.into()),
                "--into" => wishes.into = Some(said.into()),
                _ => wishes.pair = Some(said.clone()),
            }
        }

        Ok(wishes)
    }
}

fn read_kind(said: &str) -> Option<Kind> {
    Some(match said {
        "phone" => Kind::Phone,
        "tablet" => Kind::Tablet,
        "computer" => Kind::Computer,
        "laptop" => Kind::Laptop,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use vde_tether::words::Kind;

    use super::{NoWish, Wishes};

    fn read(line: &str) -> Result<Wishes, NoWish> {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();

        Wishes::read(&words)
    }

    #[test]
    fn wishes_are_read_with_their_values() {
        let wishes = read("--name Laptop --kind laptop --network --keep kept").unwrap();

        assert_eq!(wishes.name, "Laptop");
        assert_eq!(wishes.kind, Kind::Laptop);
        assert!(wishes.is_on_the_network);
        assert_eq!(wishes.keep.as_deref(), Some(std::path::Path::new("kept")));
    }

    #[test]
    fn what_cannot_be_wished_is_named() {
        assert!(matches!(read("--prot 1"), Err(NoWish::Unknown { .. })));
        assert!(matches!(read("--kind"), Err(NoWish::NothingSaid { .. })));
        assert!(matches!(
            read("--kind watch"),
            Err(NoWish::NotUnderstood { .. })
        ));
    }
}

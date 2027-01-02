use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use thiserror::Error;
use vde_tether::{PORT, Settings};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wishes {
    pub(crate) name: String,
    pub(crate) port: u16,
    pub(crate) places: Vec<Spot>,
    pub(crate) is_on_the_network: bool,
    pub(crate) keep: Option<PathBuf>,
    pub(crate) into: Option<PathBuf>,
    pub(crate) code_lives: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Whole(SocketAddr),
    WhereItListens(IpAddr),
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

impl Spot {
    pub(crate) fn at(self, port: u16) -> SocketAddr {
        match self {
            Self::Whole(place) => place,
            Self::WhereItListens(address) => SocketAddr::new(address, port),
        }
    }

    fn read(said: &str) -> Option<Self> {
        said.parse()
            .map(Self::Whole)
            .or_else(|_| said.parse().map(Self::WhereItListens))
            .ok()
    }
}

impl Default for Wishes {
    fn default() -> Self {
        Self {
            name: "A computer".to_owned(),
            port: PORT,
            places: Vec::new(),
            is_on_the_network: false,
            keep: None,
            into: None,
            code_lives: Settings::CODE_LIVES,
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

            let is_known = matches!(
                word.as_str(),
                "--name" | "--port" | "--place" | "--keep" | "--into" | "--code-lives"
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
                "--port" => wishes.port = said.parse().map_err(|_| not_understood())?,
                "--place" => wishes
                    .places
                    .push(Spot::read(said).ok_or_else(not_understood)?),
                "--keep" => wishes.keep = Some(said.into()),
                "--into" => wishes.into = Some(said.into()),

                _ => {
                    wishes.code_lives =
                        Duration::from_secs(said.parse().map_err(|_| not_understood())?);
                }
            }
        }

        Ok(wishes)
    }
}

#[cfg(test)]
mod tests {
    use super::{NoWish, Spot, Wishes};

    fn read(line: &str) -> Result<Wishes, NoWish> {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();

        Wishes::read(&words)
    }

    #[test]
    fn wishes_are_read_and_a_place_takes_the_port_it_lacks() {
        let wishes = read("--port 0 --place 10.0.2.2 --place 10.0.2.2:9 --name Desk").unwrap();

        assert_eq!((wishes.port, wishes.name.as_str()), (0, "Desk"));
        assert_eq!(
            wishes
                .places
                .iter()
                .map(|spot| spot.at(7))
                .collect::<Vec<_>>(),
            [([10, 0, 2, 2], 7).into(), ([10, 0, 2, 2], 9).into()]
        );
        assert!(matches!(wishes.places[0], Spot::WhereItListens(_)));
    }

    #[test]
    fn what_cannot_be_wished_is_named() {
        assert!(matches!(read("--prot 1"), Err(NoWish::Unknown { .. })));
        assert!(matches!(read("--port"), Err(NoWish::NothingSaid { .. })));
        assert!(matches!(
            read("--port far"),
            Err(NoWish::NotUnderstood { .. })
        ));
    }
}

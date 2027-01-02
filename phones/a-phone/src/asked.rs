use std::{path::PathBuf, str::FromStr};

use thiserror::Error;
use vde_tether::{Attention, Power, Powers, TransferId, words::PlayerCommand};

use crate::told::{POWERS, unwritten};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Pair(String),
    CallPairingOff,
    Known,
    Forget,
    Name(String),
    Allow(Powers),
    AddPlace(String),
    Attend(Attention),
    LookUp,
    Battery {
        percent: u8,
        is_charging: bool,
    },
    Clipboard(String),
    Link(String),
    Ring(bool),
    Notice {
        key: String,
        picture: Option<PathBuf>,
        title: String,
        text: String,
    },
    NoticeEnds(String),
    Press {
        key: String,
        button: Option<u32>,
    },
    Answer {
        key: String,
        button: u32,
        answer: String,
    },
    PutAway(String),
    Playing {
        title: String,
        artist: String,
    },
    PlayingEnds,
    Order {
        key: String,
        command: PlayerCommand,
        value: Option<u64>,
    },
    Send {
        path: PathBuf,
        again: Option<TransferId>,
    },
    Picture(PathBuf),
    Takes(Takes),
    Take(TransferId),
    Refuse(TransferId),
    CallOff(TransferId),
    Echo(bool),
    GoAway,
    ComeBack,
    BeginAnew,
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Takes {
    #[default]
    Yes,
    No,
    Ask,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub(crate) enum NoOrder {
    #[error("`{word}` is no order; --help lists them")]
    Unknown { word: String },
    #[error("`{word}` needs more after it")]
    NothingSaid { word: String },
    #[error("`{said}` cannot be read after `{word}`")]
    NotUnderstood { word: String, said: String },
}

struct Rest<'a> {
    word: &'a str,
    rest: &'a str,
}

impl<'a> Rest<'a> {
    fn one(&mut self) -> Result<&'a str, NoOrder> {
        let (one, rest) = self.rest.split_once(' ').unwrap_or((self.rest, ""));

        self.rest = rest.trim_start();

        if one.is_empty() {
            return Err(NoOrder::NothingSaid {
                word: self.word.to_owned(),
            });
        }

        Ok(one)
    }

    fn read<T: FromStr>(&mut self) -> Result<T, NoOrder> {
        let said = self.one()?;

        said.parse().map_err(|_| self.not_understood(said))
    }

    fn read_if_there<T: FromStr>(&mut self) -> Result<Option<T>, NoOrder> {
        if self.rest.is_empty() {
            return Ok(None);
        }

        self.read().map(Some)
    }

    fn all(&self) -> Result<String, NoOrder> {
        if self.rest.is_empty() {
            return Err(NoOrder::NothingSaid {
                word: self.word.to_owned(),
            });
        }

        Ok(unwritten(self.rest))
    }

    fn path(&self) -> Result<PathBuf, NoOrder> {
        if self.rest.is_empty() {
            return Err(NoOrder::NothingSaid {
                word: self.word.to_owned(),
            });
        }

        Ok(PathBuf::from(self.rest))
    }

    fn two(&self) -> (String, String) {
        let (one, two) = self.rest.split_once('|').unwrap_or((self.rest, ""));

        (unwritten(one), unwritten(two))
    }

    fn yes_or_no(&mut self) -> Result<bool, NoOrder> {
        match self.one()? {
            "yes" => Ok(true),
            "no" => Ok(false),
            said => Err(self.not_understood(said)),
        }
    }

    fn transfer(&mut self) -> Result<TransferId, NoOrder> {
        let said = self.one()?;

        transfer(said).ok_or_else(|| self.not_understood(said))
    }

    fn not_understood(&self, said: &str) -> NoOrder {
        NoOrder::NotUnderstood {
            word: self.word.to_owned(),
            said: said.to_owned(),
        }
    }
}

impl Asked {
    pub(crate) fn read(line: &str) -> Result<Self, NoOrder> {
        let line = line.trim();
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));

        let mut rest = Rest {
            word,
            rest: rest.trim_start(),
        };

        Ok(match word {
            "pair" => Self::Pair(rest.one()?.to_owned()),
            "call-pairing-off" => Self::CallPairingOff,
            "known" => Self::Known,
            "forget" => Self::Forget,
            "name" => Self::Name(rest.all()?),
            "allow" => Self::Allow(powers(&mut rest)?),
            "add-place" => Self::AddPlace(rest.one()?.to_owned()),

            "attend" => Self::Attend(match rest.one()? {
                "front" => Attention::Front,
                "behind" => Attention::Behind,
                "resting" => Attention::Resting,
                said => return Err(rest.not_understood(said)),
            }),

            "look-up" => Self::LookUp,
            "battery" => Self::Battery {
                percent: rest.read()?,
                is_charging: rest.rest == "charging",
            },
            "clipboard" => Self::Clipboard(rest.all()?),
            "link" => Self::Link(rest.all()?),
            "ring" => Self::Ring(true),
            "stop-ringing" => Self::Ring(false),

            "notice" | "notice-picture" => {
                let key = unwritten(rest.one()?);
                let picture = match word {
                    "notice" => None,
                    _ => Some(rest.one()?.into()),
                };
                let (title, text) = rest.two();

                Self::Notice {
                    key,
                    picture,
                    title,
                    text,
                }
            }

            "notice-ends" => Self::NoticeEnds(rest.all()?),
            "press" => Self::Press {
                key: unwritten(rest.one()?),
                button: rest.read_if_there()?,
            },
            "answer" => Self::Answer {
                key: unwritten(rest.one()?),
                button: rest.read()?,
                answer: rest.all()?,
            },
            "put-away" => Self::PutAway(rest.all()?),

            "playing" => {
                let (title, artist) = rest.two();

                Self::Playing { title, artist }
            }

            "playing-ends" => Self::PlayingEnds,
            "order" => Self::Order {
                key: unwritten(rest.one()?),
                command: command(&mut rest)?,
                value: rest.read_if_there()?,
            },
            "send" => Self::Send {
                path: rest.path()?,
                again: None,
            },
            "send-again" => Self::Send {
                again: Some(rest.transfer()?),
                path: rest.path()?,
            },
            "picture" => Self::Picture(rest.path()?),

            "takes" => Self::Takes(match rest.one()? {
                "yes" => Takes::Yes,
                "no" => Takes::No,
                "ask" => Takes::Ask,
                said => return Err(rest.not_understood(said)),
            }),

            "take" => Self::Take(rest.transfer()?),
            "refuse" => Self::Refuse(rest.transfer()?),
            "call-off" => Self::CallOff(rest.transfer()?),
            "echo" => Self::Echo(rest.yes_or_no()?),
            "go-away" => Self::GoAway,
            "come-back" => Self::ComeBack,
            "begin-anew" => Self::BeginAnew,
            "quit" => Self::Quit,

            _ => {
                return Err(NoOrder::Unknown {
                    word: word.to_owned(),
                });
            }
        })
    }
}

fn powers(rest: &mut Rest<'_>) -> Result<Powers, NoOrder> {
    match rest.rest {
        "all" => return Ok(Powers::all()),
        "none" => return Ok(Powers::NONE),
        _ => {}
    }

    let mut powers = Powers::NONE.with(power(rest)?);

    while !rest.rest.is_empty() {
        powers = powers.with(power(rest)?);
    }

    Ok(powers)
}

fn power(rest: &mut Rest<'_>) -> Result<Power, NoOrder> {
    let said = rest.one()?;

    POWERS
        .iter()
        .find(|(_, name)| *name == said)
        .map(|(power, _)| *power)
        .ok_or_else(|| rest.not_understood(said))
}

fn command(rest: &mut Rest<'_>) -> Result<PlayerCommand, NoOrder> {
    Ok(match rest.one()? {
        "play-or-pause" => PlayerCommand::PlayOrPause,
        "play" => PlayerCommand::Play,
        "pause" => PlayerCommand::Pause,
        "next" => PlayerCommand::Next,
        "previous" => PlayerCommand::Previous,
        "stop" => PlayerCommand::Stop,
        "seek" => PlayerCommand::SeekTo,
        "volume" => PlayerCommand::SetVolume,
        said => return Err(rest.not_understood(said)),
    })
}

fn transfer(said: &str) -> Option<TransferId> {
    let (pairs, []) = said.as_bytes().as_chunks::<2>() else {
        return None;
    };

    let bytes = pairs
        .iter()
        .map(|pair| u8::from_str_radix(str::from_utf8(pair).ok()?, 16).ok())
        .collect::<Option<Vec<u8>>>()?;

    TransferId::of_slice(&bytes)
}

#[cfg(test)]
mod tests {
    use vde_tether::{Attention, Power, Powers, TransferId, words::PlayerCommand};

    use super::{Asked, NoOrder, Takes};

    #[test]
    fn orders_are_read_with_all_that_follows_them() {
        let transfer = TransferId::new([0x1f; 16]);
        let spelled = "1f".repeat(16);

        for (line, meant) in [
            (
                "pair VDE-PHONE:ABC",
                Asked::Pair("VDE-PHONE:ABC".to_owned()),
            ),
            ("call-pairing-off", Asked::CallPairingOff),
            (
                "add-place 127.0.0.1:23833",
                Asked::AddPlace("127.0.0.1:23833".to_owned()),
            ),
            ("attend behind", Asked::Attend(Attention::Behind)),
            ("look-up", Asked::LookUp),
            (
                " clipboard two  words ",
                Asked::Clipboard("two  words".to_owned()),
            ),
            (
                r"clipboard one\ntwo\\three",
                Asked::Clipboard("one\ntwo\\three".to_owned()),
            ),
            (
                "link https://example.org",
                Asked::Link("https://example.org".to_owned()),
            ),
            (
                "battery 80 charging",
                Asked::Battery {
                    percent: 80,
                    is_charging: true,
                },
            ),
            (
                "order music seek 9000",
                Asked::Order {
                    key: "music".to_owned(),
                    command: PlayerCommand::SeekTo,
                    value: Some(9000),
                },
            ),
            (
                "allow send-files open-links",
                Asked::Allow(Powers::NONE.with(Power::SendFiles).with(Power::OpenLinks)),
            ),
            ("takes ask", Asked::Takes(Takes::Ask)),
            (&format!("take {spelled}"), Asked::Take(transfer)),
            (
                &format!("send-again {spelled} /tmp/a file"),
                Asked::Send {
                    path: "/tmp/a file".into(),
                    again: Some(transfer),
                },
            ),
        ] {
            assert_eq!(Asked::read(line), Ok(meant), "{line}");
        }
    }

    #[test]
    fn what_is_no_order_is_named() {
        assert!(matches!(Asked::read("dance"), Err(NoOrder::Unknown { .. })));

        for line in ["pair", "add-place", "attend", "clipboard", "take", "allow"] {
            assert!(
                matches!(Asked::read(line), Err(NoOrder::NothingSaid { .. })),
                "{line}"
            );
        }

        for line in ["attend sleeping", "take 1f", "allow fly", "echo maybe"] {
            assert!(
                matches!(Asked::read(line), Err(NoOrder::NotUnderstood { .. })),
                "{line}"
            );
        }
    }
}

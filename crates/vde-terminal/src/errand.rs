use std::{
    ffi::{OsStr, OsString},
    io::{self, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        net::UnixStream,
    },
    path::PathBuf,
    sync::Arc,
};

use parking_lot::Mutex;

use crate::asked::Start;

const NOTHING: &str = "-";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Errand {
    pub does: Does,
    pub waits: bool,
    pub token: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    List,
    OpenAWindow(Start),
    OpenATab {
        beside: Option<u64>,
        start: Start,
    },
    Type {
        tab: Option<u64>,
        text: String,
        enters: bool,
    },
    Watch {
        tab: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub window: u64,
    pub tab: u64,
    pub is_shown: bool,
    pub running: Option<String>,
    pub folder: Option<PathBuf>,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("apps inside the terminal may not type into its tabs")]
    FromInside,

    #[error("the tab is asking for a password")]
    AsksForAPassword,

    #[error("the text would run without --enter")]
    RunsWithoutEnter,

    #[error("{why}")]
    NotStarted { why: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Listed(Listed),
    Opened { tab: u64 },
    Typed,
    Done(Option<i32>),
    Refused(Refusal),
}

#[derive(Clone, Debug)]
pub struct Asker(Arc<Mutex<UnixStream>>);

#[derive(Clone, Debug)]
pub struct Awaited {
    pub asker: Asker,
    pub waits: bool,
}

#[derive(Clone, Debug)]
pub struct Told {
    pub errand: Errand,
    pub asker: Asker,
}

impl Errand {
    pub fn said(&self) -> String {
        let (does, tab, rest) = match &self.does {
            Does::List => ("list", None, String::new()),
            Does::OpenAWindow(start) => ("window", None, start.said()),
            Does::OpenATab { beside, start } => ("tab", *beside, start.said()),

            Does::Type { tab, text, enters } => (
                if *enters { "enter" } else { "type" },
                *tab,
                in_hex(text.as_ref()),
            ),

            Does::Watch { tab } => ("watch", *tab, String::new()),
        };
        let waits = if self.waits { "waits" } else { NOTHING };
        let token = self
            .token
            .as_ref()
            .map_or_else(|| NOTHING.to_owned(), |token| in_hex(token.as_ref()));

        format!("{does} {waits} {} {token} {rest}", number_said(tab))
    }

    pub fn heard(said: &str) -> Option<Self> {
        let mut parts = said.splitn(5, ' ');

        let does = parts.next()?;
        let waits = parts.next()? == "waits";
        let tab = number_heard(parts.next()?)?;
        let token = parts
            .next()
            .filter(|token| *token != NOTHING)
            .and_then(text_heard);
        let rest = parts.next()?;

        let does = match does {
            "list" => Does::List,
            "window" => Does::OpenAWindow(Start::heard(rest)),

            "tab" => Does::OpenATab {
                beside: tab,
                start: Start::heard(rest),
            },

            "type" | "enter" => Does::Type {
                tab,
                text: text_heard(rest)?,
                enters: does == "enter",
            },

            "watch" => Does::Watch { tab },
            _ => return None,
        };

        Some(Self { does, waits, token })
    }

    pub const fn tab(&self) -> Option<u64> {
        match self.does {
            Does::List | Does::OpenAWindow(_) => None,

            Does::OpenATab { beside: tab, .. } | Does::Type { tab, .. } | Does::Watch { tab } => {
                tab
            }
        }
    }
}

impl Answer {
    fn said(&self) -> String {
        match self {
            Self::Listed(listed) => {
                let folder = listed.folder.as_ref().map(|folder| folder.as_os_str());
                let running = listed.running.as_deref().unwrap_or_default();

                format!(
                    "listed {} {} {} {} {} {}",
                    listed.window,
                    listed.tab,
                    u8::from(listed.is_shown),
                    in_hex(running.as_ref()),
                    in_hex(folder.unwrap_or_default()),
                    in_hex(listed.title.as_ref()),
                )
            }

            Self::Opened { tab } => format!("opened {tab}"),
            Self::Typed => "typed".to_owned(),
            Self::Done(None) => format!("done {NOTHING}"),
            Self::Done(Some(code)) => format!("done {code}"),
            Self::Refused(Refusal::FromInside) => "inside".to_owned(),
            Self::Refused(Refusal::AsksForAPassword) => "password".to_owned(),
            Self::Refused(Refusal::RunsWithoutEnter) => "runs".to_owned(),

            Self::Refused(Refusal::NotStarted { why }) => {
                format!("failed {}", in_hex(why.as_ref()))
            }
        }
    }

    pub fn heard(said: &str) -> Option<Self> {
        let mut parts = said.split(' ');

        Some(match parts.next()? {
            "listed" => Self::Listed(Listed {
                window: parts.next()?.parse().ok()?,
                tab: parts.next()?.parse().ok()?,
                is_shown: parts.next()? == "1",
                running: text_heard(parts.next()?).filter(|running| !running.is_empty()),
                folder: out_of_hex(parts.next()?)
                    .filter(|folder| !folder.is_empty())
                    .map(PathBuf::from),
                title: text_heard(parts.next()?)?,
            }),

            "opened" => Self::Opened {
                tab: parts.next()?.parse().ok()?,
            },

            "typed" => Self::Typed,

            "done" => Self::Done(match parts.next()? {
                NOTHING => None,
                code => Some(code.parse().ok()?),
            }),

            "inside" => Self::Refused(Refusal::FromInside),
            "password" => Self::Refused(Refusal::AsksForAPassword),
            "runs" => Self::Refused(Refusal::RunsWithoutEnter),

            "failed" => Self::Refused(Refusal::NotStarted {
                why: text_heard(parts.next()?)?,
            }),

            _ => return None,
        })
    }
}

impl Asker {
    pub fn over(stream: UnixStream) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        Ok(Self(Arc::new(Mutex::new(stream))))
    }

    pub fn hears(&self, answer: &Answer) {
        let mut line = answer.said();

        line.push('\n');

        if let Err(error) = self.0.lock().write_all(line.as_bytes())
            && error.kind() != io::ErrorKind::BrokenPipe
        {
            eprintln!("vde-terminal: who asked was not answered: {error}");
        }
    }
}

fn number_said(number: Option<u64>) -> String {
    number.map_or_else(|| NOTHING.to_owned(), |number| number.to_string())
}

fn number_heard(said: &str) -> Option<Option<u64>> {
    if said == NOTHING {
        Some(None)
    } else {
        said.parse().ok().map(Some)
    }
}

fn text_heard(said: &str) -> Option<String> {
    out_of_hex(said)?.into_string().ok()
}

pub fn in_hex(part: &OsStr) -> String {
    use std::fmt::Write as _;

    let bytes = part.as_bytes();

    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

pub fn out_of_hex(part: &str) -> Option<OsString> {
    let (pairs, []) = part.as_bytes().as_chunks::<2>() else {
        return None;
    };

    pairs
        .iter()
        .map(|pair| u8::from_str_radix(str::from_utf8(pair).ok()?, 16).ok())
        .collect::<Option<Vec<u8>>>()
        .map(OsString::from_vec)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Answer, Does, Errand, Listed, Refusal};
    use crate::asked::Start;

    #[test]
    fn what_is_asked_arrives_as_it_was_said() {
        let start = Start {
            folder: Some(PathBuf::from("/a b")),
            command: vec!["echo".into(), "one two".into()],
            environment: Some(vec![("LANG".into(), "C; a=b".into())]),
            ticket: None,
            reaches: None,
            transfer: None,
        };
        let errands = [
            Does::List,
            Does::OpenAWindow(Start::default()),
            Does::OpenATab {
                beside: Some(4),
                start,
            },
            Does::Type {
                tab: None,
                text: "make\n".to_owned(),
                enters: true,
            },
            Does::Watch { tab: Some(0) },
        ];

        for (place, does) in errands.into_iter().enumerate() {
            let errand = Errand {
                does,
                waits: place % 2 == 0,
                token: (place > 2).then(|| "a token".to_owned()),
            };

            assert_eq!(Errand::heard(&errand.said()), Some(errand));
        }

        assert_eq!(Errand::heard("leave - - - "), None);
        assert_eq!(Errand::heard("list"), None);
    }

    #[test]
    fn what_is_answered_arrives_as_it_was_said() {
        let listed = Listed {
            window: 1,
            tab: 7,
            is_shown: true,
            running: None,
            folder: Some(PathBuf::from("/srv/a b")),
            title: "make · srv".to_owned(),
        };

        for answer in [
            Answer::Listed(listed),
            Answer::Opened { tab: 3 },
            Answer::Typed,
            Answer::Done(None),
            Answer::Done(Some(-1)),
            Answer::Refused(Refusal::FromInside),
            Answer::Refused(Refusal::AsksForAPassword),
            Answer::Refused(Refusal::RunsWithoutEnter),
            Answer::Refused(Refusal::NotStarted {
                why: "no such file".to_owned(),
            }),
        ] {
            assert_eq!(Answer::heard(&answer.said()), Some(answer));
        }
    }
}

use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};

use vde_core::path_of;

use crate::error::{Error, Result};

pub const HELP: &str = "\
Usage: vde-terminal [OPTIONS] [FOLDER]

Options:
      --working-directory <FOLDER>  Start in FOLDER
  -e <COMMAND> [ARGUMENTS]...       Run COMMAND in place of the shell
  -h, --help                        Show this help
  -V, --version                     Show the version
";

const FOLDER: &str = "--working-directory";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    pub folder: Option<PathBuf>,
    pub command: Vec<OsString>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Open(Start),
    Help,
    Version,
}

impl Asked {
    pub fn by(arguments: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let mut arguments = arguments.into_iter();
        let mut start = Start::default();

        while let Some(argument) = arguments.next() {
            let option = argument.to_str().unwrap_or_default();

            match option {
                "-h" | "--help" => return Ok(Self::Help),
                "-V" | "--version" => return Ok(Self::Version),

                "-e" | "--" => {
                    start.command = arguments.collect();

                    if start.command.is_empty() {
                        return Err(Error::NoCommand {
                            option: option.to_owned(),
                        });
                    }

                    break;
                }

                FOLDER => {
                    let folder = arguments.next().ok_or_else(|| Error::NoFolder {
                        option: option.to_owned(),
                    })?;

                    start.folder = Some(folder_said(&folder));
                }

                _ if option.starts_with(FOLDER) && option[FOLDER.len()..].starts_with('=') => {
                    start.folder = Some(folder_said(OsStr::new(&option[FOLDER.len() + 1..])));
                }

                _ if option.starts_with('-') => {
                    return Err(Error::UnknownOption {
                        option: option.to_owned(),
                    });
                }

                _ if start.folder.is_some() => return Err(Error::SecondFolder { argument }),
                _ => start.folder = Some(folder_said(&argument)),
            }
        }

        Ok(Self::Open(start))
    }
}

impl Start {
    pub fn asked_in(self, here: Option<PathBuf>) -> Self {
        let is_somewhere = |folder: &PathBuf| folder.parent().is_some();

        Self {
            folder: self.folder.or(here.filter(is_somewhere)),
            ..self
        }
    }

    pub fn said(&self) -> String {
        let folder = self.folder.as_ref().map(|folder| folder.as_os_str());

        [folder.unwrap_or_default()]
            .into_iter()
            .chain(self.command.iter().map(OsString::as_os_str))
            .map(in_hex)
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn heard(said: &str) -> Self {
        let mut parts = said.split(' ').filter_map(out_of_hex);

        let folder = parts.next().filter(|folder| !folder.is_empty());

        Self {
            folder: folder.map(PathBuf::from),
            command: parts.collect(),
        }
    }
}

fn folder_said(said: &OsStr) -> PathBuf {
    let path = said
        .to_str()
        .and_then(path_of)
        .unwrap_or_else(|| PathBuf::from(said));

    std::path::absolute(&path).unwrap_or(path)
}

pub fn in_hex(part: &OsStr) -> String {
    part.as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
    use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

    use super::{Asked, Start};
    use crate::error::Error;

    fn asked(arguments: &[&str]) -> Result<Asked, Error> {
        Asked::by(arguments.iter().map(OsString::from))
    }

    fn start(folder: Option<&str>, command: &[&str]) -> Start {
        Start {
            folder: folder.map(PathBuf::from),
            command: command.iter().map(OsString::from).collect(),
        }
    }

    #[test]
    fn a_folder_is_named_in_each_of_the_ways_others_ask_for_one() {
        for arguments in [
            &["--working-directory", "/tmp"][..],
            &["--working-directory=/tmp"],
            &["/tmp"],
            &["file:///tmp"],
        ] {
            assert_eq!(
                asked(arguments).unwrap(),
                Asked::Open(start(Some("/tmp"), &[])),
                "{arguments:?}"
            );
        }

        assert_eq!(asked(&[]).unwrap(), Asked::Open(Start::default()));
    }

    #[test]
    fn unless_a_folder_is_named_it_is_the_one_it_was_asked_from() {
        let from = |folder: &str| Start::default().asked_in(Some(PathBuf::from(folder)));

        assert_eq!(from("/tmp"), start(Some("/tmp"), &[]));
        assert_eq!(from("/"), Start::default());
        assert_eq!(
            start(Some("/usr"), &[]).asked_in(Some(PathBuf::from("/tmp"))),
            start(Some("/usr"), &[])
        );
    }

    #[test]
    fn all_that_follows_the_command_is_its_own() {
        assert_eq!(
            asked(&[
                "--working-directory=/tmp",
                "-e",
                "ssh",
                "-p",
                "22",
                "--help"
            ])
            .unwrap(),
            Asked::Open(start(Some("/tmp"), &["ssh", "-p", "22", "--help"]))
        );
    }

    #[test]
    fn what_is_not_understood_is_told_and_not_guessed() {
        assert!(matches!(asked(&["-e"]), Err(Error::NoCommand { .. })));
        assert!(matches!(
            asked(&["--working-directory"]),
            Err(Error::NoFolder { .. })
        ));
        assert!(matches!(
            asked(&["--fast"]),
            Err(Error::UnknownOption { .. })
        ));
        assert!(matches!(
            asked(&["/a", "/b"]),
            Err(Error::SecondFolder { .. })
        ));
        assert_eq!(asked(&["--help"]).unwrap(), Asked::Help);
        assert_eq!(asked(&["-V"]).unwrap(), Asked::Version);
    }

    #[test]
    fn what_is_asked_of_the_running_terminal_arrives_as_it_was_said() {
        let odd = Start {
            folder: Some(PathBuf::from("/a b/ü")),
            command: vec![
                OsString::from("sh"),
                OsString::from(""),
                OsString::from("echo 1\necho 2"),
                OsString::from_vec(vec![0xff, b'x']),
            ],
        };

        for asked in [Start::default(), start(None, &["htop"]), odd] {
            assert_eq!(Start::heard(&asked.said()), asked);
        }
    }
}

use std::{
    env,
    ffi::{OsStr, OsString},
    path::PathBuf,
};

use vde_core::path_of;

use crate::{
    errand::{Does, Errand, in_hex, out_of_hex},
    error::{Error, Result},
    transfer::Transfer,
};

pub const HELP: &str = "\
Usage: vde-terminal [OPTIONS] [FOLDER]

Options:
      --working-directory <FOLDER>  Start in FOLDER
  -e <COMMAND> [ARGUMENTS]...       Run COMMAND in place of the shell
  -h, --help                        Show this help
  -V, --version                     Show the version

For the terminal that is open already:
      --new-window                  Open a window and print the number of its tab
      --new-tab                     Open a tab and print its number
      --list                        List the tabs: number, window, shown, running app, folder, title
      --type <TEXT>                 Type TEXT
      --enter                       Press Enter after the text of --type
      --tab <NUMBER>                The tab that is meant, instead of the one last used
      --wait                        Wait until the command is done and end with its exit code

Commands in the terminal itself may do all of this except --type.
";
pub const TOKEN: &str = "XDG_ACTIVATION_TOKEN";

const FOLDER: &str = "--working-directory";

pub type Environment = [(OsString, OsString)];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    pub folder: Option<PathBuf>,
    pub command: Vec<OsString>,
    pub environment: Option<Vec<(OsString, OsString)>>,
    pub ticket: Option<u64>,
    pub reaches: Option<String>,
    pub transfer: Option<Box<Transfer>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Open(Start),
    Ask(Errand),
    Help,
    Version,
}

#[derive(Default)]
struct Given {
    start: Start,
    does: Option<(String, Deed)>,
    tab: Option<u64>,
    enters: bool,
    waits: bool,
}

enum Deed {
    List,
    OpenAWindow,
    OpenATab,
    Type(String),
}

impl Asked {
    pub fn by(arguments: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let mut arguments = arguments.into_iter();
        let mut given = Given::default();

        while let Some(argument) = arguments.next() {
            let option = argument.to_str().unwrap_or_default();

            match option {
                "-h" | "--help" => return Ok(Self::Help),
                "-V" | "--version" => return Ok(Self::Version),
                "--list" => given.is_to(option, Deed::List)?,
                "--new-window" => given.is_to(option, Deed::OpenAWindow)?,
                "--new-tab" => given.is_to(option, Deed::OpenATab)?,
                "--enter" => given.enters = true,
                "--wait" => given.waits = true,

                "--type" => {
                    let text = arguments
                        .next()
                        .and_then(|text| text.into_string().ok())
                        .ok_or_else(|| Error::NoText {
                            option: option.to_owned(),
                        })?;

                    given.is_to(option, Deed::Type(text))?;
                }

                "--tab" => {
                    let tab = arguments
                        .next()
                        .and_then(|tab| tab.to_str()?.parse().ok())
                        .ok_or_else(|| Error::NoTab {
                            option: option.to_owned(),
                        })?;

                    given.tab = Some(tab);
                }

                "-e" | "--" => {
                    given.start.command = arguments.collect();

                    if given.start.command.is_empty() {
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

                    given.start.folder = Some(folder_said(&folder));
                }

                _ if option.starts_with(FOLDER) && option[FOLDER.len()..].starts_with('=') => {
                    given.start.folder = Some(folder_said(OsStr::new(&option[FOLDER.len() + 1..])));
                }

                _ if option.starts_with('-') => {
                    return Err(Error::UnknownOption {
                        option: option.to_owned(),
                    });
                }

                _ if given.start.folder.is_some() => return Err(Error::SecondFolder { argument }),
                _ => given.start.folder = Some(folder_said(&argument)),
            }
        }

        given.asked()
    }
}

impl Given {
    fn is_to(&mut self, option: &str, deed: Deed) -> Result<()> {
        if let Some((before, _)) = &self.does {
            return Err(Error::NotTogether {
                one: before.clone(),
                other: option.to_owned(),
            });
        }

        self.does = Some((option.to_owned(), deed));
        Ok(())
    }

    fn asked(self) -> Result<Asked> {
        let Self {
            start,
            does,
            tab,
            enters,
            waits,
        } = self;
        let deed = does.map(|(_, deed)| deed);

        if enters && !matches!(deed, Some(Deed::Type(_))) {
            return Err(Error::OnlyWith {
                option: "--enter",
                with: "--type",
            });
        }

        let opens = matches!(deed, None | Some(Deed::OpenAWindow | Deed::OpenATab));
        let only_watches = deed.is_none() && waits && tab.is_some();

        if start != Start::default() && (!opens || only_watches) {
            return Err(Error::OnlyWith {
                option: "-e",
                with: "--new-tab",
            });
        }

        let does = match deed {
            None if only_watches => Does::Watch { tab },

            None if tab.is_some() || waits => {
                return Err(Error::OnlyWith {
                    option: if waits { "--wait" } else { "--tab" },
                    with: "--new-tab",
                });
            }

            None => return Ok(Asked::Open(start)),
            Some(Deed::List) => Does::List,
            Some(Deed::OpenAWindow) => Does::OpenAWindow(start),
            Some(Deed::OpenATab) => Does::OpenATab { beside: tab, start },
            Some(Deed::Type(text)) => Does::Type { tab, text, enters },
        };

        Ok(Asked::Ask(Errand {
            waits: waits && does != Does::List,
            does,
            token: None,
        }))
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

    #[must_use]
    pub fn with_what_surrounds_us(self) -> Self {
        const OF_ONE_START: [&str; 2] = [TOKEN, "DESKTOP_STARTUP_ID"];

        let environment = env::vars_os()
            .filter(|(name, _)| !OF_ONE_START.iter().any(|one| name == one))
            .collect();

        Self {
            environment: Some(environment),
            ..self
        }
    }

    pub fn said(&self) -> String {
        let folder = self.folder.as_ref().map(|folder| folder.as_os_str());

        let words = [folder.unwrap_or_default()]
            .into_iter()
            .chain(self.command.iter().map(OsString::as_os_str))
            .map(in_hex)
            .collect::<Vec<_>>()
            .join(" ");
        let environment = self.environment.as_ref().map(|environment| {
            environment
                .iter()
                .map(|(name, value)| format!("{}={}", in_hex(name), in_hex(value)))
                .collect::<Vec<_>>()
                .join(" ")
        });
        let ticket = self.ticket.map(|ticket| ticket.to_string());

        let reaches = self.reaches.as_ref().map(|name| in_hex(OsStr::new(name)));

        format!(
            "{words};{};{};{}",
            environment.unwrap_or_default(),
            ticket.unwrap_or_default(),
            reaches.unwrap_or_default()
        )
    }

    pub fn heard(said: &str) -> Self {
        let mut sections = said.split(';');

        let mut parts = sections
            .next()
            .unwrap_or_default()
            .split(' ')
            .filter_map(out_of_hex);

        let folder = parts.next().filter(|folder| !folder.is_empty());
        let environment = sections
            .next()
            .filter(|environment| !environment.is_empty())
            .map(|environment| {
                environment
                    .split(' ')
                    .filter_map(|pair| pair.split_once('='))
                    .filter_map(|(name, value)| Some((out_of_hex(name)?, out_of_hex(value)?)))
                    .collect()
            });

        Self {
            folder: folder.map(PathBuf::from),
            command: parts.collect(),
            environment,
            ticket: sections.next().and_then(|ticket| ticket.parse().ok()),
            reaches: sections
                .next()
                .filter(|name| !name.is_empty())
                .and_then(out_of_hex)
                .and_then(|name| name.into_string().ok()),
            transfer: None,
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

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

    use super::{Asked, Start};
    use crate::{errand::Does, error::Error};

    fn asked(arguments: &[&str]) -> Result<Asked, Error> {
        Asked::by(arguments.iter().map(OsString::from))
    }

    fn start(folder: Option<&str>, command: &[&str]) -> Start {
        Start {
            folder: folder.map(PathBuf::from),
            command: command.iter().map(OsString::from).collect(),
            ..Start::default()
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
    fn the_running_terminal_is_asked_by_options_that_fit_together() {
        let does = |arguments: &[&str]| match asked(arguments).unwrap() {
            Asked::Ask(errand) => (errand.does, errand.waits),
            other => panic!("{other:?}"),
        };

        assert_eq!(does(&["--list"]), (Does::List, false));
        assert_eq!(
            does(&["--new-tab", "--tab", "4", "--wait", "/tmp", "-e", "make"]),
            (
                Does::OpenATab {
                    beside: Some(4),
                    start: start(Some("/tmp"), &["make"]),
                },
                true
            )
        );
        assert_eq!(
            does(&["--type", "make -j8", "--enter", "--wait"]),
            (
                Does::Type {
                    tab: None,
                    text: "make -j8".to_owned(),
                    enters: true,
                },
                true
            )
        );
        assert_eq!(
            does(&["--wait", "--tab", "4"]),
            (Does::Watch { tab: Some(4) }, true)
        );

        assert!(matches!(
            asked(&["--list", "--new-tab"]),
            Err(Error::NotTogether { .. })
        ));
        assert!(matches!(asked(&["--tab", "x"]), Err(Error::NoTab { .. })));
        assert!(matches!(asked(&["--type"]), Err(Error::NoText { .. })));

        for alone in [
            &["--enter"][..],
            &["--wait"],
            &["--tab", "4"],
            &["--list", "-e", "make"],
        ] {
            assert!(
                matches!(asked(alone), Err(Error::OnlyWith { .. })),
                "{alone:?}"
            );
        }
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
            environment: Some(vec![
                (OsString::from("EMPTY"), OsString::new()),
                (OsString::from("LANG"), OsString::from("C; a=b")),
            ]),
            ticket: Some(9),
            reaches: Some("lakehouse; 湖".to_owned()),
            transfer: None,
        };

        for asked in [Start::default(), start(None, &["htop"]), odd] {
            assert_eq!(Start::heard(&asked.said()), asked);
        }
    }
}

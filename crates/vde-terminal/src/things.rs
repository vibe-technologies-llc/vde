use std::{
    env,
    ffi::OsString,
    fmt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    thread,
};

use vde_core::path_of;
use vde_toolkit::widgets::PaneId;
use vde_vt::{Found, LinkSeen, PathSeen};

use crate::{
    asked::Start,
    shell::{Shell, is_here},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub path: PathBuf,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    user: Option<String>,
    name: String,
    port: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    Address,
    OddAddress,
    Host(Host),
    Path(Spot),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    pub link: LinkSeen,
    pub opens: Opens,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wanted {
    Under(Found),
    Everything(Vec<Found>),
}

#[derive(Clone, Debug)]
pub enum Sought {
    Under { found: Found, thing: Option<Thing> },
    Everything(Vec<Thing>),
}

struct Request {
    pane: PaneId,
    shell: Arc<Shell>,
    wanted: Wanted,
}

pub struct Seeker(Sender<Request>);

impl Host {
    pub fn in_an_address(address: &str) -> Option<Self> {
        const LONGEST_USER: usize = 64;

        let said = after_the_scheme(address, "ssh://")?
            .split(['/', '?', '#'])
            .next()?;
        let (user, place) = match said.rsplit_once('@') {
            Some((user, place)) => (Some(user), place),
            None => (None, said),
        };
        let (name, port) = name_and_port(place);

        let is_usable = is_a_name(name, "._-:%")
            && user.is_none_or(|user| is_a_name(user, "._-+") && user.len() <= LONGEST_USER);

        if !is_usable {
            return None;
        }

        let port = match port {
            Some(port) => Some(port.parse().ok().filter(|port| *port > 0)?),
            None => None,
        };

        Some(Self {
            user: user.map(str::to_owned),
            name: name.to_owned(),
            port,
        })
    }

    pub fn start(&self) -> Start {
        let mut command: Vec<OsString> = vec!["ssh".into()];

        if let Some(port) = self.port {
            command.extend(["-p".into(), port.to_string().into()]);
        }

        command.extend(["--".into(), self.to_string().into()]);

        Start {
            command,
            ..Start::default()
        }
    }

    pub const fn port(&self) -> Option<u16> {
        self.port
    }
}

impl fmt::Display for Host {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(user) = &self.user {
            write!(formatter, "{user}@")?;
        }

        formatter.write_str(&self.name)
    }
}

impl Thing {
    fn of(found: Found, folder: Option<&Path>) -> Option<Self> {
        match found {
            Found::Address(link) => {
                let opens = opens_of(&link.address, folder.is_some())?;

                Some(Self { link, opens })
            }

            Found::Path(paths) => {
                let folder = folder?;

                paths.into_iter().find_map(|seen| {
                    let PathSeen {
                        path,
                        line,
                        column,
                        on,
                    } = seen;
                    let whole = whole_path(&path, folder)?;

                    Some(Self {
                        link: LinkSeen { address: path, on },
                        opens: Opens::Path(Spot {
                            path: whole,
                            line,
                            column,
                        }),
                    })
                })
            }

            Found::Commit(_) | Found::Own(_) => None,
        }
    }

    pub fn copied(&self) -> String {
        match &self.opens {
            Opens::Path(spot) => spot.path.to_string_lossy().into_owned(),
            Opens::Address | Opens::OddAddress | Opens::Host(_) => self.link.address.clone(),
        }
    }
}

impl Wanted {
    fn sought(self, folder: Option<&Path>) -> Sought {
        match self {
            Self::Under(found) => Sought::Under {
                thing: Thing::of(found.clone(), folder),
                found,
            },

            Self::Everything(found) => {
                let mut things: Vec<Thing> = Vec::new();

                for thing in found
                    .into_iter()
                    .rev()
                    .filter_map(|found| Thing::of(found, folder))
                {
                    if !things.iter().any(|known| known.link.on == thing.link.on) {
                        things.push(thing);
                    }
                }

                Sought::Everything(things)
            }
        }
    }
}

impl Seeker {
    pub fn started(tell: impl Fn(PaneId, Sought) + Send + 'static) -> Self {
        let (requests, asked) = channel::<Request>();

        thread::spawn(move || {
            while let Ok(first) = asked.recv() {
                let waiting: Vec<Request> =
                    std::iter::once(first).chain(asked.try_iter()).collect();
                let last_under = waiting
                    .iter()
                    .rposition(|request| matches!(request.wanted, Wanted::Under(_)));

                for (place, request) in waiting.into_iter().enumerate() {
                    let is_outdated =
                        matches!(request.wanted, Wanted::Under(_)) && Some(place) != last_under;

                    if !is_outdated {
                        let folder = request.shell.folder_here();

                        tell(request.pane, request.wanted.sought(folder.as_deref()));
                    }
                }
            }
        });

        Self(requests)
    }

    pub fn ask(&self, pane: PaneId, shell: Arc<Shell>, wanted: Wanted) {
        let request = Request {
            pane,
            shell,
            wanted,
        };

        if self.0.send(request).is_err() {
            eprintln!("vde-terminal: nothing looks for links any more");
        }
    }
}

fn opens_of(address: &str, is_on_this_computer: bool) -> Option<Opens> {
    const OPENED: [&str; 5] = ["https://", "http://", "mailto:", "ftp://", "git://"];
    const FILE: &str = "file://";

    let begins_with = |scheme: &str| after_the_scheme(address, scheme).is_some();

    if OPENED.into_iter().any(begins_with) {
        return Some(Opens::Address);
    }

    if begins_with("ssh://") {
        return Host::in_an_address(address).map(Opens::Host);
    }

    if begins_with(FILE) {
        return Some(Opens::Path(Spot {
            path: file_in(address).filter(|path| is_on_this_computer && is_there(path))?,
            line: None,
            column: None,
        }));
    }

    scheme_of(address).map(|_| Opens::OddAddress)
}

pub fn scheme_of(address: &str) -> Option<&str> {
    let (scheme, rest) = address.split_once(':')?;
    let is_one = scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter));

    (is_one && !rest.is_empty()).then_some(scheme)
}

fn after_the_scheme<'a>(address: &'a str, scheme: &str) -> Option<&'a str> {
    address
        .get(..scheme.len())
        .filter(|start| start.eq_ignore_ascii_case(scheme))
        .map(|_| &address[scheme.len()..])
}

fn file_in(address: &str) -> Option<PathBuf> {
    let rest = after_the_scheme(address, "file://")?
        .split(['?', '#'])
        .next()?;
    let (on, path) = rest.split_at(rest.find('/')?);

    if !is_here(on) {
        return None;
    }

    path_of(&format!("file://{path}"))
}

fn whole_path(path: &str, folder: &Path) -> Option<PathBuf> {
    let whole = match path.strip_prefix("~/") {
        Some(rest) => env::home_dir()?.join(rest),
        None => folder.join(path),
    };

    (whole.is_absolute() && is_there(&whole)).then_some(whole)
}

fn is_there(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|about| about.is_file() || about.is_dir())
}

fn name_and_port(place: &str) -> (&str, Option<&str>) {
    let in_brackets = place
        .strip_prefix('[')
        .and_then(|place| place.split_once(']'));

    if let Some((name, rest)) = in_brackets {
        return (name, rest.strip_prefix(':'));
    }

    match place.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (place, None),
    }
}

fn is_a_name(name: &str, marks: &str) -> bool {
    const LONGEST: usize = 255;

    name.len() <= LONGEST
        && name
            .starts_with(|first: char| first.is_ascii_alphanumeric() || matches!(first, '_' | ':'))
        && name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || marks.contains(letter))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use vde_vt::{Found, LinkSeen, PathSeen};

    use super::{Host, Opens, Spot, Thing, opens_of};

    fn path(path: &str, line: Option<u32>) -> PathSeen {
        PathSeen {
            path: path.to_owned(),
            line,
            column: None,
            on: vec![(0, 0..4)],
        }
    }

    #[test]
    fn known_addresses_are_opened_and_odd_ones_are_asked_about() {
        assert_eq!(opens_of("HTTPS://vde.org", true), Some(Opens::Address));
        assert_eq!(opens_of("mailto:someone", true), Some(Opens::Address));
        assert_eq!(opens_of("steam://run/1", true), Some(Opens::OddAddress));
        assert_eq!(opens_of("no address", true), None);
        assert_eq!(opens_of("file://elsewhere.org/etc", true), None);
        assert_eq!(opens_of("file:///etc", false), None);
        assert!(matches!(
            opens_of("file:///etc", true),
            Some(Opens::Path(_))
        ));
    }

    #[test]
    fn a_host_is_taken_apart_and_one_that_reads_as_an_option_is_refused() {
        let host = Host::in_an_address("ssh://mara@lake.org:2222/home").unwrap();

        assert_eq!(host.to_string(), "mara@lake.org");
        assert_eq!(
            host.start().command,
            ["ssh", "-p", "2222", "--", "mara@lake.org"]
        );
        assert_eq!(
            Host::in_an_address("ssh://[::1]:22").unwrap().to_string(),
            "::1"
        );

        for refused in [
            "ssh://-oProxyCommand=x",
            "ssh://a b",
            "ssh://lake.org:0",
            "ssh://-l@lake.org",
            "ssh://",
        ] {
            assert_eq!(Host::in_an_address(refused), None, "{refused}");
        }
    }

    #[test]
    fn the_first_path_that_is_there_is_the_one_meant() {
        let folder = env::temp_dir().join(format!("vde-terminal-things-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("lake.rs"), "").unwrap();

        let found = Found::Path(vec![path("a/lake.rs", None), path("lake.rs", Some(12))]);
        let thing = Thing::of(found.clone(), Some(&folder)).unwrap();

        assert_eq!(
            thing.opens,
            Opens::Path(Spot {
                path: folder.join("lake.rs"),
                line: Some(12),
                column: None,
            })
        );
        assert_eq!(thing.copied(), folder.join("lake.rs").to_str().unwrap());
        assert_eq!(Thing::of(found, None), None);
        assert_eq!(
            Thing::of(Found::Path(vec![path("gone.rs", None)]), Some(&folder)),
            None
        );
        assert_eq!(
            Thing::of(
                Found::Commit(LinkSeen {
                    address: "0a1b2c3".to_owned(),
                    on: Vec::new(),
                }),
                Some(&folder)
            ),
            None
        );

        fs::remove_dir_all(folder).unwrap();
    }
}

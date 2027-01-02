use std::{collections::BTreeMap, ops::Range, time::Duration};

use serde::Deserialize;
use toml::{Spanned, Value as Toml};
use vde_asking::{
    Condition, Finder, Flaw, FlawKind, Request, Scope, Written, condition_in, hosts_of, read,
};
use vde_fetching::Source;

const MOST_WAYS: usize = 16;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: Spanned<String>,
    #[serde(default)]
    secrets: BTreeMap<String, String>,
    #[serde(default)]
    headers: BTreeMap<String, Spanned<String>>,
    ok: Option<Spanned<String>>,
    error: Option<Spanned<Toml>>,
    test: Option<Spanned<Written>>,
    ways: Spanned<BTreeMap<String, Spanned<WrittenWay>>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct WrittenWay {
    takes: Spanned<Vec<Kind>>,
    #[serde(default)]
    hosts: Vec<String>,
    send: Option<Spanned<Written>>,
    send_file: Option<Spanned<Written>>,
    choose: Option<Spanned<Written>>,
    choose_when: Option<Spanned<String>>,
    look: Option<Spanned<Written>>,
    #[serde(default)]
    state: WrittenState,
    files: Option<WrittenFiles>,
    link: Option<Spanned<Written>>,
    remove: Option<Spanned<Written>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Magnets,
    Torrents,
    Links,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct WrittenState {
    ready: Option<Spanned<String>>,
    failed: Option<Spanned<String>>,
    share: Option<Spanned<Toml>>,
    share_whole: Option<Spanned<f64>>,
    word: Option<Spanned<Toml>>,
    name: Option<Spanned<Toml>>,
    size: Option<Spanned<Toml>>,
    every_seconds: Option<Spanned<u64>>,
    at_most_hours: Option<Spanned<u64>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenFiles {
    list: Spanned<Toml>,
    id: Option<Spanned<Toml>>,
    name: Option<Spanned<Toml>>,
    size: Option<Spanned<Toml>>,
    link: Option<Spanned<Toml>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken<'a> {
    Magnet,
    TorrentFile,
    Link(&'a str),
}

#[derive(Clone, Debug)]
pub struct Provider {
    pub name: String,
    pub name_at: Range<usize>,
    pub secrets: Vec<(String, String)>,
    pub test: Option<Request>,
    pub ways: Vec<Way>,
}

#[derive(Clone, Debug)]
pub struct Way {
    pub name: String,
    pub hosts: Vec<String>,
    pub send: Option<Request>,
    pub send_file: Option<Request>,
    pub choose: Option<Request>,
    pub choose_when: Option<Condition>,
    pub look: Option<Request>,
    pub state: State,
    pub files: Option<Files>,
    pub link: Option<Request>,
    pub remove: Option<Request>,
    takes: Vec<Kind>,
}

#[derive(Clone, Debug)]
pub struct State {
    pub ready: Option<Condition>,
    pub failed: Option<Condition>,
    pub share: Option<Finder>,
    pub share_whole: f64,
    pub word: Option<Finder>,
    pub name: Option<Finder>,
    pub size: Option<Finder>,
    pub every: Duration,
    pub at_most: Duration,
}

#[derive(Clone, Debug)]
pub struct Files {
    pub list: Finder,
    pub id: Option<Finder>,
    pub name: Option<Finder>,
    pub size: Option<Finder>,
    pub link: Option<Finder>,
}

impl<'a> Taken<'a> {
    pub fn of(link: &'a str) -> Option<Self> {
        if crate::fetches::is_a_torrent_file(link) {
            return Some(Self::TorrentFile);
        }

        match Source::read(link).ok()? {
            Source::Magnet(_) | Source::Torrent(_) => Some(Self::Magnet),

            Source::Link(address) => address
                .address
                .scheme()
                .is_http()
                .then(|| Self::Link(crate::fetches::host_of(link))),
        }
    }
}

impl Provider {
    pub fn read(text: &str) -> Result<Self, Flaw> {
        let file: File = read(text)?;
        let name = file.name.get_ref().trim().to_owned();

        if name.is_empty() {
            return Err(FlawKind::Missing {
                name: "name".to_owned(),
            }
            .at(&file.name));
        }

        let secrets: Vec<(String, String)> = file.secrets.clone().into_iter().collect();
        let secret_names: Vec<&str> = secrets.iter().map(|(name, _)| name.as_str()).collect();
        let secret_scope = Scope::of(&secret_names, &[]);

        let test = file
            .test
            .as_ref()
            .map(|written| file.request(written, &secret_scope))
            .transpose()?;
        let ways = file.ways.get_ref();

        if ways.is_empty() || ways.len() > MOST_WAYS {
            return Err(FlawKind::Value {
                name: "ways".to_owned(),
            }
            .at(&file.ways));
        }

        let ways = ways
            .iter()
            .map(|(name, way)| file.way(name, way, &secret_names))
            .collect::<Result<_, _>>()?;

        Ok(Self {
            name,
            name_at: file.name.span(),
            secrets,
            test,
            ways,
        })
    }

    pub fn way_for(&self, taken: Taken<'_>) -> Option<&Way> {
        self.ways.iter().find(|way| way.takes(taken))
    }

    pub fn way(&self, name: &str) -> Option<&Way> {
        self.ways.iter().find(|way| way.name == name)
    }

    pub fn hosts(&self) -> Vec<String> {
        hosts_of(
            self.test
                .iter()
                .chain(self.ways.iter().flat_map(Way::requests)),
        )
    }

    pub fn takes_any(&self, wanted: fn(&Way) -> bool) -> bool {
        self.ways.iter().any(wanted)
    }
}

impl Way {
    pub fn takes(&self, taken: Taken<'_>) -> bool {
        match taken {
            Taken::Magnet => self.takes_magnets(),
            Taken::TorrentFile => self.takes_torrents(),

            Taken::Link(host) => {
                self.takes_links()
                    && (self.hosts.is_empty() || self.hosts.iter().any(|known| is_of(host, known)))
            }
        }
    }

    pub fn takes_magnets(&self) -> bool {
        self.takes.contains(&Kind::Magnets)
    }

    pub fn takes_torrents(&self) -> bool {
        self.takes.contains(&Kind::Torrents)
    }

    pub fn takes_links(&self) -> bool {
        self.takes.contains(&Kind::Links)
    }

    fn requests(&self) -> impl Iterator<Item = &Request> {
        [
            &self.send,
            &self.send_file,
            &self.choose,
            &self.look,
            &self.link,
            &self.remove,
        ]
        .into_iter()
        .flatten()
    }
}

impl File {
    fn request(&self, written: &Spanned<Written>, scope: &Scope) -> Result<Request, Flaw> {
        let mut whole = written.get_ref().clone();

        for (name, value) in &self.headers {
            if !whole
                .headers
                .keys()
                .any(|known| known.eq_ignore_ascii_case(name))
            {
                whole.headers.insert(name.clone(), value.clone());
            }
        }

        whole.ok = whole.ok.or_else(|| self.ok.clone());
        Request::read(
            &Spanned::new(written.span(), whole),
            scope,
            self.error.as_ref(),
        )
    }

    fn way(
        &self,
        name: &str,
        written: &Spanned<WrittenWay>,
        secrets: &[&str],
    ) -> Result<Way, Flaw> {
        let way = written.get_ref();
        let missing = |name: &str| {
            FlawKind::Missing {
                name: name.to_owned(),
            }
            .at(written)
        };

        let scope = Scope::of(&["link", "magnet", "name"], &["torrent"]).with(secrets.to_vec());
        let sends = |request: &Option<Spanned<Written>>| {
            request
                .as_ref()
                .map(|request| self.request(request, &scope))
                .transpose()
        };
        let (send, send_file) = (sends(&way.send)?, sends(&way.send_file)?);

        let takes = way.takes.get_ref().clone();

        if takes.is_empty() {
            return Err(FlawKind::Value {
                name: "takes".to_owned(),
            }
            .at(&way.takes));
        }

        let found: Vec<&str> = match (&send, &send_file) {
            (Some(one), Some(other)) => one
                .names_found()
                .filter(|name| other.names_found().any(|known| known == *name))
                .collect(),
            (one, other) => one
                .iter()
                .chain(other)
                .flat_map(Request::names_found)
                .collect(),
        };
        let scope = scope.with(found);
        let later = |request: &Option<Spanned<Written>>, scope: &Scope| {
            request
                .as_ref()
                .map(|request| self.request(request, scope))
                .transpose()
        };

        let look = later(&way.look, &scope)?;
        let choose = later(&way.choose, &scope)?;
        let remove = later(&way.remove, &scope)?;

        let has_been_sent = send.is_some() || send_file.is_some();

        if look.is_some() && !has_been_sent {
            return Err(missing("send"));
        }

        if look.is_some() && way.state.ready.is_none() {
            return Err(missing("state.ready"));
        }

        if look.is_none() && way.files.is_some() {
            return Err(missing("look"));
        }

        let files = way.files.as_ref().map(WrittenFiles::read).transpose()?;
        let mut of_a_file = Vec::new();

        if let Some(files) = &files {
            of_a_file.extend(files.id.as_ref().map(|_| "file_id"));
            of_a_file.extend(files.name.as_ref().map(|_| "file_name"));
            of_a_file.extend(files.link.as_ref().map(|_| "file_link"));
        }

        let link = later(&way.link, &scope.with(of_a_file))?;

        match &link {
            Some(link) if !link.names_found().any(|name| name == "link") => {
                return Err(missing("link.finds.link"));
            }

            None if files.as_ref().is_none_or(|files| files.link.is_none()) => {
                return Err(missing("link"));
            }

            _ => {}
        }

        Ok(Way {
            name: name.to_owned(),
            hosts: way.hosts.iter().map(|host| host.to_lowercase()).collect(),
            send,
            send_file,
            choose,
            choose_when: way.choose_when.as_ref().map(condition_in).transpose()?,
            look,
            state: way.state.read()?,
            files,
            link,
            remove,
            takes,
        })
    }
}

impl WrittenState {
    fn read(&self) -> Result<State, Flaw> {
        const USUALLY_EVERY: u64 = 10;
        const USUALLY_AT_MOST: u64 = 72;
        const MOST_HOURS: u64 = 24 * 30;
        const HOUR: u64 = 3600;

        let finder =
            |written: &Option<Spanned<Toml>>| written.as_ref().map(Finder::read).transpose();
        let condition =
            |written: &Option<Spanned<String>>| written.as_ref().map(condition_in).transpose();
        let number =
            |written: &Option<Spanned<u64>>, name: &str, usual, fits: Range<u64>| match written {
                None => Ok(usual),
                Some(number) if fits.contains(number.get_ref()) => Ok(*number.get_ref()),
                Some(number) => Err(FlawKind::Value {
                    name: name.to_owned(),
                }
                .at(number)),
            };

        let share_whole = match &self.share_whole {
            None => 1.0,

            Some(whole) if whole.get_ref().is_finite() && *whole.get_ref() > 0.0 => {
                *whole.get_ref()
            }

            Some(whole) => {
                return Err(FlawKind::Value {
                    name: "share-whole".to_owned(),
                }
                .at(whole));
            }
        };

        Ok(State {
            ready: condition(&self.ready)?,
            failed: condition(&self.failed)?,
            share: finder(&self.share)?,
            share_whole,
            word: finder(&self.word)?,
            name: finder(&self.name)?,
            size: finder(&self.size)?,
            every: Duration::from_secs(number(
                &self.every_seconds,
                "every-seconds",
                USUALLY_EVERY,
                2..HOUR + 1,
            )?),
            at_most: Duration::from_secs(
                HOUR * number(
                    &self.at_most_hours,
                    "at-most-hours",
                    USUALLY_AT_MOST,
                    1..MOST_HOURS + 1,
                )?,
            ),
        })
    }
}

impl WrittenFiles {
    fn read(&self) -> Result<Files, Flaw> {
        let finder =
            |written: &Option<Spanned<Toml>>| written.as_ref().map(Finder::read).transpose();

        Ok(Files {
            list: Finder::read(&self.list)?,
            id: finder(&self.id)?,
            name: finder(&self.name)?,
            size: finder(&self.size)?,
            link: finder(&self.link)?,
        })
    }
}

fn is_of(host: &str, known: &str) -> bool {
    let host = host
        .rsplit_once(':')
        .map_or(host, |(host, _)| host)
        .to_lowercase();
    let known = known.trim_start_matches("*.");

    host == known
        || host
            .strip_suffix(known)
            .is_some_and(|before| before.ends_with('.'))
}

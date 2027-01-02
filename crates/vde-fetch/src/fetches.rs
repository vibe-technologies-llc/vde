use std::{
    collections::HashSet,
    net::Ipv4Addr,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};
use vde_core::{Secret, without_percents};

use crate::rpc::Served;

pub const DAYS: usize = 7;
pub const HOURS: usize = 24;

pub type Number = u64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why {
    pub short: String,
    pub about: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stand {
    Waiting,
    WaitsForTheHour,
    TriesAgain,
    Starting,
    Downloading,
    Checking,
    Sharing,
    Paused,
    NeedsSignIn {
        host: String,
    },
    NeedsPlainText {
        host: String,
    },
    NameTaken,
    WithProvider {
        name: String,
        word: String,
        percent: Option<u8>,
    },
    Finished {
        at: SystemTime,
    },
    Failed(Why),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Speeds {
    pub down: u32,
    pub up: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pace {
    pub down: u64,
    pub up: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub number: Number,
    pub name: String,
    pub folder: Arc<Path>,
    pub stand: Stand,
    pub size: Option<u64>,
    pub done: u64,
    pub speed: u64,
    pub up: u64,
    pub time_left: Option<Duration>,
    pub is_torrent: bool,
    pub has_files: bool,
    pub limits: Speeds,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub downloads: Arc<Vec<Arc<Download>>>,
    pub speed: u64,
    pub up: u64,
    pub lately: Arc<[Pace]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub connections: usize,
    pub speed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filling {
    pub at: u64,
    pub until: u64,
    pub server: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub address: String,
    pub program: String,
    pub percent_held: u8,
    pub down: u64,
    pub up: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub path: PathBuf,
    pub size: u64,
    pub done: u64,
    pub is_wanted: bool,
    pub is_padding: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checksum {
    NotGiven,
    CheckedWhenFinished,
    Matches,
    Differs,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Details {
    pub number: Number,
    pub host: String,
    pub last_minute: Arc<[Pace]>,
    pub there: Arc<[Range<u64>]>,
    pub filling: Arc<[Filling]>,
    pub servers: Arc<[Server]>,
    pub peers: Arc<[Peer]>,
    pub known_people: u32,
    pub sent: u64,
    pub files: Arc<[Held]>,
    pub checksum: Checksum,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub size: Option<u64>,
    pub files: Arc<[Held]>,
    pub people: u32,
    pub is_torrent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotFound {
    NeedsSignIn { host: String },
    Failed(Why),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignIn {
    Password {
        user: String,
        password: Secret,
        is_remembered: bool,
    },
    CookiesOf(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub link: String,
    pub folder: PathBuf,
    pub instead: Option<PathBuf>,
    pub wanted: Option<Vec<bool>>,
    pub sign_in: Option<SignIn>,
    pub is_paused: bool,
    pub through: Option<Through>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Through {
    pub provider: String,
    pub name: String,
    pub unwanted: Vec<(String, u64)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hour {
    #[default]
    Unlimited,
    Limited,
    Paused,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Week([[Hour; HOURS]; DAYS]);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Limits {
    pub down: u32,
    pub up: u32,
    pub at_once: u32,
    pub by_server: u32,
    pub has_schedule: bool,
    pub week: Week,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    Add(Vec<Order>),
    LookInto(String, Option<SignIn>),
    ForgetTheLinks,
    Watch(Option<Number>),
    Pause(Vec<Number>),
    GoOn(Vec<Number>),
    Remove {
        numbers: Vec<Number>,
        with_what_is_there: bool,
    },
    Move(Number, usize),
    SignIn(Number, SignIn),
    AllowWithoutEncryption(Number),
    Choose(Number, Vec<bool>),
    Limit(Limits),
    LimitEach(Vec<(Number, Speeds)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Told(Told),
    Details(Details),
    Found(String, Result<Found, NotFound>),
    AreSeveral(String, Vec<String>),
    Finished(Arc<Download>),
    Failed(Arc<Download>),
    FolderNotMade { folder: PathBuf, instead: PathBuf },
}

pub type Tells = Arc<dyn Fn(Event) + Send + Sync>;

pub trait Fetches: Served + Send + Sync {
    fn wishes(&self, wish: Wish);

    fn link_of(&self, _number: Number) -> Option<String> {
        None
    }

    fn paces(&self, _long: Duration, count: usize) -> Vec<Pace> {
        vec![Pace::default(); count]
    }

    fn ends(&self) {}

    fn browsers(&self) -> Vec<String> {
        Vec::new()
    }
}

impl Default for Week {
    fn default() -> Self {
        Self([[Hour::Unlimited; HOURS]; DAYS])
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            down: 0,
            up: 0,
            at_once: 3,
            by_server: 8,
            has_schedule: false,
            week: Week::default(),
        }
    }
}

impl Week {
    pub const fn hour(&self, day: usize, hour: usize) -> Hour {
        self.0[day][hour]
    }

    pub fn paints(&mut self, (from, to): ((usize, usize), (usize, usize)), with: Hour) {
        let days = from.0.min(to.0)..=from.0.max(to.0);
        let hours = from.1.min(to.1)..=from.1.max(to.1);

        for day in &mut self.0[days] {
            day[hours.clone()].fill(with);
        }
    }
}

impl Stand {
    pub const fn is_running(&self) -> bool {
        matches!(
            self,
            Self::Starting | Self::Downloading | Self::Checking | Self::Sharing
        )
    }

    pub const fn is_waiting(&self) -> bool {
        matches!(
            self,
            Self::Waiting
                | Self::WaitsForTheHour
                | Self::TriesAgain
                | Self::Paused
                | Self::WithProvider { .. }
        )
    }

    pub const fn has_failed(&self) -> bool {
        matches!(
            self,
            Self::Failed(_)
                | Self::NeedsSignIn { .. }
                | Self::NeedsPlainText { .. }
                | Self::NameTaken
        )
    }

    pub const fn is_finished(&self) -> bool {
        matches!(self, Self::Finished { .. } | Self::Sharing)
    }

    pub const fn can_be_paused(&self) -> bool {
        self.is_running()
            || matches!(
                self,
                Self::Waiting
                    | Self::TriesAgain
                    | Self::WaitsForTheHour
                    | Self::WithProvider { .. }
            )
    }

    pub const fn can_go_on(&self) -> bool {
        matches!(self, Self::Paused | Self::Failed(_) | Self::NameTaken)
    }
}

impl Speeds {
    pub const fn is_limited(self) -> bool {
        self.down > 0 || self.up > 0
    }
}

impl Download {
    pub const FIRST_WITH_A_PROVIDER: Number = 1 << 48;

    pub fn named_for_its_kind(&self) -> &str {
        let has_no_ending = Path::new(&self.name).extension().is_none();

        if self.is_with_a_provider() && has_no_ending {
            "of a provider.torrent"
        } else {
            &self.name
        }
    }

    pub const fn is_with_a_provider(&self) -> bool {
        self.number >= Self::FIRST_WITH_A_PROVIDER
    }

    pub const fn can_be_limited(&self) -> bool {
        !self.is_with_a_provider() && !matches!(self.stand, Stand::Finished { .. })
    }

    pub fn path(&self) -> PathBuf {
        self.folder.join(&self.name)
    }

    pub fn share(&self) -> Option<f32> {
        let size = self.size.filter(|size| *size > 0)?;

        Some((self.done as f64 / size as f64).clamp(0.0, 1.0) as f32)
    }
}

impl Details {
    pub fn connections(&self) -> usize {
        self.servers.iter().map(|server| server.connections).sum()
    }
}

impl Told {
    pub fn share_of_what_runs(&self) -> Option<f32> {
        let running = || {
            self.downloads
                .iter()
                .filter(|download| matches!(download.stand, Stand::Downloading | Stand::Checking))
                .filter_map(|download| Some((download.done, download.size?)))
        };
        let (done, size) = running().fold((0_u64, 0_u64), |(all, whole), (done, size)| {
            (all + done, whole + size)
        });

        (size > 0).then(|| (done as f64 / size as f64).clamp(0.0, 1.0) as f32)
    }

    pub fn is_loading(&self) -> bool {
        self.downloads.iter().any(|download| {
            matches!(
                download.stand,
                Stand::Starting | Stand::Downloading | Stand::Checking
            )
        })
    }

    pub fn goes_on(&self) -> bool {
        self.downloads.iter().any(|download| {
            download.stand.is_running()
                || download.stand == Stand::Waiting
                || download.is_with_a_provider() && download.stand.can_be_paused()
        })
    }
}

pub fn host_of(link: &str) -> &str {
    let after = link.split_once("://").map_or("", |(_, after)| after);
    let host = after.split(['/', '?', '#']).next().unwrap_or_default();

    host.rsplit('@').next().unwrap_or_default()
}

pub fn name_in(link: &str) -> String {
    const NAMED: &str = "dn=";

    let written = |name: &str| String::from_utf8_lossy(&without_percents(name)).into_owned();

    if is_a_magnet(link)
        && let Some(name) = link
            .split(['?', '&'])
            .find_map(|said| said.strip_prefix(NAMED))
            .filter(|name| !name.is_empty())
    {
        return written(&name.replace('+', " "));
    }

    link.split(['?', '#'])
        .next()
        .and_then(|link| link.rsplit('/').find(|part| !part.is_empty()))
        .map(written)
        .unwrap_or_else(|| link.to_owned())
}

fn is_a_magnet(link: &str) -> bool {
    const MAGNET: &str = "magnet:?";

    begins_with(link, MAGNET)
}

fn begins_with(link: &str, scheme: &str) -> bool {
    link.get(..scheme.len())
        .is_some_and(|begun| begun.eq_ignore_ascii_case(scheme))
}

pub fn is_a_link(text: &str) -> bool {
    const SCHEMES: [&str; 5] = ["http://", "https://", "ftp://", "ftps://", "sftp://"];

    is_a_magnet(text)
        || SCHEMES.iter().any(|scheme| begins_with(text, scheme)) && !host_of(text).is_empty()
        || is_a_list_of_files(Path::new(text)) && Path::new(text).is_absolute()
}

pub fn is_a_list_of_files(path: &Path) -> bool {
    const ENDINGS: [&str; 3] = ["torrent", "metalink", "meta4"];

    path.extension()
        .and_then(|ending| ending.to_str())
        .is_some_and(|ending| {
            ENDINGS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(ending))
        })
}

pub fn is_a_torrent_file(link: &str) -> bool {
    let path = Path::new(link);

    path.is_absolute()
        && path
            .extension()
            .is_some_and(|ending| ending.eq_ignore_ascii_case("torrent"))
}

pub fn links_in(text: &str) -> Vec<String> {
    let mut known = HashSet::new();
    let words = text.lines().flat_map(|line| {
        if is_a_link(line.trim()) && line.trim().starts_with('/') {
            vec![line.trim()]
        } else {
            line.split_whitespace().collect()
        }
    });

    words
        .filter(|word| is_a_link(word) && known.insert(*word))
        .map(str::to_owned)
        .collect()
}

pub fn links_typed(text: &str) -> Vec<String> {
    let links = links_in(text);

    if links.is_empty() {
        address_without_a_scheme(text.trim()).into_iter().collect()
    } else {
        links
    }
}

fn address_without_a_scheme(text: &str) -> Option<String> {
    const LONGEST_PORT: usize = 5;

    let (place, path) = text.split_once('/')?;
    let (host, port) = place.split_once(':').unwrap_or((place, "80"));

    let is_a_host = host
        .chars()
        .all(|letter| letter.is_alphanumeric() || matches!(letter, '.' | '-'))
        && host.split('.').all(|part| !part.is_empty());
    let is_of_this_computer = host == "localhost" || host.parse::<Ipv4Addr>().is_ok();
    let is_a_port = !port.is_empty()
        && port.len() <= LONGEST_PORT
        && port.chars().all(|letter| letter.is_ascii_digit());

    let is_an_address = is_a_host
        && is_a_port
        && (host.contains('.') || is_of_this_computer)
        && !path.is_empty()
        && !text.contains(char::is_whitespace);
    let scheme = if is_of_this_computer { "http" } else { "https" };

    is_an_address.then(|| format!("{scheme}://{text}"))
}

#[cfg(test)]
mod tests {
    use super::{Hour, Week, host_of, is_a_link, links_in, links_typed};

    #[test]
    fn an_address_is_typed_without_its_scheme() {
        assert_eq!(
            links_typed(" one.example/a.zip "),
            ["https://one.example/a.zip"]
        );
        assert_eq!(
            links_typed("localhost:8000/a.zip"),
            ["http://localhost:8000/a.zip"]
        );
        assert_eq!(links_typed("192.0.2.7/a.zip"), ["http://192.0.2.7/a.zip"]);
        assert_eq!(
            links_typed("http://one.example/a"),
            ["http://one.example/a"]
        );
        assert_eq!(links_typed("ftp://one.example/a"), ["ftp://one.example/a"]);
        assert_eq!(
            links_typed("ftps://one.example/a"),
            ["ftps://one.example/a"]
        );
        assert_eq!(
            links_typed("sftp://ada@one.example/a"),
            ["sftp://ada@one.example/a"]
        );

        for other in [
            "one.example",
            "a/b",
            "one. example/a",
            "gopher://one.example/a",
            "..//a",
        ] {
            assert!(links_typed(other).is_empty(), "{other}");
        }
    }

    #[test]
    fn what_is_pasted_is_searched_for_links_and_each_is_taken_once() {
        let pasted = "Look: https://one.example/a.zip\nhttps://two.example/b.iso https://one.example/a.zip\nmagnet:?xt=urn:btih:00 nothing";

        assert_eq!(
            links_in(pasted),
            [
                "https://one.example/a.zip",
                "https://two.example/b.iso",
                "magnet:?xt=urn:btih:00",
            ]
        );
    }

    #[test]
    fn a_torrent_on_this_computer_is_a_link_also_with_spaces_in_its_name() {
        let path = "/home/ines/Harbour at night.torrent";

        assert!(is_a_link(path));
        assert_eq!(links_in(path), [path]);
        assert!(!is_a_link("/home/ines/letter.odt"));
        assert!(!is_a_link("https://"));
    }

    #[test]
    fn a_host_is_told_without_who_signs_in() {
        assert_eq!(
            host_of("https://ines:secret@one.example/a?b"),
            "one.example"
        );
        assert_eq!(host_of("magnet:?xt=1"), "");
    }

    #[test]
    fn hours_are_painted_from_corner_to_corner_whichever_comes_first() {
        let mut week = Week::default();

        week.paints(((4, 17), (0, 8)), Hour::Limited);

        assert_eq!(week.hour(0, 8), Hour::Limited);
        assert_eq!(week.hour(4, 17), Hour::Limited);
        assert_eq!(week.hour(2, 12), Hour::Limited);
        assert_eq!(week.hour(5, 12), Hour::Unlimited);
        assert_eq!(week.hour(4, 18), Hour::Unlimited);
    }
}

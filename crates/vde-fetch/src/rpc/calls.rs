use std::{
    path::PathBuf,
    sync::{Arc, Weak},
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use vde_core::Secret;
use vde_fetching::{DownloadLimits, Source};

use super::{
    book::{Book, Notice, Status},
    options::{self, Options},
    paths::{self, NotAllowed},
    served::{Inside, Row, Wanted},
    shapes,
};
use crate::{
    behind::Behind,
    fetches::{Fetches, Limits, Number, Wish, name_in},
};

const AS_ARIA2: &str = "1.37.0";
const DEEPEST: usize = 16;
const MOST_CALLS: usize = 1000;
const MOST_MIRRORS: usize = 64;
const MOST_LISTED: usize = 1000;
const MOST_AT_ONCE: u32 = 20;
const MEGABYTE: u64 = 1_000_000;
const SETTLES_WITHIN: Duration = Duration::from_secs(1);

const METHODS: [&str; 35] = [
    "aria2.addUri",
    "aria2.addTorrent",
    "aria2.addMetalink",
    "aria2.remove",
    "aria2.forceRemove",
    "aria2.pause",
    "aria2.forcePause",
    "aria2.pauseAll",
    "aria2.forcePauseAll",
    "aria2.unpause",
    "aria2.unpauseAll",
    "aria2.tellStatus",
    "aria2.getUris",
    "aria2.getFiles",
    "aria2.getPeers",
    "aria2.getServers",
    "aria2.tellActive",
    "aria2.tellWaiting",
    "aria2.tellStopped",
    "aria2.changePosition",
    "aria2.getOption",
    "aria2.changeOption",
    "aria2.getGlobalOption",
    "aria2.changeGlobalOption",
    "aria2.getGlobalStat",
    "aria2.purgeDownloadResult",
    "aria2.removeDownloadResult",
    "aria2.getVersion",
    "aria2.getSessionInfo",
    "aria2.shutdown",
    "aria2.forceShutdown",
    "aria2.saveSession",
    "system.multicall",
    "system.listMethods",
    "system.listNotifications",
];

#[derive(Clone, Debug, thiserror::Error)]
pub enum Fault {
    #[error("Parse error.")]
    Parse,
    #[error("Invalid Request.")]
    InvalidRequest,
    #[error("Method not found.")]
    MethodNotFound,
    #[error("Invalid params.")]
    InvalidParams,
    #[error("Unauthorized")]
    Unauthorized,
    #[error("Too many calls in one request.")]
    TooManyCalls,
    #[error("No such download for GID#{0}")]
    NoSuchDownload(String),
    #[error("GID#{0} is the beginning of more than one GID")]
    NotUnique(String),
    #[error("GID#{0} cannot be paused now")]
    CannotPause(String),
    #[error("GID#{0} cannot be unpaused now")]
    CannotUnpause(String),
    #[error("Active Download not found for GID#{0}")]
    NotActive(String),
    #[error("GID#{0} is not in the waiting queue")]
    NotWaiting(String),
    #[error("Could not remove download result of GID#{0}")]
    NotStopped(String),
    #[error("We encountered a problem while processing the option '--{0}'")]
    BadOption(&'static str),
    #[error("{0}")]
    NotAllowed(#[from] NotAllowed),
    #[error("No URI to download.")]
    BadLink,
    #[error("Could not read the torrent.")]
    BadTorrent,
    #[error("Could not read the Metalink.")]
    BadMetalink,
    #[error("The download could not be added.")]
    NotAdded,
    #[error("Other programs cannot shut down Downloads or save a session.")]
    NotForOtherPrograms,
    #[error("Downloads is ending.")]
    Ending,
}

impl Fault {
    pub const fn code(&self) -> i32 {
        match self {
            Self::Parse => -32700,
            Self::InvalidRequest | Self::TooManyCalls => -32600,
            Self::MethodNotFound => -32601,
            Self::InvalidParams => -32602,
            _ => 1,
        }
    }

    const fn status(&self) -> u16 {
        match self.code() {
            -32601 => 404,
            _ => 400,
        }
    }

    fn told(&self) -> Value {
        json!({ "code": self.code(), "message": self.to_string() })
    }
}

pub struct Answered {
    pub status: u16,
    pub body: Vec<u8>,
    pub was_guessed: bool,
}

#[derive(Default)]
struct Request {
    calls: usize,
    was_guessed: bool,
}

enum Target {
    There(Box<Row>),
    Removed(Box<Row>, Option<Inside>),
}

type Tells = Box<dyn Fn(Notice, String) + Send + Sync>;

pub struct Calls {
    behind: Weak<Behind>,
    secret: Secret,
    home: PathBuf,
    session: String,
    book: Mutex<Book>,
    tells: Tells,
}

impl Calls {
    pub fn new(
        behind: Weak<Behind>,
        secret: Secret,
        home: PathBuf,
        session: String,
        tells: impl Fn(Notice, String) + Send + Sync + 'static,
    ) -> Self {
        Self {
            behind,
            secret,
            home,
            session,
            book: Mutex::default(),
            tells: Box::new(tells),
        }
    }

    pub fn looks(&self) {
        let _ = self.looked();
    }

    pub fn answers(&self, body: &[u8]) -> Answered {
        let mut request = Request::default();

        let said = is_shallow(body)
            .then(|| serde_json::from_slice::<Value>(body).ok())
            .flatten();

        let (status, answer) = match said {
            None => {
                let fault = Fault::Parse;

                (500, failed(Value::Null, &fault))
            }

            Some(Value::Array(batch)) if batch.is_empty() || batch.len() > MOST_CALLS => {
                (400, failed(Value::Null, &Fault::InvalidRequest))
            }

            Some(Value::Array(batch)) => {
                let answers = batch
                    .into_iter()
                    .map(|one| self.answers_one(one, &mut request).1)
                    .collect();

                (200, Value::Array(answers))
            }

            Some(one) => self.answers_one(one, &mut request),
        };

        Answered {
            status,
            body: answer.to_string().into_bytes(),
            was_guessed: request.was_guessed,
        }
    }

    fn answers_one(&self, said: Value, request: &mut Request) -> (u16, Value) {
        let Value::Object(mut said) = said else {
            return (400, failed(Value::Null, &Fault::InvalidRequest));
        };
        let Some(id) = said.remove("id") else {
            return (400, failed(Value::Null, &Fault::InvalidRequest));
        };
        let params = match said.remove("params") {
            None => Some(Vec::new()),
            Some(Value::Array(params)) => Some(params),
            Some(_) => None,
        };
        let done = match (said.get("method").and_then(Value::as_str), params) {
            (Some(method), Some(params)) => self.calls(method, params, request),
            _ => Err(Fault::InvalidRequest),
        };

        match done {
            Ok(result) => (200, json!({ "id": id, "jsonrpc": "2.0", "result": result })),
            Err(fault) => (fault.status(), failed(id, &fault)),
        }
    }

    fn calls(
        &self,
        method: &str,
        mut params: Vec<Value>,
        request: &mut Request,
    ) -> Result<Value, Fault> {
        request.calls += 1;

        if request.calls > MOST_CALLS {
            return Err(Fault::TooManyCalls);
        }

        if !METHODS.contains(&method) {
            return Err(Fault::MethodNotFound);
        }

        let token = params
            .first()
            .and_then(Value::as_str)
            .and_then(|first| first.strip_prefix("token:"))
            .map(str::to_owned);

        if token.is_some() {
            params.remove(0);
        }

        match method {
            "system.listMethods" => return Ok(json!(METHODS.as_slice())),

            "system.listNotifications" => {
                return Ok(json!(Notice::ALL.map(Notice::method)));
            }

            "system.multicall" => return self.multicall(params, request),
            _ => {}
        }

        let is_known = !request.was_guessed
            && token.is_some_and(|token| is_the_same(&token, self.secret.reveal()));

        if !is_known {
            request.was_guessed = true;
            return Err(Fault::Unauthorized);
        }

        self.heeds(method, &params)
    }

    fn multicall(&self, params: Vec<Value>, request: &mut Request) -> Result<Value, Fault> {
        let Some(Value::Array(calls)) = params.into_iter().next() else {
            return Err(Fault::InvalidParams);
        };

        if calls.len() > MOST_CALLS {
            return Err(Fault::TooManyCalls);
        }

        let answers = calls
            .into_iter()
            .map(|call| {
                let method = call.get("methodName").and_then(Value::as_str);
                let params = call
                    .get("params")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();

                let done = match method {
                    Some("system.multicall") | None => Err(Fault::InvalidRequest),
                    Some(method) => self.calls(method, params, request),
                };

                done.map_or_else(|fault| fault.told(), |result| json!([result]))
            })
            .collect();

        Ok(Value::Array(answers))
    }

    fn heeds(&self, method: &str, params: &[Value]) -> Result<Value, Fault> {
        match method {
            "aria2.addUri" => self.adds_links(params),
            "aria2.addTorrent" => self.adds_a_torrent(params),
            "aria2.addMetalink" => self.adds_a_metalink(params),
            "aria2.remove" | "aria2.forceRemove" => self.removes(gid_in(params)?),
            "aria2.pause" | "aria2.forcePause" => self.pauses(gid_in(params)?),
            "aria2.unpause" => self.goes_on(gid_in(params)?),
            "aria2.pauseAll" | "aria2.forcePauseAll" => self.pauses_all(),
            "aria2.unpauseAll" => self.goes_on_with_all(),
            "aria2.tellStatus" => self.tells_status(gid_in(params)?, &keys_at(params, 1)?),
            "aria2.tellActive" => self.tells_active(&keys_at(params, 0)?),
            "aria2.tellWaiting" => self.tells_waiting(params),
            "aria2.tellStopped" => self.tells_stopped(params),
            "aria2.getUris" => self.tells_of(gid_in(params)?, |_, inside| shapes::uris(inside)),
            "aria2.getFiles" => self.tells_of(gid_in(params)?, |(row, status), inside| {
                shapes::files(row, inside, status)
            }),
            "aria2.getPeers" => self.tells_peers(gid_in(params)?),
            "aria2.getServers" => self.tells_servers(gid_in(params)?),
            "aria2.changePosition" => self.changes_position(params),
            "aria2.getOption" => self.tells_options(gid_in(params)?),
            "aria2.changeOption" => self.changes_options(gid_in(params)?, params.get(1)),
            "aria2.getGlobalOption" => self.tells_global_options(),
            "aria2.changeGlobalOption" => self.changes_global_options(params.first()),
            "aria2.getGlobalStat" => self.tells_global_stat(),
            "aria2.purgeDownloadResult" => self.purges(),
            "aria2.removeDownloadResult" => self.removes_the_result(gid_in(params)?),
            "aria2.getVersion" => Ok(json!({
                "version": AS_ARIA2,
                "enabledFeatures": ["BitTorrent", "GZip", "HTTPS", "Message Digest", "Metalink"],
            })),
            "aria2.getSessionInfo" => Ok(json!({ "sessionId": self.session })),

            "aria2.shutdown" | "aria2.forceShutdown" | "aria2.saveSession" => {
                Err(Fault::NotForOtherPrograms)
            }

            _ => Err(Fault::MethodNotFound),
        }
    }

    fn behind(&self) -> Result<Arc<Behind>, Fault> {
        self.behind.upgrade().ok_or(Fault::Ending)
    }

    fn fetches(&self) -> Result<Arc<dyn Fetches>, Fault> {
        self.behind()?.fetches().ok_or(Fault::Ending)
    }

    fn looked(&self) -> Result<Vec<Row>, Fault> {
        let fetches = self.fetches()?;
        let mut book = self.book.lock();
        let rows = fetches.rows();

        for (notice, key) in book.looks(&rows) {
            (self.tells)(notice, shapes::gid_of(key));
        }

        Ok(rows)
    }

    fn settles(&self, holds: impl Fn(&[Row]) -> bool) -> Result<(), Fault> {
        const BETWEEN: Duration = Duration::from_millis(5);

        let until = Instant::now() + SETTLES_WITHIN;

        while !holds(&self.looked()?) && Instant::now() < until {
            thread::sleep(BETWEEN);
        }

        Ok(())
    }

    fn target(&self, said: &str) -> Result<Target, Fault> {
        let rows = self.looked()?;
        let book = self.book.lock();

        let is_a_gid = !said.is_empty()
            && said.len() <= 16
            && said.bytes().all(|byte| byte.is_ascii_hexdigit());
        let mut fitting: Vec<u64> = book
            .keys()
            .filter(|key| is_a_gid && shapes::gid_of(*key).starts_with(&said.to_ascii_lowercase()))
            .collect();

        fitting.sort_unstable();
        fitting.dedup();

        let key = match fitting.as_slice() {
            [] => return Err(Fault::NoSuchDownload(said.to_owned())),
            [only] => *only,
            _ => return Err(Fault::NotUnique(said.to_owned())),
        };

        if let Some(row) = rows.into_iter().find(|row| row.key == key) {
            return Ok(Target::There(Box::new(row)));
        }

        book.removed(key)
            .map(|removed| Target::Removed(Box::new(removed.row.clone()), removed.inside.clone()))
            .ok_or_else(|| Fault::NoSuchDownload(said.to_owned()))
    }

    fn there(&self, said: &str, otherwise: fn(String) -> Fault) -> Result<Row, Fault> {
        match self.target(said)? {
            Target::There(row) => Ok(*row),
            Target::Removed(..) => Err(otherwise(said.to_owned())),
        }
    }

    fn status_of(&self, row: &Row, keys: &[String]) -> Result<Value, Fault> {
        let inside = shapes::needs_inside(keys)
            .then(|| self.fetches().ok()?.inside(row.number))
            .flatten();

        Ok(shapes::status(
            row,
            Status::of(&row.stand),
            inside.as_ref(),
            keys,
        ))
    }

    fn tells_status(&self, gid: &str, keys: &[String]) -> Result<Value, Fault> {
        match self.target(gid)? {
            Target::There(row) => self.status_of(&row, keys),
            Target::Removed(row, inside) => Ok(removed_status(&row, inside.as_ref(), keys)),
        }
    }

    fn tells_active(&self, keys: &[String]) -> Result<Value, Fault> {
        self.looked()?
            .iter()
            .filter(|row| Status::of(&row.stand) == Status::Active)
            .take(MOST_LISTED)
            .map(|row| self.status_of(row, keys))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    }

    fn tells_waiting(&self, params: &[Value]) -> Result<Value, Fault> {
        let (offset, count) = range_in(params)?;
        let keys = keys_at(params, 2)?;
        let rows = self.looked()?;

        within(&queue_of(&rows), offset, count)
            .into_iter()
            .map(|row| self.status_of(row, &keys))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    }

    fn tells_stopped(&self, params: &[Value]) -> Result<Value, Fault> {
        let (offset, count) = range_in(params)?;
        let keys = keys_at(params, 2)?;
        let rows = self.looked()?;
        let book = self.book.lock();

        let stopped = within(book.stopped(), offset, count);
        let chosen: Vec<(Option<&Row>, Option<super::book::Removed>)> = stopped
            .into_iter()
            .map(|key| {
                (
                    rows.iter().find(|row| row.key == *key),
                    book.removed(*key).cloned(),
                )
            })
            .collect();

        drop(book);
        chosen
            .into_iter()
            .filter_map(|(row, removed)| match (row, removed) {
                (Some(row), _) => Some(self.status_of(row, &keys)),
                (None, Some(removed)) => Some(Ok(removed_status(
                    &removed.row,
                    removed.inside.as_ref(),
                    &keys,
                ))),
                (None, None) => None,
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    }

    fn tells_of(
        &self,
        gid: &str,
        shape: impl FnOnce((&Row, Status), Option<&Inside>) -> Value,
    ) -> Result<Value, Fault> {
        let (row, status, inside) = match self.target(gid)? {
            Target::There(row) => {
                let inside = self.fetches()?.inside(row.number);
                let status = Status::of(&row.stand);

                (row, status, inside)
            }

            Target::Removed(row, inside) => (row, Status::Removed, inside),
        };

        Ok(shape((&row, status), inside.as_ref()))
    }

    fn running_inside(&self, gid: &str) -> Result<(Row, Inside), Fault> {
        let row = self.there(gid, Fault::NotActive)?;

        if Status::of(&row.stand) != Status::Active {
            return Err(Fault::NotActive(gid.to_owned()));
        }

        let inside = self
            .fetches()?
            .inside(row.number)
            .ok_or_else(|| Fault::NotActive(gid.to_owned()))?;

        Ok((row, inside))
    }

    fn tells_peers(&self, gid: &str) -> Result<Value, Fault> {
        let (_, inside) = self.running_inside(gid)?;

        Ok(shapes::peers(&inside))
    }

    fn tells_servers(&self, gid: &str) -> Result<Value, Fault> {
        let (_, inside) = self.running_inside(gid)?;

        Ok(shapes::servers(&inside))
    }

    fn adds_links(&self, params: &[Value]) -> Result<Value, Fault> {
        let uris = params
            .first()
            .and_then(Value::as_array)
            .filter(|uris| !uris.is_empty() && uris.len() <= MOST_MIRRORS)
            .ok_or(Fault::InvalidParams)?
            .iter()
            .map(|uri| uri.as_str().ok_or(Fault::InvalidParams))
            .collect::<Result<Vec<_>, _>>()?;
        let said = params.get(1);
        let options = Options::read(said)?;
        let position = position_at(params, 2)?;

        let (source, sign_in) = source_of(&uris)?;
        let referrer = options.referer.clone().map(|referer| {
            if referer == "*" {
                uris[0].to_owned()
            } else {
                referer
            }
        });

        let sign_in = match &source {
            Source::Link(link) => options
                .sign_in(link.address.host(), link.address.is_secure())
                .or(sign_in),
            Source::Magnet(_) | Source::Torrent(_) => None,
        };
        let name = match &source {
            Source::Link(_) => options.out.as_deref(),
            Source::Magnet(_) | Source::Torrent(_) => None,
        };

        let expected = options.out.clone().unwrap_or_else(|| name_in(uris[0]));
        let mut wanted = self.wanted(source, &options, name, &expected)?;

        wanted.referrer = referrer;
        wanted.sign_in = sign_in;
        self.adds(wanted, said, position).map(Value::String)
    }

    fn adds_a_torrent(&self, params: &[Value]) -> Result<Value, Fault> {
        let bytes = decoded(params.first()).ok_or(Fault::BadTorrent)?;
        let at = if params.get(1).is_some_and(Value::is_array) {
            2
        } else {
            1
        };
        let said = params.get(at);
        let options = Options::read(said)?;
        let position = position_at(params, at + 1)?;
        let source = Source::torrent(&bytes).map_err(|_| Fault::BadTorrent)?;

        let (name, files) = match &source {
            Source::Torrent(torrent) => (
                torrent.name().to_owned(),
                options.priorities(torrent.files().len()),
            ),
            Source::Link(_) | Source::Magnet(_) => (String::new(), Vec::new()),
        };
        let mut wanted = self.wanted(source, &options, None, &name)?;

        wanted.files = files;
        self.adds(wanted, said, position).map(Value::String)
    }

    fn adds_a_metalink(&self, params: &[Value]) -> Result<Value, Fault> {
        let bytes = decoded(params.first()).ok_or(Fault::BadMetalink)?;
        let said = params.get(1);
        let options = Options::read(said)?;
        let position = position_at(params, 2)?;
        let sources = Source::metalink(&bytes).map_err(|_| Fault::BadMetalink)?;

        if sources.len() > MOST_LISTED {
            return Err(Fault::BadMetalink);
        }

        let wanted = sources
            .into_iter()
            .map(|source| {
                let name = source.name();

                self.wanted(source, &options, None, &name)
            })
            .collect::<Result<Vec<_>, _>>()?;

        wanted
            .into_iter()
            .enumerate()
            .map(|(place, wanted)| {
                let position = position.map(|position| position.saturating_add(place));

                self.adds(wanted, said, position).map(Value::String)
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    }

    fn wanted(
        &self,
        source: Source,
        options: &Options,
        name: Option<&str>,
        expected: &str,
    ) -> Result<Wanted, Fault> {
        let prefs = self.behind()?.prefs();
        let usual = prefs.folder();

        let (folder, instead) = match &options.dir {
            Some(dir) => {
                let mut chosen: Vec<PathBuf> = prefs.folders.values().cloned().collect();

                chosen.push(usual.clone());
                (paths::folder_allowed(dir, &self.home, &chosen)?, None)
            }

            None => match prefs.folder_for(expected) {
                Some(folder) => (folder.to_owned(), Some(usual)),
                None => (usual, None),
            },
        };

        let name = name.map(paths::name_allowed).transpose()?;

        if let Some(name) = &name {
            paths::is_free(&folder, name)?;
        }

        Ok(Wanted {
            source,
            folder,
            instead,
            name,
            checksum: options.checksum.clone(),
            sign_in: None,
            referrer: None,
            limits: options.limits(),
            is_paused: options.pause.unwrap_or(!prefs.begins_at_once),
            files: Vec::new(),
        })
    }

    fn adds(
        &self,
        wanted: Wanted,
        said: Option<&Value>,
        position: Option<usize>,
    ) -> Result<String, Fault> {
        self.looked()?;

        let number = self.fetches()?.adds(wanted).ok_or(Fault::NotAdded)?;

        self.book
            .lock()
            .sets_options(number, options::reported(said));

        if let Some(position) = position {
            self.moves(number, position)?;
        }

        self.looked()?
            .iter()
            .find(|row| row.number == number)
            .map(|row| shapes::gid_of(row.key))
            .ok_or(Fault::NotAdded)
    }

    fn moves(&self, number: Number, position: usize) -> Result<usize, Fault> {
        let rows = self.looked()?;
        let others: Vec<&Row> = rows.iter().filter(|row| row.number != number).collect();
        let queue: Vec<usize> = others
            .iter()
            .enumerate()
            .filter(|(_, row)| is_queued(row))
            .map(|(place, _)| place)
            .collect();

        let position = position.min(queue.len());
        let to = queue
            .get(position)
            .copied()
            .unwrap_or_else(|| queue.last().map_or(others.len(), |last| last + 1));

        self.fetches()?.wishes(Wish::Move(number, to));
        self.settles(|rows| {
            let queue = queue_of(rows);

            queue
                .iter()
                .position(|row| row.number == number)
                .is_none_or(|now| now == position)
        })?;
        Ok(position)
    }

    fn changes_position(&self, params: &[Value]) -> Result<Value, Fault> {
        let gid = gid_in(params)?;
        let by = params
            .get(1)
            .and_then(Value::as_i64)
            .ok_or(Fault::InvalidParams)?;
        let how = params
            .get(2)
            .and_then(Value::as_str)
            .ok_or(Fault::InvalidParams)?;

        let row = self.there(gid, Fault::NotWaiting)?;
        let rows = self.looked()?;
        let queue = queue_of(&rows);

        let at = queue
            .iter()
            .position(|queued| queued.number == row.number)
            .ok_or_else(|| Fault::NotWaiting(gid.to_owned()))?;

        let last = queue.len() as i64 - 1;
        let from = match how {
            "POS_SET" => 0,
            "POS_CUR" => at as i64,
            "POS_END" => last,
            _ => return Err(Fault::InvalidParams),
        };

        let to = from.saturating_add(by).clamp(0, last) as usize;

        self.moves(row.number, to).map(|place| json!(place))
    }

    fn removes(&self, gid: &str) -> Result<Value, Fault> {
        let row = self.there(gid, Fault::NotActive)?;

        if Status::of(&row.stand).is_stopped() {
            return Err(Fault::NotActive(gid.to_owned()));
        }

        let fetches = self.fetches()?;

        if let Some(inside) = fetches.inside(row.number) {
            self.book.lock().keeps_inside(row.number, inside);
        }

        fetches.wishes(Wish::Remove {
            numbers: vec![row.number],
            with_what_is_there: false,
        });
        self.settles(|rows| rows.iter().all(|other| other.number != row.number))?;
        Ok(shapes::gid_of(row.key).into())
    }

    fn pauses(&self, gid: &str) -> Result<Value, Fault> {
        let row = self.there(gid, Fault::CannotPause)?;

        if !can_be_paused(&row) {
            return Err(Fault::CannotPause(gid.to_owned()));
        }

        self.fetches()?.wishes(Wish::Pause(vec![row.number]));
        self.settles(|rows| {
            !rows
                .iter()
                .any(|other| other.number == row.number && can_be_paused(other))
        })?;
        Ok(shapes::gid_of(row.key).into())
    }

    fn goes_on(&self, gid: &str) -> Result<Value, Fault> {
        let row = self.there(gid, Fault::CannotUnpause)?;

        if Status::of(&row.stand) != Status::Paused {
            return Err(Fault::CannotUnpause(gid.to_owned()));
        }

        self.fetches()?.wishes(Wish::GoOn(vec![row.number]));
        self.settles(|rows| {
            !rows.iter().any(|other| {
                other.number == row.number && Status::of(&other.stand) == Status::Paused
            })
        })?;
        Ok(shapes::gid_of(row.key).into())
    }

    fn pauses_all(&self) -> Result<Value, Fault> {
        let numbers: Vec<Number> = self
            .looked()?
            .iter()
            .filter(|row| can_be_paused(row))
            .map(|row| row.number)
            .collect();

        self.fetches()?.wishes(Wish::Pause(numbers));
        self.settles(|rows| !rows.iter().any(can_be_paused))?;
        Ok("OK".into())
    }

    fn goes_on_with_all(&self) -> Result<Value, Fault> {
        let numbers: Vec<Number> = self
            .looked()?
            .iter()
            .filter(|row| Status::of(&row.stand) == Status::Paused)
            .map(|row| row.number)
            .collect();

        self.fetches()?.wishes(Wish::GoOn(numbers));
        self.settles(|rows| {
            rows.iter()
                .all(|row| Status::of(&row.stand) != Status::Paused)
        })?;
        Ok("OK".into())
    }

    fn purges(&self) -> Result<Value, Fault> {
        let numbers: Vec<Number> = self
            .looked()?
            .iter()
            .filter(|row| Status::of(&row.stand).is_stopped())
            .map(|row| row.number)
            .collect();

        self.fetches()?.wishes(Wish::Remove {
            numbers: numbers.clone(),
            with_what_is_there: false,
        });
        self.settles(|rows| rows.iter().all(|row| !numbers.contains(&row.number)))?;

        let mut book = self.book.lock();

        let removed: Vec<u64> = book.stopped().to_vec();

        for key in removed {
            book.forgets_removed(key);
        }

        Ok("OK".into())
    }

    fn removes_the_result(&self, gid: &str) -> Result<Value, Fault> {
        match self.target(gid)? {
            Target::Removed(row, _) => self.book.lock().forgets_removed(row.key),

            Target::There(row) if Status::of(&row.stand).is_stopped() => {
                self.fetches()?.wishes(Wish::Remove {
                    numbers: vec![row.number],
                    with_what_is_there: false,
                });
                self.settles(|rows| rows.iter().all(|other| other.number != row.number))?;
            }

            Target::There(_) => return Err(Fault::NotStopped(gid.to_owned())),
        }

        Ok("OK".into())
    }

    fn tells_options(&self, gid: &str) -> Result<Value, Fault> {
        let row = self.there(gid, Fault::NoSuchDownload)?;
        let by_server = self.behind()?.prefs().limits.by_server;
        let mut options = self.book.lock().options(row.number);

        for (name, value) in [
            ("dir", row.folder.display().to_string()),
            ("max-download-limit", bytes_of(row.limits.down)),
            ("max-upload-limit", bytes_of(row.limits.up)),
            ("max-connection-per-server", by_server.to_string()),
        ] {
            options.insert(name.to_owned(), value.into());
        }

        Ok(Value::Object(options))
    }

    fn changes_options(&self, gid: &str, said: Option<&Value>) -> Result<Value, Fault> {
        let row = self.there(gid, Fault::NoSuchDownload)?;
        let options = Options::read(Some(said.ok_or(Fault::InvalidParams)?))?;

        if Status::of(&row.stand) == Status::Complete {
            return Err(Fault::NoSuchDownload(gid.to_owned()));
        }

        let fetches = self.fetches()?;
        let limits = DownloadLimits {
            down: options.down.unwrap_or(row.limits.down),
            up: options.up.unwrap_or(row.limits.up),
        };

        if limits != row.limits {
            fetches.limits(row.number, limits);
            self.settles(|rows| {
                rows.iter()
                    .any(|other| other.number == row.number && other.limits == limits)
            })?;
        }

        if options.selected.is_some()
            && let Some(inside) = fetches.inside(row.number)
        {
            let wanted = options
                .priorities(inside.files.len())
                .into_iter()
                .map(|priority| priority != vde_fetching::Priority::Skip)
                .collect();

            fetches.wishes(Wish::Choose(row.number, wanted));
        }

        let mut kept = options::reported(said);

        kept.retain(|name, _| {
            ["max-download-limit", "max-upload-limit", "select-file"].contains(&name.as_str())
        });
        self.book.lock().sets_options(row.number, kept);
        Ok("OK".into())
    }

    fn tells_global_options(&self) -> Result<Value, Fault> {
        let prefs = self.behind()?.prefs();
        let limits = &prefs.limits;
        let whole = |megabytes: u32| (u64::from(megabytes) * MEGABYTE).to_string();

        Ok(json!({
            "dir": prefs.folder().display().to_string(),
            "max-overall-download-limit": whole(limits.down),
            "max-overall-upload-limit": whole(limits.up),
            "max-concurrent-downloads": limits.at_once.to_string(),
            "max-connection-per-server": limits.by_server.to_string(),
            "max-download-result": "1000",
        }))
    }

    fn changes_global_options(&self, said: Option<&Value>) -> Result<Value, Fault> {
        let said = said
            .and_then(Value::as_object)
            .ok_or(Fault::InvalidParams)?;
        let behind = self.behind()?;
        let before = behind.prefs().limits;

        let mut limits = Limits {
            down: megabytes_of(said, "max-overall-download-limit")?.unwrap_or(before.down),
            up: megabytes_of(said, "max-overall-upload-limit")?.unwrap_or(before.up),
            ..before.clone()
        };

        if let Some(at_once) = options::text(said, "max-concurrent-downloads")? {
            limits.at_once = at_once
                .parse::<u32>()
                .ok()
                .filter(|at_once| *at_once > 0)
                .ok_or(Fault::BadOption("max-concurrent-downloads"))?
                .min(MOST_AT_ONCE);
        }

        if limits != before {
            behind.limits_are(limits);
        }

        Ok("OK".into())
    }

    fn tells_global_stat(&self) -> Result<Value, Fault> {
        let rows = self.looked()?;
        let stopped = self.book.lock().stopped().len().to_string();

        let count = |wanted: fn(&Row) -> bool| rows.iter().filter(|row| wanted(row)).count();
        let down: u64 = rows.iter().map(|row| row.down).sum();
        let up: u64 = rows.iter().map(|row| row.up).sum();

        Ok(json!({
            "downloadSpeed": down.to_string(),
            "uploadSpeed": up.to_string(),
            "numActive": count(|row| Status::of(&row.stand) == Status::Active).to_string(),
            "numWaiting": count(is_queued).to_string(),
            "numStopped": stopped,
            "numStoppedTotal": stopped,
        }))
    }
}

fn removed_status(row: &Row, inside: Option<&Inside>, keys: &[String]) -> Value {
    let stopped = Row {
        down: 0,
        up: 0,
        ..row.clone()
    };

    shapes::status(&stopped, Status::Removed, inside, keys)
}

fn failed(id: Value, fault: &Fault) -> Value {
    json!({ "id": id, "jsonrpc": "2.0", "error": fault.told() })
}

fn is_shallow(body: &[u8]) -> bool {
    let (mut depth, mut is_in_text, mut is_escaped) = (0_usize, false, false);

    for byte in body {
        if is_in_text {
            is_in_text = is_escaped || *byte != b'"';
            is_escaped = !is_escaped && *byte == b'\\';
            continue;
        }

        match byte {
            b'"' => is_in_text = true,
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }

        if depth > DEEPEST {
            return false;
        }
    }

    true
}

fn is_the_same(said: &str, secret: &str) -> bool {
    let (said, secret) = (said.as_bytes(), secret.as_bytes());

    let differences =
        secret
            .iter()
            .enumerate()
            .fold(said.len() ^ secret.len(), |differences, (place, byte)| {
                differences | usize::from(said.get(place).copied().unwrap_or(!byte) ^ byte)
            });

    std::hint::black_box(differences) == 0
}

fn gid_in(params: &[Value]) -> Result<&str, Fault> {
    params
        .first()
        .and_then(Value::as_str)
        .ok_or(Fault::InvalidParams)
}

fn keys_at(params: &[Value], at: usize) -> Result<Vec<String>, Fault> {
    match params.get(at) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(keys)) => keys
            .iter()
            .map(|key| key.as_str().map(str::to_owned).ok_or(Fault::InvalidParams))
            .collect(),
        Some(_) => Err(Fault::InvalidParams),
    }
}

fn range_in(params: &[Value]) -> Result<(i64, usize), Fault> {
    let offset = params
        .first()
        .and_then(Value::as_i64)
        .ok_or(Fault::InvalidParams)?;
    let count = params
        .get(1)
        .and_then(Value::as_u64)
        .ok_or(Fault::InvalidParams)?;

    Ok((
        offset,
        usize::try_from(count)
            .unwrap_or(usize::MAX)
            .min(MOST_LISTED),
    ))
}

fn within<T>(all: &[T], offset: i64, count: usize) -> Vec<&T> {
    if offset >= 0 {
        let from = usize::try_from(offset).unwrap_or(usize::MAX);

        return all.iter().skip(from).take(count).collect();
    }

    let end = i64::try_from(all.len())
        .ok()
        .and_then(|length| usize::try_from(length.saturating_add(offset) + 1).ok())
        .unwrap_or_default();

    all[..end.min(all.len())].iter().rev().take(count).collect()
}

fn position_at(params: &[Value], at: usize) -> Result<Option<usize>, Fault> {
    match params.get(at) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(|position| Some(usize::try_from(position).unwrap_or(usize::MAX)))
            .ok_or(Fault::InvalidParams),
    }
}

fn is_queued(row: &Row) -> bool {
    matches!(Status::of(&row.stand), Status::Waiting | Status::Paused)
}

fn queue_of(rows: &[Row]) -> Vec<&Row> {
    rows.iter().filter(|row| is_queued(row)).collect()
}

fn can_be_paused(row: &Row) -> bool {
    matches!(Status::of(&row.stand), Status::Active | Status::Waiting)
}

fn source_of(uris: &[&str]) -> Result<(Source, Option<vde_fetching::SignIn>), Fault> {
    let mut read = uris
        .iter()
        .map(|uri| Source::read_with_sign_in(uri).map_err(|_| Fault::BadLink));

    let (mut first, sign_in) = read.next().ok_or(Fault::BadLink)??;

    for other in read {
        let (other, _) = other?;
        let (Source::Link(link), Source::Link(mirror)) = (&mut first, other) else {
            return Err(Fault::BadLink);
        };

        if mirror.address != link.address && !link.mirrors.contains(&mirror.address) {
            link.mirrors.push(mirror.address);
        }
    }

    Ok((first, sign_in))
}

fn decoded(said: Option<&Value>) -> Option<Vec<u8>> {
    let text = said?.as_str()?;
    let clean: String = text.split_whitespace().collect();

    STANDARD.decode(clean).ok()
}

fn bytes_of(limit: Option<u64>) -> String {
    limit.unwrap_or(0).to_string()
}

fn megabytes_of(said: &Map<String, Value>, name: &'static str) -> Result<Option<u32>, Fault> {
    Ok(options::size(said, name)?.map(|bytes| {
        bytes.map_or(0, |bytes| {
            u32::try_from(bytes.div_ceil(MEGABYTE)).unwrap_or(u32::MAX)
        })
    }))
}

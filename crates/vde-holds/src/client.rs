use std::{
    env, fmt,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::Value;

use crate::{
    error::{About, Error, Garbled},
    http::{self, Answer, Request},
    json::{self, Fields},
    limits,
    listening::Ear,
};

const OURS: ApiVersion = ApiVersion {
    major: 1,
    minor: 47,
};
const PODMAN_OWN: &str = "4.0.0";
const LEAST: ApiVersion = ApiVersion {
    major: 1,
    minor: 41,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ApiVersion {
    pub major: u32,
    pub minor: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Docker,
    Podman,
}

#[derive(Clone, Copy, Debug)]
pub struct Patience {
    pub answer: Duration,
    pub long_work: Duration,
}

#[derive(Clone, Debug)]
pub struct Client {
    socket: PathBuf,
    engine: Engine,
    version: ApiVersion,
    patience: Patience,
    programs: Vec<PathBuf>,
}

impl ApiVersion {
    pub(crate) fn parsed(text: &str) -> Option<Self> {
        let (major, minor) = text.split_once('.')?;

        Some(Self {
            major: major.parse().ok()?,
            minor: minor.parse().ok()?,
        })
    }
}

impl fmt::Display for ApiVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}", self.major, self.minor)
    }
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            answer: limits::ANSWER,
            long_work: limits::LONG_WORK,
        }
    }
}

impl Client {
    pub fn connect(socket: impl Into<PathBuf>) -> Result<Self, Error> {
        Self::connect_with(socket, Patience::default())
    }

    pub fn connect_with(socket: impl Into<PathBuf>, patience: Patience) -> Result<Self, Error> {
        let mut client = Self {
            socket: socket.into(),
            engine: Engine::Docker,
            version: OURS,
            patience,
            programs: env::var_os("PATH")
                .map(|path| env::split_paths(&path).collect())
                .unwrap_or_default(),
        };

        let answer = client.sent("GET", "/version", None, patience.answer, &About::Nothing)?;
        let told = json::parsed(&answer.collect(limits::BODY)?)?;

        let spoken = |name| {
            told.text(name)
                .and_then(|text| ApiVersion::parsed(&text))
                .ok_or(Error::NotUnderstood(Garbled::Version))
        };
        let theirs = spoken("ApiVersion")?;
        let their_least = spoken("MinAPIVersion").unwrap_or(LEAST);

        if theirs < LEAST {
            return Err(Error::TooOld {
                theirs: theirs.to_string(),
                least: LEAST.to_string(),
            });
        }

        if their_least > OURS {
            return Err(Error::TooNew {
                theirs: their_least.to_string(),
                ours: OURS.to_string(),
            });
        }

        let is_podman = told.items("Components").iter().any(|component| {
            component
                .text("Name")
                .is_some_and(|name| name.contains("Podman"))
        });

        client.engine = if is_podman {
            Engine::Podman
        } else {
            Engine::Docker
        };
        client.version = theirs.min(OURS);

        Ok(client)
    }

    #[must_use]
    pub fn looking_for_programs_in(mut self, folders: Vec<PathBuf>) -> Self {
        self.programs = folders;
        self
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    pub fn engine(&self) -> Engine {
        self.engine
    }

    pub fn version(&self) -> ApiVersion {
        self.version
    }

    pub(crate) fn patience(&self) -> Patience {
        self.patience
    }

    pub(crate) fn programs(&self) -> &[PathBuf] {
        &self.programs
    }

    fn target(&self, path: &str) -> String {
        format!("/v{}{path}", self.version)
    }

    fn sent(
        &self,
        method: &str,
        target: &str,
        body: Option<&[u8]>,
        patience: Duration,
        about: &About,
    ) -> Result<Answer, Error> {
        let stream = http::connected(&self.socket)?;
        let request = Request {
            method,
            target,
            body,
            upgrade: false,
        };

        judged(http::asked(stream, &request, patience)?, about)
    }

    pub(crate) fn json(&self, path: &str, about: &About) -> Result<Value, Error> {
        let answer = self.sent("GET", &self.target(path), None, self.patience.answer, about)?;

        json::parsed(&answer.collect(limits::BODY)?)
    }

    pub(crate) fn own_of_podman(&self, path: &str, about: &About) -> Result<Value, Error> {
        let target = format!("/v{PODMAN_OWN}{path}");
        let answer = self.sent("GET", &target, None, self.patience.answer, about)?;

        json::parsed(&answer.collect(limits::BODY)?)
    }

    pub(crate) fn slow_json(&self, path: &str, about: &About) -> Result<Value, Error> {
        let target = self.target(path);
        let answer = self.sent("GET", &target, None, self.patience.long_work, about)?;

        json::parsed(&answer.collect(limits::BODY)?)
    }

    pub(crate) fn done(
        &self,
        method: &str,
        path: &str,
        patience: Duration,
        about: &About,
    ) -> Result<u16, Error> {
        let answer = self.sent(method, &self.target(path), None, patience, about)?;
        let status = answer.status;

        answer.collect(limits::BODY)?;

        Ok(status)
    }

    pub(crate) fn answered(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        patience: Duration,
        about: &About,
    ) -> Result<Value, Error> {
        let body = body.map(|value| value.to_string().into_bytes());
        let target = self.target(path);

        let answer = self.sent(method, &target, body.as_deref(), patience, about)?;
        let bytes = answer.collect(limits::BODY)?;

        if bytes.trim_ascii().is_empty() {
            Ok(Value::Null)
        } else {
            json::parsed(&bytes)
        }
    }

    pub(crate) fn streamed(
        &self,
        ear: &Ear,
        method: &str,
        path: &str,
        about: &About,
    ) -> Result<Option<Answer>, Error> {
        let stream = http::connected(&self.socket)?;

        if !ear.hold(&stream)? {
            return Ok(None);
        }

        let request = Request {
            method,
            target: &self.target(path),
            body: None,
            upgrade: false,
        };
        let mut answer = judged(http::asked(stream, &request, self.patience.answer)?, about)?;

        answer.line.forever();

        Ok(Some(answer))
    }

    pub(crate) fn upgraded(
        &self,
        path: &str,
        body: Option<&Value>,
        about: &About,
    ) -> Result<Answer, Error> {
        let stream: UnixStream = http::connected(&self.socket)?;
        let body = body.map(|value| value.to_string().into_bytes());
        let request = Request {
            method: "POST",
            target: &self.target(path),
            body: body.as_deref(),
            upgrade: true,
        };

        let mut answer = judged(http::asked(stream, &request, self.patience.answer)?, about)?;

        answer.line.forever();

        Ok(answer)
    }
}

fn judged(answer: Answer, about: &About) -> Result<Answer, Error> {
    let status = answer.status;

    if status < 300 || status == 304 {
        return Ok(answer);
    }

    let body = answer.collect(limits::REFUSAL)?;
    let said = json::parsed(&body)
        .ok()
        .and_then(|told| told.text("message"))
        .unwrap_or_else(|| json::clean(&String::from_utf8_lossy(&body)));

    Err(Error::from_status(status, said, about))
}

pub(crate) fn encoded(text: &str) -> String {
    let only_dots = !text.is_empty() && text.bytes().all(|byte| byte == b'.');

    encoded_keeping(text, if only_dots { b"-_~" } else { b"-_.~" })
}

pub(crate) fn encoded_reference(text: &str) -> String {
    let wanders = text
        .split('/')
        .any(|part| !part.is_empty() && part.bytes().all(|byte| byte == b'.'));

    encoded_keeping(text, if wanders { b"-_~" } else { b"-_.~/:@" })
}

fn encoded_keeping(text: &str, kept: &[u8]) -> String {
    let mut out = String::new();

    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || kept.contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }

    out
}

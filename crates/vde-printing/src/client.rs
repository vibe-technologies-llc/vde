use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    error::{About, Error},
    http,
    ipp::{self, Answer, Operation, Request, Said, Status},
    limits, person,
};

const SOCKET: &str = "/run/cups/cups.sock";
const SERVICE: &str = "cupsd";
const ADMINISTRATOR: &str = "root";
const UNITS: [&str; 2] = ["cups.socket", "cups.service"];
const THIS_SERVICE: &str = "ipp://localhost/";

#[derive(Clone, Debug)]
pub struct Place {
    pub socket: PathBuf,
    pub certificate: PathBuf,
    pub person: Option<String>,
    pub own_options: Option<PathBuf>,
    pub options_of_everyone: PathBuf,
    pub programs: Vec<PathBuf>,
    pub units: Vec<PathBuf>,
    pub bus: Option<String>,
    pub patience: Duration,
    pub patience_with_a_printer: Duration,
    pub pause_at_rest: Duration,
    pub lease_of_news: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    NotInstalled,
    NotRunning,
    There,
}

#[derive(Clone, Debug)]
pub struct Printing {
    pub(crate) place: Arc<Place>,
}

impl Default for Place {
    fn default() -> Self {
        Self::of_this_computer()
    }
}

impl Place {
    pub fn of_this_computer() -> Self {
        let socket = env::var_os("CUPS_SERVER")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| SOCKET.into());
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute());

        Self {
            socket,
            person: person::name_of_this_person(),
            own_options: home.map(|home| home.join(".cups/lpoptions")),
            ..Self::of_the_system()
        }
    }

    pub fn of_the_system() -> Self {
        Self {
            socket: SOCKET.into(),
            certificate: "/run/cups/certs/0".into(),
            person: Some(ADMINISTRATOR.to_owned()),
            own_options: None,
            options_of_everyone: "/etc/cups/lpoptions".into(),
            programs: ["/usr/sbin", "/usr/bin", "/usr/local/sbin", "/sbin"]
                .map(PathBuf::from)
                .into(),
            units: [
                "/etc/systemd/system",
                "/usr/lib/systemd/system",
                "/usr/local/lib/systemd/system",
                "/lib/systemd/system",
            ]
            .map(PathBuf::from)
            .into(),
            bus: None,
            patience: limits::ANSWER,
            patience_with_a_printer: limits::PRINTER_ASKED,
            pause_at_rest: limits::PAUSE_AT_REST,
            lease_of_news: limits::LEASE,
        }
    }

    fn is_installed(&self) -> bool {
        let has = |folders: &[PathBuf], name: &str| {
            folders.iter().any(|folder| folder.join(name).exists())
        };

        has(&self.programs, SERVICE) || UNITS.iter().any(|unit| has(&self.units, unit))
    }
}

impl Default for Printing {
    fn default() -> Self {
        Self::of_this_computer()
    }
}

impl Printing {
    pub fn of_this_computer() -> Self {
        Self::at(Place::of_this_computer())
    }

    pub fn at(place: Place) -> Self {
        Self {
            place: Arc::new(place),
        }
    }

    pub fn service(&self) -> Service {
        let deadline = Instant::now() + self.place.patience;

        match http::connected(&self.place.socket, deadline) {
            Err(Error::NotThere { .. }) if self.place.is_installed() => Service::NotRunning,
            Err(Error::NotThere { .. }) => Service::NotInstalled,
            _ => Service::There,
        }
    }

    pub(crate) fn request(&self, operation: Operation, target: Option<(&str, &str)>) -> Request {
        let request = Request::new(operation);

        let request = match target {
            Some((name, address)) => request.with(name, Said::Uri(address)),
            None => request,
        };

        match &self.place.person {
            Some(name) => request.with("requesting-user-name", Said::Name(name)),
            None => request,
        }
    }

    pub(crate) fn about_the_service(&self, operation: Operation) -> Request {
        self.request(operation, Some(("printer-uri", THIS_SERVICE)))
    }

    pub(crate) fn ask_for_many(&self, request: Request) -> Result<Option<Answer>, Error> {
        match self.ask(request, About::Nothing) {
            Err(Error::Refused {
                status: Status::NOT_FOUND,
                ..
            }) => Ok(None),

            told => told.map(Some),
        }
    }

    pub(crate) fn ask(&self, request: Request, about: About<'_>) -> Result<Answer, Error> {
        self.ask_with(request, &[], about, self.place.patience)
    }

    pub(crate) fn ask_with(
        &self,
        request: Request,
        document: &[u8],
        about: About<'_>,
        patience: Duration,
    ) -> Result<Answer, Error> {
        let number = request.number();
        let whole = request.finished(document);
        let answer = self.exchanged(http::Asked::Ipp(&whole), patience)?;

        if answer.status != 200 {
            return Err(Error::from_http(answer.status));
        }

        let answer = ipp::answer(&answer.body, number)?;

        if answer.status.is_good() {
            Ok(answer)
        } else {
            Err(Error::from_ipp(answer.status, answer.said(), about))
        }
    }

    pub(crate) fn file(&self, path: &str) -> Result<Option<Vec<u8>>, Error> {
        let answer = self.exchanged(http::Asked::File(path), self.place.patience)?;

        Ok((answer.status == 200).then_some(answer.body))
    }

    fn exchanged(&self, what: http::Asked<'_>, patience: Duration) -> Result<http::Answer, Error> {
        let who = self
            .place
            .person
            .as_deref()
            .filter(|name| person::is_plain(name))
            .map(|name| format!("PeerCred {name}"));

        let answer = http::asked(&self.place.socket, who.as_deref(), what, patience)?;

        if answer.status == 401
            && answer.may_show_a_certificate
            && let Some(shown) = certificate(&self.place.certificate)
        {
            return http::asked(&self.place.socket, Some(&shown), what, patience);
        }

        Ok(answer)
    }
}

fn certificate(path: &Path) -> Option<String> {
    let certificate = person::small_file(path)?;
    let certificate = certificate.trim();

    (!certificate.is_empty() && certificate.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .then(|| format!("Local {certificate}"))
}

pub(crate) fn bounded(path: &Path, most: u64) -> Result<Vec<u8>, Error> {
    let unread = |source: io::Error| Error::NotRead {
        path: path.to_owned(),
        source,
    };

    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(unread(error)),

        Ok(known) if known.len() > most => {
            return Err(Error::TooLarge {
                path: path.to_owned(),
            });
        }

        Ok(_) => {}
    }

    fs::read(path).map_err(unread)
}

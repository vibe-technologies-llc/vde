use serde_json::{Map, Value};
use vde_fetching::{Checksum, Cookie, DownloadLimits, Priority, Secret, SignIn};

use super::calls::Fault;

const MOST_COOKIES: usize = 200;
const MOST_FILES: usize = 100_000;

const REPORTED: [&str; 7] = [
    "dir",
    "out",
    "referer",
    "max-download-limit",
    "max-upload-limit",
    "pause",
    "select-file",
];

#[derive(Debug, Default)]
pub struct Options {
    pub dir: Option<String>,
    pub out: Option<String>,
    pub referer: Option<String>,
    pub cookies: Vec<(String, String)>,
    pub user: Option<String>,
    pub password: Option<String>,
    pub checksum: Option<Checksum>,
    pub pause: Option<bool>,
    pub down: Option<Option<u64>>,
    pub up: Option<Option<u64>>,
    pub selected: Option<Vec<usize>>,
}

impl Options {
    pub fn read(said: Option<&Value>) -> Result<Self, Fault> {
        let Some(said) = said else {
            return Ok(Self::default());
        };
        let said = said.as_object().ok_or(Fault::InvalidParams)?;
        let mut options = Self {
            dir: text(said, "dir")?,
            out: text(said, "out")?.filter(|out| !out.is_empty()),
            user: text(said, "http-user")?,
            password: text(said, "http-passwd")?,
            down: size(said, "max-download-limit")?,
            up: size(said, "max-upload-limit")?,
            selected: selected(said)?,
            ..Self::default()
        };

        options.pause = match text(said, "pause")?.as_deref() {
            None => None,
            Some("true") => Some(true),
            Some("false") => Some(false),
            Some(_) => return Err(Fault::BadOption("pause")),
        };
        options.checksum = text(said, "checksum")?
            .map(|checksum| Checksum::read(&checksum))
            .transpose()
            .map_err(|_| Fault::BadOption("checksum"))?;

        for field in fields(said)? {
            options.heeds(&field)?;
        }

        if let Some(referer) = text(said, "referer")? {
            options.referer = Some(referer);
        }

        Ok(options)
    }

    fn heeds(&mut self, field: &str) -> Result<(), Fault> {
        if field.chars().any(char::is_control) {
            return Err(Fault::BadOption("header"));
        }

        let Some((name, value)) = field.split_once(':') else {
            return Err(Fault::BadOption("header"));
        };
        let value = value.trim();

        if name.eq_ignore_ascii_case("referer") {
            self.referer = Some(value.to_owned());
        } else if name.eq_ignore_ascii_case("cookie") {
            let pairs = value
                .split(';')
                .filter_map(|pair| pair.trim().split_once('='))
                .filter(|(name, _)| !name.is_empty())
                .map(|(name, value)| (name.to_owned(), value.to_owned()));

            self.cookies.extend(pairs);
            self.cookies.truncate(MOST_COOKIES);
        }

        Ok(())
    }

    pub fn limits(&self) -> DownloadLimits {
        DownloadLimits {
            down: self.down.flatten(),
            up: self.up.flatten(),
        }
    }

    pub fn sign_in(&self, host: &str, only_secure: bool) -> Option<SignIn> {
        if let Some(user) = &self.user {
            return Some(SignIn::Password {
                user: user.clone(),
                password: Secret::new(self.password.clone().unwrap_or_default()),
            });
        }

        let host = host.trim_matches(['[', ']']);
        let cookies: Vec<Cookie> = self
            .cookies
            .iter()
            .map(|(name, value)| Cookie {
                name: name.clone(),
                value: Secret::new(value.clone()),
                domain: host.to_owned(),
                with_subdomains: false,
                path: "/".to_owned(),
                only_secure,
            })
            .collect();

        (!cookies.is_empty()).then_some(SignIn::Cookies(cookies))
    }

    pub fn priorities(&self, count: usize) -> Vec<Priority> {
        let Some(selected) = &self.selected else {
            return Vec::new();
        };
        let mut priorities = vec![Priority::Skip; count];

        for place in selected {
            if let Some(priority) = place.checked_sub(1).and_then(|at| priorities.get_mut(at)) {
                *priority = Priority::Usual;
            }
        }

        priorities
    }
}

pub fn reported(said: Option<&Value>) -> Map<String, Value> {
    said.and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(name, value)| REPORTED.contains(&name.as_str()) && value.is_string())
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

pub fn text(said: &Map<String, Value>, name: &'static str) -> Result<Option<String>, Fault> {
    match said.get(name) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(Fault::BadOption(name)),
    }
}

pub fn size(said: &Map<String, Value>, name: &'static str) -> Result<Option<Option<u64>>, Fault> {
    let Some(text) = text(said, name)? else {
        return Ok(None);
    };
    let (digits, unit) = match text.strip_suffix(['K', 'k']) {
        Some(digits) => (digits, 1024),
        None => match text.strip_suffix(['M', 'm']) {
            Some(digits) => (digits, 1024 * 1024),
            None => (text.as_str(), 1),
        },
    };

    digits
        .parse::<u64>()
        .ok()
        .and_then(|number| number.checked_mul(unit))
        .map(|bytes| Some((bytes > 0).then_some(bytes)))
        .ok_or(Fault::BadOption(name))
}

fn fields(said: &Map<String, Value>) -> Result<Vec<String>, Fault> {
    let refused = || Fault::BadOption("header");

    match said.get("header") {
        None => Ok(Vec::new()),
        Some(Value::String(field)) => Ok(field
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect()),
        Some(Value::Array(fields)) => fields
            .iter()
            .map(|field| field.as_str().map(str::to_owned).ok_or_else(refused))
            .collect(),
        Some(_) => Err(refused()),
    }
}

fn selected(said: &Map<String, Value>) -> Result<Option<Vec<usize>>, Fault> {
    let Some(text) = text(said, "select-file")?.filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    let refused = || Fault::BadOption("select-file");
    let mut places = Vec::new();

    for range in text.split(',') {
        let (from, until) = range.split_once('-').unwrap_or((range, range));
        let from: usize = from.trim().parse().map_err(|_| refused())?;
        let until: usize = until.trim().parse().map_err(|_| refused())?;

        if from == 0 || until < from || until > MOST_FILES {
            return Err(refused());
        }

        places.extend(from..=until);

        if places.len() > MOST_FILES {
            return Err(refused());
        }
    }

    Ok(Some(places))
}

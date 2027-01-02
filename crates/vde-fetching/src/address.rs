use std::{fmt, net::Ipv6Addr};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;

use crate::{Secret, SignIn};

const LONGEST: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum Scheme {
    Http,
    Https,
    Ftp,
    Ftps,
    Sftp,
}

#[derive(Clone, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct Address {
    scheme: Scheme,
    user: Option<Box<str>>,
    host: Box<str>,
    port: u16,
    path: Box<str>,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum NotAnAddress {
    #[error("no http://, https://, ftp://, ftps:// or sftp:// at the start")]
    Scheme,
    #[error("no server is named")]
    NoHost,
    #[error("no server can be called {host:?}")]
    Host { host: String },
    #[error("no user can be called {user:?}")]
    User { user: String },
    #[error("{port:?} is not a port")]
    Port { port: String },
    #[error("the path contains a forbidden character")]
    Path,
    #[error("it is longer than {LONGEST} bytes")]
    TooLong,
}

impl Scheme {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::Ftp => "ftp",
            Self::Ftps => "ftps",
            Self::Sftp => "sftp",
        }
    }

    pub const fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
            Self::Ftp => 21,
            Self::Ftps => 990,
            Self::Sftp => 22,
        }
    }

    pub const fn is_http(self) -> bool {
        matches!(self, Self::Http | Self::Https)
    }

    pub const fn is_secure(self) -> bool {
        matches!(self, Self::Https | Self::Ftps | Self::Sftp)
    }
}

impl Address {
    pub(crate) fn from_http_parts(secure: bool, host: String, port: u16, path: String) -> Self {
        Self {
            scheme: if secure { Scheme::Https } else { Scheme::Http },
            user: None,
            host: host.into_boxed_str(),
            port,
            path: path.into_boxed_str(),
        }
    }

    pub fn read(text: &str) -> Result<Self, NotAnAddress> {
        Self::read_with_sign_in(text).map(|(address, _)| address)
    }

    pub fn read_with_sign_in(text: &str) -> Result<(Self, Option<SignIn>), NotAnAddress> {
        let text = text.trim();

        if text.len() > LONGEST {
            return Err(NotAnAddress::TooLong);
        }

        let (scheme, rest) = text.split_once("://").ok_or(NotAnAddress::Scheme)?;
        let scheme = match scheme.to_ascii_lowercase().as_str() {
            "https" => Scheme::Https,
            "http" => Scheme::Http,
            "ftp" => Scheme::Ftp,
            "ftps" => Scheme::Ftps,
            "sftp" => Scheme::Sftp,
            _ => return Err(NotAnAddress::Scheme),
        };

        let (authority, path) = rest
            .find(['/', '?', '#', '\\'])
            .map_or((rest, ""), |at| rest.split_at(at));
        let (who, server) = authority
            .rsplit_once('@')
            .map_or((None, authority), |(who, server)| (Some(who), server));
        let (host, port) = host_and_port(server)?;

        let (user, sign_in) = match who {
            None => (None, None),

            Some(who) if scheme.is_http() => (None, Some(sign_in_of(who))),

            Some(who) => {
                let (raw_user, raw_password) = who
                    .split_once(':')
                    .map_or((who, None), |(user, password)| (user, Some(password)));
                let plain =
                    |part: &str| String::from_utf8_lossy(&percent_decoded(part)).into_owned();

                let user = plain(raw_user);

                if user.bytes().any(|byte| matches!(byte, b'\r' | b'\n' | 0)) {
                    return Err(NotAnAddress::User { user });
                }

                let sign_in = raw_password.map(|password| SignIn::Password {
                    user: user.clone(),
                    password: Secret::new(plain(password)),
                });

                ((!user.is_empty()).then_some(user), sign_in)
            }
        };

        if scheme == Scheme::Sftp {
            let bare = host.trim_matches(['[', ']']);

            if vde_sftp::Destination::new(bare, None, port).is_none() {
                return Err(NotAnAddress::Host { host });
            }

            if let Some(user) = &user
                && vde_sftp::Destination::new(bare, Some(user), port).is_none()
            {
                return Err(NotAnAddress::User { user: user.clone() });
            }
        }

        let cleaned = clean_path(path);

        if !scheme.is_http() {
            let decoded = percent_decoded(&cleaned);

            if decoded
                .iter()
                .any(|byte| matches!(*byte, b'\r' | b'\n' | 0))
            {
                return Err(NotAnAddress::Path);
            }
        }

        Ok((
            Self {
                scheme,
                user: user.map(String::into_boxed_str),
                host: host.into_boxed_str(),
                port: port.unwrap_or_else(|| scheme.default_port()),
                path: cleaned.into_boxed_str(),
            },
            sign_in,
        ))
    }

    pub const fn scheme(&self) -> Scheme {
        self.scheme
    }

    pub const fn is_secure(&self) -> bool {
        self.scheme.is_secure()
    }

    pub fn user(&self) -> Option<&str> {
        self.user.as_deref()
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub const fn port(&self) -> u16 {
        self.port
    }

    pub fn path_and_query(&self) -> &str {
        &self.path
    }

    pub fn path(&self) -> &str {
        self.path
            .split_once('?')
            .map_or(&self.path, |(path, _)| path)
    }

    pub(crate) fn decoded_path(&self) -> Vec<u8> {
        percent_decoded(self.path())
    }

    pub(crate) fn bare_host(&self) -> &str {
        self.host.trim_matches(['[', ']'])
    }

    pub(crate) fn authority(&self) -> String {
        if self.port == self.scheme.default_port() {
            self.host.to_string()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    pub(crate) fn same_server(&self, other: &Self) -> bool {
        self.scheme == other.scheme
            && self.user == other.user
            && self.port == other.port
            && self.host == other.host
    }

    pub(crate) fn led_to(&self, location: &str) -> Result<Self, NotAnAddress> {
        let location = location.trim();

        if location.len() > LONGEST {
            return Err(NotAnAddress::TooLong);
        }

        if let Some(rest) = location.strip_prefix("//") {
            let next = Self::read(&format!("{}://{rest}", self.scheme.name()))?;

            return if next.scheme.is_http() {
                Ok(next)
            } else {
                Err(NotAnAddress::Scheme)
            };
        }

        if has_scheme(location) {
            let next = Self::read(location)?;

            return if next.scheme.is_http() {
                Ok(next)
            } else {
                Err(NotAnAddress::Scheme)
            };
        }

        let path = if location.starts_with(['/', '\\']) {
            clean_path(location).into_boxed_str()
        } else if location.starts_with('?') {
            clean_path(&format!("{}{location}", self.path())).into_boxed_str()
        } else if location.is_empty() || location.starts_with('#') {
            self.path.clone()
        } else {
            let folder = self
                .path()
                .rsplit_once('/')
                .map_or("", |(folder, _)| folder);

            clean_path(&format!("{folder}/{location}")).into_boxed_str()
        };

        Ok(Self {
            path,
            ..self.clone()
        })
    }
}

impl fmt::Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}://", self.scheme.name())?;

        if let Some(user) = &self.user {
            let mut encoded = String::with_capacity(user.len());

            for byte in user.bytes() {
                if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                    encoded.push(char::from(byte));
                } else {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
            }

            write!(formatter, "{encoded}@")?;
        }

        write!(formatter, "{}{}", self.authority(), self.path)
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

pub(crate) fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;

    while at < bytes.len() {
        let pair = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());

        if let Some(byte) = pair {
            decoded.push(byte);
            at += 3;
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }

    decoded
}

pub(crate) fn host_and_port(server: &str) -> Result<(String, Option<u16>), NotAnAddress> {
    let (host, port) = if server.starts_with('[') {
        let end = server.find(']').ok_or_else(|| NotAnAddress::Host {
            host: server.to_owned(),
        })?;
        let (host, rest) = server.split_at(end + 1);

        (host, rest.strip_prefix(':'))
    } else {
        server
            .rsplit_once(':')
            .map_or((server, None), |(host, port)| (host, Some(port)))
    };

    let port = port
        .filter(|port| !port.is_empty())
        .map(|port| {
            port.parse::<u16>()
                .ok()
                .filter(|number| *number != 0)
                .ok_or_else(|| NotAnAddress::Port {
                    port: port.to_owned(),
                })
        })
        .transpose()?;

    Ok((clean_host(host)?, port))
}

fn sign_in_of(who: &str) -> SignIn {
    let (user, password) = who.split_once(':').unwrap_or((who, ""));
    let plain = |text: &str| String::from_utf8_lossy(&percent_decoded(text)).into_owned();

    SignIn::Password {
        user: plain(user),
        password: Secret::new(plain(password)),
    }
}

fn has_scheme(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|letter: char| letter.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter))
    })
}

fn clean_host(host: &str) -> Result<String, NotAnAddress> {
    let refused = || NotAnAddress::Host {
        host: host.to_owned(),
    };

    if host.is_empty() {
        return Err(NotAnAddress::NoHost);
    }

    if let Some(inner) = host.strip_prefix('[') {
        let address: Ipv6Addr = inner
            .strip_suffix(']')
            .and_then(|inner| inner.parse().ok())
            .ok_or_else(refused)?;

        return Ok(format!("[{address}]"));
    }

    let composed: String = host
        .nfkc()
        .flat_map(char::to_lowercase)
        .map(|letter| if letter == '\u{3002}' { '.' } else { letter })
        .collect();
    let labels = composed
        .split('.')
        .map(|label| {
            if label.is_ascii() {
                Some(label.to_owned())
            } else {
                punycode(label).map(|code| format!("xn--{code}"))
            }
        })
        .collect::<Option<Vec<String>>>()
        .ok_or_else(refused)?;
    let clean = labels.join(".");

    let fits = clean.len() <= 253
        && clean
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte));

    if fits { Ok(clean) } else { Err(refused()) }
}

fn clean_path(path: &str) -> String {
    let path = path.split_once('#').map_or(path, |(path, _)| path);
    let (path, query) = path
        .split_once('?')
        .map_or((path, None), |(path, query)| (path, Some(query)));

    let mut steps: Vec<&str> = Vec::new();
    let all: Vec<&str> = path
        .strip_prefix(['/', '\\'])
        .unwrap_or(path)
        .split(['/', '\\'])
        .collect();

    for (place, step) in all.iter().enumerate() {
        let is_last = place + 1 == all.len();

        match step.to_ascii_lowercase().as_str() {
            "." | "%2e" => {
                if is_last {
                    steps.push("");
                }
            }

            ".." | ".%2e" | "%2e." | "%2e%2e" => {
                steps.pop();

                if is_last {
                    steps.push("");
                }
            }

            _ => steps.push(step),
        }
    }

    let mut clean = String::with_capacity(path.len() + 1);

    for step in steps {
        clean.push('/');
        push_encoded(&mut clean, step);
    }

    if clean.is_empty() {
        clean.push('/');
    }

    if let Some(query) = query {
        clean.push('?');
        push_encoded(&mut clean, query);
    }

    clean
}

fn push_encoded(onto: &mut String, text: &str) {
    for byte in text.bytes() {
        if byte.is_ascii_graphic() && !b"\"<>\\^`{|}".contains(&byte) {
            onto.push(char::from(byte));
        } else {
            onto.push_str(&format!("%{byte:02X}"));
        }
    }
}

fn punycode(label: &str) -> Option<String> {
    const BASE: u32 = 36;
    const LOWEST: u32 = 1;
    const HIGHEST: u32 = 26;

    let digit = |value: u32| {
        char::from_u32(if value < 26 {
            u32::from(b'a') + value
        } else {
            u32::from(b'0') + value - 26
        })
    };
    let letters: Vec<u32> = label.chars().map(u32::from).collect();
    let mut code: String = label.chars().filter(char::is_ascii).collect();

    let plain = u32::try_from(code.len()).ok()?;

    if plain > 0 {
        code.push('-');
    }

    let (mut next, mut delta, mut bias, mut handled) = (128_u32, 0_u32, 72_u32, plain);

    while (handled as usize) < letters.len() {
        let lowest = letters
            .iter()
            .copied()
            .filter(|letter| *letter >= next)
            .min()?;

        delta = delta.checked_add((lowest - next).checked_mul(handled + 1)?)?;
        next = lowest;

        for letter in &letters {
            if *letter < next {
                delta = delta.checked_add(1)?;
            }

            if *letter == next {
                let mut rest = delta;
                let mut place = BASE;

                loop {
                    let threshold = place.saturating_sub(bias).clamp(LOWEST, HIGHEST);

                    if rest < threshold {
                        break;
                    }

                    code.push(digit(threshold + (rest - threshold) % (BASE - threshold))?);
                    rest = (rest - threshold) / (BASE - threshold);
                    place += BASE;
                }

                code.push(digit(rest)?);

                let mut shrunk = if handled == plain {
                    delta / 700
                } else {
                    delta / 2
                };

                shrunk += shrunk / (handled + 1);

                let mut steps = 0;

                while shrunk > ((BASE - LOWEST) * HIGHEST) / 2 {
                    shrunk /= BASE - LOWEST;
                    steps += BASE;
                }

                bias = steps + (BASE - LOWEST + 1) * shrunk / (shrunk + 38);
                delta = 0;
                handled += 1;
            }
        }

        delta = delta.checked_add(1)?;
        next = next.checked_add(1)?;
    }

    Some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> String {
        Address::read(text).expect("an address").to_string()
    }

    #[test]
    fn an_address_is_written_in_one_clean_way() {
        assert_eq!(read("HTTPS://Files.Example:443"), "https://files.example/");
        assert_eq!(
            read("http://a.example:8080/a b/../c/./d?x=ü#part"),
            "http://a.example:8080/c/d?x=%C3%BC"
        );
        assert_eq!(
            read("http://a.example/%2e%2e/../../etc"),
            "http://a.example/etc"
        );
        assert_eq!(read("http://[::1]:81/x"), "http://[::1]:81/x");
    }

    #[test]
    fn a_name_in_other_letters_is_written_in_ascii() {
        assert_eq!(
            read("http://Bücher.example/"),
            "http://xn--bcher-kva.example/"
        );
        assert_eq!(read("http://例え.jp/"), "http://xn--r8jz45g.jp/");
    }

    #[test]
    fn line_breaks_never_reach_the_request() {
        let address = read("http://a.example/x\r\nHost: other?y\n=1");

        assert!(!address.contains(['\r', '\n', ' ']));
        assert!(Address::read("http://a.exam\r\nple/").is_err());
    }

    #[test]
    fn a_sign_in_in_the_address_is_taken_out_of_it() {
        let (address, sign_in) =
            Address::read_with_sign_in("http://mira:p%40ss@a.example/x").expect("an address");

        assert_eq!(address.to_string(), "http://a.example/x");
        assert_eq!(
            sign_in,
            Some(SignIn::Password {
                user: "mira".to_owned(),
                password: Secret::new("p@ss"),
            })
        );
    }

    #[test]
    fn a_redirect_is_followed_from_where_it_was_given() {
        let from = Address::read("https://a.example/one/two?q").expect("an address");
        let to = |location: &str| from.led_to(location).expect("an address").to_string();

        assert_eq!(to("three"), "https://a.example/one/three");
        assert_eq!(to("/three"), "https://a.example/three");
        assert_eq!(to("?z=a:b"), "https://a.example/one/two?z=a:b");
        assert_eq!(to("//b.example/x"), "https://b.example/x");
        assert_eq!(to("http://b.example"), "http://b.example/");
        assert!(from.led_to("file:///etc/passwd").is_err());
    }

    #[test]
    fn what_is_no_address_is_refused() {
        assert_eq!(Address::read("gopher://a"), Err(NotAnAddress::Scheme));
        assert_eq!(Address::read("http:///x"), Err(NotAnAddress::NoHost));
        assert!(Address::read("http://a:0/").is_err());
        assert!(Address::read("http://a:99999/").is_err());
        assert!(Address::read("http://a b/").is_err());
        assert!(Address::read("sftp://-oProxyCommand=sh/a").is_err());
        assert!(Address::read("sftp://-l@box/a").is_err());
        assert!(Address::read("ftp://box/a%0Db").is_err());
        assert!(Address::read("ftp://box/a%0Ab").is_err());
        assert!(Address::read("ftp://box/a%00b").is_err());
        assert!(Address::read("ftp://u%0D@box/a").is_err());
    }

    #[test]
    fn ftp_ftps_and_sftp_addresses_strip_passwords_and_keep_users() {
        let (ftp, sign_in) =
            Address::read_with_sign_in("ftp://ada:se%40cret@files.example:2121/pub/a%20b.iso")
                .expect("ftp");

        assert_eq!(ftp.scheme(), Scheme::Ftp);
        assert_eq!(ftp.user(), Some("ada"));
        assert_eq!(ftp.port(), 2121);
        assert_eq!(
            ftp.to_string(),
            "ftp://ada@files.example:2121/pub/a%20b.iso"
        );
        assert!(!ftp.to_string().contains("secret"));
        assert_eq!(
            sign_in,
            Some(SignIn::Password {
                user: "ada".to_owned(),
                password: Secret::new("se@cret"),
            })
        );

        let (ftps, _) = Address::read_with_sign_in("ftps://files.example:990/a.bin").expect("ftps");

        assert_eq!(ftps.scheme(), Scheme::Ftps);
        assert!(ftps.is_secure());
        assert_eq!(ftps.to_string(), "ftps://files.example/a.bin");

        let (sftp, sftp_sign_in) =
            Address::read_with_sign_in("sftp://ada@box.example:22/srv/a.bin").expect("sftp");

        assert_eq!(sftp.scheme(), Scheme::Sftp);
        assert!(sftp.is_secure());
        assert_eq!(sftp.user(), Some("ada"));
        assert_eq!(sftp.to_string(), "sftp://ada@box.example/srv/a.bin");
        assert_eq!(sftp_sign_in, None);
    }

    #[test]
    fn http_redirects_never_switch_to_ftp_or_sftp() {
        let from = Address::read("https://a.example/x").expect("http");

        assert_eq!(from.led_to("ftp://b.example/x"), Err(NotAnAddress::Scheme));
        assert_eq!(from.led_to("ftps://b.example/x"), Err(NotAnAddress::Scheme));
        assert_eq!(from.led_to("sftp://b.example/x"), Err(NotAnAddress::Scheme));
    }
}

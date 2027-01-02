use std::{collections::BTreeMap, fmt};

use crate::{limits, printers::Printer, text};

pub(crate) const PLAIN: &str = "_ipp._tcp";
pub(crate) const SECURE: &str = "_ipps._tcp";

const LOOPBACK: i32 = 1;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Address(String);

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Reached {
    ByCable,
    OnThisComputer,
    OverTheNetwork,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub called: String,
    pub model: Option<String>,
    pub place: Option<String>,
    pub reached: Reached,
    pub address: Address,
    pub works_without_a_driver: bool,
    pub prints_colour: Option<bool>,
    pub prints_both_sides: Option<bool>,
    pub id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Around {
    pub printers: Vec<Found>,
    pub still_looking: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Service {
    pub(crate) name: String,
    pub(crate) domain: String,
    pub(crate) kind: String,
    pub(crate) wire: i32,
    pub(crate) protocol: i32,
}

#[derive(Clone, Debug)]
pub(crate) struct Said {
    pub(crate) port: u16,
    pub(crate) is_local: bool,
    pub(crate) words: Vec<Vec<u8>>,
}

pub(crate) type Services = BTreeMap<Service, Said>;

impl Address {
    pub fn typed(typed: &str) -> Option<Self> {
        let typed = typed.trim();

        let (kind, rest) = match typed.split_once("://") {
            Some((kind, rest)) => (kind.to_ascii_lowercase(), rest),
            None => ("ipp".to_owned(), typed),
        };
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));

        let is_known = matches!(kind.as_str(), "ipp" | "ipps");
        let is_a_host = !host.is_empty()
            && host.len() <= 255
            && !host.starts_with('-')
            && host
                .chars()
                .all(|letter| letter.is_alphanumeric() || ".-_:[]".contains(letter));
        let is_a_path = path.len() <= 512 && path.bytes().all(|byte| byte.is_ascii_graphic());

        (is_known && is_a_host && is_a_path).then(|| {
            Self(format!(
                "{kind}://{host}/{}",
                if path.is_empty() { "ipp/print" } else { path }
            ))
        })
    }

    pub fn read(address: &str) -> Option<Self> {
        let is_whole = match address.strip_prefix("dnssd://") {
            Some(rest) => is_an_announced_name(rest),
            None => Self::typed(address).is_some_and(|typed| typed.0 == address),
        };

        is_whole.then(|| Self(address.to_owned()))
    }

    pub(crate) fn told(address: String) -> Option<Self> {
        let is_whole = address
            .split_once(':')
            .is_some_and(|(kind, rest)| !kind.is_empty() && rest.len() > 2);

        (is_whole && !address.contains(char::is_whitespace)).then_some(Self(address))
    }

    fn announced(service: &Service, id: Option<&str>) -> Self {
        let name = text::encoded(&service.name);
        let id = id
            .map(|id| format!("?uuid={}", text::encoded(id)))
            .unwrap_or_default();

        Self(format!(
            "dnssd://{name}.{}.{}/{id}",
            service.kind, service.domain
        ))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn speaks_ipp(&self) -> bool {
        ["ipp://", "ipps://", "dnssd://"]
            .iter()
            .any(|kind| self.0.starts_with(kind))
    }
}

fn is_an_announced_name(rest: &str) -> bool {
    const LONGEST: usize = 512;

    let Some((service, asked)) = rest.split_once('/') else {
        return false;
    };
    let named = [SECURE, PLAIN].iter().find_map(|kind| {
        let (name, domain) = service.split_once(&format!(".{kind}."))?;

        Some((name, domain.trim_end_matches('.')))
    });

    let is_a_name = |name: &str| {
        !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.~%".contains(&byte))
    };
    let is_an_id = |id: &str| {
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    };

    rest.len() <= LONGEST
        && named.is_some_and(|(name, domain)| is_a_name(name) && is_a_name(domain))
        && (asked.is_empty() || asked.strip_prefix("?uuid=").is_some_and(is_an_id))
}

impl fmt::Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Found {
    pub fn is(&self, printer: &Printer) -> bool {
        printer.address.as_ref().is_some_and(|address| {
            *address == self.address.0
                || self
                    .id
                    .as_ref()
                    .is_some_and(|id| address.to_lowercase().contains(&id.to_lowercase()))
        })
    }

    fn announced(service: &Service, said: &Said, reached: Reached) -> Self {
        let word = |name: &str| {
            said.words.iter().find_map(|word| {
                let (one, value) = word.split_at(word.iter().position(|byte| *byte == b'=')?);

                one.eq_ignore_ascii_case(name.as_bytes())
                    .then(|| text::clean_bytes(&value[1..]))
                    .filter(|value| !value.is_empty())
            })
        };
        let is_so = |name: &str| match word(name)?.as_str() {
            "T" | "t" => Some(true),
            "F" | "f" => Some(false),
            _ => None,
        };

        let id = word("UUID").filter(|id| {
            id.len() >= 32
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
        });
        let works_without_a_driver = word("pdl").is_some_and(|all| {
            all.split(',').any(|one| {
                matches!(
                    one.trim(),
                    "application/pdf" | "image/pwg-raster" | "image/urf"
                )
            })
        });

        Self {
            called: text::clean(&service.name),
            model: word("ty").or_else(|| word("product")),
            place: word("note"),
            reached,
            address: Address::announced(service, id.as_deref()),
            works_without_a_driver,
            prints_colour: is_so("Color"),
            prints_both_sides: is_so("Duplex"),
            id,
        }
    }
}

impl Said {
    fn is_a_printer_of_this_service(&self) -> bool {
        self.is_local
            && self
                .words
                .iter()
                .any(|word| word.starts_with(b"rp=printers/") || word.starts_with(b"rp=classes/"))
    }
}

pub(crate) fn listed(services: &Services) -> Vec<Found> {
    let mut all: BTreeMap<(&str, &str), Vec<(&Service, &Said)>> = BTreeMap::new();

    for (service, said) in services {
        if said.port != 0 && !said.is_a_printer_of_this_service() {
            all.entry((&service.name, &service.domain))
                .or_default()
                .push((service, said));
        }
    }

    all.into_values()
        .filter_map(|ways| {
            let is_local = ways.iter().any(|(_, said)| said.is_local);
            let is_only_here = ways.iter().all(|(service, _)| service.wire == LOOPBACK);

            let reached = match (is_local, is_only_here) {
                (true, true) => Reached::ByCable,
                (true, false) => Reached::OnThisComputer,
                (false, _) => Reached::OverTheNetwork,
            };

            let (service, said) = ways
                .iter()
                .find(|(service, _)| service.kind == SECURE)
                .or(ways.first())?;

            Some(Found::announced(service, said, reached))
        })
        .take(limits::FOUND)
        .collect()
}

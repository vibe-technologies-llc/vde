use vde_asking::{Asker, Flaw, Proxies, Stop, Trust, Values};
use vde_services::{Checked, Imported, Keys, Named, Shelf, Trade};
use vde_toolkit::widgets::Icon;

use super::{Provider, described::Way};
use crate::words;

pub const AGENT: &str = concat!("vde-fetch/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug)]
pub struct Places {
    pub shelf: Shelf,
    pub keys: Keys,
}

impl Places {
    pub fn of_the_person() -> Option<Self> {
        const SHELF: &str = "vde/downloads/providers";
        const APPLICATION: &str = "vde-downloads-provider";

        Some(Self {
            shelf: Shelf::of_the_person(SHELF)?,
            keys: Keys::of_the_person(APPLICATION),
        })
    }
}

pub fn trade(Places { shelf, keys }: Places) -> Trade {
    Trade {
        shelf,
        keys,
        named: Named {
            icon: Icon::Cloud,
            all: words::providers,
            add: words::add_provider,
            none: words::no_providers,
            none_about: words::no_providers_about,
            imports: words::provider_files,
        },
        example: include_str!("example.toml"),
        endings: &["toml"],
        checks,
        tries,
        imports,
    }
}

fn checks(text: &str) -> Result<Checked, Flaw> {
    let provider = Provider::read(text)?;
    let about = taken_by(&provider);

    Ok(Checked {
        about,
        hosts: provider.hosts(),
        can_be_tried: provider.test.is_some(),
        name_at: provider.name_at,
        name: provider.name,
        secrets: provider.secrets,
    })
}

fn taken_by(provider: &Provider) -> String {
    let links = || {
        let hosts: Vec<&str> = provider
            .ways
            .iter()
            .filter(|way| way.takes_links())
            .flat_map(|way| way.hosts.iter().map(String::as_str))
            .collect();
        let takes_all = provider.takes_any(|way| way.takes_links() && way.hosts.is_empty());

        match hosts.as_slice() {
            _ if takes_all => words::takes_links().to_owned(),
            [only] => words::takes_links_of(*only),
            several => words::takes_links_of_several(several.len() as u64),
        }
    };

    [
        provider
            .takes_any(Way::takes_magnets)
            .then(|| words::takes_magnets().to_owned()),
        provider
            .takes_any(Way::takes_torrents)
            .then(|| words::takes_torrents().to_owned()),
        provider.takes_any(Way::takes_links).then(links),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

fn tries(text: &str, values: &Values, stop: &Stop) -> Result<(), String> {
    let provider = Provider::read(text).map_err(|flaw| flaw.to_string())?;
    let Some(test) = &provider.test else {
        return Ok(());
    };

    Asker::new(AGENT, Proxies::FromEnvironment, Trust::System)
        .asks(test, values, stop)
        .map(drop)
        .map_err(|trouble| trouble.told_by(&provider.name))
}

fn imports(name: &str, bytes: &[u8]) -> Result<Imported, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| words::provider_not_read(name))?
        .to_owned();
    let known = Provider::read(&text).map_or_else(|_| name.to_owned(), |provider| provider.name);

    Ok(Imported {
        name: known,
        text,
        secrets: Vec::new(),
    })
}

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use vde_fetching::{Cookie, Secret};

use crate::sqlite::{Database, Table, Unreadable};

const FIREFOX: &str = "Firefox";
const TABLE: &str = "moz_cookies";

#[derive(Debug, thiserror::Error)]
pub enum NoCookies {
    #[error("there is no profile of Firefox")]
    NoProfile,
    #[error("the cookies could not be copied")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Unreadable(#[from] Unreadable),
}

pub fn browsers() -> Vec<String> {
    database().map(|_| FIREFOX.to_owned()).into_iter().collect()
}

pub fn of_the_host(host: &str) -> Result<Vec<Cookie>, NoCookies> {
    let path = database().ok_or(NoCookies::NoProfile)?;

    Ok(sent_to(host, &Database::open(&path)?.table(TABLE)?))
}

fn database() -> Option<PathBuf> {
    const FOLDERS: [&str; 2] = [".config/mozilla/firefox", ".mozilla/firefox"];
    const COOKIES: &str = "cookies.sqlite";

    let home = env::home_dir()?;

    FOLDERS
        .iter()
        .map(|folder| home.join(folder))
        .filter_map(|folder| {
            let said = fs::read_to_string(folder.join("profiles.ini")).ok()?;

            Some(profile_in(&said, &folder)?.join(COOKIES))
        })
        .find(|path| path.is_file())
}

fn profile_in(said: &str, folder: &Path) -> Option<PathBuf> {
    let mut sections: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();

    for line in said.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            sections.push((name, Vec::new()));
        } else if let (Some((_, said)), Some(pair)) = (sections.last_mut(), line.split_once('=')) {
            said.push(pair);
        }
    }

    let said_in = |section: &[(&str, &str)], key: &str| {
        section
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, value)| PathBuf::from(value))
    };
    let installed = sections
        .iter()
        .filter(|(name, _)| name.starts_with("Install"))
        .find_map(|(_, section)| said_in(section, "Default"));
    let profiles = || {
        sections
            .iter()
            .filter(|(name, _)| name.starts_with("Profile"))
    };

    let usual = || {
        profiles()
            .find(|(_, section)| section.contains(&("Default", "1")))
            .or_else(|| profiles().next())
            .and_then(|(_, section)| said_in(section, "Path"))
    };

    installed.or_else(usual).map(|path| folder.join(path))
}

fn sent_to(host: &str, table: &Table) -> Vec<Cookie> {
    let place = |name: &str| table.columns.iter().position(|column| column == name);
    let places = (
        place("name"),
        place("value"),
        place("host"),
        place("path"),
        place("isSecure"),
        place("originAttributes"),
    );
    let (Some(name), Some(value), Some(of), Some(path), Some(secure), Some(apart)) = places else {
        return Vec::new();
    };

    table
        .rows
        .iter()
        .filter(|row| {
            row.get(apart)
                .and_then(|value| value.text())
                .is_none_or(str::is_empty)
        })
        .filter_map(|row| {
            let text = |at: usize| row.get(at).and_then(|value| value.text());
            let domain = text(of)?;

            is_of_the_host(domain, host).then_some(Cookie {
                name: text(name)?.to_owned(),
                value: Secret::new(text(value)?),
                with_subdomains: domain.starts_with('.'),
                domain: domain.trim_start_matches('.').to_owned(),
                path: text(path)?.to_owned(),
                only_secure: row.get(secure)?.is_true(),
            })
        })
        .collect()
}

fn is_of_the_host(domain: &str, host: &str) -> bool {
    match domain.strip_prefix('.') {
        Some(domain) => host
            .strip_suffix(domain)
            .is_some_and(|before| before.is_empty() || before.ends_with('.')),
        None => domain == host,
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{is_of_the_host, profile_in};

    #[test]
    fn a_cookie_goes_only_to_its_own_site() {
        assert!(is_of_the_host(".club.example", "members.club.example"));
        assert!(is_of_the_host(".club.example", "club.example"));
        assert!(is_of_the_host(
            "members.club.example",
            "members.club.example"
        ));
        assert!(!is_of_the_host(".club.example", "badclub.example"));
        assert!(!is_of_the_host("club.example", "members.club.example"));
    }

    #[test]
    fn the_profile_that_firefox_opens_is_the_one_that_is_read() {
        let folder = Path::new("/home/ines/.mozilla/firefox");
        let said = "[Install4F96D1932A9F858E]\nDefault=abc.default-release\nLocked=1\n\n[Profile1]\nName=default\nPath=old.default\nDefault=1\n\n[Profile0]\nName=other\nPath=abc.default-release\n";

        assert_eq!(
            profile_in(said, folder),
            Some(folder.join("abc.default-release"))
        );
        assert_eq!(
            profile_in(said.split_once("\n\n").unwrap().1, folder),
            Some(PathBuf::from("/home/ines/.mozilla/firefox/old.default"))
        );
        assert_eq!(profile_in("", folder), None);
    }
}

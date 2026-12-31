use std::{
    fmt,
    path::{Path, PathBuf},
};

use vde_core::without_percents;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub host: String,
    pub share: Option<String>,
    pub below: PathBuf,
    pub person: Option<String>,
}

impl Address {
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let (rest, has_percents) = if let Some(rest) = text.strip_prefix("smb://") {
            (rest.to_owned(), true)
        } else {
            (text.strip_prefix(r"\\")?.replace('\\', "/"), false)
        };
        let plain = |part: &str| {
            if has_percents {
                String::from_utf8_lossy(&without_percents(part)).into_owned()
            } else {
                part.to_owned()
            }
        };
        let (host, path) = rest.split_once('/').unwrap_or((&rest, ""));
        let (person, host) = match host.rsplit_once('@') {
            Some((person, host)) => (person.split(':').next(), host),
            None => (None, host),
        };

        let path = plain(path);
        let mut parts = path
            .split('/')
            .filter(|part| !matches!(*part, "" | "." | ".."));

        let share = parts.next().map(str::to_owned);
        let below: PathBuf = parts.collect();
        let is_a_host = !host.is_empty()
            && host
                .chars()
                .all(|letter| letter.is_alphanumeric() || "-._:[]".contains(letter));

        (is_a_host && !path.contains('\0')).then(|| Self {
            host: host.to_owned(),
            share,
            below,
            person: person.map(plain).filter(|person| !person.is_empty()),
        })
    }

    pub fn of_a_host(host: &str) -> Self {
        Self {
            host: host.to_owned(),
            share: None,
            below: PathBuf::new(),
            person: None,
        }
    }
}

impl fmt::Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("smb://")?;

        if let Some(person) = &self.person {
            write!(formatter, "{person}@")?;
        }

        formatter.write_str(&self.host)?;

        if let Some(share) = &self.share {
            write!(formatter, "/{share}")?;
        }

        if self.below != Path::new("") {
            write!(formatter, "/{}", self.below.display())?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::Address;

    #[test]
    fn a_share_is_named_as_a_link_or_as_windows_does() {
        let whole = Address {
            host: "box".to_owned(),
            share: Some("My Music".to_owned()),
            below: PathBuf::from("a/b"),
            person: None,
        };

        assert_eq!(
            Address::read("smb://box/My%20Music/a/b/"),
            Some(whole.clone())
        );
        assert_eq!(Address::read(r"\\box\My Music\a\b"), Some(whole.clone()));
        assert_eq!(whole.to_string(), "smb://box/My Music/a/b");
        assert_eq!(
            Address::read("smb://media@box/a").unwrap().to_string(),
            "smb://media@box/a"
        );
        assert_eq!(
            Address::read("smb://someone:secret@10.0.0.2"),
            Some(Address {
                person: Some("someone".to_owned()),
                ..Address::of_a_host("10.0.0.2")
            })
        );
    }

    #[test]
    fn what_is_no_share_is_refused() {
        for text in [
            "",
            "smb://",
            "/home",
            "smb:///share",
            "smb://a b/c",
            "ftp://box",
            "smb://box/share/a%00b",
        ] {
            assert_eq!(Address::read(text), None, "{text}");
        }

        for text in [
            "smb://box/s/../../etc",
            "smb://box/s/%2e%2e/./etc",
            "smb://box/s/..%2f..%2fetc",
            "smb://box/s%2F..%2F%2Fetc",
        ] {
            let read = Address::read(text).unwrap();

            assert_eq!(read.share.as_deref(), Some("s"), "{text}");
            assert_eq!(read.below, PathBuf::from("etc"), "{text}");
        }
    }
}

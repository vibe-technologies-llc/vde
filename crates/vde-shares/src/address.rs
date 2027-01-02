use std::{
    fmt,
    net::Ipv6Addr,
    path::{Path, PathBuf},
};

use vde_core::without_percents;

pub const NFS_PORT: u16 = 2049;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShareKind {
    #[default]
    Smb,
    Nfs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub kind: ShareKind,
    pub host: String,
    pub port: Option<u16>,
    pub share: Option<String>,
    pub below: PathBuf,
    pub person: Option<String>,
}

impl Address {
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();

        if let Some(rest) = text.strip_prefix("smb://") {
            return Self::read_smb(rest, true);
        }

        if let Some(rest) = text.strip_prefix(r"\\") {
            return Self::read_smb(&rest.replace('\\', "/"), false);
        }

        if let Some(rest) = text.strip_prefix("nfs://") {
            return Self::read_nfs_uri(rest);
        }

        Self::read_nfs_colon(text)
    }

    pub fn of_a_host(host: &str) -> Self {
        Self {
            kind: ShareKind::Smb,
            host: host.to_owned(),
            port: None,
            share: None,
            below: PathBuf::new(),
            person: None,
        }
    }

    pub fn of_nfs_host(host: &str, port: Option<u16>) -> Self {
        Self {
            kind: ShareKind::Nfs,
            host: host.to_owned(),
            port: port.filter(|port| *port != NFS_PORT && *port != 0),
            share: None,
            below: PathBuf::new(),
            person: None,
        }
    }

    pub const fn is_nfs(&self) -> bool {
        matches!(self.kind, ShareKind::Nfs)
    }

    fn read_smb(rest: &str, has_percents: bool) -> Option<Self> {
        let plain = |part: &str| {
            if has_percents {
                String::from_utf8_lossy(&without_percents(part)).into_owned()
            } else {
                part.to_owned()
            }
        };
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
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
            kind: ShareKind::Smb,
            host: host.to_owned(),
            port: None,
            share,
            below,
            person: person.map(plain).filter(|person| !person.is_empty()),
        })
    }

    fn read_nfs_uri(rest: &str) -> Option<Self> {
        let (authority, path) = match rest.split_once('/') {
            Some((authority, path)) => (authority, Some(path)),
            None => (rest, None),
        };
        let (host, port) = split_host_and_port(authority)?;

        if !is_valid_nfs_host(host) || port == Some(0) {
            return None;
        }

        let share = match path {
            Some(path) => Some(clean_nfs_path(path, true)?),
            None => None,
        };

        Some(Self {
            kind: ShareKind::Nfs,
            host: host.to_owned(),
            port: port.filter(|port| *port != NFS_PORT),
            share,
            below: PathBuf::new(),
            person: None,
        })
    }

    fn read_nfs_colon(text: &str) -> Option<Self> {
        if text.contains("://") {
            return None;
        }

        let (host, path) = if let Some(bracketed) = text.strip_prefix('[') {
            let (host, rest) = bracketed.split_once("]:/")?;

            (host, rest)
        } else {
            text.split_once(":/")?
        };

        if !is_valid_nfs_host(host) {
            return None;
        }

        let share = clean_nfs_path(path, false)?;

        Some(Self {
            kind: ShareKind::Nfs,
            host: host.to_owned(),
            port: None,
            share: Some(share),
            below: PathBuf::new(),
            person: None,
        })
    }
}

impl fmt::Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            ShareKind::Smb => {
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

            ShareKind::Nfs => {
                formatter.write_str("nfs://")?;

                if self.host.contains(':') {
                    write!(formatter, "[{}]", self.host)?;
                } else {
                    formatter.write_str(&self.host)?;
                }

                if let Some(port) = self.port {
                    write!(formatter, ":{port}")?;
                }

                if let Some(share) = &self.share {
                    formatter.write_str(share)?;
                }

                Ok(())
            }
        }
    }
}

fn split_host_and_port(authority: &str) -> Option<(&str, Option<u16>)> {
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let (host, after) = bracketed.split_once(']')?;

        match after.strip_prefix(':') {
            Some(port) => (host, Some(port)),
            None if after.is_empty() => (host, None),
            None => return None,
        }
    } else {
        match authority.split_once(':') {
            Some((name, port)) if !port.contains(':') => (name, Some(port)),
            _ => (authority, None),
        }
    };
    let port = match port {
        Some(port) => Some(port.parse().ok()?),
        None => None,
    };

    Some((host, port))
}

fn is_valid_nfs_host(host: &str) -> bool {
    if host.is_empty() || host.len() > 255 {
        return false;
    }

    if host.parse::<Ipv6Addr>().is_ok() {
        return true;
    }

    !host.starts_with(['.', '-'])
        && host
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || ".-_".contains(letter))
}

fn clean_nfs_path(path: &str, has_percents: bool) -> Option<String> {
    let decoded = if has_percents {
        String::from_utf8(without_percents(path)).ok()?
    } else {
        path.to_owned()
    };

    if decoded.len() > 1024
        || decoded.contains(['\0', ',', '\\'])
        || decoded
            .chars()
            .any(|letter| letter.is_control() || letter.is_whitespace())
    {
        return None;
    }

    let parts: Vec<&str> = decoded
        .split('/')
        .filter(|part| !matches!(*part, "" | "." | ".."))
        .collect();

    if parts.is_empty() {
        Some("/".to_owned())
    } else {
        Some(format!("/{}", parts.join("/")))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Address, ShareKind};

    #[test]
    fn a_share_is_named_as_a_link_or_as_windows_does() {
        let whole = Address {
            kind: ShareKind::Smb,
            host: "box".to_owned(),
            port: None,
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
    fn an_nfs_share_is_named_as_a_link_or_with_a_colon() {
        let whole = Address {
            kind: ShareKind::Nfs,
            host: "nas".to_owned(),
            port: None,
            share: Some("/srv/music".to_owned()),
            below: PathBuf::new(),
            person: None,
        };

        assert_eq!(Address::read("nfs://nas/srv/music/"), Some(whole.clone()));
        assert_eq!(Address::read("nas:/srv/music"), Some(whole.clone()));
        assert_eq!(whole.to_string(), "nfs://nas/srv/music");

        let root = Address::read("nas:/").unwrap();

        assert_eq!(root.share.as_deref(), Some("/"));
        assert_eq!(root.to_string(), "nfs://nas/");
        assert_eq!(Address::read("nfs://nas/"), Some(root));

        let host_only = Address::read("nfs://nas").unwrap();

        assert_eq!(host_only.share, None);
        assert_eq!(host_only.to_string(), "nfs://nas");

        let with_port = Address::read("nfs://nas:12049/export").unwrap();

        assert_eq!(with_port.port, Some(12049));
        assert_eq!(with_port.to_string(), "nfs://nas:12049/export");
        assert_eq!(Address::read("nfs://nas:2049/export").unwrap().port, None);

        let ipv6 = Address::read("[fe80::1]:/srv/photos").unwrap();

        assert_eq!(ipv6.host, "fe80::1");
        assert_eq!(ipv6.share.as_deref(), Some("/srv/photos"));
        assert_eq!(ipv6.to_string(), "nfs://[fe80::1]/srv/photos");
        assert_eq!(Address::read("nfs://[fe80::1]/srv/photos"), Some(ipv6));
    }

    #[test]
    fn what_is_no_share_is_refused() {
        for text in [
            "",
            "smb://",
            "nfs://",
            "nfs:///export",
            "nfs://nas:0/export",
            "nfs://nas:70000/export",
            "nfs://-flag/export",
            "nfs://.box/export",
            "nfs://a b/export",
            "nfs://nas/a,b",
            "nfs://nas/a b",
            "nfs://nas/a%20b",
            "nfs://nas/a%0Ab",
            "nfs://nas/a%00b",
            "nas:/a,b",
            "nas:/a b",
            "nas:/a\nb",
            "-flag:/srv",
            "/home/a:b/c",
            "/home",
            "smb:///share",
            "smb://a b/c",
            "ftp://box",
            "http://box/a",
            "smb://box/share/a%00b",
        ] {
            assert_eq!(Address::read(text), None, "{text:?}");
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

        let cleaned = Address::read("nfs://box/srv/../../etc").unwrap();

        assert_eq!(cleaned.share.as_deref(), Some("/srv/etc"));
    }
}

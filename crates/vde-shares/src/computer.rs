use std::{
    fmt,
    net::Ipv6Addr,
    path::{Path, PathBuf},
};

use vde_core::without_percents;

use crate::address::Address;

const SCHEMES: [&str; 2] = ["sftp://", "ssh://"];
const PHONE_SCHEME: &str = "phone://";

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct PhoneAddress(pub [u8; 32]);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    host: String,
    person: Option<String>,
    port: Option<u16>,
    pub below: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Meant {
    Share(Address),
    Computer(Computer),
}

impl PhoneAddress {
    pub fn read(text: &str) -> Option<Self> {
        let hex = text.trim().strip_prefix(PHONE_SCHEME)?;
        let bytes = hex.as_bytes();

        if bytes.len() != 64 {
            return None;
        }

        let mut key = [0_u8; 32];

        for (slot, pair) in key.iter_mut().zip(bytes.as_chunks::<2>().0) {
            let high = hex_nibble(pair[0])?;
            let low = hex_nibble(pair[1])?;

            *slot = (high << 4) | low;
        }

        Some(Self(key))
    }

    pub fn folder_name(&self) -> String {
        let mut out = String::with_capacity(6 + 64);

        out.push_str("phone-");

        for byte in self.0 {
            let _ = fmt::Write::write_fmt(&mut out, format_args!("{byte:02x}"));
        }

        out
    }
}

impl fmt::Display for PhoneAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(PHONE_SCHEME)?;

        for byte in self.0 {
            write!(formatter, "{byte:02x}")?;
        }

        Ok(())
    }
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

impl Computer {
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let rest = SCHEMES
            .iter()
            .find_map(|scheme| text.strip_prefix(scheme))?;
        let (authority, path) = rest
            .split_once('/')
            .map_or((rest, None), |(authority, path)| (authority, Some(path)));
        let (person, host) = match authority.rsplit_once('@') {
            Some((person, host)) => (person.split(':').next(), host),
            None => (None, authority),
        };
        let (host, port) = parted(host)?;
        let person = match person.map(plain) {
            Some(person) if !person.is_empty() => Some(person),
            _ => None,
        };
        let below = match path {
            Some(path) => Some(path_below(path)?),
            None => None,
        };

        Self::checked(host, person, port).map(|computer| Self { below, ..computer })
    }

    pub fn announced(address: &str, port: u16) -> Option<Self> {
        const OF_SSH: u16 = 22;

        Self::checked(address, None, (port != OF_SSH).then_some(port))
    }

    fn checked(host: &str, person: Option<String>, port: Option<u16>) -> Option<Self> {
        let is_a_person = person
            .as_deref()
            .is_none_or(|person| is_a_word(person, "._-@+"));
        let is_a_host =
            host.parse::<Ipv6Addr>().is_ok() || (is_a_word(host, "._-") && !host.starts_with('.'));

        (is_a_host && is_a_person && port != Some(0)).then(|| Self {
            host: host.to_owned(),
            person,
            port,
            below: None,
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn person(&self) -> Option<&str> {
        self.person.as_deref()
    }

    pub const fn port(&self) -> Option<u16> {
        self.port
    }

    pub fn is_the_same_as(&self, other: &Self) -> bool {
        self.person == other.person
            && self.port == other.port
            && self.host.eq_ignore_ascii_case(&other.host)
    }

    pub fn without_a_path(&self) -> Self {
        Self {
            below: None,
            ..self.clone()
        }
    }

    pub fn folder_name(&self) -> String {
        self.without_a_path()
            .to_string()
            .split_off(SCHEMES[0].len())
    }
}

impl fmt::Display for Computer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(SCHEMES[0])?;

        if let Some(person) = &self.person {
            write!(formatter, "{person}@")?;
        }

        if self.host.contains(':') {
            write!(formatter, "[{}]", self.host)?;
        } else {
            formatter.write_str(&self.host)?;
        }

        if let Some(port) = self.port {
            write!(formatter, ":{port}")?;
        }

        if let Some(below) = &self.below {
            write!(formatter, "{}", below.display())?;
        }

        Ok(())
    }
}

impl Meant {
    pub fn read(text: &str) -> Option<Self> {
        Address::read(text)
            .map(Self::Share)
            .or_else(|| Computer::read(text).map(Self::Computer))
    }
}

impl From<Address> for Meant {
    fn from(address: Address) -> Self {
        Self::Share(address)
    }
}

fn is_a_word(text: &str, beside_letters: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || beside_letters.contains(letter))
}

fn parted(host: &str) -> Option<(&str, Option<u16>)> {
    let (host, port) = if let Some(bracketed) = host.strip_prefix('[') {
        let (host, after) = bracketed.split_once(']')?;

        match after.strip_prefix(':') {
            Some(port) => (host, Some(port)),
            None if after.is_empty() => (host, None),
            None => return None,
        }
    } else {
        match host.split_once(':') {
            Some((name, port)) if !port.contains(':') => (name, Some(port)),
            _ => (host, None),
        }
    };
    let port = match port {
        Some(port) => Some(port.parse().ok()?),
        None => None,
    };

    Some((host, port))
}

fn plain(part: &str) -> String {
    String::from_utf8_lossy(&without_percents(part)).into_owned()
}

fn path_below(path: &str) -> Option<PathBuf> {
    let decoded = plain(path);

    (!decoded.contains('\0')).then(|| {
        let names = decoded
            .split('/')
            .filter(|part| !matches!(*part, "" | "." | ".."));

        names.fold(Path::new("/").to_path_buf(), |below, name| below.join(name))
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Computer, Meant};

    fn read(text: &str) -> (String, Option<String>, Option<u16>, Option<PathBuf>) {
        let computer = Computer::read(text).unwrap();

        (
            computer.host,
            computer.person,
            computer.port,
            computer.below,
        )
    }

    #[test]
    fn another_computer_is_named_with_who_where_and_which_folder() {
        let path = |path: &str| Some(PathBuf::from(path));

        assert_eq!(read("sftp://box"), ("box".into(), None, None, None));
        assert_eq!(
            read("ssh://ada@10.0.0.2:2222/srv/My%20Music/"),
            (
                "10.0.0.2".into(),
                Some("ada".into()),
                Some(2222),
                path("/srv/My Music")
            )
        );
        assert_eq!(
            read("sftp://someone:secret@box/"),
            ("box".into(), Some("someone".into()), None, path("/"))
        );
        assert_eq!(
            read("sftp://ada%40work@[fe80::1]:22"),
            ("fe80::1".into(), Some("ada@work".into()), Some(22), None)
        );
        assert_eq!(
            read("sftp://::1/a/../b"),
            ("::1".into(), None, None, path("/a/b"))
        );
    }

    #[test]
    fn what_is_written_can_be_read_again() {
        for text in [
            "sftp://box",
            "sftp://ada@box:2222/srv/a b",
            "sftp://[::1]:7/",
        ] {
            let computer = Computer::read(text).unwrap();

            assert_eq!(computer.to_string(), text);
            assert_eq!(Computer::read(&computer.to_string()), Some(computer));
        }

        assert_eq!(
            Computer::read("ssh://ada@box:2222/srv")
                .unwrap()
                .folder_name(),
            "ada@box:2222"
        );
    }

    #[test]
    fn nothing_that_ssh_could_take_for_an_option_or_a_command_is_a_name() {
        for text in [
            "sftp://",
            "sftp:///srv",
            "sftp://-oProxyCommand=sh",
            "sftp://.",
            "sftp://..",
            "sftp://..:22",
            "sftp://.box",
            "sftp://ada@-v",
            "sftp://-l@box",
            "sftp://-oProxyCommand=sh@box",
            "sftp://a b",
            "sftp://a%20b",
            "sftp://box%h",
            "sftp://ada%20x@box",
            "sftp://ada%0A@box",
            "sftp://ada%24%28id%29@box",
            "sftp://a;b@box",
            "sftp://box;id",
            "sftp://box`id`",
            "sftp://$(id)",
            "sftp://box\nHost x",
            "sftp://box:0",
            "sftp://box:65536",
            "sftp://box:-p",
            "sftp://[::1",
            "sftp://[::1]x",
            "sftp://[-v]",
            "sftp://box/a%00b",
            "scp://box",
            "box:/srv",
        ] {
            assert_eq!(Computer::read(text), None, "{text:?}");
        }
    }

    #[test]
    fn what_the_network_announces_is_held_to_the_same() {
        assert_eq!(
            Computer::announced("10.0.0.2", 22),
            Computer::read("sftp://10.0.0.2")
        );
        assert_eq!(
            Computer::announced("10.0.0.2", 2022),
            Computer::read("sftp://10.0.0.2:2022")
        );
        assert_eq!(Computer::announced("-oProxyCommand=sh", 22), None);
        assert_eq!(Computer::announced("a b", 22), None);
        assert_eq!(Computer::announced("box", 0), None);
    }

    #[test]
    fn an_address_says_which_of_the_two_it_is() {
        assert!(matches!(
            Meant::read("smb://box/music"),
            Some(Meant::Share(_))
        ));
        assert!(matches!(Meant::read("ssh://box"), Some(Meant::Computer(_))));
        assert_eq!(Meant::read("ftp://box"), None);
    }
}

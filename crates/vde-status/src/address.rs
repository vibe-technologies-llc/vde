use std::{fmt, net::IpAddr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address {
    pub ip: IpAddr,
    pub prefix: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Domain(String);

impl Address {
    pub fn read(text: &str) -> Option<Self> {
        let (ip, prefix) = match text.trim().split_once('/') {
            Some((ip, prefix)) => (ip, Some(prefix)),
            None => (text.trim(), None),
        };
        let ip: IpAddr = ip.trim().parse().ok()?;
        let prefix = match prefix {
            Some(prefix) => Self::prefix_of(ip, prefix)?,
            None => longest_prefix(ip),
        };

        Some(Self { ip, prefix })
    }

    pub fn prefix_of(ip: IpAddr, text: &str) -> Option<u8> {
        let text = text.trim();

        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }

        text.parse()
            .ok()
            .filter(|prefix| *prefix <= longest_prefix(ip))
    }

    pub fn network(&self) -> Self {
        let beyond = u32::from(longest_prefix(self.ip) - self.prefix);

        let ip = match self.ip {
            IpAddr::V4(ip) => {
                let kept = u32::MAX.checked_shl(beyond).unwrap_or(0);

                IpAddr::V4((u32::from(ip) & kept).into())
            }

            IpAddr::V6(ip) => {
                let kept = u128::MAX.checked_shl(beyond).unwrap_or(0);

                IpAddr::V6((u128::from(ip) & kept).into())
            }
        };

        Self {
            ip,
            prefix: self.prefix,
        }
    }

    pub fn holds(&self, ip: IpAddr) -> bool {
        let other = Self {
            ip,
            prefix: self.prefix.min(longest_prefix(ip)),
        };

        ip.is_ipv4() == self.ip.is_ipv4() && other.network() == self.network()
    }
}

impl fmt::Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.ip, self.prefix)
    }
}

impl Domain {
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let name = text.strip_suffix('.').unwrap_or(text);

        is_a_name(name).then(|| Self(name.to_owned()))
    }

    pub fn of_a_server(text: &str) -> Option<Self> {
        let servers: Vec<String> = text
            .split(';')
            .map(|server| {
                Self::read(server)
                    .map(|domain| domain.0)
                    .filter(|name| name.contains('.') && name.parse::<IpAddr>().is_err())
            })
            .collect::<Option<_>>()?;

        Some(Self(servers.join(";")))
    }

    pub fn of_the_account(identity: &str) -> Option<Self> {
        let (_, after) = identity.trim().rsplit_once('@')?;

        Self::of_a_server(after)
    }

    pub fn name(&self) -> &str {
        &self.0
    }
}

pub const fn longest_prefix(ip: IpAddr) -> u8 {
    match ip {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    }
}

fn is_a_name(name: &str) -> bool {
    const LONGEST: usize = 253;
    const LONGEST_PART: usize = 63;

    name.len() <= LONGEST
        && name.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= LONGEST_PART
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
}

#[cfg(test)]
mod tests {
    use super::{Address, Domain};

    #[test]
    fn an_address_is_read_with_the_length_of_its_network_part_or_as_one_computer() {
        let shown = |text| Address::read(text).map(|address| address.to_string());

        assert_eq!(shown(" 10.0.0.2/24 ").as_deref(), Some("10.0.0.2/24"));
        assert_eq!(shown("10.0.0.2").as_deref(), Some("10.0.0.2/32"));
        assert_eq!(shown("fd00::2/64").as_deref(), Some("fd00::2/64"));
        assert_eq!(shown("fd00::2").as_deref(), Some("fd00::2/128"));

        for wrong in [
            "10.0.0.2/33",
            "10.0.0.2/+4",
            "10.0.0.2/",
            "10.0.0/8",
            "fd00::2/129",
            "house",
            "",
        ] {
            assert_eq!(shown(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_network_holds_what_begins_the_way_it_does() {
        let of = |text: &str| Address::read(text).unwrap();
        let holds = |network: &str, ip: &str| of(network).holds(ip.parse().unwrap());

        assert_eq!(of("10.8.3.7/16").network(), of("10.8.0.0/16"));
        assert_eq!(of("fd08::7/64").network(), of("fd08::/64"));
        assert_eq!(of("10.8.3.7/0").network(), of("0.0.0.0/0"));
        assert!(holds("10.8.0.0/16", "10.8.200.1"));
        assert!(!holds("10.8.0.0/16", "10.9.0.1"));
        assert!(holds("0.0.0.0/0", "203.0.113.5"));
        assert!(!holds("0.0.0.0/0", "2001:db8::1"));
    }

    #[test]
    fn a_server_is_named_by_a_domain_of_at_least_two_parts() {
        for right in [
            "example.edu",
            "radius.example.edu.",
            "xn--bcher-kva.example",
            "one.example.edu; two.example.edu",
        ] {
            assert!(Domain::of_a_server(right).is_some(), "{right}");
        }

        for wrong in [
            "edu",
            "com.",
            "",
            "example..edu",
            "exa mple.edu",
            "*.example.edu",
            "-a.example.edu",
            "person@example.edu",
            "192.168.1.1",
            "a.example.edu;edu",
            "a.example.edu;",
        ] {
            assert!(Domain::of_a_server(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn the_domain_after_the_at_of_a_name_is_proposed() {
        let proposed =
            |identity| Domain::of_the_account(identity).map(|domain| domain.name().to_owned());

        assert_eq!(
            proposed("person@example.edu").as_deref(),
            Some("example.edu")
        );
        assert_eq!(proposed("person"), None);
        assert_eq!(proposed("person@edu"), None);
    }
}

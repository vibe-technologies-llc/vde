use std::net::IpAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(
    all(not(target_os = "linux"), not(test)),
    expect(dead_code, reason = "only a computer looks at its own addresses")
)]
pub(crate) enum Rank {
    Card,
    Tunnel,
    Inside,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Wire {
    pub(crate) rank: Rank,
    pub(crate) index: u32,
    pub(crate) addresses: Vec<IpAddr>,
}

impl Wire {
    pub(crate) fn leads_outside(&self) -> bool {
        self.rank < Rank::Inside
    }
}

pub(crate) fn places_to_tell(wires: &[Wire]) -> Vec<IpAddr> {
    let mut all: Vec<(bool, Rank, IpAddr)> = wires
        .iter()
        .filter(|wire| wire.leads_outside())
        .flat_map(|wire| {
            wire.addresses
                .iter()
                .map(|address| (address.is_ipv6(), wire.rank, *address))
        })
        .collect();

    all.sort_by_key(|(is_v6, rank, _)| (*rank, *is_v6));
    all.into_iter().map(|(_, _, address)| address).collect()
}

pub(crate) fn places_for_a_code(wires: &[Wire]) -> Vec<IpAddr> {
    const MOST_V4: usize = 2;
    const MOST_V6: usize = 1;

    let all = places_to_tell(wires);
    let v4 = all.iter().filter(|address| address.is_ipv4()).take(MOST_V4);
    let v6 = all.iter().filter(|address| address.is_ipv6()).take(MOST_V6);

    v4.chain(v6).copied().collect()
}

#[cfg(target_os = "linux")]
pub(crate) use self::linux::{Changes, here};
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub(crate) use self::other::{Changes, here};
#[cfg(target_os = "windows")]
pub(crate) use self::windows::{Changes, here};

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        collections::BTreeMap,
        fs, io,
        net::{IpAddr, Ipv4Addr, Ipv6Addr},
        os::fd::OwnedFd,
        path::PathBuf,
    };

    use rustix::net::{
        AddressFamily, Protocol, RecvFlags, SendFlags, SocketFlags, SocketType, bind,
        netlink::SocketAddrNetlink, recv, sendto, socket_with,
    };
    use smol::Async;

    use super::{Rank, Wire};

    const HEADER: usize = 16;
    const ABOUT_AN_ADDRESS: usize = 8;
    const MOST_AT_ONCE: usize = 64 << 10;

    pub(crate) struct Changes {
        socket: Async<OwnedFd>,
    }

    impl Changes {
        pub(crate) fn new() -> io::Result<Self> {
            const LINKS: u32 = 0x1;
            const ADDRESSES_4: u32 = 0x10;
            const ADDRESSES_6: u32 = 0x100;

            let socket = opened(SocketFlags::CLOEXEC | SocketFlags::NONBLOCK)?;

            bind(
                &socket,
                &SocketAddrNetlink::new(0, LINKS | ADDRESSES_4 | ADDRESSES_6),
            )?;
            Ok(Self {
                socket: Async::new(socket)?,
            })
        }

        pub(crate) async fn next(&self) -> io::Result<()> {
            let mut bytes = vec![0; MOST_AT_ONCE];

            self.socket
                .read_with(|socket| {
                    recv(socket, &mut bytes, RecvFlags::empty())
                        .map(|_| ())
                        .map_err(io::Error::from)
                })
                .await
        }
    }

    pub(crate) fn here() -> Vec<Wire> {
        let Ok(addresses) = addresses() else {
            return Vec::new();
        };

        let mut wires: Vec<Wire> = addresses
            .into_iter()
            .map(|(index, addresses)| Wire {
                rank: ranked(index),
                index,
                addresses,
            })
            .collect();

        wires.sort();
        wires
    }

    fn opened(flags: SocketFlags) -> io::Result<OwnedFd> {
        const THE_ONE_FOR_ROUTES: Option<Protocol> = None;

        Ok(socket_with(
            AddressFamily::NETLINK,
            SocketType::RAW,
            flags,
            THE_ONE_FOR_ROUTES,
        )?)
    }

    fn addresses() -> io::Result<BTreeMap<u32, Vec<IpAddr>>> {
        const ASKS_FOR_ADDRESSES: u16 = 22;
        const ALL_OF_THEM: u16 = 0x301;

        let socket = opened(SocketFlags::CLOEXEC)?;
        let length = HEADER + ABOUT_AN_ADDRESS;
        let mut question = Vec::with_capacity(length);

        question.extend((length as u32).to_ne_bytes());
        question.extend(ASKS_FOR_ADDRESSES.to_ne_bytes());
        question.extend(ALL_OF_THEM.to_ne_bytes());
        question.resize(length, 0);
        sendto(
            &socket,
            &question,
            SendFlags::empty(),
            &SocketAddrNetlink::new(0, 0),
        )?;

        let mut found = BTreeMap::new();
        let mut bytes = vec![0; MOST_AT_ONCE];

        loop {
            let (_, length) = recv(&socket, &mut bytes, RecvFlags::empty())?;

            if !read(&bytes[..length.min(bytes.len())], &mut found) {
                return Ok(found);
            }
        }
    }

    pub(super) fn read(mut bytes: &[u8], found: &mut BTreeMap<u32, Vec<IpAddr>>) -> bool {
        const IS_OVER: u16 = 3;
        const IS_AN_ERROR: u16 = 2;
        const IS_AN_ADDRESS: u16 = 20;

        while let Some(length) = number(bytes, 0).map(|length| length as usize) {
            let (Some(kind), Some(message)) = (short(bytes, 4), bytes.get(HEADER..length)) else {
                return false;
            };

            match kind {
                IS_OVER | IS_AN_ERROR => return false,

                IS_AN_ADDRESS => {
                    if let Some((index, address)) = address(message) {
                        found.entry(index).or_default().push(address);
                    }
                }

                _ => {}
            }

            bytes = bytes.get(length.next_multiple_of(4)..).unwrap_or_default();
        }

        true
    }

    fn address(message: &[u8]) -> Option<(u32, IpAddr)> {
        const WIDELY: u8 = 200;
        const NOT_TO_BE_USED: u32 = 0x08 | 0x20 | 0x40;
        const THE_ADDRESS: u16 = 1;
        const THE_LOCAL_ONE: u16 = 2;
        const FLAGS: u16 = 8;

        let scope = *message.get(3)?;
        let index = number(message, 4)?;
        let mut flags = u32::from(*message.get(2)?);
        let mut given = None;
        let mut local = None;
        let mut rest = message.get(ABOUT_AN_ADDRESS..)?;

        while let (Some(length), Some(kind)) = (short(rest, 0), short(rest, 2)) {
            let length = usize::from(length);
            let value = rest.get(4..length)?;

            match kind {
                THE_ADDRESS => given = read_address(value),
                THE_LOCAL_ONE => local = read_address(value),
                FLAGS => flags = number(value, 0)?,
                _ => {}
            }

            rest = rest.get(length.next_multiple_of(4)..).unwrap_or_default();
        }

        let address = local.or(given)?;

        (scope <= WIDELY && flags & NOT_TO_BE_USED == 0 && !address.is_loopback())
            .then_some((index, address))
    }

    fn read_address(value: &[u8]) -> Option<IpAddr> {
        <[u8; 4]>::try_from(value)
            .map(|octets| Ipv4Addr::from(octets).into())
            .or_else(|_| <[u8; 16]>::try_from(value).map(|octets| Ipv6Addr::from(octets).into()))
            .ok()
    }

    fn number(bytes: &[u8], at: usize) -> Option<u32> {
        bytes
            .get(at..at + 4)?
            .try_into()
            .ok()
            .map(u32::from_ne_bytes)
    }

    fn short(bytes: &[u8], at: usize) -> Option<u16> {
        bytes
            .get(at..at + 2)?
            .try_into()
            .ok()
            .map(u16::from_ne_bytes)
    }

    fn ranked(index: u32) -> Rank {
        let Some(folder) = folder_of(index) else {
            return Rank::Tunnel;
        };
        let is_a_card = |folder: &PathBuf| folder.join("device").exists();

        if is_a_card(&folder) {
            return Rank::Card;
        }

        if folder.join("bridge").exists() {
            let joins_a_card = fs::read_dir(folder.join("brif"))
                .into_iter()
                .flatten()
                .flatten()
                .any(|port| is_a_card(&PathBuf::from("/sys/class/net").join(port.file_name())));

            return if joins_a_card {
                Rank::Card
            } else {
                Rank::Inside
            };
        }

        Rank::Tunnel
    }

    fn folder_of(index: u32) -> Option<PathBuf> {
        fs::read_dir("/sys/class/net")
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .find(|folder| {
                fs::read_to_string(folder.join("ifindex"))
                    .is_ok_and(|told| told.trim().parse() == Ok(index))
            })
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::{collections::BTreeMap, io, net::IpAddr};

    use super::{Rank, Wire};

    pub(crate) struct Changes;

    impl Changes {
        pub(crate) const fn new() -> io::Result<Self> {
            Ok(Self)
        }

        pub(crate) async fn next(&self) -> io::Result<()> {
            std::future::pending().await
        }
    }

    pub(crate) fn here() -> Vec<Wire> {
        let Ok(interfaces) = if_addrs::get_if_addrs() else {
            return Vec::new();
        };
        let mut by_index: BTreeMap<u32, Vec<IpAddr>> = BTreeMap::new();
        let mut fallback = u32::MAX;

        for interface in interfaces {
            if interface.is_loopback() {
                continue;
            }

            let index = interface.index.unwrap_or_else(|| {
                let assigned = fallback;

                fallback = fallback.saturating_sub(1);
                assigned
            });

            by_index.entry(index).or_default().push(interface.ip());
        }

        let mut wires: Vec<Wire> = by_index
            .into_iter()
            .map(|(index, addresses)| Wire {
                rank: Rank::Card,
                index,
                addresses,
            })
            .collect();

        wires.sort();
        wires
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod other {
    use std::io;

    use super::Wire;

    pub(crate) struct Changes;

    impl Changes {
        pub(crate) const fn new() -> io::Result<Self> {
            Ok(Self)
        }

        pub(crate) async fn next(&self) -> io::Result<()> {
            std::future::pending().await
        }
    }

    pub(crate) const fn here() -> Vec<Wire> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{Rank, Wire, places_for_a_code, places_to_tell};

    #[test]
    fn cards_come_before_tunnels_and_what_is_inside_this_machine_is_left_out() {
        let v4 = |last| IpAddr::from([10, 0, 0, last]);
        let v6 = |last| IpAddr::from([0xfd00, 0, 0, 0, 0, 0, 0, last]);
        let wire = |rank, index, addresses: &[IpAddr]| Wire {
            rank,
            index,
            addresses: addresses.to_vec(),
        };

        let wires = [
            wire(Rank::Inside, 4, &[v4(4)]),
            wire(Rank::Tunnel, 3, &[v4(3)]),
            wire(Rank::Card, 1, &[v6(1), v4(1)]),
            wire(Rank::Card, 2, &[v4(2), v6(2)]),
        ];

        assert_eq!(places_to_tell(&wires), [v4(1), v4(2), v6(1), v6(2), v4(3)]);
        assert_eq!(places_for_a_code(&wires), [v4(1), v4(2), v6(1)]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn what_the_kernel_answers_is_read_and_cut_off_it_never_panics() {
        use std::collections::BTreeMap;

        use super::linux;

        let mut message = Vec::new();

        message.extend(48_u32.to_ne_bytes());
        message.extend(20_u16.to_ne_bytes());
        message.extend([0; 10]);
        message.extend([2, 24, 0x80, 0]);
        message.extend(7_u32.to_ne_bytes());

        for (kind, last) in [(1_u16, 255), (2, 9)] {
            message.extend(8_u16.to_ne_bytes());
            message.extend(kind.to_ne_bytes());
            message.extend([192, 168, 0, last]);
        }

        message.extend(8_u16.to_ne_bytes());
        message.extend(8_u16.to_ne_bytes());
        message.extend(0x80_u32.to_ne_bytes());

        let mut found = BTreeMap::new();

        assert!(linux::read(&message, &mut found));
        assert_eq!(found[&7], [IpAddr::from([192, 168, 0, 9])]);

        for length in 0..message.len() {
            linux::read(&message[..length], &mut BTreeMap::new());
        }

        for at in 0..message.len() {
            let mut spoilt = message.clone();

            spoilt[at] ^= 0xff;
            linux::read(&spoilt, &mut BTreeMap::new());
        }
    }

    #[test]
    fn this_machine_tells_its_own_addresses() {
        for wire in super::here() {
            assert!(!wire.addresses.is_empty());
            assert!(wire.addresses.iter().all(|address| !address.is_loopback()));
        }
    }
}

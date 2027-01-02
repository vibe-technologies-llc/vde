use std::{net::IpAddr, time::Duration};

use rustix::{
    io::Result,
    net::{
        AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType,
        netlink::SocketAddrNetlink,
        recv, sendto, socket_with,
        sockopt::{Timeout, set_socket_timeout},
    },
    time::{ClockId, clock_gettime},
};

const HEAD: usize = 16;
const ADDRESS: usize = 8;
const ENDS: u16 = 3;
const FAILED: u16 = 2;

pub(crate) fn held_for(ip: IpAddr) -> Option<Duration> {
    let now = clock_gettime(ClockId::Monotonic);
    let now = Duration::new(
        u64::try_from(now.tv_sec).ok()?,
        u32::try_from(now.tv_nsec).ok()?,
    );

    told_of_all(|message| given_at(message, ip))
        .ok()
        .flatten()
        .map(|at| now.saturating_sub(at))
}

fn told_of_all<T>(finds: impl Fn(&[u8]) -> Option<T>) -> Result<Option<T>> {
    const GET_ADDRESSES: u16 = 22;
    const ASKS_FOR_ALL: u16 = 0x301;
    const LARGEST: usize = 64 * 1024;
    const PATIENCE: Duration = Duration::from_millis(200);

    let socket = socket_with(
        AddressFamily::NETLINK,
        SocketType::RAW,
        SocketFlags::CLOEXEC,
        None,
    )?;
    let long = (HEAD + ADDRESS) as u32;
    let question: Vec<u8> = [
        &long.to_ne_bytes()[..],
        &GET_ADDRESSES.to_ne_bytes(),
        &ASKS_FOR_ALL.to_ne_bytes(),
        &[0; 8],
        &[0; ADDRESS],
    ]
    .concat();

    set_socket_timeout(&socket, Timeout::Recv, Some(PATIENCE))?;
    sendto(
        &socket,
        &question,
        SendFlags::empty(),
        &SocketAddrNetlink::new(0, 0),
    )?;

    let mut room = vec![0; LARGEST];

    loop {
        let (long, _) = recv(&socket, &mut room[..], RecvFlags::empty())?;

        for (kind, message) in messages(&room[..long]) {
            if matches!(kind, ENDS | FAILED) {
                return Ok(None);
            }

            if let Some(found) = finds(message) {
                return Ok(Some(found));
            }
        }

        if long == 0 {
            return Ok(None);
        }
    }
}

fn messages(mut all: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let long = usize::try_from(u32::from_ne_bytes(all.first_chunk::<4>().copied()?)).ok()?;
        let kind = u16::from_ne_bytes(all.get(4..6)?.try_into().ok()?);
        let message = all.get(HEAD..long)?;

        all = all.get(long.next_multiple_of(4)..).unwrap_or_default();
        Some((kind, message))
    })
}

fn given_at(message: &[u8], ip: IpAddr) -> Option<Duration> {
    const THE_ADDRESS: u16 = 1;
    const WHEN: u16 = 6;
    const GIVEN: usize = 8;

    let bytes = match ip {
        IpAddr::V4(ip) => ip.octets().to_vec(),
        IpAddr::V6(ip) => ip.octets().to_vec(),
    };
    let told: Vec<(u16, &[u8])> = attributes(message.get(ADDRESS..)?).collect();
    let of = |wanted| told.iter().find(|(kind, _)| *kind == wanted);

    of(THE_ADDRESS).filter(|(_, told)| *told == bytes)?;

    let (_, when) = of(WHEN)?;
    let hundredths = u32::from_ne_bytes(when.get(GIVEN..GIVEN + 4)?.try_into().ok()?);

    Some(Duration::from_millis(u64::from(hundredths) * 10))
}

fn attributes(mut all: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    const HEAD: usize = 4;

    std::iter::from_fn(move || {
        let long = usize::from(u16::from_ne_bytes(all.first_chunk::<2>().copied()?));
        let kind = u16::from_ne_bytes(all.get(2..4)?.try_into().ok()?);
        let told = all.get(HEAD..long)?;

        all = all.get(long.next_multiple_of(4)..).unwrap_or_default();
        Some((kind, told))
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{attributes, given_at, held_for, messages};

    fn attribute(kind: u16, told: &[u8]) -> Vec<u8> {
        let long = (told.len() + 4) as u16;

        [&long.to_ne_bytes()[..], &kind.to_ne_bytes(), told].concat()
    }

    #[test]
    fn the_address_of_this_computer_is_held_since_it_began_and_a_strange_one_is_not() {
        assert!(held_for("127.0.0.1".parse().unwrap()).is_some());
        assert_eq!(held_for("203.0.113.77".parse().unwrap()), None);
    }

    #[test]
    fn when_an_address_was_given_is_read_from_what_the_kernel_says_of_it() {
        let when: Vec<u8> = [0, 0, 12_345_u32, 99]
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect();
        let message = [
            vec![0; 8],
            attribute(1, &[10, 8, 0, 2]),
            attribute(6, &when),
        ]
        .concat();

        assert_eq!(
            given_at(&message, "10.8.0.2".parse().unwrap()),
            Some(Duration::from_millis(123_450))
        );
        assert_eq!(given_at(&message, "10.8.0.3".parse().unwrap()), None);
        assert_eq!(given_at(&message[..20], "10.8.0.2".parse().unwrap()), None);
    }

    #[test]
    fn what_is_cut_off_is_no_message() {
        assert_eq!(messages(&[40, 0, 0, 0, 20, 0]).count(), 0);
        assert_eq!(messages(&[0; 32]).count(), 0);
        assert_eq!(attributes(&[1, 0, 1, 0]).count(), 0);
        assert_eq!(attributes(&[40, 0, 1, 0, 1]).count(), 0);
    }
}

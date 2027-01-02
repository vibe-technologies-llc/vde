use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::{
    event::{PollFd, PollFlags, poll},
    fs::makedev,
    io::{Errno, Result},
    net::{
        AddressFamily, RecvFlags, SocketFlags, SocketType, bind,
        netlink::{GENERIC, SocketAddrNetlink},
        recv, socket_with,
    },
    process::getuid,
};

const LENGTH_OF_THE_HEAD: usize = 20;
const LENGTH_OF_A_WORD_BEFORE: usize = 4;

#[derive(Debug)]
pub struct Quotas {
    socket: OwnedFd,
    person: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crossing {
    pub device: u64,
    pub is_used_up: bool,
}

#[derive(Default)]
struct Told {
    person: Option<u64>,
    warning: Option<u64>,
    major: Option<u64>,
    minor: Option<u64>,
}

impl AsFd for Quotas {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }
}

impl Quotas {
    pub fn heard() -> Result<Self> {
        const GROUP_OF_QUOTAS: u32 = 1 << 16;

        let socket = socket_with(
            AddressFamily::NETLINK,
            SocketType::DGRAM,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            Some(GENERIC),
        )?;

        bind(&socket, &SocketAddrNetlink::new(0, GROUP_OF_QUOTAS))?;
        Ok(Self {
            socket,
            person: getuid().as_raw().into(),
        })
    }

    pub fn wait(&self) -> Result<Vec<Crossing>> {
        loop {
            match poll(&mut [PollFd::new(&self.socket, PollFlags::IN)], None) {
                Ok(_) | Err(Errno::INTR) => {}
                Err(errno) => return Err(errno),
            }

            let crossings = self.news()?;

            if !crossings.is_empty() {
                return Ok(crossings);
            }
        }
    }

    fn news(&self) -> Result<Vec<Crossing>> {
        const LONGEST: usize = 4096;

        let mut told = [0; LONGEST];
        let mut crossings = Vec::new();

        loop {
            match recv(&self.socket, &mut told[..], RecvFlags::empty()) {
                Ok((read, _)) => crossings.extend(crossing_in(&told[..read], self.person)),
                Err(Errno::AGAIN) => return Ok(crossings),
                Err(Errno::INTR | Errno::NOBUFS) => {}
                Err(errno) => return Err(errno),
            }
        }
    }
}

fn crossing_in(message: &[u8], person: u64) -> Option<Crossing> {
    const KIND_OF_QUOTAS: u16 = 17;
    const USED_UP: [u64; 2] = [1, 4];
    const HAS_ROOM_AGAIN: [u64; 4] = [7, 8, 9, 10];
    const OF: u16 = 2;
    const WARNING: u16 = 3;
    const MAJOR: u16 = 4;
    const MINOR: u16 = 5;

    let kind = u16::from_ne_bytes(*message.get(4..6)?.first_chunk()?);
    let mut rest = message.get(LENGTH_OF_THE_HEAD..)?;
    let mut told = Told::default();

    if kind != KIND_OF_QUOTAS {
        return None;
    }

    while let Some((length, after)) = rest.split_first_chunk::<2>() {
        let length = usize::from(u16::from_ne_bytes(*length));
        let name = u16::from_ne_bytes(*after.first_chunk()?);
        let value = rest.get(LENGTH_OF_A_WORD_BEFORE..length)?;
        let number = match value.len() {
            4 => value
                .first_chunk()
                .map(|bytes| u32::from_ne_bytes(*bytes).into()),
            8 => value.first_chunk().map(|bytes| u64::from_ne_bytes(*bytes)),
            _ => None,
        };

        match name {
            OF => told.person = number,
            WARNING => told.warning = number,
            MAJOR => told.major = number,
            MINOR => told.minor = number,
            _ => {}
        }

        rest = rest.get(length.next_multiple_of(4)..).unwrap_or_default();
    }

    let warning = told.warning.filter(|_| told.person == Some(person))?;
    let is_used_up = USED_UP.contains(&warning);

    (is_used_up || HAS_ROOM_AGAIN.contains(&warning)).then_some(Crossing {
        device: makedev(
            u32::try_from(told.major?).ok()?,
            u32::try_from(told.minor?).ok()?,
        ),
        is_used_up,
    })
}

#[cfg(test)]
mod tests {
    use rustix::fs::makedev;

    use super::{Crossing, LENGTH_OF_THE_HEAD, Quotas, crossing_in};

    const ME: u64 = 1000;

    fn message(kind: u16, person: u64, warning: u32) -> Vec<u8> {
        let word = |name: u16, value: &[u8]| {
            let length = (4 + value.len()) as u16;

            [&length.to_ne_bytes(), &name.to_ne_bytes(), value].concat()
        };
        let mut head = vec![0; LENGTH_OF_THE_HEAD];

        head[4..6].copy_from_slice(&kind.to_ne_bytes());

        [
            head,
            word(1, &0_u32.to_ne_bytes()),
            word(2, &person.to_ne_bytes()),
            word(3, &warning.to_ne_bytes()),
            word(4, &0_u32.to_ne_bytes()),
            word(5, &27_u32.to_ne_bytes()),
            word(6, &0_u64.to_ne_bytes()),
        ]
        .concat()
    }

    #[test]
    fn a_quota_is_told_of_as_it_is_used_up_and_as_there_is_room_again() {
        let told = |is_used_up| {
            Some(Crossing {
                device: makedev(0, 27),
                is_used_up,
            })
        };

        assert_eq!(crossing_in(&message(17, ME, 4), ME), told(true));
        assert_eq!(crossing_in(&message(17, ME, 1), ME), told(true));
        assert_eq!(crossing_in(&message(17, ME, 9), ME), told(false));
        assert_eq!(crossing_in(&message(17, ME, 10), ME), told(false));
    }

    #[test]
    fn what_is_of_others_or_no_end_of_a_quota_is_left_out() {
        assert_eq!(crossing_in(&message(17, ME + 1, 4), ME), None);
        assert_eq!(crossing_in(&message(17, ME, 6), ME), None);
        assert_eq!(crossing_in(&message(16, ME, 4), ME), None);
        assert_eq!(crossing_in(&[0; 7], ME), None);
        assert_eq!(crossing_in(&message(17, ME, 4)[..30], ME), None);
    }

    #[test]
    fn nobody_needs_rights_to_hear_of_quotas() {
        assert!(Quotas::heard().unwrap().news().unwrap().is_empty());
    }
}

use std::{collections::HashMap, fs, path::Path, time::Duration};

use rustix::{
    io::{Errno, Result},
    net::{
        AddressFamily, Protocol, RecvFlags, SendFlags, SocketFlags, SocketType,
        netlink::{SOCK_DIAG, SocketAddrNetlink},
        recv, sendto, socket_with,
        sockopt::{Timeout, set_socket_timeout},
    },
};

const HEAD: usize = 16;

pub fn holders_of_sockets(proc: &Path, among: &[u32]) -> HashMap<u64, u32> {
    let sockets = sockets_of_the_machine().unwrap_or_default();
    let mut holders = HashMap::new();

    for process in among {
        let Ok(held) = fs::read_dir(proc.join(process.to_string()).join("fd")) else {
            continue;
        };

        for held in held.flatten() {
            let socket = fs::read_link(held.path())
                .ok()
                .and_then(|to| number_of_a_socket(to.to_str()?))
                .and_then(|number| sockets.get(&number));

            if let Some(socket) = socket {
                holders.entry(*socket).or_insert(*process);
            }
        }
    }

    holders
}

fn number_of_a_socket(held: &str) -> Option<u32> {
    held.strip_prefix("socket:[")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

fn sockets_of_the_machine() -> Result<HashMap<u32, u64>> {
    const PATIENCE: Duration = Duration::from_millis(200);
    const ROOM: usize = 1 << 16;

    let kernel = socket_with(
        AddressFamily::NETLINK,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC,
        Some(SOCK_DIAG),
    )?;
    let mut all = HashMap::new();
    let mut answer = vec![0; ROOM];

    set_socket_timeout(&kernel, Timeout::Recv, Some(PATIENCE))?;

    for family in [AddressFamily::INET, AddressFamily::INET6] {
        for protocol in [rustix::net::ipproto::TCP, rustix::net::ipproto::UDP] {
            sendto(
                &kernel,
                &question(family, protocol),
                SendFlags::empty(),
                &SocketAddrNetlink::new(0, 0),
            )?;

            loop {
                let (_, length) = recv(&kernel, answer.as_mut_slice(), RecvFlags::empty())?;
                let answer = answer.get(..length).ok_or(Errno::MSGSIZE)?;

                if takes_an_answer(answer, &mut all) {
                    break;
                }
            }
        }
    }

    Ok(all)
}

fn question(family: AddressFamily, protocol: Protocol) -> Vec<u8> {
    const LENGTH: usize = HEAD + 56;
    const BY_FAMILY: u16 = 20;
    const ASKS_FOR_ALL: u16 = 0x301;
    const IN_ANY_STATE: u32 = u32::MAX;

    let mut question = Vec::with_capacity(LENGTH);

    question.extend((LENGTH as u32).to_ne_bytes());
    question.extend(BY_FAMILY.to_ne_bytes());
    question.extend(ASKS_FOR_ALL.to_ne_bytes());
    question.extend([0; 8]);
    question.extend([family.as_raw() as u8, protocol.as_raw().get() as u8, 0, 0]);
    question.extend(IN_ANY_STATE.to_ne_bytes());
    question.resize(LENGTH, 0);
    question
}

fn takes_an_answer(mut answer: &[u8], into: &mut HashMap<u32, u64>) -> bool {
    const FAILED: u16 = 2;
    const IS_ALL: u16 = 3;
    const SOCKET_AT: usize = HEAD + 44;
    const NUMBER_AT: usize = HEAD + 68;

    while let Some(head) = answer.first_chunk::<HEAD>() {
        let length = u32::from_ne_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind = u16::from_ne_bytes([head[4], head[5]]);

        if [FAILED, IS_ALL].contains(&kind) || length < HEAD {
            return true;
        }

        let Some(told) = answer.get(..length) else {
            return true;
        };
        let socket = told
            .get(SOCKET_AT..)
            .and_then(|rest| rest.first_chunk())
            .map(|bytes| u64::from_ne_bytes(*bytes));
        let number = told
            .get(NUMBER_AT..)
            .and_then(|rest| rest.first_chunk())
            .map(|bytes| u32::from_ne_bytes(*bytes));

        if let (Some(socket), Some(number)) = (socket, number)
            && number != 0
        {
            into.insert(number, socket);
        }

        answer = answer.get(length.next_multiple_of(4)..).unwrap_or_default();
    }

    false
}

#[cfg(test)]
mod tests {
    use std::{
        net::{TcpListener, UdpSocket},
        path::Path,
        process,
    };

    use rustix::net::sockopt::socket_cookie;

    use super::{holders_of_sockets, number_of_a_socket};

    #[test]
    fn a_socket_is_found_with_the_process_that_holds_it_over_either_address_and_protocol() {
        let own = process::id();
        let listens = TcpListener::bind("127.0.0.1:0").unwrap();
        let calls = UdpSocket::bind("[::1]:0").unwrap();

        let (listens, calls) = (
            socket_cookie(&listens).unwrap(),
            socket_cookie(&calls).unwrap(),
        );

        let holders = holders_of_sockets(Path::new("/proc"), &[own]);

        assert_eq!(holders.get(&listens), Some(&own));
        assert_eq!(holders.get(&calls), Some(&own));
        assert!(holders_of_sockets(Path::new("/proc"), &[]).is_empty());
    }

    #[test]
    fn only_a_socket_is_taken_for_one() {
        assert_eq!(number_of_a_socket("socket:[4711]"), Some(4_711));

        for held in ["/dev/null", "pipe:[4711]", "socket:[]", "socket:[4711"] {
            assert_eq!(number_of_a_socket(held), None, "{held}");
        }
    }
}

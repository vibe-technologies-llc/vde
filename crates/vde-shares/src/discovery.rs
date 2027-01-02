use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpStream, UdpSocket},
    str,
    sync::mpsc::{Sender, channel},
    thread,
    time::{Duration, Instant},
};

use rustix::net::sockopt::{set_ip_multicast_if_with_ifindex, set_ipv6_multicast_if};

use crate::{afar::CallOff, around::Neighbour, envelope, error::NotLooked};

const PORT: u16 = 3702;
const MOST_COMPUTERS: usize = 64;

struct Way {
    socket: UdpSocket,
    group: SocketAddr,
    wires: Vec<u32>,
}

struct Round {
    asked: HashSet<String>,
    known: HashSet<String>,
    resolving: HashSet<String>,
    found: Sender<Neighbour>,
    on_their_way: usize,
}

impl Way {
    fn over(socket: UdpSocket, group: SocketAddr, wires: Vec<u32>) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            group,
            wires,
        })
    }

    fn asks(&self, what: &str) {
        if self.wires.is_empty() {
            let _ = self.socket.send_to(what.as_bytes(), self.group);

            return;
        }

        for &wire in &self.wires {
            let turned = match self.group {
                SocketAddr::V4(_) => set_ip_multicast_if_with_ifindex(
                    &self.socket,
                    &Ipv4Addr::UNSPECIFIED,
                    &Ipv4Addr::UNSPECIFIED,
                    wire,
                ),
                SocketAddr::V6(_) => set_ipv6_multicast_if(&self.socket, wire),
            };
            let group = match self.group {
                SocketAddr::V4(group) => SocketAddr::V4(group),

                SocketAddr::V6(group) => {
                    SocketAddr::V6(SocketAddrV6::new(*group.ip(), group.port(), 0, wire))
                }
            };

            if turned.is_ok() {
                let _ = self.socket.send_to(what.as_bytes(), group);
            }
        }
    }
}

impl Round {
    fn hears(&mut self, datagram: &[u8], from: IpAddr, way: &Way) {
        let can_be_reached =
            !matches!(from, IpAddr::V6(address) if address.is_unicast_link_local());
        let Some(answer) = str::from_utf8(datagram)
            .ok()
            .and_then(envelope::answer)
            .filter(|answer| can_be_reached && self.asked.contains(&answer.answers_to))
        else {
            return;
        };

        for one in answer.matches {
            let is_wanted = one.is_a_computer || self.resolving.contains(&one.endpoint);

            if !is_wanted
                || self.known.contains(&one.endpoint)
                || self.known.len() >= MOST_COMPUTERS
            {
                continue;
            }

            match one.addresses.iter().find_map(|address| place_of(address)) {
                Some((port, path)) => {
                    self.known.insert(one.endpoint.clone());
                    self.asks_the_name(SocketAddr::new(from, port), path, one.endpoint);
                }

                None if self.resolving.len() < MOST_COMPUTERS
                    && !self.resolving.contains(&one.endpoint) =>
                {
                    let Ok(id) = made_up_id() else {
                        continue;
                    };

                    way.asks(&envelope::resolve(&id, &one.endpoint));
                    self.asked.insert(id);
                    self.resolving.insert(one.endpoint);
                }

                None => {}
            }
        }
    }

    fn asks_the_name(&mut self, at: SocketAddr, path: String, endpoint: String) {
        let found = self.found.clone();

        self.on_their_way += 1;
        thread::spawn(move || {
            let address = at.ip().to_canonical().to_string();
            let name = asked_its_name(at, &path, &endpoint).unwrap_or_else(|| address.clone());

            let _ = found.send(Neighbour {
                name,
                address,
                shares: true,
                nfs_port: None,
                ssh_port: None,
            });
        });
    }
}

pub fn look_for_windows_computers(
    call_off: &CallOff,
    told: impl Fn(Vec<Neighbour>, bool) -> bool,
) -> Result<(), NotLooked> {
    const LISTENS: Duration = Duration::from_secs(4);

    looked_over(&ways()?, LISTENS, call_off, told)
}

fn ways() -> Result<Vec<Way>, NotLooked> {
    const OF_EVERY_V4: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
    const OF_EVERY_V6: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0xc);

    let wires = wires();

    let v4 = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| Way::over(socket, (OF_EVERY_V4, PORT).into(), wires.clone()))
        .map_err(|source| NotLooked::NoSocket { source })?;
    let v6 = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0))
        .and_then(|socket| Way::over(socket, (OF_EVERY_V6, PORT).into(), wires));

    Ok([Some(v4), v6.ok()].into_iter().flatten().collect())
}

fn wires() -> Vec<u32> {
    const IS_UP: u32 = 0x1;
    const IS_LOOPBACK: u32 = 0x8;
    const IS_POINT_TO_POINT: u32 = 0x10;
    const TAKES_MULTICAST: u32 = 0x1000;

    fs::read_dir("/sys/class/net")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|wire| {
            let told = |what: &str| fs::read_to_string(wire.path().join(what)).ok();
            let flags = told("flags")?;
            let flags = u32::from_str_radix(flags.trim().trim_start_matches("0x"), 16).ok()?;
            let is_one_to_ask = flags & (IS_UP | TAKES_MULTICAST) == IS_UP | TAKES_MULTICAST
                && flags & (IS_LOOPBACK | IS_POINT_TO_POINT) == 0;

            is_one_to_ask.then(|| told("ifindex")?.trim().parse().ok())?
        })
        .collect()
}

fn looked_over(
    ways: &[Way],
    listens: Duration,
    call_off: &CallOff,
    told: impl Fn(Vec<Neighbour>, bool) -> bool,
) -> Result<(), NotLooked> {
    const ASKS_AGAIN_AFTER: Duration = Duration::from_millis(500);
    const LARGEST: usize = 32 * 1024;
    const MOST_AT_ONCE: usize = 64;
    const A_GLANCE: Duration = Duration::from_millis(20);

    let id = made_up_id()?;
    let probe = envelope::probe(&id);
    let (found, heard) = channel();

    let mut round = Round {
        asked: HashSet::from([id]),
        known: HashSet::new(),
        resolving: HashSet::new(),
        found,
        on_their_way: 0,
    };
    let mut computers: Vec<Neighbour> = Vec::new();
    let mut datagram = vec![0; LARGEST];
    let mut is_asked_again = false;
    let begun = Instant::now();

    ways.iter().for_each(|way| way.asks(&probe));

    while !call_off.is_off() && (begun.elapsed() < listens || round.on_their_way > 0) {
        if !is_asked_again && begun.elapsed() >= ASKS_AGAIN_AFTER {
            is_asked_again = true;
            ways.iter().for_each(|way| way.asks(&probe));
        }

        let mut is_quiet = true;

        for way in ways.iter().filter(|_| begun.elapsed() < listens) {
            for _ in 0..MOST_AT_ONCE {
                let Ok((length, from)) = way.socket.recv_from(&mut datagram) else {
                    break;
                };

                is_quiet = false;
                round.hears(&datagram[..length], from.ip(), way);
            }
        }

        let before = computers.len();

        while let Ok(computer) = heard.try_recv() {
            round.on_their_way -= 1;
            computers.push(computer);
        }

        if computers.len() > before {
            computers.sort();
            computers.dedup();

            if !told(computers.clone(), false) {
                return Ok(());
            }
        }

        if is_quiet {
            thread::sleep(A_GLANCE);
        }
    }

    if !call_off.is_off() {
        told(computers, true);
    }

    Ok(())
}

fn made_up_id() -> Result<String, NotLooked> {
    let mut bytes = [0; 16];

    getrandom::fill(&mut bytes).map_err(|source| NotLooked::NoChance { source })?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;

    let hex = format!("{:032x}", u128::from_be_bytes(bytes));

    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

fn place_of(address: &str) -> Option<(u16, String)> {
    const OF_THE_WEB: u16 = 80;
    const LONGEST: usize = 256;

    let rest = address.strip_prefix("http://")?;
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let port = match authority.rsplit_once(':') {
        Some((_, port)) if !port.contains(']') => port.parse().ok()?,
        _ => OF_THE_WEB,
    };
    let path = if path.is_empty() { "/" } else { path };
    let is_plain = path.len() <= LONGEST && path.bytes().all(|byte| byte.is_ascii_graphic());

    (port != 0 && is_plain).then(|| (port, path.to_owned()))
}

fn asked_its_name(at: SocketAddr, path: &str, endpoint: &str) -> Option<String> {
    const PATIENCE: Duration = Duration::from_secs(3);
    const LARGEST: usize = 64 * 1024;

    let ends_at = Instant::now() + PATIENCE;
    let left = || {
        ends_at
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
    };

    let asked = envelope::get(&made_up_id().ok()?, &made_up_id().ok()?, endpoint);
    let mut line = TcpStream::connect_timeout(&at, left()?).ok()?;

    line.set_write_timeout(Some(left()?)).ok()?;
    write!(
        line,
        "POST {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/soap+xml; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{asked}",
        SocketAddr::new(at.ip(), at.port()),
        asked.len(),
    )
    .ok()?;

    let mut answered = Vec::new();
    let mut piece = [0; 4096];

    loop {
        line.set_read_timeout(Some(left()?)).ok()?;

        let length = line.read(&mut piece).ok()?;

        answered.extend_from_slice(&piece[..length]);

        if let Some(body) = whole_body(&answered, length == 0) {
            return envelope::computer_name(&String::from_utf8_lossy(&body));
        }

        if length == 0 || answered.len() > LARGEST {
            return None;
        }
    }
}

fn whole_body(answered: &[u8], is_over: bool) -> Option<Vec<u8>> {
    let end = answered.windows(4).position(|part| part == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&answered[..end]).to_ascii_lowercase();
    let body = &answered[end + 4..];
    let mut lines = head.lines();

    if lines.next()?.split_ascii_whitespace().nth(1) != Some("200") {
        return None;
    }

    let mut length = None;

    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        match name.trim() {
            "transfer-encoding" if value.contains("chunked") => return unchunked(body),
            "content-length" => length = value.trim().parse::<usize>().ok(),
            _ => {}
        }
    }

    match length {
        Some(length) => body.get(..length).map(<[u8]>::to_vec),
        None => is_over.then(|| body.to_vec()),
    }
}

fn unchunked(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut whole = Vec::new();

    loop {
        let end = body.windows(2).position(|part| part == b"\r\n")?;
        let size = str::from_utf8(&body[..end]).ok()?.split(';').next()?;
        let size = usize::from_str_radix(size.trim(), 16).ok()?;

        body = &body[end + 2..];

        if size == 0 {
            return Some(whole);
        }

        whole.extend_from_slice(body.get(..size)?);
        body = body.get(size.checked_add(2)?..)?;
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
        str,
        sync::mpsc::{Receiver, channel},
        thread,
        time::Duration,
    };

    use parking_lot::Mutex;

    use super::{Way, looked_over, place_of, unchunked, whole_body};
    use crate::{CallOff, around::Neighbour};

    const LISTENS: Duration = Duration::from_millis(700);

    #[derive(Clone, Copy)]
    enum Says {
        ItsAddress,
        WhereOnlyWhenResolved,
    }

    fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
        text.split_once(start)
            .and_then(|(_, rest)| rest.split_once(end))
            .map_or("", |(inside, _)| inside)
    }

    fn matched(kind: &str, asked: &str, endpoint: &str, types: &str, address: &str) -> String {
        format!(
            "<e><h><RelatesTo>{asked}</RelatesTo></h><b><{kind}><EndpointReference>\
             <Address>{endpoint}</Address></EndpointReference><Types>{types}</Types>\
             <XAddrs>{address}</XAddrs></{kind}></b></e>"
        )
    }

    fn serves_the_name(reply: impl Fn(&str) -> String + Send + 'static) -> (u16, Receiver<String>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (heard, hears) = channel();

        thread::spawn(move || {
            for line in listener.incoming() {
                let mut line = line.unwrap();
                let mut asked = Vec::new();
                let mut piece = [0; 4096];

                while !String::from_utf8_lossy(&asked).contains("</soap:Envelope>") {
                    let length = line.read(&mut piece).unwrap();

                    assert!(length > 0);

                    asked.extend_from_slice(&piece[..length]);
                }

                let asked = String::from_utf8(asked).unwrap();

                line.write_all(reply(&asked).as_bytes()).unwrap();

                if heard.send(asked).is_err() {
                    return;
                }
            }
        });

        (port, hears)
    }

    fn of_that_length(name: &str) -> String {
        let body = format!("<e><pub:Computer>{name}/Workgroup:W</pub:Computer></e>");

        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    fn stands_in(says: Says, port: u16, before: Vec<String>) -> (SocketAddr, Receiver<String>) {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let at = socket.local_addr().unwrap();
        let (heard, hears) = channel();

        thread::spawn(move || {
            let mut datagram = [0; 8192];

            while let Ok((length, from)) = socket.recv_from(&mut datagram) {
                let asked = str::from_utf8(&datagram[..length]).unwrap().to_owned();
                let id = between(&asked, "<wsa:MessageID>", "</wsa:MessageID>");
                let elsewhere = format!("http://192.0.2.1:{port}/one/");

                let answer = if asked.contains("/Resolve</wsa:Action>") {
                    matched(
                        "ResolveMatch",
                        id,
                        "urn:uuid:one",
                        "pub:Computer",
                        &elsewhere,
                    )
                } else {
                    let address = match says {
                        Says::ItsAddress => elsewhere.as_str(),
                        Says::WhereOnlyWhenResolved => "",
                    };

                    matched("ProbeMatch", id, "urn:uuid:one", "pub:Computer", address)
                };

                for told in before.iter().chain([&answer]) {
                    socket.send_to(told.as_bytes(), from).unwrap();
                }

                if heard.send(asked).is_err() {
                    return;
                }
            }
        });

        (at, hears)
    }

    fn found(group: SocketAddr) -> Vec<Neighbour> {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let way = Way::over(socket, group, Vec::new()).unwrap();
        let all = Mutex::new(Vec::new());

        looked_over(&[way], LISTENS, &CallOff::default(), |computers, is_all| {
            if is_all {
                *all.lock() = computers;
            }

            true
        })
        .unwrap();
        all.into_inner()
    }

    fn here(name: &str) -> Neighbour {
        Neighbour {
            name: name.to_owned(),
            address: "127.0.0.1".to_owned(),
            shares: true,
            nfs_port: None,
            ssh_port: None,
        }
    }

    #[test]
    fn a_computer_that_answers_is_asked_for_its_name_where_it_answered_from() {
        let (port, asked_for_the_name) = serves_the_name(|_| of_that_length("TOWER"));
        let (group, probed) = stands_in(Says::ItsAddress, port, Vec::new());

        assert_eq!(found(group), [here("TOWER")]);

        let probe = probed.recv().unwrap();

        assert!(probe.contains("<wsd:Types>wsdp:Device</wsd:Types>"));

        let asked = asked_for_the_name.recv().unwrap();
        let (head, body) = asked.split_once("\r\n\r\n").unwrap();
        let names: Vec<&str> = head
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(':'))
            .map(|(name, _)| name)
            .collect();

        assert!(head.starts_with("POST /one/ HTTP/1.1\r\n"), "{head}");
        assert_eq!(
            names,
            ["Host", "Content-Type", "Content-Length", "Connection"]
        );
        assert!(head.contains(&format!("Host: 127.0.0.1:{port}")), "{head}");
        assert!(body.contains("<wsa:To>urn:uuid:one</wsa:To>"));
        assert!(asked_for_the_name.try_recv().is_err());
    }

    #[test]
    fn a_computer_that_does_not_say_where_it_is_is_asked_for_that_first() {
        let chunked = |_: &str| {
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
             11\r\n<e><pub:Computer>\r\n4;x=y\r\nDESK\r\n17\r\n</pub:Computer></e>    \r\n0\r\n\r\n"
                .to_owned()
        };
        let (port, _asked) = serves_the_name(chunked);
        let (group, probed) = stands_in(Says::WhereOnlyWhenResolved, port, Vec::new());

        assert_eq!(found(group), [here("DESK")]);
        assert!(
            probed
                .try_iter()
                .any(|asked| asked.contains("<wsa:Address>urn:uuid:one</wsa:Address>"))
        );
    }

    #[test]
    fn a_computer_that_will_not_say_its_name_is_shown_by_its_address() {
        let (port, _asked) = serves_the_name(|_| "HTTP/1.1 500 No\r\n\r\n".to_owned());
        let (group, _probed) = stands_in(Says::ItsAddress, port, Vec::new());

        assert_eq!(found(group), [here("127.0.0.1")]);
    }

    #[test]
    fn what_is_made_to_harm_or_was_not_asked_for_is_passed_over() {
        let (port, asked_for_the_name) = serves_the_name(|_| of_that_length("TOWER"));
        let unasked = matched(
            "ProbeMatch",
            "urn:uuid:other",
            "urn:uuid:two",
            "pub:Computer",
            &format!("http://127.0.0.1:{port}/two"),
        );
        let harmful = vec![
            "\u{0}\u{1}<<<".to_owned(),
            "x".repeat(8000),
            "<RelatesTo>".repeat(700),
            unasked,
        ];

        let (group, _probed) = stands_in(Says::ItsAddress, port, harmful);

        assert_eq!(found(group), [here("TOWER")]);
        assert_eq!(asked_for_the_name.try_iter().count(), 1);
    }

    #[test]
    fn what_is_called_off_is_listened_to_no_more() {
        let call_off = CallOff::default();
        let (group, _probed) = stands_in(Says::ItsAddress, 9, Vec::new());
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();

        let way = Way::over(socket, group, Vec::new()).unwrap();

        call_off.call_off();

        looked_over(&[way], Duration::from_secs(60), &call_off, |_, _| {
            panic!("told after it was called off")
        })
        .unwrap();
    }

    #[test]
    fn only_a_plain_place_on_the_web_is_asked() {
        assert_eq!(
            place_of("http://10.0.0.2:5357/a-b/"),
            Some((5357, "/a-b/".to_owned()))
        );
        assert_eq!(place_of("http://[fe80::1]"), Some((80, "/".to_owned())));

        for address in [
            "https://box/",
            "file:///etc/passwd",
            "http://box:0/",
            "http://box:99999/",
            "http://box/a b",
            "http://box/a\r\nHost: other",
            &format!("http://box/{}", "a".repeat(300)),
        ] {
            assert_eq!(place_of(address), None, "{address:?}");
        }
    }

    #[test]
    fn a_reply_that_lies_about_its_length_is_no_reply() {
        assert_eq!(unchunked(b"ffffffffffffffff\r\nab\r\n0\r\n\r\n"), None);
        assert_eq!(unchunked(b"zz\r\n"), None);
        assert_eq!(unchunked(b"5\r\nab"), None);
        assert_eq!(
            whole_body(b"HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\nab", true),
            None
        );
        assert_eq!(
            whole_body(b"HTTP/1.1 200 OK\r\n\r\nab", true),
            Some(b"ab".to_vec())
        );
        assert_eq!(whole_body(b"HTTP/1.1 200 OK\r\n\r\nab", false), None);
        assert_eq!(whole_body(b"nothing\r\n\r\n", true), None);
    }
}

use std::{
    collections::HashMap,
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    path::Path,
    time::{Duration, Instant},
};

use crate::{address::Address, around::Tunnel, since};

const OFTEN_ENOUGH: Duration = Duration::from_secs(5);
const A_LIVE_SERVER_ANSWERS_WITHIN: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub received: u64,
    pub sent: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    #[default]
    Waits,
    Works,
    NeverAnswered,
    StoppedAnswering,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pulse {
    pub answer: Answer,
    pub all: Counts,
    pub a_second: Counts,
    pub open_for: Option<Duration>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Inside {
    pub(crate) own: Vec<Address>,
    pub(crate) asked: Option<SocketAddr>,
}

#[derive(Debug)]
struct Listening {
    last: (Instant, Counts),
    heard: Option<Instant>,
    unanswered_since: Option<Instant>,
    asked: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct Pulses {
    tunnels: HashMap<String, Listening>,
}

impl Counts {
    pub(crate) fn of(interface: &str) -> Option<Self> {
        Self::under(Path::new("/sys/class/net"), interface)
    }

    fn under(folder: &Path, interface: &str) -> Option<Self> {
        if interface.is_empty() || interface.starts_with('.') || interface.contains('/') {
            return None;
        }

        let counted = folder.join(interface).join("statistics");
        let number = |name: &str| -> Option<u64> {
            fs::read_to_string(counted.join(name))
                .ok()?
                .trim()
                .parse()
                .ok()
        };

        Some(Self {
            received: number("rx_bytes")?,
            sent: number("tx_bytes")?,
        })
    }

    fn since(self, before: Self, passed: Duration) -> Self {
        let a_second = |now: u64, before: u64| {
            let bytes = now.saturating_sub(before) as f64;

            (bytes / passed.as_secs_f64().max(0.1)) as u64
        };

        Self {
            received: a_second(self.received, before.received),
            sent: a_second(self.sent, before.sent),
        }
    }
}

impl Inside {
    pub(crate) fn of(own: Vec<Address>, dns: &[IpAddr], allowed: &[Address]) -> Self {
        const DISCARD: u16 = 9;
        const NOBODY_V4: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 9));
        const NOBODY_V6: IpAddr = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 9));

        let has_a_way = |ip: &IpAddr| {
            own.iter()
                .any(|address| address.ip.is_ipv4() == ip.is_ipv4())
                && allowed.iter().any(|address| address.holds(*ip))
        };
        let first_of = |address: &Address| match (address.prefix, address.ip) {
            (0, IpAddr::V4(_)) => NOBODY_V4,
            (0, IpAddr::V6(_)) => NOBODY_V6,
            (prefix, ip) if prefix == crate::address::longest_prefix(ip) => ip,
            _ => next_to(address.network().ip),
        };

        let asked = dns
            .iter()
            .copied()
            .chain(allowed.iter().map(first_of))
            .find(has_a_way)
            .map(|ip| SocketAddr::new(ip, DISCARD));

        Self { own, asked }
    }

    fn ask(&self) {
        let Some(asked) = self.asked else {
            return;
        };
        let any: IpAddr = if asked.is_ipv4() {
            Ipv4Addr::UNSPECIFIED.into()
        } else {
            Ipv6Addr::UNSPECIFIED.into()
        };
        let Ok(socket) = UdpSocket::bind(SocketAddr::new(any, 0)) else {
            return;
        };

        let goes_inside = socket.connect(asked).is_ok()
            && socket
                .local_addr()
                .is_ok_and(|from| self.own.iter().any(|address| address.ip == from.ip()));

        if goes_inside {
            let _ = socket.send(&[]);
        }
    }
}

impl Listening {
    fn begun(now: Instant, counts: Counts) -> Self {
        Self {
            last: (now, counts),
            heard: (counts.received > 0).then_some(now),
            unanswered_since: None,
            asked: None,
        }
    }

    fn take(&mut self, now: Instant, counts: Counts) -> Pulse {
        let (before, was) = self.last;

        if counts.received < was.received || counts.sent < was.sent {
            *self = Self::begun(now, counts);
        } else if counts.received > was.received {
            self.heard = Some(now);
            self.unanswered_since = None;
        }

        self.last = (now, counts);

        Pulse {
            answer: self.answer(now),
            all: counts,
            a_second: counts.since(was, now.duration_since(before)),
            open_for: None,
        }
    }

    fn answer(&self, now: Instant) -> Answer {
        let is_silent = self
            .unanswered_since
            .is_some_and(|since| now.duration_since(since) >= A_LIVE_SERVER_ANSWERS_WITHIN);

        match (self.heard.is_some(), is_silent) {
            (false, false) => Answer::Waits,
            (false, true) => Answer::NeverAnswered,
            (true, false) => Answer::Works,
            (true, true) => Answer::StoppedAnswering,
        }
    }

    fn asks_now(&mut self, now: Instant) -> bool {
        let is_quiet =
            |at: Option<Instant>| at.is_none_or(|at| now.duration_since(at) >= OFTEN_ENOUGH);
        let asks = is_quiet(self.heard) && is_quiet(self.asked);

        if asks {
            self.asked = Some(now);
            self.unanswered_since.get_or_insert(now);
        }

        asks
    }
}

impl Pulses {
    pub fn look(&mut self, tunnels: &[Tunnel]) -> HashMap<String, Pulse> {
        let now = Instant::now();
        let open = tunnels
            .iter()
            .filter(|tunnel| tunnel.is_open && tunnel.is_wireguard);

        let felt: HashMap<String, (String, Pulse)> = open
            .filter_map(|tunnel| {
                let counts = Counts::of(&tunnel.interface)?;
                let listening = self
                    .tunnels
                    .entry(tunnel.interface.clone())
                    .or_insert_with(|| Listening::begun(now, counts));

                let mut pulse = listening.take(now, counts);

                if listening.asks_now(now) {
                    tunnel.inside.ask();
                }

                pulse.open_for = tunnel
                    .inside
                    .own
                    .first()
                    .and_then(|own| since::held_for(own.ip));

                Some((tunnel.interface.clone(), (tunnel.name.clone(), pulse)))
            })
            .collect();

        self.tunnels
            .retain(|interface, _| felt.contains_key(interface));
        felt.into_values().collect()
    }
}

fn next_to(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(ip) => IpAddr::V4(u32::from(ip).wrapping_add(1).into()),
        IpAddr::V6(ip) => IpAddr::V6(u128::from(ip).wrapping_add(1).into()),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        net::{IpAddr, SocketAddr},
        time::{Duration, Instant},
    };

    use super::{Answer, Counts, Inside, Listening};
    use crate::address::Address;

    struct MadeUp {
        listening: Listening,
        at: Instant,
        counts: Counts,
    }

    impl MadeUp {
        fn with(received: u64, sent: u64) -> Self {
            let (at, counts) = (Instant::now(), Counts { received, sent });

            Self {
                listening: Listening::begun(at, counts),
                at,
                counts,
            }
        }

        fn after(&mut self, seconds: u64, received: u64, sent: u64) -> Answer {
            let mut answer = Answer::Waits;

            for second in 0..seconds {
                self.at += Duration::from_secs(1);

                if second == 0 {
                    self.counts.received += received;
                    self.counts.sent += sent;
                }

                answer = self.listening.take(self.at, self.counts).answer;
                self.listening.asks_now(self.at);
            }

            answer
        }
    }

    fn addresses(all: &[&str]) -> Vec<Address> {
        all.iter().filter_map(|one| Address::read(one)).collect()
    }

    fn asked(dns: &[&str], allowed: &[&str]) -> Option<SocketAddr> {
        let dns: Vec<IpAddr> = dns.iter().filter_map(|one| one.parse().ok()).collect();

        Inside::of(addresses(&["10.8.0.2/32"]), &dns, &addresses(allowed)).asked
    }

    #[test]
    fn a_tunnel_that_nobody_answers_waits_and_then_says_so() {
        let mut tunnel = MadeUp::with(0, 0);

        assert_eq!(tunnel.after(10, 0, 0), Answer::Waits);
        assert_eq!(tunnel.after(10, 0, 0), Answer::NeverAnswered);
        assert_eq!(tunnel.after(1, 92, 180), Answer::Works);
    }

    #[test]
    fn a_server_that_falls_silent_is_told_within_a_quarter_of_a_minute_and_so_is_its_return() {
        let mut tunnel = MadeUp::with(5_000, 9_000);

        assert_eq!(tunnel.after(4, 300, 200), Answer::Works);
        assert_eq!(tunnel.after(12, 0, 4_000), Answer::Works);
        assert_eq!(tunnel.after(10, 0, 4_000), Answer::StoppedAnswering);
        assert_eq!(tunnel.after(60, 0, 32), Answer::StoppedAnswering);
        assert_eq!(tunnel.after(1, 92, 148), Answer::Works);
    }

    #[test]
    fn what_is_sent_to_keep_a_tunnel_open_is_no_sign_that_it_fell_silent() {
        let mut tunnel = MadeUp::with(5_000, 9_000);

        for _ in 0..20 {
            assert_eq!(tunnel.after(5, 32, 32), Answer::Works);
        }
    }

    #[test]
    fn a_tunnel_turned_on_anew_begins_anew() {
        let mut tunnel = MadeUp::with(5_000, 9_000);

        tunnel.after(3, 100, 100);
        tunnel.counts = Counts::default();

        assert_eq!(tunnel.after(1, 0, 0), Answer::Waits);
    }

    #[test]
    fn what_goes_each_way_is_told_by_the_second() {
        let mut tunnel = MadeUp::with(1_000, 1_000);

        tunnel.at += Duration::from_secs(2);

        let now = Counts {
            received: 5_000,
            sent: 1_400,
        };
        let pulse = tunnel.listening.take(tunnel.at, now);

        assert_eq!(pulse.all, now);
        assert_eq!(
            pulse.a_second,
            Counts {
                received: 2_000,
                sent: 200
            }
        );
    }

    #[test]
    fn what_is_asked_lies_inside_the_tunnel() {
        let at = |text: &str| text.parse().ok();

        assert_eq!(
            asked(&["10.8.0.1"], &["0.0.0.0/0", "::/0"]),
            at("10.8.0.1:9")
        );
        assert_eq!(asked(&["1.1.1.1"], &["10.8.0.0/24"]), at("10.8.0.1:9"));
        assert_eq!(asked(&[], &["10.8.0.7/32"]), at("10.8.0.7:9"));
        assert_eq!(asked(&[], &["0.0.0.0/0"]), at("192.0.2.9:9"));
        assert_eq!(asked(&[], &["fd00::/64"]), None);
        assert_eq!(asked(&[], &[]), None);
    }

    #[test]
    fn a_question_that_would_not_go_inside_is_not_asked() {
        let listens = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let heard = || listens.recv(&mut [0; 8]).is_ok();
        let inside = |own: &str| Inside {
            own: addresses(&[own]),
            asked: listens.local_addr().ok(),
        };

        listens
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        inside("10.8.0.2/32").ask();

        assert!(!heard());

        inside("127.0.0.1/32").ask();

        assert!(heard());
    }

    #[test]
    fn counts_are_read_of_a_device_and_of_nothing_that_is_no_name_of_one() {
        let folder = std::env::temp_dir().join(format!("vde-pulse-{}", std::process::id()));
        let counted = folder.join("office/statistics");

        fs::create_dir_all(&counted).unwrap();
        fs::write(counted.join("rx_bytes"), "1084\n").unwrap();
        fs::write(counted.join("tx_bytes"), "1512\n").unwrap();

        assert_eq!(
            Counts::under(&folder, "office"),
            Some(Counts {
                received: 1_084,
                sent: 1_512
            })
        );

        for none in ["", "home", "../office", ".", ".."] {
            assert_eq!(Counts::under(&folder, none), None, "{none}");
        }

        fs::remove_dir_all(folder).unwrap();
    }
}

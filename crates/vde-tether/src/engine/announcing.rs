use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use smol::{Async, Timer, channel::Receiver, future::or};

use super::{
    hub::Hub,
    wires::{Wire, here},
};
use crate::{
    dns::{Data, LONGEST, Name, Packet, Question, Record, Wanted},
    keys::PublicKey,
    presence::{Day, SERVICE, Sign},
};

pub(crate) const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
pub(crate) const MDNS: u16 = 5353;

const LIVES: u32 = 120;
const LOCAL: &str = "local";

pub(crate) struct Announced {
    records: Vec<Record>,
}

impl Announced {
    pub(crate) fn of(computer: &PublicKey, day: Day, port: u16, addresses: &[IpAddr]) -> Self {
        let sign = Sign::of(computer, day).to_string();
        let service = service();

        let one = Name::below(&sign, &service);
        let host = Name::below(&sign, &Name::new(LOCAL));

        let record = |name: &Name, data| Record {
            name: name.clone(),
            data,
            lives: LIVES,
            is_the_only_one: true,
        };
        let mut records = vec![
            Record {
                is_the_only_one: false,
                ..record(&service, Data::Pointer(one.clone()))
            },
            record(
                &one,
                Data::Service {
                    port,
                    host: host.clone(),
                },
            ),
            record(&one, Data::Empty),
        ];

        records.extend(
            addresses
                .iter()
                .map(|address| record(&host, Data::Address(*address))),
        );
        Self { records }
    }

    pub(crate) fn told(&self) -> Packet {
        Packet {
            is_an_answer: true,
            records: self.records.clone(),
            ..Packet::default()
        }
    }

    pub(crate) fn taken_back(&self) -> Packet {
        let mut packet = self.told();

        for record in &mut packet.records {
            record.lives = 0;
        }

        packet
    }

    pub(crate) fn answer(&self, asked: &Packet, is_old_fashioned: bool) -> Option<Packet> {
        if asked.is_an_answer {
            return None;
        }

        let questions: Vec<&Question> = asked
            .questions
            .iter()
            .filter(|question| self.records.iter().any(|record| record.answers(question)))
            .collect();

        if questions.is_empty() {
            return None;
        }

        let is_known = questions.iter().all(|question| {
            question.wanted == Wanted::Pointer
                && asked.records.iter().any(|record| {
                    record.lives >= LIVES / 2
                        && self.records[0].data == record.data
                        && record.answers(question)
                })
        });

        if is_known {
            return None;
        }

        let mut packet = self.told();

        if is_old_fashioned {
            packet.id = asked.id;
            packet.questions = questions.into_iter().cloned().collect();
        }

        Some(packet)
    }
}

pub(crate) fn service() -> Name {
    Name::new(&format!("{SERVICE}.{LOCAL}"))
}

struct Ways {
    socket: Async<UdpSocket>,
    wires: Vec<u32>,
}

pub(crate) async fn announces(hub: Arc<Hub>, changed: Receiver<()>) {
    const TRIES_AGAIN_AFTER: Duration = Duration::from_secs(30);

    loop {
        match announced(&hub, &changed).await {
            Ok(()) => return,

            Err(error) => {
                tracing::warn!(%error, "the computer cannot be announced");
                Timer::after(TRIES_AGAIN_AFTER).await;
            }
        }
    }
}

async fn announced(hub: &Hub, changed: &Receiver<()>) -> io::Result<()> {
    const SAID_TWICE: Duration = Duration::from_secs(1);
    const MOST_ANSWERS_A_SECOND: u32 = 40;

    let mut said: Option<Announced> = None;
    let mut again: Option<Instant> = None;
    let mut ways = Ways::new(&here())?;
    let mut bytes = vec![0; LONGEST];
    let mut is_new = true;
    let mut answers = 0;
    let mut counted_since = Instant::now();

    loop {
        let time = SystemTime::now();

        if is_new {
            let wires = here();
            let now = hub.announced(Day::of(time));

            ways = Ways::new(&wires)?;

            if let Some(before) = &said {
                let is_another = now
                    .as_ref()
                    .is_none_or(|now| now.records[1].name != before.records[1].name);

                if is_another {
                    ways.tell_all(&before.taken_back()).await;
                }
            }

            if let Some(now) = &now {
                ways.tell_all(&now.told()).await;
                again = Some(Instant::now() + SAID_TWICE);
            }

            said = now;
            is_new = false;
        }

        let midnight = Instant::now() + Day::ends_in(time) + Duration::from_secs(1);
        let next = again.map_or(midnight, |again| again.min(midnight));

        enum Came {
            Datagram(usize, SocketAddr),
            Changed,
            Time,
            Over,
        }

        let came = or(
            async {
                match ways.socket.recv_from(&mut bytes).await {
                    Ok((length, from)) => Came::Datagram(length, from),
                    Err(_) => Came::Changed,
                }
            },
            or(
                async {
                    match changed.recv().await {
                        Ok(()) => Came::Changed,
                        Err(_) => Came::Over,
                    }
                },
                async {
                    Timer::at(next).await;
                    Came::Time
                },
            ),
        )
        .await;

        match came {
            Came::Changed => is_new = true,

            Came::Time => match again.take() {
                Some(_) => {
                    if let Some(said) = &said {
                        ways.tell_all(&said.told()).await;
                    }
                }

                None => is_new = true,
            },

            Came::Over => {
                if let Some(said) = &said {
                    ways.tell_all(&said.taken_back()).await;
                }

                return Ok(());
            }

            Came::Datagram(length, from) => {
                if counted_since.elapsed() > Duration::from_secs(1) {
                    counted_since = Instant::now();
                    answers = 0;
                }

                let is_old_fashioned = from.port() != MDNS;
                let Some(asked) = Packet::read(&bytes[..length]) else {
                    continue;
                };

                let Some(answer) = said
                    .as_ref()
                    .and_then(|said| said.answer(&asked, is_old_fashioned))
                    .filter(|_| answers < MOST_ANSWERS_A_SECOND)
                else {
                    continue;
                };
                let to_one = is_old_fashioned
                    || asked
                        .questions
                        .iter()
                        .all(|question| question.answers_to_one);

                answers += 1;

                if to_one {
                    let _ = ways.socket.send_to(&answer.written(), from).await;
                } else {
                    ways.tell_all(&answer).await;
                }
            }
        }
    }
}

impl Ways {
    #[cfg(target_os = "linux")]
    fn new(wires: &[Wire]) -> io::Result<Self> {
        use rustix::net::{
            AddressFamily, SocketFlags, SocketType, bind, socket_with,
            sockopt::{
                set_ip_add_membership_with_ifindex, set_ip_multicast_loop, set_ip_multicast_ttl,
                set_socket_reuseaddr, set_socket_reuseport,
            },
        };

        const FAR: u32 = 255;

        let socket = socket_with(
            AddressFamily::INET,
            SocketType::DGRAM,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )?;

        set_socket_reuseaddr(&socket, true)?;
        set_socket_reuseport(&socket, true)?;
        bind(&socket, &SocketAddr::from((Ipv4Addr::UNSPECIFIED, MDNS)))?;
        set_ip_multicast_ttl(&socket, FAR)?;
        set_ip_multicast_loop(&socket, true)?;

        let wires = wires
            .iter()
            .filter(|wire| wire.leads_outside())
            .map(|wire| wire.index)
            .filter(|index| {
                set_ip_add_membership_with_ifindex(&socket, &GROUP, &Ipv4Addr::UNSPECIFIED, *index)
                    .is_ok()
            })
            .collect();

        Ok(Self {
            socket: Async::new(UdpSocket::from(socket))?,
            wires,
        })
    }

    #[cfg(not(target_os = "linux"))]
    fn new(_: &[Wire]) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    async fn tell_all(&self, packet: &Packet) {
        let bytes = packet.written();

        for wire in &self.wires {
            if self.turns_to(*wire) {
                let _ = self.socket.send_to(&bytes, (GROUP, MDNS)).await;
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn turns_to(&self, wire: u32) -> bool {
        rustix::net::sockopt::set_ip_multicast_if_with_ifindex(
            &self.socket,
            &Ipv4Addr::UNSPECIFIED,
            &Ipv4Addr::UNSPECIFIED,
            wire,
        )
        .is_ok()
    }

    #[cfg(not(target_os = "linux"))]
    const fn turns_to(&self, _: u32) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::IpAddr,
        time::{Duration, UNIX_EPOCH},
    };

    use super::{Announced, service};
    use crate::{
        PublicKey,
        dns::{Data, Name, Packet, Question, Wanted},
        presence::Day,
    };

    fn announced() -> Announced {
        Announced::of(
            &PublicKey::new([3; 32]),
            Day::of(UNIX_EPOCH + Duration::from_hours(24)),
            23833,
            &[IpAddr::from([10, 0, 0, 2])],
        )
    }

    fn asks(name: Name, wanted: Wanted) -> Packet {
        Packet {
            id: 7,
            questions: vec![Question {
                name,
                wanted,
                answers_to_one: true,
            }],
            ..Packet::default()
        }
    }

    #[test]
    fn who_asks_for_the_service_is_told_all_it_takes_to_call() {
        let answer = announced()
            .answer(&asks(service(), Wanted::Pointer), true)
            .unwrap();

        assert_eq!(answer.id, 7);
        assert_eq!(answer.questions.len(), 1);
        assert!(
            answer
                .records
                .iter()
                .any(|record| matches!(&record.data, Data::Service { port: 23833, .. }))
        );
        assert!(
            answer
                .records
                .iter()
                .any(|record| record.data == Data::Address(IpAddr::from([10, 0, 0, 2])))
        );
        assert_eq!(Packet::read(&answer.written()), Some(answer));
    }

    #[test]
    fn what_is_asked_of_others_and_what_is_known_already_is_not_answered() {
        let announced = announced();
        let mut knows = asks(service(), Wanted::Pointer);

        knows.records = vec![announced.told().records[0].clone()];

        assert_eq!(announced.answer(&knows, false), None);
        assert_eq!(announced.answer(&announced.told(), false), None);
        assert_eq!(
            announced.answer(&asks(Name::new("_http._tcp.local"), Wanted::Pointer), false),
            None
        );
    }

    #[test]
    fn what_is_announced_holds_neither_the_key_nor_a_name_that_lasts() {
        let key = PublicKey::new([3; 32]);
        let told = announced().told().written();
        let tomorrow = Announced::of(
            &key,
            Day::of(UNIX_EPOCH + Duration::from_hours(48)),
            23833,
            &[IpAddr::from([10, 0, 0, 2])],
        )
        .told()
        .written();

        assert!(!told.windows(4).any(|part| part == &key.bytes()[..4]));
        assert_ne!(told, tomorrow);
        assert!(
            announced()
                .taken_back()
                .records
                .iter()
                .all(|record| record.lives == 0)
        );
    }
}

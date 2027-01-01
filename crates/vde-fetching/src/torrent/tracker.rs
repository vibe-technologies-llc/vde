use std::{
    fmt::Write,
    net::{SocketAddr, UdpSocket},
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use smol::{Async, Timer, future::FutureExt};

use super::{
    bencode::Value,
    crowd::{Crowd, compact_people, compact_people_of_six},
    metainfo::InfoHash,
};
use crate::{
    Address,
    address::host_and_port,
    http::{Ask, Client, Manners},
    progress::Progress,
};

const SHORTEST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_PAUSE: Duration = Duration::from_secs(3600);
const AFTER_A_FAILURE: Duration = Duration::from_secs(120);
const PATIENCE: Duration = Duration::from_secs(40);
const LONGEST_ANSWER: usize = 2 * 1024 * 1024;
const UDP_MARK: u64 = 0x0417_2710_1980;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Occasion {
    Begins,
    Goes,
    IsWhole,
    Ends,
}

#[derive(Clone)]
pub(crate) struct Announcer {
    pub(crate) client: Arc<Client>,
    pub(crate) crowd: Arc<Crowd>,
    pub(crate) progress: Arc<Progress>,
    pub(crate) info_hash: InfoHash,
    pub(crate) own_id: [u8; 20],
    pub(crate) port: u16,
}

struct Answer {
    people: Vec<SocketAddr>,
    pause: Duration,
    with_everything: u32,
    others: u32,
}

impl Announcer {
    pub(crate) async fn keep_announcing(self, tracker: String) {
        let mut occasion = Occasion::Begins;

        loop {
            let pause = match self.announce(&tracker, occasion).await {
                Some(pause) => {
                    occasion = Occasion::Goes;
                    pause
                }

                None => AFTER_A_FAILURE,
            };

            Timer::after(pause).await;
        }
    }

    pub(crate) async fn announce(&self, tracker: &str, occasion: Occasion) -> Option<Duration> {
        let asked = async {
            match tracker.strip_prefix("udp://") {
                Some(rest) => self.by_udp(rest, occasion).await,
                None => self.by_http(tracker, occasion).await,
            }
        };
        let answer = asked
            .or(async {
                Timer::after(PATIENCE).await;

                None
            })
            .await?;

        self.crowd.add(answer.people);
        self.crowd
            .with_everything
            .fetch_max(answer.with_everything, Ordering::Relaxed);
        self.crowd.people.fetch_max(
            answer.with_everything.saturating_add(answer.others),
            Ordering::Relaxed,
        );

        Some(answer.pause.clamp(SHORTEST_PAUSE, LONGEST_PAUSE))
    }

    fn amounts(&self) -> (u64, u64, u64) {
        let done = self.progress.done.load(Ordering::Relaxed);

        (
            self.progress.up.load(Ordering::Relaxed),
            self.progress.down.load(Ordering::Relaxed),
            self.progress
                .size()
                .map_or(1, |size| size.saturating_sub(done)),
        )
    }

    async fn by_http(&self, tracker: &str, occasion: Occasion) -> Option<Answer> {
        let (up, down, left) = self.amounts();
        let mut link = tracker.to_owned();

        link.push(if tracker.contains('?') { '&' } else { '?' });

        let _ = write!(
            link,
            "info_hash={}&peer_id={}&port={}&uploaded={up}&downloaded={down}&left={left}&compact=1&numwant=100",
            escaped(&self.info_hash),
            escaped(&self.own_id),
            self.port
        );

        link.push_str(match occasion {
            Occasion::Begins => "&event=started",
            Occasion::Goes => "",
            Occasion::IsWhole => "&event=completed",
            Occasion::Ends => "&event=stopped",
        });

        let address = Address::read(&link).ok()?;
        let manners = Manners::new(address.clone(), None, None, true);

        let arrived = self
            .client
            .travel(
                Ask {
                    address,
                    range: None,
                    if_range: None,
                    apart: false,
                },
                &manners,
            )
            .await
            .ok()
            .filter(|arrived| arrived.head.status == 200)?;
        let body = arrived.body.collect(LONGEST_ANSWER).await.ok()??;
        let value = Value::read(&body)?;
        let amount = |name: &str| value.get(name).and_then(Value::amount);
        let count = |name: &str| amount(name).and_then(|count| u32::try_from(count).ok());

        value.get("failure reason").is_none().then(|| Answer {
            people: people_of(&value),
            pause: Duration::from_secs(amount("interval").unwrap_or(1800)),
            with_everything: count("complete").unwrap_or(0),
            others: count("incomplete").unwrap_or(0),
        })
    }

    async fn by_udp(&self, rest: &str, occasion: Occasion) -> Option<Answer> {
        let (host, port) = host_and_port(rest.split(['/', '?']).next()?).ok()?;

        let address = self
            .client
            .resolve(host.trim_matches(['[', ']']), port?)
            .await
            .ok()?
            .into_iter()
            .next()?;
        let any = if address.is_ipv4() {
            SocketAddr::from(([0, 0, 0, 0], 0))
        } else {
            SocketAddr::from(([0_u16; 8], 0))
        };
        let socket = Async::<UdpSocket>::bind(any).ok()?;

        socket.get_ref().connect(address).ok()?;

        let chance = four()?;
        let mut greeting = UDP_MARK.to_be_bytes().to_vec();

        greeting.extend_from_slice(&[0; 4]);
        greeting.extend_from_slice(&chance);

        let greeted = said(&socket, &greeting, 0, chance).await?;
        let (up, down, left) = self.amounts();
        let chance = four()?;
        let occasion = match occasion {
            Occasion::Goes => 0_u32,
            Occasion::IsWhole => 1,
            Occasion::Begins => 2,
            Occasion::Ends => 3,
        };
        let mut message = greeted.get(8..16)?.to_vec();

        message.extend_from_slice(&1_u32.to_be_bytes());
        message.extend_from_slice(&chance);
        message.extend_from_slice(&self.info_hash);
        message.extend_from_slice(&self.own_id);

        for amount in [down, left, up] {
            message.extend_from_slice(&amount.to_be_bytes());
        }

        message.extend_from_slice(&occasion.to_be_bytes());
        message.extend_from_slice(&[0; 4]);
        message.extend_from_slice(&self.own_id[16..]);
        message.extend_from_slice(&100_u32.to_be_bytes());
        message.extend_from_slice(&self.port.to_be_bytes());

        let answer = said(&socket, &message, 1, chance).await?;
        let number = |from: usize| {
            answer
                .get(from..from + 4)
                .and_then(|four| four.try_into().ok())
                .map(u32::from_be_bytes)
        };
        let people = answer.get(20..)?;

        Some(Answer {
            pause: Duration::from_secs(number(8)?.into()),
            others: number(12)?,
            with_everything: number(16)?,
            people: if address.is_ipv4() {
                compact_people(people).collect()
            } else {
                compact_people_of_six(people).collect()
            },
        })
    }
}

fn escaped(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "%{byte:02X}");

        text
    })
}

fn people_of(value: &Value<'_>) -> Vec<SocketAddr> {
    let mut people: Vec<SocketAddr> = match value.get("peers") {
        Some(Value::Bytes(bytes)) => compact_people(bytes).collect(),
        Some(Value::List(list)) => list
            .iter()
            .filter_map(|person| {
                let port = u16::try_from(person.get("port")?.amount()?).ok()?;

                Some(SocketAddr::new(
                    person.get("ip")?.text()?.parse().ok()?,
                    port,
                ))
            })
            .collect(),
        _ => Vec::new(),
    };

    if let Some(bytes) = value.get("peers6").and_then(Value::bytes) {
        people.extend(compact_people_of_six(bytes));
    }

    people
}

async fn said(
    socket: &Async<UdpSocket>,
    message: &[u8],
    action: u32,
    chance: [u8; 4],
) -> Option<Vec<u8>> {
    let mut room = vec![0; 4096];

    for attempt in 0..3 {
        socket.send(message).await.ok()?;

        let heard = async {
            loop {
                let read = socket.recv(&mut room).await.ok()?;

                if room[..read].get(4..8) == Some(&chance) {
                    return Some(room[..read].to_vec());
                }
            }
        };
        let answer = heard
            .or(async {
                Timer::after(Duration::from_secs(4 << attempt)).await;

                None
            })
            .await;

        if let Some(answer) = answer {
            return (answer[..4] == action.to_be_bytes()).then_some(answer);
        }
    }

    None
}

fn four() -> Option<[u8; 4]> {
    let mut chance = [0; 4];

    getrandom::fill(&mut chance).ok()?;

    Some(chance)
}

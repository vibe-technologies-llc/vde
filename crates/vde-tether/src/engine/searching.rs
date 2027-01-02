use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};

use rustix::net::sockopt::set_ip_multicast_if;
use smol::{Async, Timer};

use super::{
    announcing::{GROUP, MDNS, service},
    hub::{Attention, Hub},
    line::{Gone, within},
    wires::{Wire, here},
};
use crate::dns::{Data, LONGEST, Packet, Question, Wanted};

pub(crate) async fn searches(hub: Arc<Hub>) {
    const LISTENS: Duration = Duration::from_millis(900);
    const RESTS_BEHIND: Duration = Duration::from_mins(1);
    const MOST_ROUNDS_AT_ONCE: u32 = 5;
    const RESTS: Duration = Duration::from_secs(5);
    const LOOKS_AGAIN_AFTER: Duration = Duration::from_millis(500);

    let mut rounds = 0;

    loop {
        let (attention, is_needed) = hub.misses_somebody();

        if !is_needed || attention == Attention::Resting {
            rounds = 0;
            Timer::after(LOOKS_AGAIN_AFTER).await;
            continue;
        }

        if let Err(error) = searched(&hub, LISTENS).await {
            tracing::debug!(%error, "the network cannot be asked");
        }

        rounds += 1;

        if attention == Attention::Behind {
            Timer::after(RESTS_BEHIND).await;
        } else if rounds > MOST_ROUNDS_AT_ONCE {
            Timer::after(RESTS).await;
        } else {
            Timer::after(LOOKS_AGAIN_AFTER).await;
        }
    }
}

async fn searched(hub: &Hub, listens: Duration) -> Result<(), Gone> {
    let socket = Async::<UdpSocket>::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    let question = Packet {
        questions: vec![Question {
            name: service(),
            wanted: Wanted::Pointer,
            answers_to_one: true,
        }],
        ..Packet::default()
    };
    let until = Instant::now() + listens;
    let mut bytes = vec![0; LONGEST];
    let asked = question.written();
    let mut sent = false;

    for address in here()
        .into_iter()
        .filter(Wire::leads_outside)
        .flat_map(|wire| wire.addresses)
    {
        if let IpAddr::V4(v4) = address
            && set_ip_multicast_if(&socket, &v4).is_ok()
            && socket.send_to(&asked, (GROUP, MDNS)).await.is_ok()
        {
            sent = true;
        }
    }

    if !sent {
        socket.send_to(&asked, (GROUP, MDNS)).await?;
    }

    loop {
        let left = until.saturating_duration_since(Instant::now());

        if left.is_zero() {
            return Ok(());
        }

        let came = within(left, async {
            let received: io::Result<(usize, SocketAddr)> = socket.recv_from(&mut bytes).await;

            Ok(received?)
        })
        .await;

        match came {
            Ok((length, from)) => {
                for (name, places) in Packet::read(&bytes[..length])
                    .into_iter()
                    .flat_map(|packet| computers_in(&packet, from.ip()))
                {
                    hub.found(&name, places);
                }
            }

            Err(Gone::Silent) => return Ok(()),
            Err(gone) => return Err(gone),
        }
    }
}

fn computers_in(packet: &Packet, from: IpAddr) -> Vec<(String, Vec<SocketAddr>)> {
    const MOST: usize = 8;

    let service = service();

    packet
        .records
        .iter()
        .filter(|record| record.lives > 0 && record.name.is_below(&service))
        .filter_map(|record| {
            let Data::Service { port, host } = &record.data else {
                return None;
            };

            let told = packet
                .records
                .iter()
                .filter_map(|record| match record.data {
                    Data::Address(address) if record.name.is(host) => Some(address),
                    _ => None,
                });
            let places = [from]
                .into_iter()
                .chain(told.filter(|address| *address != from))
                .map(|address| SocketAddr::new(address, *port))
                .take(MOST)
                .collect();

            Some((record.name.first_label()?.to_owned(), places))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        net::IpAddr,
        time::{Duration, UNIX_EPOCH},
    };

    use super::computers_in;
    use crate::{
        PublicKey,
        engine::announcing::Announced,
        presence::{Day, Sign},
    };

    #[test]
    fn a_computer_is_found_by_what_it_announces_first_where_it_answered_from() {
        let key = PublicKey::new([3; 32]);
        let day = Day::of(UNIX_EPOCH + Duration::from_hours(24));
        let [here, other] = [[10, 0, 0, 2], [10, 9, 0, 2]].map(IpAddr::from);

        let announced = Announced::of(&key, day, 23833, &[other, here]);
        let found = computers_in(&announced.told(), here);

        assert_eq!(found.len(), 1);
        assert!(Sign::is_of(&found[0].0, &key, day));
        assert_eq!(found[0].1, [(here, 23833).into(), (other, 23833).into()]);
        assert!(computers_in(&announced.taken_back(), here).is_empty());
    }
}

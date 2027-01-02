mod driver;
mod packet;
mod state;
#[cfg(test)]
mod tests;

pub(crate) use self::driver::{Utp, UtpStream};
#[cfg(feature = "fuzzing")]
pub fn fuzz_packet_and_dispatcher(bytes: &[u8]) {
    use std::net::{Ipv4Addr, SocketAddr};

    let _ = packet::Packet::decode(bytes);

    let mut dispatcher = driver::Dispatcher::new();
    let mut now_us = 1_000_000_u64;
    let mut rest = bytes;
    let mut step = 0_u16;

    while rest.len() >= 3 && step < 128 {
        let port = u16::from_be_bytes([rest[0], rest[1]]).max(1);
        let len = usize::from(rest[2]).min(rest.len() - 3);
        let datagram = &rest[3..3 + len];
        let from = SocketAddr::from((Ipv4Addr::new(127, 0, 0, 1 + (step % 8) as u8), port));

        let replies = dispatcher.on_datagram(datagram, from, now_us);

        for (_, reply) in &replies {
            assert!(reply.len() <= packet::MAX_PACKET_SIZE);
        }

        if step % 16 == 15 {
            let _ = dispatcher.tick(now_us);
        }

        now_us = now_us.saturating_add(50_000);
        rest = &rest[3 + len..];
        step += 1;
    }

    assert!(dispatcher.half_open_count() <= driver::MOST_HALF_OPEN);
    assert!(dispatcher.connection_count() <= driver::MOST_CONNECTIONS);
}

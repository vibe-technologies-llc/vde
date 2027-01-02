use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::Arc,
    time::Duration,
};

use super::{
    driver::{
        Dispatcher, LINGER_US, MOST_CONNECTIONS, MOST_HALF_OPEN, MOST_HALF_OPEN_PER_ADDR, Utp,
    },
    packet::{Kind, MAX_PACKET_SIZE, Packet, PacketError, VERSION},
    state::{Connection, PACKET_PAYLOAD, Phase, RECV_WINDOW_BYTES, SEND_BUFFER_BYTES},
};
use crate::torrent::datagrams::Ports;

struct Rng(u64);

impl Rng {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;

        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn chance(&mut self, percent: u64) -> bool {
        (self.next_u64() % 100) < percent
    }

    fn range(&mut self, low: u64, high: u64) -> u64 {
        if low >= high {
            return low;
        }

        low + (self.next_u64() % (high - low))
    }
}

#[derive(PartialEq, Eq)]
struct InFlightWire {
    deliver_at: u64,
    order: u64,
    to_b: bool,
    bytes: Vec<u8>,
}

impl Ord for InFlightWire {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        Reverse((self.deliver_at, self.order)).cmp(&Reverse((other.deliver_at, other.order)))
    }
}

impl PartialOrd for InFlightWire {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

struct NetConfig {
    seed: u64,
    loss_pct: u64,
    dup_pct: u64,
    min_delay_us: u64,
    max_delay_us: u64,
    clock_offset_b: u64,
    clock_jump_at_us: Option<u64>,
    clock_jump_delta: i64,
}

fn run_simulated_transfer(
    payload: &[u8],
    initial_seq_a: u16,
    initial_seq_b: u16,
    cfg: NetConfig,
    pause_reader_until_zero_wnd: bool,
) -> Vec<u8> {
    let mut rng = Rng::new(cfg.seed);
    let mut wire = BinaryHeap::<InFlightWire>::new();
    let mut order = 0_u64;
    let mut now = 1_000_000_u64;
    let mut offset_b = cfg.clock_offset_b;
    let mut jumped = false;

    let clock_b = |t: u64, off: u64| t.wrapping_add(off);

    let mut a = Connection::initiate(1000, initial_seq_a, now);
    let mut b: Option<Connection> = None;

    let mut send_pos = 0_usize;
    let mut received = Vec::with_capacity(payload.len());
    let mut reader_paused = pause_reader_until_zero_wnd;
    let mut saw_full_recv_buffer = false;

    let mut enqueue = |from_a: bool, pkt: Packet, t: u64, wire: &mut BinaryHeap<InFlightWire>| {
        if rng.chance(cfg.loss_pct) {
            return;
        }

        let bytes = pkt.encode();
        let delay = rng.range(cfg.min_delay_us, cfg.max_delay_us + 1);

        order += 1;
        wire.push(InFlightWire {
            deliver_at: t + delay,
            order,
            to_b: from_a,
            bytes: bytes.clone(),
        });

        if rng.chance(cfg.dup_pct) {
            let dup_delay = rng.range(cfg.min_delay_us, cfg.max_delay_us + 1);

            order += 1;
            wire.push(InFlightWire {
                deliver_at: t + dup_delay,
                order,
                to_b: from_a,
                bytes,
            });
        }
    };

    while let Some(pkt) = a.poll_transmit() {
        enqueue(true, pkt, now, &mut wire);
    }

    let limit = now + 180_000_000;

    while now < limit {
        if !jumped
            && let Some(jump_at) = cfg.clock_jump_at_us
            && now >= jump_at
        {
            jumped = true;
            offset_b = offset_b.wrapping_add(cfg.clock_jump_delta as u64);
        }

        if a.phase() == Phase::Connected && send_pos < payload.len() {
            let wrote = a.write(&payload[send_pos..], now);

            send_pos += wrote;

            if send_pos == payload.len() {
                a.close(now);
            }
        }

        if let Some(conn_b) = &mut b {
            assert!(conn_b.buffered_recv_bytes() <= RECV_WINDOW_BYTES);
            assert!(conn_b.buffered_send_bytes() <= SEND_BUFFER_BYTES);

            if reader_paused {
                if conn_b.buffered_recv_bytes() >= RECV_WINDOW_BYTES - PACKET_PAYLOAD * 4 {
                    saw_full_recv_buffer = true;
                    reader_paused = false;
                }
            } else {
                let mut scratch = [0_u8; 4096];

                loop {
                    let n = conn_b.read(&mut scratch, clock_b(now, offset_b));

                    if n == 0 {
                        break;
                    }

                    received.extend_from_slice(&scratch[..n]);
                }
            }

            if conn_b.is_eof() && conn_b.phase() == Phase::Connected {
                conn_b.close(clock_b(now, offset_b));
            }
        }

        assert!(a.buffered_recv_bytes() <= RECV_WINDOW_BYTES);
        assert!(a.buffered_send_bytes() <= SEND_BUFFER_BYTES);

        while let Some(pkt) = a.poll_transmit() {
            enqueue(true, pkt, now, &mut wire);
        }

        if let Some(conn_b) = &mut b {
            while let Some(pkt) = conn_b.poll_transmit() {
                enqueue(false, pkt, now, &mut wire);
            }
        }

        if received.len() == payload.len()
            && a.phase() == Phase::Closed
            && b.as_ref().is_some_and(|c| c.phase() == Phase::Closed)
        {
            break;
        }

        let next_wire = wire.peek().map(|item| item.deliver_at);
        let next_a = a.next_timeout_us();
        let next_b = b
            .as_ref()
            .and_then(|c| c.next_timeout_us())
            .map(|tb| tb.wrapping_sub(offset_b));

        let next_event = [next_wire, next_a, next_b]
            .into_iter()
            .flatten()
            .filter(|&t| t >= now)
            .min();

        let Some(next_t) = next_event else {
            break;
        };

        now = next_t;

        while wire.peek().is_some_and(|item| item.deliver_at <= now) {
            let item = wire.pop().expect("packet");
            let decoded = Packet::decode(&item.bytes).expect("valid encoded packet");

            if item.to_b {
                let tb = clock_b(now, offset_b);

                match &mut b {
                    None if decoded.kind == Kind::Syn => {
                        b = Some(Connection::accept(&decoded, initial_seq_b, tb));
                    }

                    Some(conn_b) => conn_b.on_packet(&decoded, tb),
                    None => {}
                }
            } else {
                a.on_packet(&decoded, now);
            }
        }

        if a.next_timeout_us().is_some_and(|t| now >= t) {
            a.handle_timeout(now);
        }

        if let Some(conn_b) = &mut b {
            let tb = clock_b(now, offset_b);

            if conn_b.next_timeout_us().is_some_and(|t| tb >= t) {
                conn_b.handle_timeout(tb);
            }
        }
    }

    if pause_reader_until_zero_wnd {
        assert!(saw_full_recv_buffer);
    }

    assert_eq!(a.phase(), Phase::Closed);
    assert_eq!(b.expect("accepted").phase(), Phase::Closed);
    received
}

#[test]
fn simulated_net_with_loss_reordering_duplicates_delay_and_jumping_clocks_delivers_all_bytes() {
    let payload: Vec<u8> = (0..180_000_usize)
        .map(|i| (i.wrapping_mul(37) ^ (i >> 5)) as u8)
        .collect();
    let got = run_simulated_transfer(
        &payload,
        10,
        500,
        NetConfig {
            seed: 0x5eed_cafe_1234_5678,
            loss_pct: 6,
            dup_pct: 5,
            min_delay_us: 5_000,
            max_delay_us: 45_000,
            clock_offset_b: 900_000_000,
            clock_jump_at_us: Some(4_000_000),
            clock_jump_delta: -250_000_000,
        },
        false,
    );

    assert_eq!(got, payload);
}

#[test]
fn sequence_numbers_wrap_across_u16_boundary_without_loss() {
    let payload: Vec<u8> = (0..96_000_usize).map(|i| (i * 13) as u8).collect();
    let got = run_simulated_transfer(
        &payload,
        65_510,
        65_520,
        NetConfig {
            seed: 0x9999_8888_7777_6666,
            loss_pct: 4,
            dup_pct: 3,
            min_delay_us: 2_000,
            max_delay_us: 15_000,
            clock_offset_b: 42_000,
            clock_jump_at_us: None,
            clock_jump_delta: 0,
        },
        false,
    );

    assert_eq!(got, payload);
}

#[test]
fn zero_receive_window_pauses_sender_and_resumes_when_reader_drains() {
    let payload: Vec<u8> = (0..(RECV_WINDOW_BYTES + 64 * 1024))
        .map(|i| (i * 29) as u8)
        .collect();
    let got = run_simulated_transfer(
        &payload,
        1,
        100,
        NetConfig {
            seed: 0x1111_2222_3333_4444,
            loss_pct: 2,
            dup_pct: 2,
            min_delay_us: 2_000,
            max_delay_us: 10_000,
            clock_offset_b: 0,
            clock_jump_at_us: None,
            clock_jump_delta: 0,
        },
        true,
    );

    assert_eq!(got, payload);
}

#[test]
fn simultaneous_close_reset_and_silence_behave_cleanly() {
    let mut now = 1_000_000_u64;

    let mut a = Connection::initiate(400, 1, now);

    let syn = a.poll_transmit().expect("syn");
    let mut b = Connection::accept(&syn, 10, now);

    let syn_ack = b.poll_transmit().expect("syn_ack");

    a.on_packet(&syn_ack, now + 5_000);
    a.write(b"ping", now + 6_000);

    let data = a.poll_transmit().expect("data");

    b.on_packet(&data, now + 10_000);

    let ack = b.poll_transmit().expect("ack");

    a.on_packet(&ack, now + 15_000);

    assert_eq!(a.phase(), Phase::Connected);
    assert_eq!(b.phase(), Phase::Connected);

    now += 20_000;
    a.close(now);
    b.close(now);

    let fin_a = a.poll_transmit().expect("fin_a");
    let fin_b = b.poll_transmit().expect("fin_b");

    a.on_packet(&fin_b, now + 5_000);
    b.on_packet(&fin_a, now + 5_000);

    while let Some(pkt) = a.poll_transmit() {
        b.on_packet(&pkt, now + 10_000);
    }

    while let Some(pkt) = b.poll_transmit() {
        a.on_packet(&pkt, now + 10_000);
    }

    assert_eq!(a.phase(), Phase::Closed);
    assert_eq!(b.phase(), Phase::Closed);

    let mut c = Connection::initiate(500, 1, 1_000_000);

    let syn = c.poll_transmit().expect("syn");
    let mut d = Connection::accept(&syn, 20, 1_000_000);

    let syn_ack = d.poll_transmit().expect("syn_ack");

    c.on_packet(&syn_ack, 1_005_000);

    let wrong_reset = Packet {
        kind: Kind::Reset,
        connection_id: 9999,
        timestamp_us: 0,
        timestamp_diff_us: 0,
        wnd_size: 0,
        seq_nr: 0,
        ack_nr: 0,
        sack: Vec::new(),
        payload: Vec::new(),
    };

    c.on_packet(&wrong_reset, 1_010_000);

    assert_eq!(c.phase(), Phase::Connected);

    d.reset(1_015_000);

    let rst = d.poll_transmit().expect("rst");

    c.on_packet(&rst, 1_020_000);

    assert_eq!(c.phase(), Phase::Reset);

    let mut silent = Connection::initiate(600, 1, 1_000_000);

    let _ = silent.poll_transmit();

    while let Some(deadline) = silent.next_timeout_us() {
        silent.handle_timeout(deadline);

        while silent.poll_transmit().is_some() {}
    }

    assert_eq!(silent.phase(), Phase::Reset);
}

#[test]
fn ledbat_fills_empty_bottleneck_and_yields_when_another_flow_fills_the_queue() {
    let link_bytes_per_sec = 250_000_u64;
    let prop_delay_us = 10_000_u64;
    let mut now = 1_000_000_u64;

    let mut a = Connection::initiate(700, 1, now);

    let syn = a.poll_transmit().expect("syn");
    let mut b = Connection::accept(&syn, 100, now + prop_delay_us);

    let syn_ack = b.poll_transmit().expect("syn_ack");

    now += 2 * prop_delay_us;
    a.on_packet(&syn_ack, now);

    let mut queue_free_at = now;
    let mut wire = BinaryHeap::<InFlightWire>::new();
    let mut order = 0_u64;
    let filler = vec![0xab; 16 * 1024];

    let empty_start = now + 2_000_000;
    let empty_end = empty_start + 3_000_000;
    let competing_start = empty_end;
    let competing_end = competing_start + 3_000_000;

    let mut empty_bytes = 0_usize;
    let mut competing_bytes = 0_usize;
    let mut cwnd_empty_max = 0_usize;
    let mut cwnd_competing_min = usize::MAX;
    let mut scratch = [0_u8; 4096];

    while now < competing_end {
        if a.send_capacity() > 0 {
            a.write(&filler, now);
        }

        while let Some(pkt) = a.poll_transmit() {
            let bytes = pkt.encode();
            let tx_us = (bytes.len() as u64 * 1_000_000) / link_bytes_per_sec;
            let extra_queue = if now >= competing_start { 160_000 } else { 0 };
            let start_tx = queue_free_at.max(now);

            queue_free_at = start_tx + tx_us;

            let deliver_at = queue_free_at + prop_delay_us + extra_queue;

            order += 1;
            wire.push(InFlightWire {
                deliver_at,
                order,
                to_b: true,
                bytes,
            });
        }

        while let Some(pkt) = b.poll_transmit() {
            let bytes = pkt.encode();

            order += 1;
            wire.push(InFlightWire {
                deliver_at: now + prop_delay_us,
                order,
                to_b: false,
                bytes,
            });
        }

        let next_wire = wire.peek().map(|item| item.deliver_at);
        let next_a = a.next_timeout_us();

        let next_t = [next_wire, next_a]
            .into_iter()
            .flatten()
            .filter(|&t| t >= now)
            .min()
            .unwrap_or(competing_end);

        now = next_t.min(competing_end);

        while wire.peek().is_some_and(|item| item.deliver_at <= now) {
            let item = wire.pop().expect("item");
            let pkt = Packet::decode(&item.bytes).expect("pkt");

            if item.to_b {
                b.on_packet(&pkt, now);

                loop {
                    let n = b.read(&mut scratch, now);

                    if n == 0 {
                        break;
                    }

                    if now >= empty_start && now < empty_end {
                        empty_bytes += n;
                    } else if now >= competing_start && now < competing_end {
                        competing_bytes += n;
                    }
                }
            } else {
                a.on_packet(&pkt, now);

                if now >= empty_start && now < empty_end {
                    cwnd_empty_max = cwnd_empty_max.max(a.cwnd());
                } else if now >= competing_start + 1_000_000 && now < competing_end {
                    cwnd_competing_min = cwnd_competing_min.min(a.cwnd());
                }
            }
        }

        if a.next_timeout_us().is_some_and(|t| now >= t) {
            a.handle_timeout(now);
        }
    }

    let capacity_in_window = (link_bytes_per_sec * 3) as usize;
    let utilization = empty_bytes as f64 / capacity_in_window as f64;

    assert!(
        utilization >= 0.80,
        "empty bottleneck utilization was {:.1}% ({empty_bytes}/{capacity_in_window})",
        utilization * 100.0
    );
    assert!(
        cwnd_competing_min < cwnd_empty_max / 2,
        "LEDBAT did not yield: empty max cwnd={cwnd_empty_max}, competing min cwnd={cwnd_competing_min}"
    );
    assert!(
        competing_bytes < empty_bytes / 2,
        "LEDBAT throughput did not yield: empty={empty_bytes}, competing={competing_bytes}"
    );
}

#[test]
fn hostile_packets_never_panic_grow_unbounded_or_amplify() {
    let valid_syn = Packet {
        kind: Kind::Syn,
        connection_id: 42,
        timestamp_us: 1,
        timestamp_diff_us: 0,
        wnd_size: 65_535,
        seq_nr: 1,
        ack_nr: 0,
        sack: Vec::new(),
        payload: Vec::new(),
    }
    .encode();

    let mut wrong_version = valid_syn.clone();

    wrong_version[0] = (4 << 4) | 2;

    let mut unknown_kind = valid_syn.clone();

    unknown_kind[0] = (7 << 4) | VERSION;

    let mut truncated_ext = valid_syn.clone();

    truncated_ext[1] = 1;
    truncated_ext.push(0);

    let mut bad_sack_len = valid_syn.clone();

    bad_sack_len[1] = 1;
    bad_sack_len.extend_from_slice(&[0, 3, 1, 2, 3]);

    let mut zero_sack = valid_syn.clone();

    zero_sack[1] = 1;
    zero_sack.extend_from_slice(&[0, 0]);

    let mut huge_ext_chain = valid_syn.clone();

    huge_ext_chain[1] = 2;

    for _ in 0..10 {
        huge_ext_chain.extend_from_slice(&[2, 0]);
    }

    let mut empty_data = valid_syn.clone();

    empty_data[0] = VERSION;

    let mut syn_with_payload = valid_syn.clone();

    syn_with_payload.extend_from_slice(b"extra");

    let oversized = vec![0x01; MAX_PACKET_SIZE + 1];

    let table: &[(&[u8], PacketError)] = &[
        (&[], PacketError::TooShort),
        (&[0x41; 19], PacketError::TooShort),
        (&oversized, PacketError::TooLong),
        (&wrong_version, PacketError::UnsupportedVersion(2)),
        (&unknown_kind, PacketError::UnknownKind(7)),
        (&truncated_ext, PacketError::TruncatedExtension),
        (&bad_sack_len, PacketError::MalformedSack),
        (&zero_sack, PacketError::MalformedSack),
        (&huge_ext_chain, PacketError::TooManyExtensions),
        (&empty_data, PacketError::EmptyData),
        (&syn_with_payload, PacketError::UnexpectedPayload),
    ];

    for (raw, expected) in table {
        assert_eq!(Packet::decode(raw), Err(*expected));
    }

    let mut dispatcher = Dispatcher::new();
    let stranger = SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 9999));

    for (raw, _) in table {
        let replies = dispatcher.on_datagram(raw, stranger, 1_000_000);

        assert!(replies.is_empty());
    }

    for i in 0..200_u16 {
        let from = SocketAddr::from((
            Ipv4Addr::new(10, 1, (i / 250) as u8, (i % 250) as u8 + 1),
            1000 + i,
        ));
        let syn = Packet {
            kind: Kind::Syn,
            connection_id: i,
            timestamp_us: 1,
            timestamp_diff_us: 0,
            wnd_size: 65_535,
            seq_nr: 1,
            ack_nr: 0,
            sack: Vec::new(),
            payload: Vec::new(),
        }
        .encode();

        let replies = dispatcher.on_datagram(&syn, from, 1_000_000);
        let reply_bytes: usize = replies.iter().map(|(_, bytes)| bytes.len()).sum();

        assert!(reply_bytes <= syn.len());
    }

    assert!(dispatcher.half_open_count() <= MOST_HALF_OPEN);
    assert!(dispatcher.connection_count() <= MOST_CONNECTIONS);

    let mut per_ip_disp = Dispatcher::new();
    let flooder = SocketAddr::from((Ipv4Addr::new(10, 2, 0, 5), 5555));

    for i in 0..20_u16 {
        let syn = Packet {
            kind: Kind::Syn,
            connection_id: i,
            timestamp_us: 1,
            timestamp_diff_us: 0,
            wnd_size: 65_535,
            seq_nr: 1,
            ack_nr: 0,
            sack: Vec::new(),
            payload: Vec::new(),
        }
        .encode();
        let _ = per_ip_disp.on_datagram(&syn, flooder, 1_000_000);
    }

    assert_eq!(per_ip_disp.half_open_count(), MOST_HALF_OPEN_PER_ADDR);

    let spoofed_rst = Packet {
        kind: Kind::Reset,
        connection_id: 0,
        timestamp_us: 1,
        timestamp_diff_us: 0,
        wnd_size: 0,
        seq_nr: 0,
        ack_nr: 0,
        sack: Vec::new(),
        payload: Vec::new(),
    }
    .encode();
    let other_addr = SocketAddr::from((Ipv4Addr::new(10, 9, 9, 9), 5555));

    assert!(
        per_ip_disp
            .on_datagram(&spoofed_rst, other_addr, 1_000_100)
            .is_empty()
    );
    assert_eq!(per_ip_disp.half_open_count(), MOST_HALF_OPEN_PER_ADDR);

    let guessed_state = Packet {
        kind: Kind::State,
        connection_id: 12345,
        timestamp_us: 1,
        timestamp_diff_us: 0,
        wnd_size: 65_535,
        seq_nr: 1,
        ack_nr: 1,
        sack: Vec::new(),
        payload: Vec::new(),
    }
    .encode();

    assert!(
        per_ip_disp
            .on_datagram(&guessed_state, other_addr, 1_000_200)
            .is_empty()
    );
}

fn packet_of(kind: Kind, connection_id: u16, seq_nr: u16, ack_nr: u16) -> Packet {
    Packet {
        kind,
        connection_id,
        timestamp_us: 1,
        timestamp_diff_us: 0,
        wnd_size: 1 << 20,
        seq_nr,
        ack_nr,
        sack: Vec::new(),
        payload: Vec::new(),
    }
}

#[test]
fn a_lost_packet_is_sent_again_and_slows_down_only_once_a_round_trip() {
    const ROUND_TRIP: u64 = 100_000;
    const GROWN: usize = 40;

    let mut now = 1_000_000;

    let mut a = Connection::initiate(700, 1, now);

    a.poll_transmit().expect("syn");
    now += ROUND_TRIP;
    a.on_packet(&packet_of(Kind::State, 700, 10, 1), now);

    for _ in 0..GROWN {
        a.write(&vec![0; PACKET_PAYLOAD * 64], now);

        let last = std::iter::from_fn(|| a.poll_transmit())
            .filter(|packet| packet.kind == Kind::Data)
            .last()
            .expect("data")
            .seq_nr;

        now += ROUND_TRIP;

        let mut all_arrived = packet_of(Kind::State, 700, 10, last);

        all_arrived.timestamp_diff_us = 50_000;
        a.on_packet(&all_arrived, now);
    }

    a.write(&vec![0; PACKET_PAYLOAD * 64], now);

    let flight: Vec<u16> = std::iter::from_fn(|| a.poll_transmit())
        .filter(|packet| packet.kind == Kind::Data)
        .map(|packet| packet.seq_nr)
        .collect();
    let lost = flight[0];
    let before = a.cwnd();

    assert!(flight.len() > 12);

    let mut sent_again = 0;

    for arrived in 1..=12_u16 {
        let mut heard = packet_of(Kind::State, 700, 10, lost.wrapping_sub(1));
        let bits = (1_u32 << arrived) - 1;

        heard.sack = bits.to_le_bytes().to_vec();
        now += 1_000;
        a.on_packet(&heard, now);

        sent_again += std::iter::from_fn(|| a.poll_transmit())
            .filter(|packet| packet.kind == Kind::Data && packet.seq_nr == lost)
            .count();
    }

    assert_eq!(sent_again, 1);
    assert!(a.cwnd() >= before / 2, "{} of {before}", a.cwnd());
}

#[test]
fn a_closed_stream_is_not_kept_by_a_stranger_who_goes_on_talking() {
    let mut dispatcher = Dispatcher::new();
    let stranger = SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 9999));
    let start = 1_000_000;
    let talk = packet_of(Kind::State, 43, 2, 0).encode();

    dispatcher.on_datagram(&packet_of(Kind::Syn, 42, 1, 0).encode(), stranger, start);
    dispatcher.on_datagram(&talk, stranger, start);
    dispatcher.release((stranger, 43), start);

    for second in 1..LINGER_US / 1_000_000 {
        let now = start + second * 1_000_000;
        let ours = dispatcher.tick(now);
        let acked = ours
            .iter()
            .filter_map(|(_, bytes)| Packet::decode(bytes).ok())
            .map(|packet| packet.seq_nr)
            .max()
            .unwrap_or(0);

        dispatcher.on_datagram(
            &packet_of(Kind::State, 43, 2, acked).encode(),
            stranger,
            now,
        );
    }

    assert_eq!(dispatcher.connection_count(), 1);

    dispatcher.tick(start + LINGER_US);

    assert_eq!(dispatcher.connection_count(), 0);
}

#[test]
fn an_attempt_given_up_early_leaves_nothing_behind() {
    let crew = Arc::new(smol::Executor::new());
    let silent = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("socket");
    let address = silent.local_addr().expect("address");

    smol::block_on(crew.run(async {
        let utp = Utp::start(&crew, &Ports::open(&crew, 0, false)).expect("utp");

        for _ in 0..8 {
            let attempt = crew.spawn({
                let utp = utp.clone();

                async move { utp.connect(address).await.map(|_| ()) }
            });

            smol::Timer::after(Duration::from_millis(5)).await;

            assert_eq!(utp.connection_count(), 1);

            attempt.cancel().await;

            assert_eq!(utp.connection_count(), 0);
        }
    }));
}

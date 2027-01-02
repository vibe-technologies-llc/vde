use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6},
    sync::Arc,
    time::Instant,
};

use smol::Executor;

use super::{
    Dht, nodes_of, nodes6_of, split_host_port,
    table::{
        BUCKET, Family, MOST_PER_HOST_IN_BUCKET, MOST_PER_HOST_IN_TABLE, MOST_PER_HOST_SHARED,
        MOST_QUERIES_PER_MINUTE, Table, is_usable,
    },
};
use crate::{
    Proxies, Trust,
    http::{Client, Crew, ProxyTable},
    torrent::{
        bencode::{Value, Writer},
        crowd::{Crowd, compact, compact_of_six},
        datagrams::{Ports, open_v6_on},
        metainfo::InfoHash,
    },
};

struct Yard {
    crew: Crew,
    client: Arc<Client>,
}

impl Yard {
    fn new() -> Self {
        let crew: Crew = Arc::new(Executor::new());
        let client = Client::new(crew.clone(), Trust::System, ProxyTable::new(&Proxies::None));

        Self { crew, client }
    }

    fn run<T>(&self, future: impl std::future::Future<Output = T>) -> T {
        smol::block_on(self.crew.run(future))
    }

    fn start(&self, port: u16, meeting_points: Vec<String>, allow_v6: bool) -> Arc<Dht> {
        Dht::start(
            &self.crew,
            self.client.clone(),
            &Ports::open(&self.crew, port, allow_v6),
            meeting_points,
        )
        .expect("a dht node")
    }
}

fn port_of(dht: &Dht, family: Family) -> u16 {
    dht.socket(family)
        .expect("a socket")
        .get_ref()
        .local_addr()
        .expect("an address")
        .port()
}

fn query_bytes(name: &str, transaction: &[u8], arguments: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut writer = Writer::default();

    writer.table().text("a").table();
    arguments(&mut writer);
    writer
        .end()
        .text("q")
        .text(name)
        .text("t")
        .bytes(transaction)
        .text("y")
        .text("q")
        .end();
    writer.0
}

#[test]
fn host_and_port_split_handles_both_families() {
    assert_eq!(split_host_port("127.0.0.1:6881"), Some(("127.0.0.1", 6881)));
    assert_eq!(split_host_port("[::1]:6881"), Some(("::1", 6881)));
    assert_eq!(
        split_host_port("router.bittorrent.com:6881"),
        Some(("router.bittorrent.com", 6881))
    );
    assert_eq!(split_host_port("::1:6881"), None);
    assert_eq!(split_host_port("[]:6881"), None);
    assert_eq!(split_host_port("127.0.0.1"), None);
}

#[test]
fn only_usable_addresses_are_accepted() {
    assert!(is_usable(SocketAddr::from((Ipv4Addr::LOCALHOST, 6881))));
    assert!(is_usable(SocketAddr::from(([198, 51, 100, 1], 6881))));
    assert!(is_usable(SocketAddr::from((Ipv6Addr::LOCALHOST, 6881))));
    assert!(is_usable(SocketAddr::from((
        "2001:db8::1".parse::<Ipv6Addr>().expect("v6"),
        6881
    ))));
    assert!(is_usable(SocketAddr::from((
        "fd00::1".parse::<Ipv6Addr>().expect("ula"),
        6881
    ))));

    assert!(!is_usable(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))));
    assert!(!is_usable(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 6881))));
    assert!(!is_usable(SocketAddr::from(([224, 0, 0, 1], 6881))));
    assert!(!is_usable(SocketAddr::from(([169, 254, 1, 1], 6881))));
    assert!(!is_usable(SocketAddr::from((Ipv6Addr::LOCALHOST, 0))));
    assert!(!is_usable(SocketAddr::from((Ipv6Addr::UNSPECIFIED, 6881))));
    assert!(!is_usable(SocketAddr::from((
        "::ffff:127.0.0.1".parse::<Ipv6Addr>().expect("mapped"),
        6881
    ))));
    assert!(!is_usable(SocketAddr::from((
        "fe80::1".parse::<Ipv6Addr>().expect("link local"),
        6881
    ))));
    assert!(!is_usable(SocketAddr::from((
        "ff02::1".parse::<Ipv6Addr>().expect("multicast"),
        6881
    ))));
}

#[test]
fn ipv6_socket_uses_same_port_and_is_v6_only() {
    let yard = Yard::new();
    let dht = yard.start(0, Vec::new(), true);
    let v4_port = port_of(&dht, Family::V4);
    let v6_port = port_of(&dht, Family::V6);

    assert_eq!(v4_port, v6_port);

    let v6_socket = dht.socket(Family::V6).expect("v6 socket").get_ref();

    assert_eq!(
        rustix::net::sockopt::ipv6_v6only(v6_socket).ok(),
        Some(true)
    );
}

#[test]
fn a_peer_is_found_over_ipv6_alone() {
    let yard = Yard::new();

    yard.run(async {
        let info_hash: InfoHash = [0x42; 20];
        let seed = yard.start(0, Vec::new(), true);
        let seed_v6 = format!("[::1]:{}", port_of(&seed, Family::V6));
        let middle = yard.start(0, vec![seed_v6.clone()], true);
        let middle_v6 = format!("[::1]:{}", port_of(&middle, Family::V6));

        let sharer = yard.start(0, vec![seed_v6, middle_v6.clone()], true);
        let seeker = yard.start(0, vec![middle_v6], true);

        sharer
            .find(&yard.crew, info_hash, &Crowd::default(), Some(51234))
            .await;

        let crowd = Crowd::default();

        seeker.find(&yard.crew, info_hash, &crowd, None).await;

        let found = crowd.next(Instant::now());

        assert_eq!(found, Some(SocketAddr::from((Ipv6Addr::LOCALHOST, 51234))));
        assert_eq!(crowd.next(Instant::now()), None);
    });
}

#[test]
fn peers_are_found_over_both_families_at_once() {
    let yard = Yard::new();

    yard.run(async {
        let info_hash: InfoHash = [0x77; 20];
        let hub = yard.start(0, Vec::new(), true);
        let hub_v4 = format!("127.0.0.1:{}", port_of(&hub, Family::V4));
        let hub_v6 = format!("[::1]:{}", port_of(&hub, Family::V6));
        let sharer_v4 = yard.start(0, vec![hub_v4.clone()], true);
        let sharer_v6 = yard.start(0, vec![hub_v6.clone()], true);

        let seeker = yard.start(0, vec![hub_v4, hub_v6], true);

        sharer_v4
            .find(&yard.crew, info_hash, &Crowd::default(), Some(51114))
            .await;
        sharer_v6
            .find(&yard.crew, info_hash, &Crowd::default(), Some(51116))
            .await;

        let crowd = Crowd::default();

        seeker.find(&yard.crew, info_hash, &crowd, None).await;

        let mut found = Vec::new();
        let now = Instant::now();

        while let Some(address) = crowd.next(now) {
            found.push(address);
        }

        assert!(found.contains(&SocketAddr::from((Ipv4Addr::LOCALHOST, 51114))));
        assert!(found.contains(&SocketAddr::from((Ipv6Addr::LOCALHOST, 51116))));
    });
}

#[test]
fn want_is_answered_with_n4_n6_both_and_none() {
    let yard = Yard::new();
    let dht = yard.start(0, Vec::new(), true);
    let peer_v4 = SocketAddr::from((Ipv4Addr::LOCALHOST, 40004));
    let peer_v6 = SocketAddr::from((Ipv6Addr::LOCALHOST, 40006));
    let from_v4 = SocketAddr::from((Ipv4Addr::LOCALHOST, 41004));
    let from_v6 = SocketAddr::from((Ipv6Addr::LOCALHOST, 41006));
    let asker = [0x11; 20];
    let target = [0x22; 20];

    dht.know([0xaa; 20], peer_v4);
    dht.know([0xbb; 20], peer_v6);

    let ask = |family: Family, from: SocketAddr, wants: Option<&[&str]>| {
        let packet = query_bytes("find_node", b"ab", |writer| {
            writer
                .text("id")
                .bytes(&asker)
                .text("target")
                .bytes(&target);

            if let Some(wants) = wants {
                writer.text("want").list();

                for want in wants {
                    writer.text(want);
                }

                writer.end();
            }
        });
        let parsed = Value::read(&packet).expect("a query");

        dht.answer(family, &parsed, b"ab", from).expect("an answer")
    };

    let only_v4 = ask(Family::V6, from_v6, Some(&["n4"]));
    let parsed = Value::read(&only_v4).expect("reply");
    let reply = parsed.get("r").expect("r");

    assert_eq!(
        parsed.get("ip").and_then(Value::bytes),
        Some(compact_of_six(from_v6).expect("v6").as_slice())
    );
    assert!(reply.get("nodes").is_some());
    assert!(reply.get("nodes6").is_none());
    assert_eq!(
        nodes_of(reply.get("nodes").and_then(Value::bytes).expect("nodes")),
        vec![([0xaa; 20], peer_v4)]
    );

    let only_v6 = ask(Family::V4, from_v4, Some(&["n6"]));
    let parsed = Value::read(&only_v6).expect("reply");
    let reply = parsed.get("r").expect("r");

    assert_eq!(
        parsed.get("ip").and_then(Value::bytes),
        Some(compact(from_v4).expect("v4").as_slice())
    );
    assert!(reply.get("nodes").is_none());
    assert!(reply.get("nodes6").is_some());
    assert!(
        nodes6_of(reply.get("nodes6").and_then(Value::bytes).expect("nodes6"))
            .contains(&([0xbb; 20], peer_v6))
    );

    let both = ask(Family::V6, from_v6, Some(&["n4", "n6"]));
    let parsed = Value::read(&both).expect("reply");
    let reply = parsed.get("r").expect("r");

    assert!(reply.get("nodes").is_some());
    assert!(reply.get("nodes6").is_some());

    let default_v6 = ask(Family::V6, from_v6, None);
    let parsed = Value::read(&default_v6).expect("reply");
    let reply = parsed.get("r").expect("r");

    assert!(reply.get("nodes").is_none());
    assert!(reply.get("nodes6").is_some());

    let default_v4 = ask(Family::V4, from_v4, None);
    let parsed = Value::read(&default_v4).expect("reply");
    let reply = parsed.get("r").expect("r");

    assert!(reply.get("nodes").is_some());
    assert!(reply.get("nodes6").is_none());

    let empty = ask(Family::V6, from_v6, Some(&[]));
    let parsed = Value::read(&empty).expect("reply");
    let reply = parsed.get("r").expect("r");

    assert!(reply.get("nodes").is_none());
    assert!(reply.get("nodes6").is_none());
}

#[test]
fn broken_nodes6_does_no_harm() {
    let yard = Yard::new();

    assert!(nodes6_of(&[0; 37]).is_empty());
    assert!(nodes6_of(&[0; 39]).is_empty());

    let mut mixed = Vec::new();
    let mapped = SocketAddr::from((
        "::ffff:127.0.0.1".parse::<Ipv6Addr>().expect("mapped"),
        6881,
    ));
    let zero_port = SocketAddr::from((Ipv6Addr::LOCALHOST, 0));
    let link_local = SocketAddr::from(("fe80::1".parse::<Ipv6Addr>().expect("ll"), 6881));
    let good = SocketAddr::from((Ipv6Addr::LOCALHOST, 6889));

    for (tag, address) in [
        (1_u8, mapped),
        (2_u8, zero_port),
        (3_u8, link_local),
        (4_u8, good),
    ] {
        mixed.extend_from_slice(&[tag; 20]);
        mixed.extend_from_slice(&compact_of_six(address).expect("18 bytes"));
    }

    assert_eq!(nodes6_of(&mixed), vec![([4; 20], good)]);

    yard.run(async {
        let liar = open_v6_on(0).expect("v6 socket");
        let liar_port = liar.get_ref().local_addr().expect("addr").port();
        let bad_payload = mixed.clone();
        let truncated_payload = vec![0xaa; 37];

        yard.crew
            .spawn(async move {
                let mut room = vec![0; 4096];

                for round in 0..2 {
                    let Ok((length, from)) = liar.recv_from(&mut room).await else {
                        break;
                    };
                    let Some((value, _)) = Value::read_first(&room[..length]) else {
                        continue;
                    };
                    let Some(number) = value.get("t").and_then(Value::bytes) else {
                        continue;
                    };
                    let nodes6 = if round == 0 {
                        &truncated_payload
                    } else {
                        &bad_payload
                    };
                    let mut writer = Writer::default();

                    writer
                        .table()
                        .text("r")
                        .table()
                        .text("id")
                        .bytes(&[0x55; 20])
                        .text("nodes6")
                        .bytes(nodes6)
                        .end()
                        .text("t")
                        .bytes(number)
                        .text("y")
                        .text("r")
                        .end();

                    let _ = liar.send_to(&writer.0, from).await;
                }
            })
            .detach();

        let seeker = yard.start(0, vec![format!("[::1]:{liar_port}")], true);
        let liar_address = SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, liar_port, 0, 0));

        let first = seeker
            .ask(Family::V6, liar_address, [0x99; 20], false)
            .await
            .expect("first reply");
        let second = seeker
            .ask(Family::V6, liar_address, [0x99; 20], false)
            .await
            .expect("second reply");

        assert!(first.nodes.is_empty());
        assert_eq!(second.nodes, vec![([4; 20], good)]);
    });
}

#[test]
fn token_of_another_address_is_refused() {
    let yard = Yard::new();
    let dht = yard.start(0, Vec::new(), true);
    let info_hash: InfoHash = [0x33; 20];
    let first = SocketAddr::from(("2001:db8:1:2::1".parse::<Ipv6Addr>().expect("v6"), 50001));
    let second = SocketAddr::from(("2001:db8:1:2::2".parse::<Ipv6Addr>().expect("v6"), 50002));

    let get_peers = query_bytes("get_peers", b"t1", |writer| {
        writer
            .text("id")
            .bytes(&[0x10; 20])
            .text("info_hash")
            .bytes(&info_hash);
    });
    let reply = dht
        .answer(
            Family::V6,
            &Value::read(&get_peers).expect("query"),
            b"t1",
            first,
        )
        .expect("reply");
    let token = Value::read(&reply)
        .expect("value")
        .get("r")
        .and_then(|r| r.get("token"))
        .and_then(Value::bytes)
        .expect("token")
        .to_vec();

    let announce = query_bytes("announce_peer", b"t2", |writer| {
        writer
            .text("id")
            .bytes(&[0x11; 20])
            .text("info_hash")
            .bytes(&info_hash)
            .text("port")
            .number(51234)
            .text("token")
            .bytes(&token);
    });
    let parsed_announce = Value::read(&announce).expect("announce");

    assert!(
        dht.answer(Family::V6, &parsed_announce, b"t2", second)
            .is_none()
    );
    assert!(dht.people_sharing(Family::V6, info_hash).is_empty());

    assert!(
        dht.answer(Family::V6, &parsed_announce, b"t2", first)
            .is_some()
    );
    assert_eq!(
        dht.people_sharing(Family::V6, info_hash),
        vec![SocketAddr::new(first.ip(), 51234)]
    );
}

#[test]
fn a_flooding_slash_64_does_not_fill_table_or_shared_store() {
    let own = [0_u8; 20];
    let mut table = Table::new(Family::V6, 1);
    let info_hash: InfoHash = [0x88; 20];

    for index in 1_u16..=40 {
        let mut id = [0_u8; 20];

        id[0] = 0x80;
        id[18..20].copy_from_slice(&index.to_be_bytes());

        let ip = Ipv6Addr::new(0x2001, 0x0db8, 0x0001, 0x0002, 0, 0, 0, index);

        table.know(&own, id, SocketAddr::from((ip, 6881)));
        table.shares(info_hash, SocketAddr::from((ip, 6881)));
    }

    assert!(table.buckets[0].len() <= MOST_PER_HOST_IN_BUCKET);
    assert!(table.buckets[0].len() < BUCKET);
    assert!(table.size() <= MOST_PER_HOST_IN_TABLE);
    assert_eq!(table.people_sharing(info_hash).len(), MOST_PER_HOST_SHARED);

    for index in 1_u16..=40 {
        let mut id = [0_u8; 20];

        id[1] = index as u8;
        id[18..20].copy_from_slice(&index.to_be_bytes());

        let ip = Ipv6Addr::new(0x2001, 0x0db8, 0x0001, 0x0002, 0, 0, 1, index);

        table.know(&own, id, SocketAddr::from((ip, 6881)));
    }

    assert_eq!(table.size(), MOST_PER_HOST_IN_TABLE);

    let other_ip = Ipv6Addr::new(0x2001, 0x0db8, 0x0009, 0x0009, 0, 0, 0, 1);
    let mut other_id = [0_u8; 20];

    other_id[0] = 0x80;
    other_id[19] = 0xff;
    table.know(&own, other_id, SocketAddr::from((other_ip, 6881)));
    table.shares(info_hash, SocketAddr::from((other_ip, 6881)));

    assert_eq!(table.size(), MOST_PER_HOST_IN_TABLE + 1);
    assert_eq!(
        table.people_sharing(info_hash).len(),
        MOST_PER_HOST_SHARED + 1
    );

    let now = Instant::now();
    let mut allowed = 0;

    for index in 1_u16..=(MOST_QUERIES_PER_MINUTE as u16 + 30) {
        let ip = Ipv6Addr::new(0x2001, 0x0db8, 0x0001, 0x0002, 0, 0, 2, index);

        if table.allow_query(SocketAddr::from((ip, 6881)), now) {
            allowed += 1;
        }
    }

    assert_eq!(allowed, MOST_QUERIES_PER_MINUTE);
    assert!(table.allow_query(SocketAddr::from((other_ip, 6881)), now));
}

#[test]
fn read_only_query_does_not_add_sender_to_ipv6_table() {
    let yard = Yard::new();
    let dht = yard.start(0, Vec::new(), true);
    let from = SocketAddr::from((Ipv6Addr::LOCALHOST, 52000));
    let mut writer = Writer::default();

    writer
        .table()
        .text("a")
        .table()
        .text("id")
        .bytes(&[0x44; 20])
        .end()
        .text("q")
        .text("ping")
        .text("ro")
        .number(1)
        .text("t")
        .bytes(b"ro")
        .text("y")
        .text("q")
        .end();

    let parsed = Value::read(&writer.0).expect("query");

    assert!(dht.answer(Family::V6, &parsed, b"ro", from).is_some());
    assert_eq!(dht.size(Family::V6), 0);
}

#[test]
fn without_ipv6_ipv4_still_finds_peers() {
    let yard = Yard::new();

    yard.run(async {
        let info_hash: InfoHash = [0x5a; 20];
        let hub = yard.start(0, Vec::new(), false);

        assert!(hub.socket(Family::V6).is_none());

        let hub_v4 = format!("127.0.0.1:{}", port_of(&hub, Family::V4));
        let sharer = yard.start(0, vec![hub_v4.clone()], false);
        let seeker = yard.start(0, vec![hub_v4], false);

        assert!(sharer.socket(Family::V6).is_none());
        assert!(seeker.socket(Family::V6).is_none());

        sharer
            .find(&yard.crew, info_hash, &Crowd::default(), Some(51444))
            .await;

        let crowd = Crowd::default();

        seeker.find(&yard.crew, info_hash, &crowd, None).await;

        assert_eq!(
            crowd.next(Instant::now()),
            Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 51444)))
        );
    });
}

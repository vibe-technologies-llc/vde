use std::{
    net::{Ipv4Addr, Ipv6Addr, TcpListener, UdpSocket},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use sha1::{Digest, Sha1};
use vde_fetching::{Event, Leftover, Limits, Order, Priority, Source, Start, State, Via};

use crate::world::{Reply, Site, World, assert_same, noise};

const MIB: usize = 1024 * 1024;
const PIECE: usize = 256 * 1024;

pub fn push_bytes(onto: &mut Vec<u8>, bytes: &[u8]) {
    onto.extend_from_slice(format!("{}:", bytes.len()).as_bytes());
    onto.extend_from_slice(bytes);
}

fn torrent(files: &[(&str, &[u8])], tracker: Option<&Site>) -> Vec<u8> {
    let content: Vec<u8> = files
        .iter()
        .flat_map(|(_, bytes)| bytes.iter().copied())
        .collect();
    let hashes: Vec<u8> = content
        .chunks(PIECE)
        .flat_map(|piece| <[u8; 20]>::from(Sha1::digest(piece)))
        .collect();
    let mut all = b"d".to_vec();

    if let Some(tracker) = tracker {
        all.extend_from_slice(b"8:announce");
        push_bytes(
            &mut all,
            format!("http://{}/announce", tracker.address).as_bytes(),
        );
    }

    all.extend_from_slice(b"4:infod5:filesl");

    for (path, content) in files {
        all.extend_from_slice(format!("d6:lengthi{}e4:pathl", content.len()).as_bytes());

        for step in path.split('/') {
            push_bytes(&mut all, step.as_bytes());
        }

        all.extend_from_slice(b"ee");
    }

    all.extend_from_slice(format!("e4:name5:Atlas12:piece lengthi{PIECE}e6:pieces").as_bytes());
    push_bytes(&mut all, &hashes);
    all.extend_from_slice(b"ee");
    all
}

fn tracker() -> Site {
    let people = Arc::new(Mutex::new(Vec::<u16>::new()));

    Site::start(move |request| {
        let port: u16 = request
            .path
            .split(['?', '&'])
            .find_map(|pair| pair.strip_prefix("port="))
            .and_then(|port| port.parse().ok())
            .expect("a port");
        let mut people = people.lock();

        if !people.contains(&port) {
            people.push(port);
        }

        let packed: Vec<u8> = people
            .iter()
            .flat_map(|port| [127, 0, 0, 1].into_iter().chain(port.to_be_bytes()))
            .collect();
        let mut body = b"d8:completei1e10:incompletei1e8:intervali60e5:peers".to_vec();

        push_bytes(&mut body, &packed);
        body.push(b'e');
        Reply::whole(Arc::new(body))
    })
}

pub fn person(limits: Limits) -> World {
    World::with(limits, |setup| {
        setup.share_with_strangers = true;
        setup.meeting_points.clear();
    })
}

pub fn sharing() -> World {
    person(Limits {
        share_until_ratio: Some(100.0),
        ..Limits::default()
    })
}

pub fn port_free_for_both() -> u16 {
    std::iter::repeat_with(|| {
        let port = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))
            .ok()?
            .local_addr()
            .ok()?
            .port();

        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).ok()?;
        TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)).ok()?;
        UdpSocket::bind((Ipv6Addr::UNSPECIFIED, port)).ok()?;

        Some(port)
    })
    .flatten()
    .next()
    .expect("a port")
}

pub fn limited(down: u64) -> World {
    person(Limits {
        down: Some(down),
        ..Limits::default()
    })
}

pub fn give(world: &World, torrent: &[u8], files: &[(&str, &[u8])]) {
    let folder = world.folder.join("give");
    let mut order = Order::new(Source::torrent(torrent).expect("a torrent"), &folder);

    order.start = Start::Paused;

    let id = world.fetcher().add(order).expect("an order");

    world.fetcher().resume(&[id]);
    world.until(id, |download| download.state == State::Downloading);
    world.fetcher().pause(&[id]);

    let journal = folder.join(".Atlas.part-journal");
    let until = Instant::now() + Duration::from_secs(5);

    while !journal.exists() {
        assert!(Instant::now() < until, "no journal was written");

        std::thread::sleep(Duration::from_millis(5));
    }

    std::fs::remove_file(journal).expect("removed");

    for (path, content) in files {
        let path = folder.join("Atlas.part").join(path);

        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, content).expect("a file");
    }

    world.fetcher().resume(&[id]);
    world.until(id, |download| download.state == State::Sharing);
}

pub fn assert_whole(world: &World, files: &[(&str, &[u8])]) {
    for (path, content) in files {
        assert_same(&world.got().join("Atlas").join(path), content);
    }
}

#[test]
fn a_torrent_goes_from_one_to_another_through_a_tracker() {
    let (maps, film) = (noise(3 * MIB + 77, 60), noise(5 * MIB, 61));

    let files: &[(&str, &[u8])] = &[
        ("Maps/north.bin", &maps),
        ("empty.txt", b""),
        ("Films/strait.mp4", &film),
    ];
    let tracker = tracker();

    let described = torrent(files, Some(&tracker));
    let first = sharing();
    let mut second = person(Limits::default());

    give(&first, &described, files);

    let id = second.add(Source::torrent(&described).expect("a torrent"));
    let path = second.finished(id);

    assert_eq!(path, second.got().join("Atlas"));

    assert_whole(&second, files);

    assert_eq!(second.names(), ["Atlas"]);

    second.until(id, |download| {
        matches!(download.state, State::Finished { .. })
    });

    let details = second.fetcher().details(id).expect("details");

    assert_eq!(details.files.len(), 3);
    assert!(details.files.iter().all(|file| file.done == file.size));
}

#[test]
fn a_magnet_link_brings_the_list_first_and_then_the_files() {
    let film = noise(4 * MIB, 62);
    let files: &[(&str, &[u8])] = &[("a.mp4", &film), ("b.txt", b"read me")];
    let tracker = tracker();

    let described = torrent(files, Some(&tracker));
    let first = sharing();
    let mut second = sharing();

    give(&first, &described, files);

    let Ok(Source::Torrent(known)) = Source::torrent(&described) else {
        panic!("a torrent");
    };
    let magnet = Source::read(&known.magnet().to_string()).expect("a magnet");
    let inquiry = second.fetcher().inspect(magnet.clone(), None);
    let found = second
        .event(|event| match event {
            Event::Inspected { inquiry: of, found } if *of == inquiry => Some(found.clone()),
            _ => None,
        })
        .expect("the list");

    assert_eq!(found.files.len(), 2);
    assert_eq!(found.size, Some(film.len() as u64 + 7));

    let id = second.add(magnet);

    second.finished(id);
    assert_whole(&second, files);
}

#[test]
fn only_the_chosen_files_are_kept() {
    let (one, two) = (noise(MIB + 5, 63), noise(2 * MIB, 64));

    let files: &[(&str, &[u8])] = &[("one.bin", &one), ("deep/two.bin", &two)];
    let tracker = tracker();

    let described = torrent(files, Some(&tracker));
    let first = sharing();
    let mut second = sharing();

    give(&first, &described, files);

    let mut order = second.order(Source::torrent(&described).expect("a torrent"));

    order.files = vec![Priority::Usual, Priority::Skip];

    let id = second.fetcher().add(order).expect("an order");
    let path = second.finished(id);

    assert_same(&path.join("one.bin"), &one);

    assert!(!path.join("deep").exists());

    let row = second.until(id, |download| download.state == State::Sharing);

    assert_eq!(row.size, Some(one.len() as u64));

    second.fetcher().remove(&[id], Leftover::Delete);

    let until = Instant::now() + Duration::from_secs(5);

    while path.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }

    assert!(!path.exists());
}

#[test]
fn a_torrent_that_was_stopped_goes_on_and_checks_what_it_cannot_be_sure_of() {
    let film = noise(20 * MIB, 65);
    let files: &[(&str, &[u8])] = &[("a.mp4", &film)];
    let tracker = tracker();

    let described = torrent(files, Some(&tracker));
    let first = sharing();
    let mut second = limited(6 * MIB as u64);

    give(&first, &described, files);

    let id = second.add(Source::torrent(&described).expect("a torrent"));

    second.until(id, |download| download.done > 6 * MIB as u64);
    second.stop();

    let journal = second.got().join(".Atlas.part-journal");

    assert!(journal.exists());

    std::fs::remove_file(journal).expect("removed");
    second.start_again();

    let row = second.until(id, |download| {
        download.state == State::Downloading && download.done > 0
    });

    assert!(row.done > 5 * MIB as u64);

    second.finished(id);
    assert_whole(&second, files);
}

#[test]
fn people_find_each_other_without_a_tracker() {
    let film = noise(2 * MIB, 66);
    let files: &[(&str, &[u8])] = &[("a.mp4", &film)];
    let described = torrent(files, None);
    let port = port_free_for_both();
    let middle = World::with(Limits::default(), |setup| {
        setup.share_with_strangers = true;
        setup.meeting_points.clear();
        setup.port = Some(port);
    });
    let wakes = middle.add(
        Source::read("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567")
            .expect("a magnet"),
    );

    middle.until(wakes, |download| download.state == State::Starting);
    std::thread::sleep(Duration::from_millis(100));

    let through = |ratio| {
        World::with(
            Limits {
                share_until_ratio: ratio,
                ..Limits::default()
            },
            |setup| {
                setup.share_with_strangers = true;
                setup.meeting_points = vec![format!("127.0.0.1:{port}")];
            },
        )
    };
    let first = through(Some(100.0));
    let mut second = through(None);

    give(&first, &described, files);
    std::thread::sleep(Duration::from_millis(500));

    let id = second.add(Source::torrent(&described).expect("a torrent"));

    second.finished(id);
    assert_whole(&second, files);
}

#[test]
fn a_torrent_is_loaded_from_a_peer_met_over_ipv6_only() {
    let film = noise(2 * MIB, 69);
    let files: &[(&str, &[u8])] = &[("a.mp4", &film)];
    let described = torrent(files, None);
    let port = port_free_for_both();
    let middle = World::with(Limits::default(), |setup| {
        setup.share_with_strangers = true;
        setup.find_local_peers = false;
        setup.meeting_points.clear();
        setup.port = Some(port);
    });
    let wakes = middle.add(
        Source::read("magnet:?xt=urn:btih:1123456789abcdef0123456789abcdef01234567")
            .expect("a magnet"),
    );

    middle.until(wakes, |download| download.state == State::Starting);
    std::thread::sleep(Duration::from_millis(100));

    let through = |ratio| {
        World::with(
            Limits {
                share_until_ratio: ratio,
                ..Limits::default()
            },
            |setup| {
                setup.share_with_strangers = true;
                setup.find_local_peers = false;
                setup.meeting_points = vec![format!("[::1]:{port}")];
            },
        )
    };
    let first = through(Some(100.0));
    let mut second = through(None);

    give(&first, &described, files);
    std::thread::sleep(Duration::from_millis(500));

    let id = second.add(Source::torrent(&described).expect("a torrent"));

    second.finished(id);
    assert_whole(&second, files);
}

#[test]
fn without_ipv6_ipv4_dht_finds_peers_as_before() {
    let film = noise(2 * MIB, 70);
    let files: &[(&str, &[u8])] = &[("a.mp4", &film)];
    let described = torrent(files, None);
    let port = port_free_for_both();
    let middle = World::with(Limits::default(), |setup| {
        setup.share_with_strangers = true;
        setup.find_local_peers = false;
        setup.disable_ipv6 = true;
        setup.meeting_points.clear();
        setup.port = Some(port);
    });
    let wakes = middle.add(
        Source::read("magnet:?xt=urn:btih:2123456789abcdef0123456789abcdef01234567")
            .expect("a magnet"),
    );

    middle.until(wakes, |download| download.state == State::Starting);
    std::thread::sleep(Duration::from_millis(100));

    let through = |ratio| {
        World::with(
            Limits {
                share_until_ratio: ratio,
                ..Limits::default()
            },
            |setup| {
                setup.share_with_strangers = true;
                setup.find_local_peers = false;
                setup.disable_ipv6 = true;
                setup.meeting_points = vec![format!("127.0.0.1:{port}")];
            },
        )
    };
    let first = through(Some(100.0));
    let mut second = through(None);

    give(&first, &described, files);
    std::thread::sleep(Duration::from_millis(500));

    let id = second.add(Source::torrent(&described).expect("a torrent"));

    second.finished(id);
    assert_whole(&second, files);
}

#[test]
fn a_giver_of_wrong_bytes_is_found_out() {
    let film = noise(3 * MIB, 67);
    let files: &[(&str, &[u8])] = &[("a.mp4", &film)];
    let tracker = tracker();

    let described = torrent(files, Some(&tracker));
    let first = sharing();
    let mut spoiled = film.to_vec();

    spoiled[MIB + 1] ^= 1;
    give(&first, &described, files);
    std::fs::write(first.folder.join("give/Atlas/a.mp4"), &spoiled).expect("spoiled");

    let second = sharing();
    let id = second.add(Source::torrent(&described).expect("a torrent"));

    second.until(id, |download| download.down > 0 || download.done > 0);
    std::thread::sleep(Duration::from_secs(2));

    let row = second.until(id, |_| true);

    assert!(row.done < film.len() as u64);
    assert_eq!(row.state, State::Downloading);
    assert!(second.got().join("Atlas.part").exists());
}

#[test]
fn details_of_a_torrent_show_people_and_its_link_is_a_magnet() {
    let film = noise(16 * MIB, 68);
    let files: &[(&str, &[u8])] = &[("a.mp4", &film)];
    let tracker = tracker();

    let described = torrent(files, Some(&tracker));
    let first = sharing();

    give(&first, &described, files);

    let second = limited(2 * MIB as u64);
    let id = second.add(Source::torrent(&described).expect("a torrent"));

    second.until(id, |download| {
        download.done > MIB as u64 && download.down > 0
    });

    let details = second.fetcher().details(id).expect("details");
    let swarm = details.swarm.expect("a swarm");

    assert!(
        details
            .source
            .to_string()
            .starts_with("magnet:?xt=urn:btih:")
    );

    let [peer] = &swarm.peers[..] else {
        panic!("{:?}", swarm.peers);
    };

    assert!(swarm.known_people >= 1);
    assert_eq!(peer.program, "Downloads");
    assert!((peer.part_held - 1.0).abs() < f32::EPSILON && peer.down > 0);
    assert_eq!(details.connections[0].via, Via::Torrent);
    assert!(details.connections[0].encrypted);
    assert!(!details.finished_parts.is_empty());
    assert!(tracker.sent.load(Ordering::Relaxed) > 0);
}

#[test]
fn a_magnet_nobody_shares_can_be_removed() {
    let world = sharing();
    let id = world.add(
        Source::read("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Nothing")
            .expect("a magnet"),
    );

    world.until(id, |download| download.state == State::Starting);
    world.fetcher().remove(&[id], Leftover::Keep);

    let until = Instant::now() + Duration::from_secs(5);

    while !world.fetcher().snapshot().downloads.is_empty() {
        assert!(Instant::now() < until);

        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(world.names().is_empty());
}

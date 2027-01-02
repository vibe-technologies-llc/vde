use std::{
    net::UdpSocket,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use sha1::{Digest, Sha1};
use vde_fetching::{Limits, Order, Source, Start, State};

use crate::world::{Reply, Site, World, assert_same, noise};

const KIB: usize = 1024;
const MIB: usize = 1024 * 1024;

fn push_bytes(onto: &mut Vec<u8>, bytes: &[u8]) {
    onto.extend_from_slice(format!("{}:", bytes.len()).as_bytes());
    onto.extend_from_slice(bytes);
}

fn single_torrent(name: &str, body: &[u8], piece: usize, web_seeds: &[String]) -> Vec<u8> {
    let hashes: Vec<u8> = body
        .chunks(piece)
        .flat_map(|chunk| <[u8; 20]>::from(Sha1::digest(chunk)))
        .collect();
    let mut all = b"d4:infod6:length".to_vec();

    all.extend_from_slice(format!("i{}e4:name", body.len()).as_bytes());
    push_bytes(&mut all, name.as_bytes());
    all.extend_from_slice(format!("12:piece lengthi{piece}e6:pieces").as_bytes());
    push_bytes(&mut all, &hashes);
    all.push(b'e');

    if !web_seeds.is_empty() {
        all.extend_from_slice(b"8:url-listl");

        for seed in web_seeds {
            push_bytes(&mut all, seed.as_bytes());
        }

        all.push(b'e');
    }

    all.push(b'e');
    all
}

fn multi_torrent(
    name: &str,
    files: &[(&str, &[u8])],
    piece: usize,
    tracker: Option<&Site>,
    web_seeds: &[String],
    private: bool,
) -> Vec<u8> {
    let content: Vec<u8> = files
        .iter()
        .flat_map(|(_, bytes)| bytes.iter().copied())
        .collect();
    let hashes: Vec<u8> = content
        .chunks(piece)
        .flat_map(|chunk| <[u8; 20]>::from(Sha1::digest(chunk)))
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

    all.extend_from_slice(b"e4:name");
    push_bytes(&mut all, name.as_bytes());
    all.extend_from_slice(format!("12:piece lengthi{piece}e6:pieces").as_bytes());
    push_bytes(&mut all, &hashes);

    if private {
        all.extend_from_slice(b"7:privatei1e");
    }

    all.push(b'e');

    if !web_seeds.is_empty() {
        all.extend_from_slice(b"8:url-listl");

        for seed in web_seeds {
            push_bytes(&mut all, seed.as_bytes());
        }

        all.push(b'e');
    }

    all.push(b'e');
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

fn give(world: &World, torrent: &[u8], name: &str, files: &[(&str, &[u8])]) {
    let folder = world.folder.join("give");
    let mut order = Order::new(Source::torrent(torrent).expect("a torrent"), &folder);

    order.start = Start::Paused;

    let id = world.fetcher().add(order).expect("an order");

    world.fetcher().resume(&[id]);
    world.until(id, |download| download.state == State::Downloading);
    world.fetcher().pause(&[id]);

    let journal = folder.join(format!(".{name}.part-journal"));
    let until = Instant::now() + Duration::from_secs(5);

    while !journal.exists() {
        assert!(Instant::now() < until, "no journal was written");

        std::thread::sleep(Duration::from_millis(5));
    }

    std::fs::remove_file(journal).expect("removed");

    for (path, content) in files {
        let path = folder.join(format!("{name}.part")).join(path);

        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, content).expect("a file");
    }

    world.fetcher().resume(&[id]);
    world.until(id, |download| download.state == State::Sharing);
}

fn free_udp_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0")
        .expect("a port")
        .local_addr()
        .expect("an address")
        .port()
}

fn local_world(group_port: u16, ratio: Option<f32>) -> World {
    World::with(
        Limits {
            share_until_ratio: ratio,
            ..Limits::default()
        },
        move |setup| {
            setup.share_with_strangers = true;
            setup.find_local_peers = true;
            setup.meeting_points.clear();
            setup.local_peers_loopback = Some(group_port);
        },
    )
}

#[test]
fn a_single_file_torrent_loads_from_a_web_seed_alone() {
    let body = noise(512 * KIB + 33, 101);
    let site = Site::start({
        let body = body.clone();

        move |request| match request.path.as_str() {
            "/direct/atlas.bin" | "/folder/My%20Atlas%20%231.bin" => {
                Reply::of(request, &body, "\"a\"")
            }

            _ => Reply::status(404),
        }
    });

    for (name, url) in [
        (
            "atlas.bin",
            format!("http://{}/direct/atlas.bin", site.address),
        ),
        (
            "My Atlas #1.bin",
            format!("http://{}/folder/", site.address),
        ),
    ] {
        let described = single_torrent(name, &body, 64 * KIB, &[url]);
        let mut world = World::new();

        let id = world.add(Source::torrent(&described).expect("a torrent"));
        let path = world.finished(id);

        assert_same(&path, &body);

        assert!(site.sent.load(Ordering::Relaxed) >= body.len() as u64);
    }
}

#[test]
fn a_multi_file_torrent_loads_across_borders_with_encoded_names_from_a_web_seed() {
    let first = noise(100 * KIB + 17, 102);
    let second = noise(200 * KIB + 29, 103);

    let files: &[(&str, &[u8])] = &[
        ("Maps & Charts/north #1?.bin", &first),
        ("empty.txt", b""),
        ("Café/south +2.bin", &second),
    ];
    let site = Site::start({
        let first = first.clone();
        let second = second.clone();

        move |request| match request.path.as_str() {
            "/pub/My%20Atlas/Maps%20%26%20Charts/north%20%231%3F.bin" => {
                Reply::of(request, &first, "\"1\"")
            }

            "/pub/My%20Atlas/Caf%C3%A9/south%20%2B2.bin" => Reply::of(request, &second, "\"2\""),
            _ => Reply::status(404),
        }
    });

    let described = multi_torrent(
        "My Atlas",
        files,
        64 * KIB,
        None,
        &[format!("http://{}/pub", site.address)],
        false,
    );
    let mut world = World::new();

    let id = world.add(Source::torrent(&described).expect("a torrent"));
    let path = world.finished(id);

    assert_same(&path.join("Maps & Charts/north #1?.bin"), &first);
    assert_same(&path.join("empty.txt"), b"");
    assert_same(&path.join("Café/south +2.bin"), &second);
}

#[test]
fn peers_and_a_web_seed_load_a_torrent_together() {
    let body = noise(4 * MIB, 104);
    let files: &[(&str, &[u8])] = &[("a.bin", &body)];
    let tracker = tracker();
    let site = Site::start({
        let body = body.clone();

        move |request| match request.path.as_str() {
            "/pub/Atlas/a.bin" => Reply {
                by_second: Some(2 * MIB as u64),
                ..Reply::of(request, &body, "\"a\"")
            },
            _ => Reply::status(404),
        }
    });

    let seedless = multi_torrent("Atlas", files, 256 * KIB, Some(&tracker), &[], false);
    let described = multi_torrent(
        "Atlas",
        files,
        256 * KIB,
        Some(&tracker),
        &[format!("http://{}/pub/", site.address)],
        false,
    );
    let first = World::with(
        Limits {
            up: Some(2 * MIB as u64),
            share_until_ratio: Some(100.0),
            ..Limits::default()
        },
        |setup| {
            setup.share_with_strangers = true;
            setup.meeting_points.clear();
        },
    );
    let mut second = World::with(Limits::default(), |setup| {
        setup.share_with_strangers = true;
        setup.meeting_points.clear();
    });

    give(&first, &seedless, "Atlas", files);

    let id = second.add(Source::torrent(&described).expect("a torrent"));
    let path = second.finished(id);

    assert_same(&path.join("a.bin"), &body);

    assert!(site.sent.load(Ordering::Relaxed) > 0);

    let details = second.fetcher().details(id).expect("details");

    assert_eq!(details.swarm.map(|swarm| swarm.sent).unwrap_or(0), 0);
}

#[test]
fn a_magnet_link_with_a_web_seed_loads_its_files_from_it() {
    let body = noise(512 * KIB, 105);
    let files: &[(&str, &[u8])] = &[("a.bin", &body)];
    let tracker = tracker();
    let site = Site::start({
        let body = body.clone();

        move |request| match request.path.as_str() {
            "/pub/Atlas/a.bin" => Reply::of(request, &body, "\"a\""),
            _ => Reply::status(404),
        }
    });
    let seed_url = format!("http://{}/pub/", site.address);

    let described = multi_torrent("Atlas", files, 128 * KIB, Some(&tracker), &[], false);
    let first = World::with(
        Limits {
            up: Some(32 * KIB as u64),
            share_until_ratio: Some(100.0),
            ..Limits::default()
        },
        |setup| {
            setup.share_with_strangers = true;
            setup.meeting_points.clear();
        },
    );
    let mut second = World::with(Limits::default(), |setup| {
        setup.share_with_strangers = true;
        setup.meeting_points.clear();
    });

    give(&first, &described, "Atlas", files);

    let Ok(Source::Torrent(known)) = Source::torrent(&described) else {
        panic!("a torrent");
    };
    let magnet_text = format!(
        "{}&ws={}",
        known.magnet(),
        seed_url.replace(':', "%3A").replace('/', "%2F")
    );

    assert!(magnet_text.contains("&ws="), "{magnet_text}");

    let magnet = Source::read(&magnet_text).expect("a magnet");
    let id = second.add(magnet);
    let path = second.finished(id);

    assert_same(&path.join("a.bin"), &body);

    assert!(site.sent.load(Ordering::Relaxed) > 0);
}

#[test]
fn a_broken_web_seed_is_left_aside_and_another_source_finishes_the_torrent() {
    let body = noise(256 * KIB, 106);
    let mut spoiled = body.as_ref().clone();

    spoiled[10] ^= 0xff;

    let spoiled = Arc::new(spoiled);
    let smaller = noise(128 * KIB, 107);
    let good = Site::start({
        let body = body.clone();

        move |request| Reply::of(request, &body, "\"ok\"")
    });

    let lying = Site::start({
        let spoiled = spoiled.clone();

        move |request| Reply::of(request, &spoiled, "\"bad\"")
    });
    let no_ranges = Site::start({
        let body = body.clone();

        move |_| Reply::whole(body.clone())
    });
    let wrong_size = Site::start({
        let smaller = smaller.clone();

        move |request| Reply::of(request, &smaller, "\"small\"")
    });
    let gone = Site::start(|_| Reply::status(404));
    let retry_after = Site::start(|_| Reply::status(503).with("retry-after", "60"));

    for (label, bad_site) in [
        ("lying", &lying),
        ("no_ranges", &no_ranges),
        ("wrong_size", &wrong_size),
        ("gone", &gone),
        ("retry_after", &retry_after),
    ] {
        let described = single_torrent(
            "atlas.bin",
            &body,
            64 * KIB,
            &[
                format!("http://{}/atlas.bin", bad_site.address),
                format!("http://{}/atlas.bin", good.address),
            ],
        );
        let mut world = World::new();

        let id = world.add(Source::torrent(&described).expect("a torrent"));
        let path = world.finished(id);

        assert_same(&path, &body);

        assert!(!bad_site.requests().is_empty(), "{label} was never tried");
    }

    assert!((1..=2).contains(&retry_after.requests().len()));
}

#[test]
fn a_web_seed_that_asks_to_wait_is_tried_again_after_retry_after() {
    let body = noise(128 * KIB, 108);
    let began = Instant::now();
    let tries = Arc::new(AtomicU32::new(0));
    let site = Site::start({
        let body = body.clone();
        let tries = tries.clone();

        move |request| {
            tries.fetch_add(1, Ordering::Relaxed);

            if began.elapsed() < Duration::from_millis(500) {
                Reply::status(429).with("retry-after", "1")
            } else {
                Reply::of(request, &body, "\"ok\"")
            }
        }
    });

    let described = single_torrent(
        "atlas.bin",
        &body,
        64 * KIB,
        &[format!("http://{}/atlas.bin", site.address)],
    );
    let mut world = World::new();

    let id = world.add(Source::torrent(&described).expect("a torrent"));
    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(began.elapsed() >= Duration::from_millis(900));
    assert!(tries.load(Ordering::Relaxed) >= 3);
}

#[test]
fn the_speed_limit_holds_with_a_web_seed() {
    let body = noise(2 * MIB, 109);
    let site = Site::start({
        let body = body.clone();

        move |request| Reply::of(request, &body, "\"ok\"")
    });

    let described = single_torrent(
        "atlas.bin",
        &body,
        128 * KIB,
        &[format!("http://{}/atlas.bin", site.address)],
    );
    let mut world = World::with(
        Limits {
            down: Some(MIB as u64),
            ..Limits::default()
        },
        |_| {},
    );
    let began = Instant::now();

    let id = world.add(Source::torrent(&described).expect("a torrent"));
    let path = world.finished(id);
    let elapsed = began.elapsed();

    assert_same(&path, &body);

    assert!(
        elapsed >= Duration::from_millis(1400),
        "finished too fast for 1 MiB/s limit: {elapsed:?}"
    );
}

#[test]
fn a_web_seed_download_can_be_stopped_in_the_middle_and_gone_on_with() {
    let body = noise(3 * MIB, 110);
    let site = Site::start({
        let body = body.clone();

        move |request| Reply {
            by_second: Some(1500 * KIB as u64),
            ..Reply::of(request, &body, "\"ok\"")
        }
    });

    let described = single_torrent(
        "atlas.bin",
        &body,
        128 * KIB,
        &[format!("http://{}/atlas.bin", site.address)],
    );
    let mut world = World::new();

    let id = world.add(Source::torrent(&described).expect("a torrent"));

    world.until(id, |download| download.done >= 512 * KIB as u64);
    world.stop();

    let sent_before_stop = site.sent.load(Ordering::Relaxed);

    world.start_again();

    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(
        site.sent.load(Ordering::Relaxed) < body.len() as u64 + sent_before_stop,
        "did not resume from kept pieces"
    );
}

#[test]
fn two_engines_find_each_other_over_loopback_multicast_without_tracker_or_dht() {
    let body = noise(512 * KIB, 111);
    let files: &[(&str, &[u8])] = &[("a.bin", &body)];
    let described = multi_torrent("Atlas", files, 128 * KIB, None, &[], false);
    let group_port = free_udp_port();
    let first = local_world(group_port, Some(100.0));
    let mut second = local_world(group_port, None);

    give(&first, &described, "Atlas", files);

    let id = second.add(Source::torrent(&described).expect("a torrent"));
    let path = second.finished(id);

    assert_same(&path.join("a.bin"), &body);
}

#[test]
fn a_private_torrent_says_and_hears_nothing_on_local_discovery() {
    let body = noise(256 * KIB, 112);
    let files: &[(&str, &[u8])] = &[("a.bin", &body)];
    let described = multi_torrent("Atlas", files, 128 * KIB, None, &[], true);
    let group_port = free_udp_port();
    let first = local_world(group_port, Some(100.0));
    let second = local_world(group_port, None);

    give(&first, &described, "Atlas", files);

    let id = second.add(Source::torrent(&described).expect("a torrent"));

    second.until(id, |download| download.state == State::Downloading);
    std::thread::sleep(Duration::from_millis(1200));

    let details = second.fetcher().details(id).expect("details");

    assert_eq!(
        details.swarm.map(|swarm| swarm.known_people).unwrap_or(0),
        0
    );
    assert!(details.connections.is_empty());
}

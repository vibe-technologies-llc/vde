use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use vde_fetching::{
    Algorithm, Checksum, ChecksumState, Clash, ClashAnswer, Event, Limits, Reason, Source, State,
};

use crate::world::{Reply, Site, World, assert_same, noise};

const MIB: usize = 1024 * 1024;

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};

    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn metalink_with_pieces(
    name: &str,
    size: Option<usize>,
    whole: bool,
    piece_length: usize,
    body: &[u8],
    urls: &[String],
) -> Source {
    let mut text =
        format!(r#"<metalink xmlns="urn:ietf:params:xml:ns:metalink"><file name="{name}">"#);

    if let Some(size) = size {
        text.push_str(&format!("<size>{size}</size>"));
    }

    if whole {
        text.push_str(&format!(r#"<hash type="sha-256">{}</hash>"#, sha256(body)));
    }

    text.push_str(&format!(
        r#"<pieces length="{piece_length}" type="sha-256">"#
    ));

    for chunk in body.chunks(piece_length) {
        text.push_str(&format!("<hash>{}</hash>", sha256(chunk)));
    }

    text.push_str("</pieces>");

    for (order, url) in urls.iter().enumerate() {
        text.push_str(&format!(r#"<url priority="{}">{url}</url>"#, order + 1));
    }

    text.push_str("</file></metalink>");

    Source::metalink(text.as_bytes())
        .expect("a metalink")
        .remove(0)
}

fn spoiled(body: &[u8], at: usize) -> Arc<Vec<u8>> {
    let mut bytes = body.to_vec();

    bytes[at] ^= 0xff;
    Arc::new(bytes)
}

#[test]
fn a_large_file_comes_over_several_connections_and_is_right() {
    let body = noise(24 * MIB + 13, 1);
    let site = Site::start({
        let body = body.clone();

        move |request| Reply {
            by_second: Some(20 * MIB as u64),
            ..Reply::of(request, &body, "\"a\"")
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/files/harbour%20map.iso"));
    let path = world.finished(id);

    assert_eq!(path, world.got().join("harbour map.iso"));

    assert_same(&path, &body);

    assert_eq!(world.names(), ["harbour map.iso"]);

    let ranges = site.requests().len();

    assert!((3..20).contains(&ranges), "{ranges} requests");
    assert!(site.most_open.load(Ordering::Relaxed) <= 4);
    assert!(site.sent.load(Ordering::Relaxed) < body.len() as u64 * 5 / 4);
}

#[test]
fn many_small_files_share_their_connections() {
    let site = Site::start(|request| {
        let seed = request.path.len() as u64 * 31 + u64::from(request.path.as_bytes()[2]);

        Reply::of(request, &noise(3000 + seed as usize, seed), "\"a\"")
    });
    let mut world = World::new();

    let ids: Vec<_> = (0..200)
        .map(|number| world.add(site.link(&format!("/{number}.txt"))))
        .collect();

    for id in ids {
        world.finished(id);
    }

    let connections = site
        .requests()
        .iter()
        .map(|request| request.on_connection)
        .max();

    assert_eq!(world.names().len(), 200);
    assert!(connections < Some(12), "{connections:?}");
}

#[test]
fn files_of_every_way_of_sending_arrive_whole() {
    let body = noise(3 * MIB, 3);
    let site = Site::start({
        let body = body.clone();

        move |request| match request.path.as_str() {
            "/chunks" => Reply {
                in_chunks: true,
                ..Reply::whole(body.clone())
            },
            "/until-closed" => Reply {
                announces_length: false,
                ..Reply::whole(body.clone())
            },
            "/whole" => Reply::whole(body.clone()).with("accept-ranges", "none"),
            "/empty" => match request.range() {
                Some(_) => Reply::status(416).with("content-range", "bytes */0"),
                None => Reply::status(200),
            },
            "/refuses-ranges" => match request.range() {
                Some(_) => Reply::status(416),
                None => Reply::whole(body.clone()),
            },
            _ => Reply::status(404),
        }
    });
    let mut world = World::new();

    for name in ["/chunks", "/until-closed", "/whole", "/refuses-ranges"] {
        let id = world.add(site.link(name));
        let path = world.finished(id);

        assert_same(&path, &body);

        let download = world.until(id, |download| download.size.is_some());

        assert_eq!(download.size, Some(body.len() as u64), "{name}");
    }

    let empty = world.add(site.link("/empty"));
    let path = world.finished(empty);

    assert_same(&path, b"");
}

#[test]
fn a_slow_mirror_does_not_hold_the_file_back() {
    let body = noise(16 * MIB, 4);
    let serving = |rate: u64| {
        let body = body.clone();

        Site::start(move |request| Reply {
            by_second: Some(rate),
            ..Reply::of(request, &body, "\"a\"")
        })
    };
    let slow = serving(100_000);
    let fast = serving(20_000_000);

    let text = format!(
        "<metalink><file name=\"atlas.bin\"><size>{}</size><hash type=\"sha-256\">{}</hash>\
         <url priority=\"1\">http://{}/x</url><url priority=\"2\">http://{}/x</url></file></metalink>",
        body.len(),
        sha256(&body),
        slow.address,
        fast.address
    );
    let source = Source::metalink(text.as_bytes())
        .expect("a metalink")
        .remove(0);
    let mut world = World::new();
    let began = Instant::now();

    let id = world.add(source);
    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(began.elapsed() < Duration::from_secs(3));
    assert!(matches!(
        world.fetcher().details(id).expect("details").checksum,
        ChecksumState::Matches(_)
    ));
}

#[test]
fn a_mirror_that_is_gone_or_has_another_file_is_left_out() {
    let body = noise(6 * MIB, 5);
    let good = Site::start({
        let body = body.clone();

        move |request| Reply::of(request, &body, "\"a\"")
    });
    let other = Site::start({
        let other = noise(5 * MIB, 6);

        move |request| Reply::of(request, &other, "\"b\"")
    });
    let Source::Link(mut link) = good.link("/x") else {
        panic!("a link");
    };
    let Source::Link(elsewhere) = other.link("/x") else {
        panic!("a link");
    };

    link.mirrors = vec![
        elsewhere.address,
        vde_fetching::Address::read("http://127.0.0.1:1/x").expect("an address"),
    ];

    let mut world = World::new();

    let id = world.add(Source::Link(link));
    let path = world.finished(id);

    assert_same(&path, &body);
}

#[test]
fn a_server_that_allows_few_connections_still_gives_the_file() {
    let body = noise(12 * MIB, 7);
    let site = Site::start({
        let body = body.clone();

        move |request| {
            if request.open_connections > 2 {
                return Reply {
                    closes: true,
                    ..Reply::status(503).with("retry-after", "1")
                };
            }

            Reply {
                by_second: Some(12 * MIB as u64),
                ..Reply::of(request, &body, "\"a\"")
            }
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/x"));
    let path = world.finished(id);

    assert_same(&path, &body);
}

#[test]
fn a_busy_server_is_asked_again_when_it_said() {
    let site = Site::start(|request| {
        if request.number == 0 {
            Reply::status(503).with("retry-after", "1")
        } else {
            Reply::of(request, &noise(100, 1), "\"a\"")
        }
    });
    let mut world = World::new();
    let began = Instant::now();

    let id = world.add(site.link("/x"));

    world.finished(id);

    assert!(began.elapsed() >= Duration::from_millis(900));
}

#[test]
fn connections_that_break_again_and_again_still_end_in_the_right_file() {
    let body = noise(8 * MIB, 8);
    let site = Site::start({
        let body = body.clone();

        move |request| Reply {
            cut_after: Some(700_000 + request.number as usize * 1000),
            ..Reply::of(request, &body, "\"a\"")
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/x"));
    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(site.sent.load(Ordering::Relaxed) < body.len() as u64 * 2);
}

#[test]
fn checksums_are_compared_whether_given_by_the_person_or_the_server() {
    let body = noise(2 * MIB, 9);
    let digest = {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use sha2::{Digest, Sha256};

        STANDARD.encode(Sha256::digest(&*body))
    };
    let site = Site::start({
        let body = body.clone();

        move |request| {
            let reply = Reply::of(request, &body, "\"a\"");

            match request.path.as_str() {
                "/right" => reply.with("repr-digest", &format!("sha-256=:{digest}:")),
                "/wrong" => reply.with(
                    "repr-digest",
                    "sha-256=:LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=:",
                ),
                _ => reply,
            }
        }
    });
    let mut world = World::new();

    let right = world.add(site.link("/right"));

    world.finished(right);

    let wrong = world.add(site.link("/wrong"));
    let reason = world.failed(wrong);

    assert!(matches!(reason, Reason::ChecksumDiffers { .. }), "{reason}");

    let mut order = world.order(site.link("/given"));

    order.checksum = Some(Checksum::read(&sha256(&body)).expect("a checksum"));

    let given = world.fetcher().add(order).expect("an order");

    world.finished(given);

    assert_eq!(world.names(), ["given", "right"]);
}

#[test]
fn a_name_that_is_taken_is_numbered_replaced_or_asked_about() {
    let site = Site::start(|request| Reply::of(request, &noise(100, 1), "\"a\""));
    let mut world = World::new();

    std::fs::write(world.got().join("x.tar.gz"), "mine").expect("a file");

    let numbered = world.add(site.link("/x.tar.gz"));

    assert_eq!(world.finished(numbered), world.got().join("x (1).tar.gz"));

    let mut order = world.order(site.link("/x.tar.gz"));

    order.clash = Clash::Ask;

    let asking = world.fetcher().add(order).expect("an order");

    world
        .event(|event| matches!(event, Event::NameTaken { id, .. } if *id == asking).then_some(()));

    assert!(matches!(world.state(asking), Some(State::NameTaken { .. })));
    assert_eq!(
        std::fs::read(world.got().join("x.tar.gz")).expect("the file"),
        b"mine"
    );

    world
        .fetcher()
        .answer_clash(asking, ClashAnswer::Replace)
        .expect("an answer");

    let path = world.finished(asking);

    assert_eq!(path, world.got().join("x.tar.gz"));

    assert_same(&path, &noise(100, 1));
}

#[test]
fn what_is_looked_at_first_is_not_loaded() {
    let asked = Arc::new(AtomicU32::new(0));
    let site = Site::start({
        let asked = asked.clone();

        move |request| {
            asked.fetch_add(1, Ordering::Relaxed);

            if request.path == "/gone" {
                return Reply::status(404);
            }

            Reply {
                by_second: Some(1000),
                ..Reply::of(request, &noise(5 * MIB, 1), "\"a\"")
            }
            .with(
                "content-disposition",
                "attachment; filename=\"Lighthouse.mp4\"",
            )
        }
    });
    let mut world = World::new();

    let inquiry = world.fetcher().inspect(site.link("/id?7"), None);
    let found = world
        .event(|event| match event {
            Event::Inspected { inquiry: of, found } if *of == inquiry => Some(found.clone()),
            _ => None,
        })
        .expect("an answer");

    assert_eq!(found.name, "Lighthouse.mp4");
    assert_eq!(found.size, Some(5 * MIB as u64));
    assert!(found.can_go_on);

    let inquiry = world.fetcher().inspect(site.link("/gone"), None);
    let found = world.event(|event| match event {
        Event::Inspected { inquiry: of, found } if *of == inquiry => Some(found.clone()),
        _ => None,
    });

    assert_eq!(found, Err(Reason::NotThere { status: 404 }));
    assert!(world.fetcher().snapshot().downloads.is_empty());
    assert!(world.names().is_empty());
}

#[test]
fn a_file_too_large_for_the_disk_is_told_before_it_is_begun() {
    let site = Site::start(|_| Reply {
        announces_length: false,
        ..Reply::whole(noise(10, 1)).with("content-length", "9000000000000000000")
    });
    let mut world = World::new();

    let id = world.add(site.link("/x"));
    let reason = world.failed(id);

    assert!(
        matches!(reason, Reason::DiskFull { needed: 9_000_000_000_000_000_000, free, .. } if free > 0),
        "{reason}"
    );
    assert!(world.names().is_empty());
}

#[test]
fn a_folder_that_may_not_be_written_is_told() {
    let site = Site::start(|request| Reply::of(request, &noise(10, 1), "\"a\""));
    let mut world = World::new();

    let mut order = world.order(site.link("/x"));

    order.folder = Path::new("/proc/vde").to_owned();

    let id = world.fetcher().add(order).expect("an order");
    let reason = world.failed(id);

    assert!(
        matches!(
            reason,
            Reason::NotWritable { .. } | Reason::FolderMissing { .. }
        ),
        "{reason}"
    );
}

#[test]
fn details_show_the_parts_and_the_servers_while_it_loads() {
    let body = noise(32 * MIB, 10);
    let site = Site::start({
        let body = body.clone();

        move |request| Reply {
            by_second: Some(4 * MIB as u64),
            ..Reply::of(request, &body, "\"a\"")
        }
    });
    let world = World::with(
        Limits {
            connections_by_server: 3,
            ..Limits::default()
        },
        |_| {},
    );

    let id = world.add(site.link("/x"));
    let download = world.until(id, |download| {
        download.state == State::Downloading && download.done > 6 * MIB as u64 && download.down > 0
    });
    let details = world.fetcher().details(id).expect("details");

    assert_eq!(download.size, Some(body.len() as u64));
    assert!(download.time_left.is_some() && download.can_go_on);
    assert_eq!(details.connections.len(), 3);
    assert!(
        details
            .connections
            .iter()
            .all(|connection| connection.host == "127.0.0.1" && connection.address.is_some())
    );
    assert_eq!(details.finished_parts.len(), 3);
    assert_eq!(details.worked_parts.len(), 3);

    let mut fillers: Vec<Option<usize>> = details.worked_parts.iter().map(|part| part.by).collect();

    fillers.sort();

    assert_eq!(fillers, [Some(0), Some(1), Some(2)]);
}

#[test]
fn the_speed_of_one_download_and_of_all_is_known_by_the_second() {
    let body = noise(8 * MIB, 77);
    let site = Site::start({
        let body = body.clone();

        move |request| Reply {
            by_second: Some(2 * MIB as u64),
            ..Reply::of(request, &body, "\"a\"")
        }
    });
    let world = World::with(
        Limits {
            connections_by_server: 1,
            ..Limits::default()
        },
        |_| {},
    );
    let runs = |paces: &[vde_fetching::Pace]| paces.iter().filter(|pace| pace.down > 0).count();

    let id = world.add(site.link("/x"));

    world.until(id, |download| download.done > 6 * MIB as u64);

    let details = world.fetcher().details(id).expect("details");
    let of_all = world.fetcher().paces(Duration::from_secs(60), 60);

    assert_eq!((details.last_minute.len(), of_all.len()), (60, 60));
    assert!(runs(&details.last_minute) >= 2, "{:?}", details.last_minute);
    assert!(runs(&of_all) >= 2, "{of_all:?}");
    assert!(of_all.iter().all(|pace| pace.down < 4 * MIB as u64));
}

#[test]
fn a_spoiled_metalink_piece_is_loaded_again_alone() {
    let piece = 512 * 1024;
    let body = noise(4 * piece, 31);

    let broken = spoiled(&body, piece + 17);
    let spoiled_once = Arc::new(AtomicU32::new(0));
    let site = Site::start({
        let (body, broken, spoiled_once) = (body.clone(), broken.clone(), spoiled_once.clone());

        move |request| {
            let (start, end) = request.range().unwrap_or((0, Some(body.len())));
            let end = end.unwrap_or(body.len());

            let touches_piece = start < 2 * piece && end > piece;
            let give = if touches_piece && spoiled_once.fetch_add(1, Ordering::Relaxed) == 0 {
                &broken
            } else {
                &body
            };

            Reply::of(request, give, "\"a\"")
        }
    });
    let source = metalink_with_pieces(
        "atlas.bin",
        Some(body.len()),
        true,
        piece,
        &body,
        &[format!("http://{}/x", site.address)],
    );
    let mut world = World::with(
        Limits {
            connections_by_server: 1,
            ..Limits::default()
        },
        |_| {},
    );

    let id = world.add(source);
    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(matches!(
        world.fetcher().details(id).expect("details").checksum,
        ChecksumState::Matches(_)
    ));

    let requests = site.requests();
    let ranges: Vec<_> = requests.iter().map(crate::world::Request::range).collect();

    assert_eq!(
        ranges,
        [Some((0, None)), Some((piece, Some(2 * piece)))],
        "{requests:?}"
    );
    assert_eq!(
        site.sent.load(Ordering::Relaxed),
        (body.len() + piece) as u64
    );
}

#[test]
fn a_metalink_without_a_size_or_whole_checksum_still_checks_pieces() {
    let piece = 512 * 1024;
    let body = noise(4 * piece, 32);

    let broken = spoiled(&body, 2 * piece + 5);
    let spoiled_once = Arc::new(AtomicU32::new(0));
    let site = Site::start({
        let (body, broken, spoiled_once) = (body.clone(), broken.clone(), spoiled_once.clone());

        move |request| {
            let (start, end) = request.range().unwrap_or((0, Some(body.len())));
            let end = end.unwrap_or(body.len());

            let touches_piece = start < 3 * piece && end > 2 * piece;
            let give = if touches_piece && spoiled_once.fetch_add(1, Ordering::Relaxed) == 0 {
                &broken
            } else {
                &body
            };

            Reply::of(request, give, "\"a\"")
        }
    });
    let source = metalink_with_pieces(
        "unsized.bin",
        None,
        false,
        piece,
        &body,
        &[format!("http://{}/x", site.address)],
    );
    let mut world = World::new();

    let id = world.add(source);
    let path = world.finished(id);

    assert_same(&path, &body);
}

#[test]
fn a_mirror_that_always_spoils_a_piece_is_passed_over_for_another() {
    let piece = 512 * 1024;
    let body = noise(4 * piece, 33);

    let broken = spoiled(&body, piece + 9);
    let bad = Site::start({
        let broken = broken.clone();

        move |request| Reply::of(request, &broken, "\"bad\"")
    });
    let good = Site::start({
        let body = body.clone();

        move |request| Reply::of(request, &body, "\"good\"")
    });

    let source = metalink_with_pieces(
        "mirrored.bin",
        Some(body.len()),
        true,
        piece,
        &body,
        &[
            format!("http://{}/x", bad.address),
            format!("http://{}/x", good.address),
        ],
    );
    let mut world = World::new();

    let id = world.add(source);
    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(
        good.requests()
            .iter()
            .any(|request| request.range() == Some((piece, Some(2 * piece)))),
        "good mirror requests: {:?}",
        good.requests()
    );
}

#[test]
fn a_piece_that_stays_wrong_ends_the_download_without_leaving_the_file() {
    let piece = 512 * 1024;
    let body = noise(4 * piece, 34);

    let broken = spoiled(&body, 2 * piece + 3);
    let site = Site::start({
        let broken = broken.clone();

        move |request| Reply::of(request, &broken, "\"bad\"")
    });
    let source = metalink_with_pieces(
        "broken.bin",
        Some(body.len()),
        true,
        piece,
        &body,
        &[format!("http://{}/x", site.address)],
    );
    let mut world = World::new();

    let id = world.add(source);
    let reason = world.failed(id);

    assert_eq!(
        reason,
        Reason::PieceChecksumDiffers {
            piece: 2,
            algorithm: Algorithm::Sha256,
        }
    );
    assert!(world.names().is_empty());
}

#[test]
fn a_server_without_ranges_that_spoils_a_piece_once_reloads_whole_and_finishes() {
    let piece = 512 * 1024;
    let body = noise(4 * piece, 36);

    let broken = spoiled(&body, piece + 7);
    let site = Site::start({
        let (body, broken) = (body.clone(), broken.clone());

        move |request| {
            let give = if request.number == 0 { &broken } else { &body };

            Reply::whole(give.clone()).with("accept-ranges", "none")
        }
    });
    let source = metalink_with_pieces(
        "whole-once.bin",
        Some(body.len()),
        true,
        piece,
        &body,
        &[format!("http://{}/whole", site.address)],
    );
    let mut world = World::new();

    let id = world.add(source);
    let path = world.finished(id);

    assert_same(&path, &body);

    assert_eq!(site.requests().len(), 2, "{:?}", site.requests());
}

#[test]
fn a_server_without_ranges_that_always_spoils_a_piece_fails_with_piece_checksum() {
    let piece = 512 * 1024;
    let body = noise(4 * piece, 37);

    let broken = spoiled(&body, 2 * piece + 11);
    let site = Site::start({
        let broken = broken.clone();

        move |_| Reply::whole(broken.clone()).with("accept-ranges", "none")
    });
    let source = metalink_with_pieces(
        "whole-broken.bin",
        Some(body.len()),
        true,
        piece,
        &body,
        &[format!("http://{}/whole", site.address)],
    );
    let mut world = World::new();

    let id = world.add(source);
    let reason = world.failed(id);

    assert_eq!(
        reason,
        Reason::PieceChecksumDiffers {
            piece: 2,
            algorithm: Algorithm::Sha256,
        }
    );
    assert_eq!(site.requests().len(), 3, "{:?}", site.requests());
    assert!(world.names().is_empty());
}

#[test]
fn a_no_range_mirror_that_always_spoils_a_piece_falls_back_to_a_good_range_mirror() {
    let piece = 512 * 1024;
    let body = noise(4 * piece, 38);

    let broken = spoiled(&body, piece + 13);
    let bad = Site::start({
        let broken = broken.clone();

        move |_| Reply::whole(broken.clone()).with("accept-ranges", "none")
    });
    let good = Site::start({
        let body = body.clone();

        move |request| Reply::of(request, &body, "\"good\"")
    });

    let source = metalink_with_pieces(
        "mixed-mirrors.bin",
        Some(body.len()),
        true,
        piece,
        &body,
        &[
            format!("http://{}/whole", bad.address),
            format!("http://{}/x", good.address),
        ],
    );
    let mut world = World::new();

    let id = world.add(source);
    let path = world.finished(id);

    assert_same(&path, &body);

    assert_eq!(bad.requests().len(), 1, "{:?}", bad.requests());
    assert_eq!(
        good.requests()
            .iter()
            .map(crate::world::Request::range)
            .collect::<Vec<_>>(),
        [Some((piece, Some(2 * piece)))],
        "{:?}",
        good.requests()
    );
}

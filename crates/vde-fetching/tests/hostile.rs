use std::{
    io::Write,
    net::TcpListener,
    sync::{Arc, atomic::Ordering},
};

use vde_fetching::{Address, Cookie, Event, Garbled, Reason, Secret, SignIn, Source, State};

use crate::world::{Reply, Site, World, assert_same, noise, read_request};

const MIB: usize = 1024 * 1024;

fn raw(answer: impl Fn(&mut std::net::TcpStream) + Send + 'static) -> Source {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address");

    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            if read_request(&mut stream).is_some() {
                answer(&mut stream);
            }
        }
    });

    Source::read(&format!("http://{address}/x")).expect("a link")
}

#[test]
fn no_name_a_server_gives_leaves_the_folder() {
    let site = Site::start(|request| {
        let name = match request.path.as_str() {
            "/1" => "../../../escape.sh",
            "/2" => "/etc/passwd",
            "/3" => "..\\..\\evil.exe",
            "/4" => ".bashrc",
            _ => "a\u{202e}gpj.exe",
        };

        Reply::of(request, &noise(64, 1), "\"a\"").with(
            "content-disposition",
            &format!("attachment; filename=\"{name}\""),
        )
    });
    let mut world = World::new();

    for path in ["/1", "/2", "/3", "/4", "/5", "/%2e%2e%2fup"] {
        let id = world.add(site.link(path));
        let path = world.finished(id);

        assert_eq!(path.parent(), Some(world.got().as_path()));
    }

    assert_eq!(
        world.names(),
        [
            "a gpj (1).exe",
            "a gpj.exe",
            "bashrc",
            "escape.sh",
            "evil.exe",
            "passwd"
        ]
    );
}

#[test]
fn a_server_that_lies_about_ranges_is_read_from_the_start() {
    let body = noise(10 * MIB, 30);
    let site = Site::start({
        let body = body.clone();

        move |request| {
            let asks_within = request.range().is_some_and(|(start, _)| start > 0);
            let honest = Reply {
                by_second: Some(20 * MIB as u64),
                ..Reply::of(request, &body, "\"a\"")
            };

            match request.path.as_str() {
                "/other-part" if asks_within => Reply {
                    status: 206,
                    part: 0..4096,
                    ..Reply::whole(body.clone())
                }
                .with("content-range", &format!("bytes 0-4095/{}", body.len())),
                "/whole" if asks_within => Reply::whole(body.clone()).with("etag", "\"a\""),
                "/no-part" if asks_within => Reply {
                    status: 206,
                    ..Reply::whole(body.clone())
                },
                _ => honest,
            }
        }
    });
    let mut world = World::new();

    for path in ["/other-part", "/whole", "/no-part"] {
        let id = world.add(site.link(path));
        let path = world.finished(id);

        assert_same(&path, &body);
    }
}

#[test]
fn answers_that_cannot_be_read_are_refused_with_a_reason() {
    for (answer, what) in [
        (&b"hello\r\n\r\n"[..], Garbled::Head),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: -5\r\n\r\nhello",
            Garbled::Length,
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\nhello",
            Garbled::Length,
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nhello",
            Garbled::Chunks,
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhello\r\n0\r\n\r\n",
            Garbled::Chunks,
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\nhello",
            Garbled::Head,
        ),
    ] {
        let mut world = World::new();

        let id = world.add(raw(move |stream| {
            let _ = stream.write_all(answer);
        }));

        assert_eq!(
            world.failed(id),
            Reason::Garbled {
                host: "127.0.0.1".to_owned(),
                what
            }
        );
        assert!(world.names().is_empty());
    }
}

#[test]
fn a_head_without_end_is_given_up() {
    let mut world = World::new();

    let id = world.add(raw(|stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n");

        while stream.write_all(&[b'a'; 4096]).is_ok() {}
    }));

    assert!(matches!(
        world.failed(id),
        Reason::Garbled {
            what: Garbled::HeadTooLong,
            ..
        }
    ));
}

#[test]
fn redirects_are_followed_but_not_forever_or_to_other_kinds_of_address() {
    let site = Site::start(|request| match request.path.as_str() {
        "/a" => Reply::status(302).with("location", "b/../c?d"),
        "/c?d" => Reply::status(307).with("location", "/end.txt"),
        "/loop" => Reply::status(301).with("location", "/loop"),
        "/file" => Reply::status(302).with("location", "file:///etc/passwd"),
        _ => Reply::of(request, &noise(50, 1), "\"a\""),
    });
    let mut world = World::new();

    let id = world.add(site.link("/a"));
    let path = world.finished(id);

    assert_eq!(path, world.got().join("end.txt"));

    let circling = world.add(site.link("/loop"));

    assert!(matches!(
        world.failed(circling),
        Reason::TooManyRedirects { .. }
    ));

    let local = world.add(site.link("/file"));

    assert_eq!(world.failed(local), Reason::RedirectUnreadable);
}

#[test]
fn a_sign_in_is_asked_for_used_and_kept_from_other_servers() {
    let other = Site::start(|request| Reply::of(request, &noise(5 * MIB, 31), "\"a\""));
    let elsewhere = format!("http://localhost:{}/y", other.address.port());
    let site = Site::start(move |request| {
        let given = request.fields.get("authorization").map(String::as_str);

        match (request.path.as_str(), given) {
            ("/away", Some("Basic bWlyYTpyaWdodA==")) => {
                Reply::status(302).with("location", &elsewhere)
            }

            (_, Some("Basic bWlyYTpyaWdodA==")) => Reply::of(request, &noise(5 * MIB, 31), "\"a\""),
            _ => Reply::status(401).with("www-authenticate", "Basic realm=\"Members\""),
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/x"));
    let asked = |world: &mut World| {
        world.event(|event| match event {
            Event::NeedsSignIn {
                id: of,
                host,
                realm,
                refused,
            } if *of == id => Some((host.clone(), realm.clone(), *refused)),
            _ => None,
        })
    };
    let password = |password: &str| SignIn::Password {
        user: "mira".to_owned(),
        password: Secret::new(password),
    };

    assert_eq!(
        asked(&mut world),
        ("127.0.0.1".to_owned(), "Members".to_owned(), false)
    );

    world.fetcher().sign_in(id, password("wrong"));

    assert!(asked(&mut world).2);

    world.fetcher().sign_in(id, password("right"));

    let path = world.finished(id);

    assert_same(&path, &noise(5 * MIB, 31));

    let mut order = world.order(site.link("/away"));

    order.sign_in = Some(password("right"));

    let away = world.fetcher().add(order).expect("an order");

    world.finished(away);

    assert!(!other.requests().is_empty());
    assert!(
        other
            .requests()
            .iter()
            .all(|request| !request.fields.contains_key("authorization"))
    );

    world.stop();

    for entry in std::fs::read_dir(world.folder.join("state"))
        .expect("the state")
        .flatten()
    {
        let bytes = std::fs::read(entry.path()).expect("a file");

        assert!(!bytes.windows(5).any(|window| window == b"right"));
    }
}

#[test]
fn cookies_are_handed_to_their_server_only() {
    let other = Site::start(|request| Reply::of(request, &noise(10, 1), "\"a\""));
    let elsewhere = format!("http://localhost:{}/y", other.address.port());
    let site = Site::start(move |request| {
        match (
            request.path.as_str(),
            request.fields.get("cookie").map(String::as_str),
        ) {
            ("/x", Some("session=abc")) => Reply::status(302)
                .with("location", "/next")
                .with("set-cookie", "step=2; Path=/"),

            ("/next", Some("session=abc; step=2")) => {
                Reply::status(302).with("location", &elsewhere)
            }

            _ => Reply::status(403),
        }
    });
    let mut world = World::new();

    let mut order = world.order(site.link("/x"));

    order.sign_in = Some(SignIn::Cookies(vec![Cookie {
        name: "session".to_owned(),
        value: Secret::new("abc"),
        domain: "127.0.0.1".to_owned(),
        with_subdomains: false,
        path: "/".to_owned(),
        only_secure: false,
    }]));

    let id = world.fetcher().add(order).expect("an order");

    world.finished(id);

    assert!(
        other
            .requests()
            .iter()
            .all(|request| !request.fields.contains_key("cookie"))
    );
}

#[test]
fn a_mirror_named_by_the_server_helps_with_the_file() {
    let body = noise(16 * MIB, 32);
    let serving = |link: Option<String>| {
        let body = body.clone();

        Site::start(move |request| {
            let reply = Reply {
                by_second: Some(3 * MIB as u64),
                ..Reply::of(request, &body, "\"a\"")
            };

            match &link {
                Some(link) => reply.with("link", &format!("<{link}>; rel=duplicate")),
                None => reply,
            }
        })
    };
    let mirror = serving(None);

    let site = serving(Some(format!("http://{}/copy", mirror.address)));
    let mut world = World::new();

    let id = world.add(site.link("/x"));
    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(mirror.sent.load(Ordering::Relaxed) > 2 * MIB as u64);
}

#[test]
fn broken_statuses_become_reasons() {
    let site = Site::start(|request| Reply::status(request.path[1..].parse().expect("a status")));
    let mut world = World::new();

    for (status, reason) in [
        (404, Reason::NotThere { status: 404 }),
        (410, Reason::NotThere { status: 410 }),
        (403, Reason::NotAllowed { status: 403 }),
        (418, Reason::UnexpectedStatus { status: 418 }),
    ] {
        let id = world.add(site.link(&format!("/{status}")));

        assert_eq!(world.failed(id), reason);
        assert_eq!(world.state(id), Some(State::Failed(reason)));
    }
}

#[test]
fn a_server_that_is_not_there_is_told() {
    let mut world = World::new();

    let id = world.add(Source::read("http://127.0.0.1:1/x").expect("a link"));

    assert_eq!(
        world.failed(id),
        Reason::ConnectionRefused {
            host: "127.0.0.1".to_owned()
        }
    );
}

#[test]
fn an_address_with_a_line_break_sends_nothing_of_its_own() {
    let site = Site::start(|request| Reply::of(request, &noise(10, 1), "\"a\""));
    let address = Address::read(&format!(
        "http://{}/x\r\nevil: 1\r\n\r\nGET /y",
        site.address
    ))
    .expect("an address");
    let mut world = World::new();

    let id = world.add(Source::Link(vde_fetching::Link::to(address)));

    world.finished(id);

    let asked = site.requests();

    assert_eq!(asked.len(), 1);
    assert!(!asked[0].fields.contains_key("evil"));

    drop(Arc::new(asked));
}

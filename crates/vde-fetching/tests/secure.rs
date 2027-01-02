use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    pin::Pin,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use bytes::Bytes;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use smol::io::{AsyncRead as _, AsyncWrite as _};
use vde_fetching::{
    Address, Call, Distrust, Limits, Method, Proxies, Reason, Requests, Secret, Source, Stop,
    Trust, Via,
};

use crate::world::{Reply, Site, World, assert_same, certificate, noise, read_request};

const MIB: usize = 1024 * 1024;

struct Adapted(smol::Async<TcpStream>);

impl tokio::io::AsyncRead for Adapted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        room: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let read = std::task::ready!(
            Pin::new(&mut self.0).poll_read(context, room.initialize_unfilled())
        )?;

        room.advance(read);

        Poll::Ready(Ok(()))
    }
}

impl tokio::io::AsyncWrite for Adapted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(context, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_close(context)
    }
}

fn encrypted(to: SocketAddr, certificate: &str, key: &str, speaks: &str) -> SocketAddr {
    let mut config =
        rustls::ServerConfig::builder_with_provider(Arc::new(rustls_graviola::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(
                vec![
                    CertificateDer::from_pem_slice(certificate.as_bytes()).expect("a certificate"),
                ],
                PrivateKeyDer::from_pem_slice(key.as_bytes()).expect("a key"),
            )
            .expect("a server");

    config.alpn_protocols = vec![speaks.as_bytes().to_vec()];

    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address");

    std::thread::spawn(move || {
        for outer in listener.incoming().flatten() {
            let config = config.clone();

            std::thread::spawn(move || {
                let _ = pass_on(outer, to, config);
            });
        }
    });

    address
}

fn pass_on(
    mut outer: TcpStream,
    to: SocketAddr,
    config: Arc<rustls::ServerConfig>,
) -> io::Result<()> {
    let mut inner = TcpStream::connect(to)?;
    let mut tls = rustls::ServerConnection::new(config).map_err(io::Error::other)?;
    let mut room = vec![0; 64 * 1024];
    let waits = |trouble: &io::Error| trouble.kind() == io::ErrorKind::WouldBlock;

    outer.set_nonblocking(true)?;
    inner.set_nonblocking(true)?;

    loop {
        let mut moved = false;

        match tls.read_tls(&mut outer) {
            Ok(0) => return Ok(()),
            Ok(_) => moved = true,
            Err(trouble) if waits(&trouble) => {}
            Err(trouble) => return Err(trouble),
        }

        let state = tls.process_new_packets();

        if let Err(trouble) = state {
            let _ = tls.write_tls(&mut outer);

            return Err(io::Error::other(trouble));
        }

        if let Ok(read) = tls.reader().read(&mut room)
            && read > 0
        {
            inner.set_nonblocking(false)?;
            inner.write_all(&room[..read])?;
            inner.set_nonblocking(true)?;
            moved = true;
        }

        if !tls.is_handshaking() && !tls.wants_write() {
            match inner.read(&mut room) {
                Ok(0) => {
                    tls.send_close_notify();
                    tls.write_tls(&mut outer)?;

                    return Ok(());
                }

                Ok(read) => {
                    tls.writer().write_all(&room[..read])?;
                    moved = true;
                }

                Err(trouble) if waits(&trouble) => {}
                Err(trouble) => return Err(trouble),
            }
        }

        while tls.wants_write() {
            match tls.write_tls(&mut outer) {
                Ok(_) => moved = true,
                Err(trouble) if waits(&trouble) => break,
                Err(trouble) => return Err(trouble),
            }
        }

        if !moved {
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

fn second_version(body: Arc<Vec<u8>>, connections: Arc<AtomicU32>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address");

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let body = body.clone();

            connections.fetch_add(1, Ordering::Relaxed);
            std::thread::spawn(move || {
                let _ = smol::block_on(answer_second(stream, body));
            });
        }
    });

    address
}

async fn answer_second(stream: TcpStream, body: Arc<Vec<u8>>) -> Result<(), h2::Error> {
    let stream = Adapted(smol::Async::new(stream).expect("a stream"));
    let mut connection = h2::server::handshake(stream).await?;
    let crew = Rc::new(smol::LocalExecutor::new());

    crew.run(async {
        while let Some(asked) = connection.accept().await {
            let (request, mut respond) = asked?;
            let body = body.clone();

            crew.spawn(async move {
                if request.method() == http::Method::POST {
                    let told = request.headers().clone();
                    let mut asked = request.into_body();
                    let mut heard = Vec::new();

                    while let Some(Ok(piece)) = asked.data().await {
                        let _ = asked.flow_control().release_capacity(piece.len());

                        heard.extend_from_slice(&piece);
                    }

                    let answer = http::Response::builder()
                        .header("x-key", &told["x-key"])
                        .body(())
                        .expect("an answer");

                    if let Ok(mut stream) = respond.send_response(answer, false) {
                        let _ = stream.send_data(heard.into(), true);
                    }

                    return;
                }

                let range = request
                    .headers()
                    .get("range")
                    .and_then(|range| range.to_str().ok()?.strip_prefix("bytes=")?.split_once('-'))
                    .map(|(start, last)| {
                        let start: usize = start.parse().expect("a start");

                        start..last.parse().map_or(body.len(), |last: usize| last + 1)
                    })
                    .unwrap_or(0..body.len());
                let answer = http::Response::builder()
                    .status(206)
                    .header("etag", "\"a\"")
                    .header("content-length", range.len())
                    .header(
                        "content-range",
                        format!("bytes {}-{}/{}", range.start, range.end - 1, body.len()),
                    )
                    .body(())
                    .expect("an answer");
                let Ok(mut stream) = respond.send_response(answer, false) else {
                    return;
                };
                let mut left = Bytes::copy_from_slice(&body[range]);

                while !left.is_empty() {
                    stream.reserve_capacity(left.len().min(64 * 1024));

                    let Some(Ok(room)) =
                        std::future::poll_fn(|context| stream.poll_capacity(context)).await
                    else {
                        return;
                    };
                    let piece = left.split_to(room.min(left.len()));

                    if stream.send_data(piece, left.is_empty()).is_err() {
                        return;
                    }
                }
            })
            .detach();
        }

        Ok(())
    })
    .await
}

fn secure_link(address: SocketAddr, path: &str) -> Source {
    Source::read(&format!("https://localhost:{}{path}", address.port())).expect("a link")
}

#[test]
fn an_encrypted_file_is_loaded_by_the_first_version() {
    let body = noise(6 * MIB, 50);
    let site = Site::start({
        let body = body.clone();

        move |request| Reply::of(request, &body, "\"a\"")
    });
    let address = encrypted(
        site.address,
        include_str!("trust/server.pem"),
        include_str!("trust/server.key"),
        "http/1.1",
    );
    let mut world = World::new();

    let id = world.add(secure_link(address, "/x"));
    let path = world.finished(id);

    assert_same(&path, &body);
}

#[test]
fn the_second_version_is_used_where_the_server_has_it() {
    let body = noise(700 * 1024, 51);
    let connections = Arc::new(AtomicU32::new(0));

    let inner = second_version(body.clone(), connections.clone());
    let address = encrypted(
        inner,
        include_str!("trust/server.pem"),
        include_str!("trust/server.key"),
        "h2",
    );
    let mut world = World::new();

    let first = world.add(secure_link(address, "/first"));

    world.finished(first);

    let ids: Vec<_> = (0..20)
        .map(|number| world.add(secure_link(address, &format!("/{number}"))))
        .collect();

    for id in ids {
        let path = world.finished(id);

        assert_same(&path, &body);
    }

    assert!(connections.load(Ordering::Relaxed) <= 2);
}

#[test]
fn what_is_sent_along_arrives_whole_by_the_second_version_too() {
    let sent = noise(3 * MIB, 53);
    let inner = second_version(noise(10, 54), Arc::default());
    let address = encrypted(
        inner,
        include_str!("trust/server.pem"),
        include_str!("trust/server.key"),
        "h2",
    );
    let ours = certificate(include_str!("trust/ca.pem"));
    let requests = Requests::new(Proxies::None, Trust::These(vec![ours]));
    let to = Address::read(&format!("https://localhost:{}/up", address.port())).expect("address");

    let call = Call {
        fields: vec![("X-Key".to_owned(), Secret::new("tern"))],
        body: Some(sent.as_slice().into()),
        ..Call::to(Method::Post, to)
    };

    let reply = requests.call(&call, &Stop::new()).expect("a reply");

    assert_eq!(reply.status, 200);
    assert!(reply.body == *sent);
    assert!(
        reply
            .fields
            .contains(&("x-key".to_owned(), "tern".to_owned()))
    );
    assert_eq!(call.sent.load(Ordering::Relaxed), 3 * MIB as u64);
}

#[test]
fn a_large_file_by_the_second_version_comes_in_parts_too() {
    let body = noise(40 * MIB, 52);
    let connections = Arc::new(AtomicU32::new(0));

    let inner = second_version(body.clone(), connections.clone());
    let address = encrypted(
        inner,
        include_str!("trust/server.pem"),
        include_str!("trust/server.key"),
        "h2",
    );
    let mut world = World::with(
        Limits {
            down: Some(40 * MIB as u64),
            ..Limits::default()
        },
        |_| {},
    );

    let id = world.add(secure_link(address, "/x"));

    world.until(id, |download| {
        let connections = world
            .fetcher()
            .details(download.id)
            .map(|details| details.connections)
            .unwrap_or_default();

        connections
            .iter()
            .any(|connection| connection.via == Via::Http2 && connection.encrypted)
    });

    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(connections.load(Ordering::Relaxed) > 1);
}

#[test]
fn a_certificate_that_cannot_be_trusted_stops_the_download() {
    let site = Site::start(|request| Reply::of(request, &noise(10, 1), "\"a\""));

    for (certificate, key, trusts, why) in [
        (
            include_str!("trust/expired.pem"),
            include_str!("trust/expired.key"),
            true,
            Distrust::Expired,
        ),
        (
            include_str!("trust/elsewhere.pem"),
            include_str!("trust/elsewhere.key"),
            true,
            Distrust::OtherName,
        ),
        (
            include_str!("trust/server.pem"),
            include_str!("trust/server.key"),
            false,
            Distrust::UnknownIssuer,
        ),
    ] {
        let address = encrypted(site.address, certificate, key, "http/1.1");
        let mut world = World::with(Default::default(), |setup| {
            if !trusts {
                setup.trust = vde_fetching::Trust::These(vec![crate::world::certificate(
                    include_str!("trust/elsewhere.pem"),
                )]);
            }
        });

        let id = world.add(secure_link(address, "/x"));

        assert_eq!(
            world.failed(id),
            Reason::NotTrusted {
                host: "localhost".to_owned(),
                why
            }
        );
    }

    assert!(site.requests().is_empty());
}

#[test]
fn nobody_is_led_from_an_encrypted_page_to_an_open_one_without_being_asked() {
    let open = Site::start(|request| Reply::of(request, &noise(10, 1), "\"a\""));
    let to = format!("http://{}/y", open.address);
    let site = Site::start(move |_| Reply::status(302).with("location", &to));
    let address = encrypted(
        site.address,
        include_str!("trust/server.pem"),
        include_str!("trust/server.key"),
        "http/1.1",
    );
    let mut world = World::new();

    let id = world.add(secure_link(address, "/x"));

    assert!(matches!(
        world.failed(id),
        Reason::LeavesSecureConnection { .. }
    ));
    assert!(open.requests().is_empty());

    world.fetcher().allow_without_encryption(id);
    world.finished(id);
}

#[test]
fn proxies_are_used_for_open_and_encrypted_addresses() {
    let body = noise(100_000, 53);
    let site = Site::start({
        let body = body.clone();

        move |request| {
            let path = request
                .path
                .split_once("//")
                .map_or(request.path.as_str(), |_| "/absolute")
                .to_owned();

            assert!(path == "/absolute" || path == "/inside");

            Reply::of(request, &body, "\"a\"")
        }
    });
    let inner = encrypted(
        site.address,
        include_str!("trust/server.pem"),
        include_str!("trust/server.key"),
        "http/1.1",
    );
    let tunnel = tunnel();
    let mut world = World::with(Default::default(), |setup| {
        setup.proxies = Proxies::These {
            http: Some(format!("http://mira:secret@{}", site.address)),
            https: Some(format!("http://{tunnel}")),
            except: Vec::new(),
        };
    });

    let open = world.add(Source::read("http://files.example/x").expect("a link"));
    let path = world.finished(open);

    assert_same(&path, &body);

    assert_eq!(
        site.requests()[0]
            .fields
            .get("proxy-authorization")
            .map(String::as_str),
        Some("Basic bWlyYTpzZWNyZXQ=")
    );

    let hidden = world.add(secure_link(inner, "/inside"));
    let path = world.finished(hidden);

    assert_same(&path, &body);
}

#[test]
fn a_socks_proxy_is_told_the_name_and_signed_in_to() {
    let body = noise(100_000, 54);
    let site = Site::start({
        let body = body.clone();

        move |request| Reply::of(request, &body, "\"a\"")
    });
    let socks = socks(site.address);
    let mut world = World::with(Default::default(), |setup| {
        setup.proxies = Proxies::These {
            http: Some(format!("socks5h://mira:secret@{socks}")),
            https: None,
            except: Vec::new(),
        };
    });

    let id = world.add(Source::read("http://files.example/x").expect("a link"));
    let path = world.finished(id);

    assert_same(&path, &body);
}

fn socks(to: SocketAddr) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address");

    std::thread::spawn(move || {
        for mut outer in listener.incoming().flatten() {
            hear(&mut outer, &[5, 2, 0, 2]);
            outer.write_all(&[5, 2]).expect("an answer");
            hear(&mut outer, b"\x01\x04mira\x06secret");
            outer.write_all(&[1, 0]).expect("an answer");
            hear(&mut outer, b"\x05\x01\x00\x03\x0dfiles.example\x00\x50");
            outer
                .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 80])
                .expect("an answer");
            join(outer, TcpStream::connect(to).expect("the target"));
        }
    });

    address
}

fn hear(from: &mut TcpStream, expected: &[u8]) {
    let mut room = vec![0; expected.len()];

    from.read_exact(&mut room).expect("a message");

    assert_eq!(room, expected);
}

fn join(mut outer: TcpStream, mut inner: TcpStream) {
    let (mut back, mut forth) = (
        inner.try_clone().expect("a copy"),
        outer.try_clone().expect("a copy"),
    );

    std::thread::spawn(move || io::copy(&mut back, &mut forth));
    std::thread::spawn(move || io::copy(&mut outer, &mut inner));
}

fn tunnel() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address");

    std::thread::spawn(move || {
        for mut outer in listener.incoming().flatten() {
            let Some((method, target, _)) = read_request(&mut outer) else {
                continue;
            };

            assert_eq!(method, "CONNECT");

            let port = target.rsplit_once(':').expect("a port").1;
            let inner = TcpStream::connect(format!("127.0.0.1:{port}")).expect("the target");

            outer
                .write_all(b"HTTP/1.1 200 Connected\r\n\r\n")
                .expect("an answer");
            join(outer, inner);
        }
    });

    address
}

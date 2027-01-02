use std::{
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use vde_fetching::{
    Address, Distrust, Event, Garbled, Limits, Link, Proxies, Reason, Secret, SignIn, Source,
};

use crate::world::{Reply, Site, World, assert_same, noise};

const MIB: usize = 1024 * 1024;

#[derive(Clone)]
struct FtpConfig {
    body: Arc<Vec<u8>>,
    modified: Option<String>,
    support_size: bool,
    support_rest: bool,
    support_epsv: bool,
    pasv_ip: [u8; 4],
    override_data_port: Option<u16>,
    implicit_tls: bool,
    offer_auth_tls: bool,
    break_auth_tls: bool,
    cert_pem: &'static str,
    key_pem: &'static str,
    require_user: Option<(String, String)>,
    cut_first_after: Option<usize>,
    endless_greeting: bool,
    unterminated_greeting: bool,
    is_folder: bool,
    talks_on_before_tls: bool,
    hangs_up_when_cut: bool,
}

impl FtpConfig {
    fn plain(body: Arc<Vec<u8>>) -> Self {
        Self {
            body,
            modified: Some("20260101120000".to_owned()),
            support_size: true,
            support_rest: true,
            support_epsv: true,
            pasv_ip: [127, 0, 0, 1],
            override_data_port: None,
            implicit_tls: false,
            offer_auth_tls: false,
            break_auth_tls: false,
            cert_pem: include_str!("trust/server.pem"),
            key_pem: include_str!("trust/server.key"),
            require_user: None,
            cut_first_after: None,
            endless_greeting: false,
            unterminated_greeting: false,
            is_folder: false,
            talks_on_before_tls: false,
            hangs_up_when_cut: false,
        }
    }
}

struct FtpServer {
    address: SocketAddr,
    retr_count: Arc<AtomicU32>,
    rest_nonzero_count: Arc<AtomicU32>,
    pasv_count: Arc<AtomicU32>,
    stops: Arc<AtomicBool>,
}

impl Drop for FtpServer {
    fn drop(&mut self) {
        self.stops.store(true, Ordering::Relaxed);

        let _ = TcpStream::connect(self.address);
    }
}

impl FtpServer {
    fn start(config: FtpConfig) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("ftp port");
        let address = listener.local_addr().expect("ftp addr");
        let retr_count = Arc::new(AtomicU32::new(0));
        let rest_nonzero_count = Arc::new(AtomicU32::new(0));
        let pasv_count = Arc::new(AtomicU32::new(0));
        let stops = Arc::new(AtomicBool::new(false));
        let tls_config = (config.implicit_tls || config.offer_auth_tls).then(|| {
            Arc::new(
                ServerConfig::builder_with_provider(Arc::new(rustls_graviola::default_provider()))
                    .with_safe_default_protocol_versions()
                    .expect("versions")
                    .with_no_client_auth()
                    .with_single_cert(
                        vec![
                            CertificateDer::from_pem_slice(config.cert_pem.as_bytes())
                                .expect("cert"),
                        ],
                        PrivateKeyDer::from_pem_slice(config.key_pem.as_bytes()).expect("key"),
                    )
                    .expect("server config"),
            )
        });

        let (t_retr, t_rest, t_pasv, t_stops) = (
            retr_count.clone(),
            rest_nonzero_count.clone(),
            pasv_count.clone(),
            stops.clone(),
        );

        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if t_stops.load(Ordering::Relaxed) {
                    break;
                }

                let config = config.clone();
                let tls_config = tls_config.clone();
                let (retr, rest, pasv) = (t_retr.clone(), t_rest.clone(), t_pasv.clone());

                thread::spawn(move || {
                    let _ = handle_ftp_client(stream, config, tls_config, retr, rest, pasv);
                });
            }
        });

        Self {
            address,
            retr_count,
            rest_nonzero_count,
            pasv_count,
            stops,
        }
    }

    fn link(&self, scheme: &str, path: &str) -> Source {
        Source::read(&format!(
            "{scheme}://localhost:{}{path}",
            self.address.port()
        ))
        .expect("link")
    }
}

enum Conn {
    Plain(BufReader<TcpStream>),
    Tls(Box<BufReader<StreamOwned<ServerConnection, TcpStream>>>),
}

impl Conn {
    fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Plain(reader) => {
                reader.get_mut().write_all(bytes)?;
                reader.get_mut().flush()
            }

            Self::Tls(reader) => {
                reader.get_mut().write_all(bytes)?;
                reader.get_mut().flush()
            }
        }
    }

    fn read_line(&mut self, line: &mut String) -> std::io::Result<usize> {
        line.clear();

        match self {
            Self::Plain(reader) => reader.read_line(line),
            Self::Tls(reader) => reader.read_line(line),
        }
    }

    fn upgrade_tls(self, tls_config: Arc<ServerConfig>) -> std::io::Result<Self> {
        let Self::Plain(reader) = self else {
            return Ok(self);
        };
        let stream = reader.into_inner();
        let conn = ServerConnection::new(tls_config).map_err(std::io::Error::other)?;

        let mut tls = StreamOwned::new(conn, stream);

        while tls.conn.is_handshaking() {
            tls.conn.complete_io(&mut tls.sock)?;
        }

        Ok(Self::Tls(Box::new(BufReader::new(tls))))
    }
}

fn handle_ftp_client(
    stream: TcpStream,
    config: FtpConfig,
    tls_config: Option<Arc<ServerConfig>>,
    retr_count: Arc<AtomicU32>,
    rest_nonzero_count: Arc<AtomicU32>,
    pasv_count: Arc<AtomicU32>,
) -> std::io::Result<()> {
    let mut conn = if config.implicit_tls {
        let tls = tls_config.clone().expect("tls config");

        Conn::Plain(BufReader::new(stream)).upgrade_tls(tls)?
    } else {
        Conn::Plain(BufReader::new(stream))
    };

    if config.endless_greeting {
        conn.write_all(b"220-start\r\n")?;

        for _ in 0..300 {
            conn.write_all(b" still going\r\n")?;
        }

        return Ok(());
    }

    if config.unterminated_greeting {
        conn.write_all(b"220-welcome without end\r\n")?;

        return Ok(());
    }

    conn.write_all(b"220-Scripted FTP\r\n220 Ready\r\n")?;

    let mut line = String::new();
    let mut pending_user: Option<String> = None;
    let mut data_listener: Option<TcpListener> = None;
    let mut encrypted_data = config.implicit_tls;
    let mut offset: usize = 0;

    while conn.read_line(&mut line)? > 0 {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let (verb, arg) = trimmed
            .split_once(' ')
            .map_or((trimmed, ""), |(verb, arg)| (verb, arg));

        match verb.to_ascii_uppercase().as_str() {
            "FEAT" => {
                let mut reply = String::from("211-Features:\r\n UTF8\r\n");

                if config.offer_auth_tls {
                    reply.push_str(" AUTH TLS\r\n");
                }

                if config.support_size {
                    reply.push_str(" SIZE\r\n");
                }

                if config.modified.is_some() {
                    reply.push_str(" MDTM\r\n");
                }

                if config.support_rest {
                    reply.push_str(" REST STREAM\r\n");
                }

                reply.push_str("211 End\r\n");
                conn.write_all(reply.as_bytes())?;
            }

            "AUTH" if arg.eq_ignore_ascii_case("TLS") => {
                if config.break_auth_tls {
                    conn.write_all(b"500 TLS broken\r\n")?;
                } else if let Some(tls) = &tls_config {
                    conn.write_all(if config.talks_on_before_tls {
                        b"234 Proceed with TLS\r\n200 Said by somebody between\r\n"
                    } else {
                        b"234 Proceed with TLS\r\n"
                    })?;
                    conn = conn.upgrade_tls(tls.clone())?;
                } else {
                    conn.write_all(b"502 No TLS\r\n")?;
                }
            }

            "PBSZ" => conn.write_all(b"200 PBSZ ok\r\n")?,

            "PROT" => {
                encrypted_data = arg.eq_ignore_ascii_case("P");
                conn.write_all(b"200 PROT ok\r\n")?;
            }

            "USER" => {
                pending_user = Some(arg.to_owned());
                conn.write_all(b"331 Password required\r\n")?;
            }

            "PASS" => match &config.require_user {
                Some((expected_user, expected_pass)) => {
                    if pending_user.as_deref() == Some(expected_user.as_str())
                        && arg == expected_pass
                    {
                        conn.write_all(b"230 Logged in\r\n")?;
                    } else {
                        conn.write_all(b"530 Login incorrect\r\n")?;
                    }
                }

                None => conn.write_all(b"230 Anonymous logged in\r\n")?,
            },

            "OPTS" => conn.write_all(b"200 UTF8 on\r\n")?,
            "TYPE" => conn.write_all(b"200 Type set to I\r\n")?,

            "SIZE" => {
                if config.is_folder {
                    conn.write_all(b"550 Not a plain file\r\n")?;
                } else if config.support_size {
                    conn.write_all(format!("213 {}\r\n", config.body.len()).as_bytes())?;
                } else {
                    conn.write_all(b"502 SIZE unsupported\r\n")?;
                }
            }

            "MDTM" => match &config.modified {
                Some(stamp) if !config.is_folder => {
                    conn.write_all(format!("213 {stamp}\r\n").as_bytes())?;
                }

                _ => conn.write_all(b"502 MDTM unsupported\r\n")?,
            },

            "CWD" => {
                if config.is_folder {
                    conn.write_all(b"250 Directory changed\r\n")?;
                } else {
                    conn.write_all(b"550 Not a directory\r\n")?;
                }
            }

            "EPSV" => {
                if !config.support_epsv {
                    conn.write_all(b"502 EPSV refused\r\n")?;
                } else if let Some(port) = config.override_data_port {
                    conn.write_all(
                        format!("229 Entering Extended Passive Mode (|||{port}|)\r\n").as_bytes(),
                    )?;
                } else {
                    let listener = TcpListener::bind("127.0.0.1:0")?;
                    let port = listener.local_addr()?.port();

                    data_listener = Some(listener);
                    conn.write_all(
                        format!("229 Entering Extended Passive Mode (|||{port}|)\r\n").as_bytes(),
                    )?;
                }
            }

            "PASV" => {
                pasv_count.fetch_add(1, Ordering::Relaxed);

                let port = if let Some(port) = config.override_data_port {
                    port
                } else {
                    let listener = TcpListener::bind("127.0.0.1:0")?;
                    let port = listener.local_addr()?.port();

                    data_listener = Some(listener);
                    port
                };
                let [a, b, c, d] = config.pasv_ip;
                let (p1, p2) = (port >> 8, port & 0xff);

                conn.write_all(
                    format!("227 Entering Passive Mode ({a},{b},{c},{d},{p1},{p2})\r\n").as_bytes(),
                )?;
            }

            "REST" => {
                if !config.support_rest {
                    conn.write_all(b"502 REST refused\r\n")?;
                } else {
                    offset = arg.parse().unwrap_or(0);

                    if offset > 0 {
                        rest_nonzero_count.fetch_add(1, Ordering::Relaxed);
                    }

                    conn.write_all(b"350 Restarting\r\n")?;
                }
            }

            "RETR" => {
                if config.is_folder {
                    conn.write_all(b"550 Is a directory\r\n")?;
                    continue;
                }

                let attempt = retr_count.fetch_add(1, Ordering::Relaxed);
                let Some(listener) = data_listener.take() else {
                    conn.write_all(b"425 No data connection\r\n")?;
                    continue;
                };

                conn.write_all(b"150 Opening data connection\r\n")?;

                let (mut data, _) = listener.accept()?;
                let slice = &config.body[offset.min(config.body.len())..];
                let to_send = match config.cut_first_after {
                    Some(limit) if attempt == 0 => &slice[..limit.min(slice.len())],
                    _ => slice,
                };

                if encrypted_data {
                    let tls = tls_config.clone().expect("tls config");
                    let server_conn = ServerConnection::new(tls).map_err(std::io::Error::other)?;
                    let mut tls_data = StreamOwned::new(server_conn, data);

                    let _ = tls_data.write_all(to_send);
                    let _ = tls_data.flush();
                } else {
                    let _ = data.write_all(to_send);
                    let _ = data.flush();
                }

                offset = 0;

                if config.cut_first_after.is_some() && attempt == 0 {
                    if config.hangs_up_when_cut {
                        return Ok(());
                    }

                    let _ = conn.write_all(b"426 Connection closed; transfer aborted\r\n");
                } else {
                    let _ = conn.write_all(b"226 Transfer complete\r\n");
                }
            }

            "ABOR" => conn.write_all(b"226 Aborted\r\n")?,

            "QUIT" => {
                conn.write_all(b"221 Goodbye\r\n")?;
                break;
            }

            _ => conn.write_all(b"500 Unknown command\r\n")?,
        }
    }

    Ok(())
}

#[test]
fn ftp_downloads_a_whole_file_and_in_parts() {
    let body = noise(4 * MIB + 13, 71);
    let server = FtpServer::start(FtpConfig::plain(body.clone()));
    let mut world = World::new();

    let id = world.add(server.link("ftp", "/pub/atlas.bin"));
    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(server.rest_nonzero_count.load(Ordering::Relaxed) >= 1);
}

#[test]
fn ftp_resumes_after_a_stop_and_restart() {
    let body = noise(3 * MIB, 72);
    let mut cfg = FtpConfig::plain(body.clone());

    cfg.cut_first_after = Some(512 * 1024);

    let server = FtpServer::start(cfg);
    let mut world = World::new();

    let id = world.add(server.link("ftp", "/pub/resumed.bin"));
    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(server.retr_count.load(Ordering::Relaxed) >= 2);
}

#[test]
fn ftp_resumes_from_journal_across_a_full_restart() {
    let body = noise(3 * MIB, 83);
    let server = FtpServer::start(FtpConfig::plain(body.clone()));
    let mut world = World::with(
        Limits {
            down: Some(512 * 1024),
            connections_by_server: 2,
            connections_by_download: 2,
            ..Limits::default()
        },
        |_| {},
    );

    let id = world.add(server.link("ftp", "/pub/journal.bin"));

    world.until(id, |download| download.done >= 512 * 1024);
    world.fetcher().pause(&[id]);
    world.until(id, |download| download.state == vde_fetching::State::Paused);
    world.start_again();
    world.fetcher().set_limits(Limits::default());
    world.fetcher().resume(&[id]);

    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(server.rest_nonzero_count.load(Ordering::Relaxed) >= 1);
}

#[test]
fn ftp_works_without_rest_and_without_size() {
    let body = noise(300 * 1024, 73);

    for (support_rest, support_size) in [(false, true), (true, false), (false, false)] {
        let mut cfg = FtpConfig::plain(body.clone());

        cfg.support_rest = support_rest;
        cfg.support_size = support_size;

        let server = FtpServer::start(cfg);
        let mut world = World::new();

        let id = world.add(server.link("ftp", "/pub/plain.bin"));
        let path = world.finished(id);

        assert_same(&path, &body);
    }
}

#[test]
fn ftp_falls_back_to_pasv_and_ignores_the_host_in_its_answer() {
    let body = noise(128 * 1024, 74);
    let mut cfg = FtpConfig::plain(body.clone());

    cfg.support_epsv = false;
    cfg.pasv_ip = [192, 0, 2, 99];

    let server = FtpServer::start(cfg);
    let mut world = World::new();

    let id = world.add(server.link("ftp", "/pub/pasv.bin"));
    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(server.pasv_count.load(Ordering::Relaxed) >= 1);
}

#[test]
fn ftp_refuses_privileged_data_ports_like_port_22() {
    let body = noise(16 * 1024, 75);

    for support_epsv in [true, false] {
        let mut cfg = FtpConfig::plain(body.clone());

        cfg.support_epsv = support_epsv;
        cfg.override_data_port = Some(22);

        let server = FtpServer::start(cfg);
        let mut world = World::new();

        let id = world.add(server.link("ftp", "/pub/port22.bin"));
        let reason = world.failed(id);

        assert!(
            matches!(
                reason,
                Reason::Garbled {
                    what: Garbled::DataPort,
                    ..
                }
            ),
            "{reason:?}"
        );
    }
}

#[test]
fn ftp_refuses_endless_and_unterminated_replies() {
    let body = noise(4096, 76);

    for (endless, unterminated) in [(true, false), (false, true)] {
        let mut cfg = FtpConfig::plain(body.clone());

        cfg.endless_greeting = endless;
        cfg.unterminated_greeting = unterminated;

        let server = FtpServer::start(cfg);
        let mut world = World::new();

        let id = world.add(server.link("ftp", "/pub/bad.bin"));
        let reason = world.failed(id);

        assert!(
            matches!(
                reason,
                Reason::Garbled {
                    what: Garbled::Reply,
                    ..
                }
            ),
            "{reason:?}"
        );
    }
}

#[test]
fn ftp_upgrades_with_auth_tls_and_ftps_works_from_the_first_byte() {
    let body = noise(256 * 1024, 77);

    let mut explicit = FtpConfig::plain(body.clone());

    explicit.offer_auth_tls = true;

    let explicit_server = FtpServer::start(explicit);
    let mut world = World::new();

    let id = world.add(explicit_server.link("ftp", "/pub/explicit.bin"));

    assert_same(&world.finished(id), &body);

    let mut implicit = FtpConfig::plain(body.clone());

    implicit.implicit_tls = true;

    let implicit_server = FtpServer::start(implicit);
    let id = world.add(implicit_server.link("ftps", "/pub/implicit.bin"));

    assert_same(&world.finished(id), &body);
}

#[test]
fn ftp_fails_when_tls_is_offered_and_broken_without_falling_back() {
    let body = noise(16 * 1024, 78);
    let mut cfg = FtpConfig::plain(body);

    cfg.offer_auth_tls = true;
    cfg.break_auth_tls = true;

    let server = FtpServer::start(cfg);
    let mut world = World::new();

    let id = world.add(server.link("ftp", "/pub/broken-tls.bin"));
    let reason = world.failed(id);

    assert!(matches!(reason, Reason::TlsFailed { .. }), "{reason:?}");
}

#[test]
fn what_was_said_before_the_encryption_is_not_taken_for_an_answer_within_it() {
    let mut cfg = FtpConfig::plain(noise(16 * 1024, 78));

    cfg.offer_auth_tls = true;
    cfg.talks_on_before_tls = true;

    let server = FtpServer::start(cfg);
    let mut world = World::new();

    let id = world.add(server.link("ftp", "/pub/injected.bin"));
    let reason = world.failed(id);

    assert!(matches!(reason, Reason::TlsFailed { .. }), "{reason:?}");
}

#[test]
fn a_file_of_unknown_length_that_breaks_off_is_not_taken_for_whole() {
    let body = noise(300 * 1024, 81);
    let mut cfg = FtpConfig::plain(body.clone());

    cfg.support_size = false;
    cfg.cut_first_after = Some(100 * 1024);
    cfg.hangs_up_when_cut = true;

    let server = FtpServer::start(cfg);
    let mut world = World::new();

    let id = world.add(server.link("ftp", "/pub/cut.bin"));

    assert_same(&world.finished(id), &body);
}

#[test]
fn ftps_refuses_a_wrong_certificate() {
    let body = noise(16 * 1024, 79);
    let mut cfg = FtpConfig::plain(body);

    cfg.implicit_tls = true;
    cfg.cert_pem = include_str!("trust/elsewhere.pem");
    cfg.key_pem = include_str!("trust/elsewhere.key");

    let server = FtpServer::start(cfg);
    let mut world = World::new();

    let id = world.add(server.link("ftps", "/pub/wrong-cert.bin"));
    let reason = world.failed(id);

    assert!(
        matches!(
            reason,
            Reason::NotTrusted {
                why: Distrust::OtherName,
                ..
            }
        ),
        "{reason:?}"
    );
}

#[test]
fn ftp_refuses_plain_credentials_until_allowed_and_reports_wrong_password() {
    let body = noise(32 * 1024, 80);
    let mut cfg = FtpConfig::plain(body.clone());

    cfg.require_user = Some(("ada".to_owned(), "correct".to_owned()));

    let server = FtpServer::start(cfg);
    let mut world = World::new();
    let (source, sign_in) = Source::read_with_sign_in(&format!(
        "ftp://ada:wrong@localhost:{}/pub/secret.bin",
        server.address.port()
    ))
    .expect("source");

    let mut order = vde_fetching::Order::new(source, world.folder.clone());

    order.sign_in = sign_in;

    let id = world.fetcher().add(order).expect("added");
    let reason = world.failed(id);

    assert!(
        matches!(reason, Reason::PlainTextSignIn { .. }),
        "{reason:?}"
    );

    world.fetcher().allow_without_encryption(id);

    let refused = world.event(|event| match event {
        Event::NeedsSignIn {
            id: who, refused, ..
        } if *who == id => Some(*refused),
        _ => None,
    });

    assert!(refused);

    world.fetcher().sign_in(
        id,
        SignIn::Password {
            user: "ada".to_owned(),
            password: Secret::new("correct"),
        },
    );

    let path = world.finished(id);

    assert_same(&path, &body);
}

#[test]
fn ftp_refuses_folders_and_proxies_and_supports_mixed_http_mirrors() {
    let body = noise(2 * MIB, 81);
    let mut folder_cfg = FtpConfig::plain(body.clone());

    folder_cfg.is_folder = true;

    let folder_server = FtpServer::start(folder_cfg);
    let mut world = World::new();

    let slash_id = world.add(folder_server.link("ftp", "/pub/dir/"));

    assert_eq!(world.failed(slash_id), Reason::IsAFolder);

    let dir_id = world.add(folder_server.link("ftp", "/pub/dir"));

    assert_eq!(world.failed(dir_id), Reason::IsAFolder);

    let ftp_server = FtpServer::start(FtpConfig::plain(body.clone()));
    let http_site = Site::start({
        let body = body.clone();

        move |request| Reply::of(request, &body, "\"mixed\"")
    });
    let mut link = Link::to(
        Address::read(&format!(
            "ftp://localhost:{}/pub/mixed.bin",
            ftp_server.address.port()
        ))
        .expect("ftp"),
    );

    link.mirrors.push(
        Address::read(&format!(
            "http://127.0.0.1:{}/mixed.bin",
            http_site.address.port()
        ))
        .expect("http"),
    );

    let mixed_id = world.add(Source::Link(link));

    assert_same(&world.finished(mixed_id), &body);

    let mut proxied = World::with(Limits::default(), |setup| {
        setup.proxies = Proxies::These {
            http: Some("http://127.0.0.1:1".to_owned()),
            https: None,
            except: Vec::new(),
        };
        setup.attempts = 1;
    });

    let proxied_id = proxied.add(ftp_server.link("ftp", "/pub/mixed.bin"));
    let reason = proxied.failed(proxied_id);

    assert!(
        matches!(reason, Reason::ProxyNotSupported { ref scheme } if scheme == "ftp"),
        "{reason:?}"
    );

    let _ = Duration::from_secs(0);
}

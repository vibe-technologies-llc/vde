use std::{
    fs,
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use vde_fetching::{Address, Limits, Link, Proxies, Reason, Source};
use vde_sftp::{
    Ssh,
    stand_in::{Folder, Says, Server, made_up},
};

use crate::world::{Reply, Site, World, assert_same, noise};

const MIB: usize = 1024 * 1024;

#[test]
fn sftp_downloads_through_the_stand_in_and_refuses_folders() {
    let payload = b"hello from the sftp stand-in!".to_vec();
    let served = payload.clone();
    let mut world = World::with(Limits::default(), move |setup| {
        let served = served.clone();

        setup.sftp_dial = Some(Arc::new(move |_, _, _| {
            let served = served.clone();

            Ok(made_up(move |asked| match asked.kind {
                17 => Says::Attrs(0o100_644, served.len() as u64),
                3 => Says::Handle,

                5 => {
                    let handle_len =
                        u32::from_be_bytes(asked.body[..4].try_into().unwrap()) as usize;
                    let at = 4 + handle_len;
                    let offset =
                        u64::from_be_bytes(asked.body[at..at + 8].try_into().unwrap()) as usize;
                    let length = u32::from_be_bytes(asked.body[at + 8..at + 12].try_into().unwrap())
                        as usize;

                    if offset >= served.len() {
                        Says::Status(1)
                    } else {
                        let end = (offset + length).min(served.len());

                        Says::Data(served[offset..end].to_vec())
                    }
                }

                4 => Says::Status(0),
                _ => Says::Status(8),
            }))
        }));
    });

    let id = world.add(Source::read("sftp://box/pub/hello.txt").expect("sftp"));

    assert_same(&world.finished(id), &payload);

    let slash = world.add(Source::read("sftp://box/pub/folder/").expect("folder"));

    assert_eq!(world.failed(slash), Reason::IsAFolder);

    let mut folder_world = World::with(Limits::default(), |setup| {
        setup.sftp_dial = Some(Arc::new(|_, _, _| {
            Ok(made_up(|asked| match asked.kind {
                17 => Says::Attrs(0o040_755, 4096),
                _ => Says::Status(2),
            }))
        }));
    });

    let dir = folder_world.add(Source::read("sftp://box/pub/folder").expect("dir"));

    assert_eq!(folder_world.failed(dir), Reason::IsAFolder);
}

#[test]
fn sftp_downloads_in_parts_resumes_mixes_mirrors_and_pipelines_over_sftp_server() {
    let folder = Folder::new("fetching-sftp");
    let body = noise(3 * MIB + 17, 91);
    let file_path = folder.path().join("atlas.bin");

    fs::write(&file_path, &*body).expect("write fixture");

    let servers = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let kept_servers = servers.clone();
    let dials = Arc::new(AtomicU32::new(0));
    let counted = dials.clone();

    let mut world = World::with(Limits::default(), move |setup| {
        let kept = kept_servers.clone();
        let counted = counted.clone();

        setup.sftp_dial = Some(Arc::new(move |_, _, _| {
            counted.fetch_add(1, Ordering::Relaxed);

            let (server, sftp) = Server::started();

            kept.lock().push(server);
            Ok(sftp)
        }));
    });

    let url = format!("sftp://box{}", file_path.display());
    let id = world.add(Source::read(&url).expect("sftp link"));

    assert_same(&world.finished(id), &body);

    assert!(dials.load(Ordering::Relaxed) >= 2);

    let dir_url = format!("sftp://box{}", folder.path().display());
    let dir_id = world.add(Source::read(&dir_url).expect("dir link"));

    assert_eq!(world.failed(dir_id), Reason::IsAFolder);

    let http_site = Site::start({
        let body = body.clone();

        move |request| Reply::of(request, &body, "\"sftp-mixed\"")
    });
    let mut link = Link::to(Address::read(&url).expect("sftp"));

    link.mirrors.push(
        Address::read(&format!(
            "http://127.0.0.1:{}/atlas.bin",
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

    let proxied_id = proxied.add(Source::read(&url).expect("sftp"));

    assert!(matches!(
        proxied.failed(proxied_id),
        Reason::ProxyNotSupported { ref scheme } if scheme == "sftp"
    ));

    let far_servers = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let far_kept = far_servers.clone();
    let mut far_world = World::with(Limits::default(), move |setup| {
        let kept = far_kept.clone();

        setup.limits.connections_by_server = 1;
        setup.limits.connections_by_download = 1;
        setup.sftp_dial = Some(Arc::new(move |_, _, _| {
            let (server, sftp) = Server::far_away(Duration::from_millis(15));

            kept.lock().push(server);
            Ok(sftp)
        }));
    });
    let began = Instant::now();
    let far_id = far_world.add(Source::read(&url).expect("far sftp"));

    assert_same(&far_world.finished(far_id), &body);

    assert!(
        began.elapsed() < Duration::from_secs(6),
        "pipelined reads took {:?}",
        began.elapsed()
    );
}

struct LocalSshd {
    folder: Folder,
    daemon: Child,
    port: u16,
}

impl LocalSshd {
    fn start(name: &str) -> Self {
        let folder = Folder::new(&format!("fetching-sshd-{name}"));
        let at = |file: &str| folder.path().join(file);

        keygen(&at("host"));
        keygen(&at("key"));
        fs::copy(at("key.pub"), at("authorized_keys")).unwrap();

        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let config = format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\n\
             PidFile none\nStrictModes no\nUsePAM no\nPasswordAuthentication no\n\
             KbdInteractiveAuthentication no\nSubsystem sftp internal-sftp\n",
            at("host").display(),
            at("authorized_keys").display(),
        );

        fs::write(at("sshd_config"), config).unwrap();

        let daemon = Command::new("/usr/bin/sshd")
            .args(["-D", "-e", "-f"])
            .arg(at("sshd_config"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("sshd");
        let began = Instant::now();

        while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err() {
            assert!(began.elapsed() < Duration::from_secs(10), "sshd silent");

            thread::sleep(Duration::from_millis(10));
        }

        Self {
            folder,
            daemon,
            port,
        }
    }

    fn trust_key(&self, key: &str) {
        let public = fs::read_to_string(self.folder.path().join(format!("{key}.pub"))).unwrap();
        let line = format!("[127.0.0.1]:{} {public}", self.port);

        fs::write(self.folder.path().join("known_hosts"), line).unwrap();
    }

    fn ssh(&self) -> Ssh {
        let at = |file: &str| self.folder.path().join(file);
        let config = format!(
            "Host *\nIdentityFile {}\nIdentitiesOnly yes\nIdentityAgent none\n\
             UserKnownHostsFile {}\nGlobalKnownHostsFile /dev/null\n\
             UpdateHostKeys no\n",
            at("key").display(),
            at("known_hosts").display(),
        );

        fs::write(at("ssh_config"), config).unwrap();

        Ssh {
            program: "/usr/bin/ssh".into(),
            first: vec!["-F".into(), at("ssh_config").into()],
            askpass: None,
            longest_to_connect: Duration::from_secs(20),
        }
    }
}

impl Drop for LocalSshd {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

fn keygen(at: &Path) {
    let status = Command::new("/usr/bin/ssh-keygen")
        .args(["-q", "-t", "ed25519", "-C", "test", "-N", "", "-f"])
        .arg(at)
        .stdin(Stdio::null())
        .status()
        .expect("ssh-keygen");

    assert!(status.success());
}

#[test]
fn sftp_downloads_over_real_sshd_and_refuses_changed_host_keys() {
    let sshd = LocalSshd::start("real");
    let body = noise(512 * 1024, 92);
    let file = sshd.folder.path().join("real.bin");

    fs::write(&file, &*body).unwrap();
    sshd.trust_key("host");

    let ssh = sshd.ssh();
    let mut world = World::with(Limits::default(), move |setup| {
        setup.sftp_ssh = Some(ssh.clone());
    });
    let url = format!("sftp://127.0.0.1:{}{}", sshd.port, file.display());

    let id = world.add(Source::read(&url).expect("sftp"));

    assert_same(&world.finished(id), &body);

    keygen(&sshd.folder.path().join("other"));
    sshd.trust_key("other");

    let bad_ssh = sshd.ssh();
    let mut bad_world = World::with(Limits::default(), move |setup| {
        setup.sftp_ssh = Some(bad_ssh.clone());
        setup.attempts = 1;
    });

    let bad_id = bad_world.add(Source::read(&url).expect("sftp"));

    assert!(matches!(
        bad_world.failed(bad_id),
        Reason::HostKeyChanged { .. }
    ));
}

#[test]
fn sftp_resumes_from_journal_across_a_full_restart() {
    let folder = Folder::new("fetching-sftp-resume");
    let body = noise(3 * MIB, 93);
    let file_path = folder.path().join("resumed.bin");

    fs::write(&file_path, &*body).expect("write fixture");

    let servers = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let kept = servers.clone();
    let mut world = World::with(
        Limits {
            down: Some(512 * 1024),
            connections_by_server: 2,
            connections_by_download: 2,
            ..Limits::default()
        },
        move |setup| {
            let kept = kept.clone();

            setup.sftp_dial = Some(Arc::new(move |_, _, _| {
                let (server, sftp) = Server::started();

                kept.lock().push(server);
                Ok(sftp)
            }));
        },
    );

    let url = format!("sftp://box{}", file_path.display());
    let id = world.add(Source::read(&url).expect("sftp"));

    world.until(id, |download| download.done >= 512 * 1024);
    world.fetcher().pause(&[id]);
    world.until(id, |download| download.state == vde_fetching::State::Paused);
    world.start_again();
    world.fetcher().set_limits(Limits::default());
    world.fetcher().resume(&[id]);

    assert_same(&world.finished(id), &body);
}

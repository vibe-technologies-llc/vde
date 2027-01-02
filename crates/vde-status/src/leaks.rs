use std::{
    env, fs,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    io::Errno,
    net::{
        AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType,
        netlink::{GENERIC, SocketAddrNetlink},
        recv, sendto, socket_with,
    },
};
use vde_config::TunnelAppsMode;
use vde_work::{
    BYPASS_MARK, SteerMode, TUNNEL_APP_MARK, TUNNEL_APPS_BPF_PIN_ROOT,
    TUNNEL_APPS_PROTOCOL_VERSION, TUNNEL_APPS_STATE_ROOT, TunnelAppsAction, TunnelAppsOutcome,
    TunnelAppsRequest, TunnelAppsRule, TunnelAppsTrouble,
};
use zbus::{Connection, block_on};

use crate::{
    address::Address,
    around::{Around, Settings, Tunnel, tunnels},
    blocking::Aside,
    keeper::keep_the_tunnels,
    kept_tunnel::{KeptTunnel, Ways, settings_at},
    pulse::{Answer, Pulse, Pulses},
    wireguard::{Key, Peer, WireGuard, decoded},
};

const SEALED: &str = include_str!("leaks/sealed.sh");
const IS_SEALED: &str = "/run/sealed";
const SETTINGS_IN: &str = "/run/home";

const OURS: &str = "Y2xpZW50LXByaXZhdGUta2V5LW9mLXRoZS10ZXN0ISE=";
const OF_THE_SERVER: &str = "c2VydmVyLXByaXZhdGUta2V5LW9mLXRoZS10ZXN0ISE=";

const OUTSIDE: [&str; 2] = ["198.51.100.9:7", "[2001:db8:9::9]:7"];
const NAMES: [&str; 3] = ["192.168.77.1:53", "198.51.100.9:53", "[2001:db8:9::9]:53"];
const HOUSE: &str = "192.168.77.1:7";
const IN_THE_TUNNEL: &str = "10.8.0.1";

const BLOCKS: Ways = Ways {
    by_itself: false,
    blocks: true,
    lets_the_house_through: true,
    apps_mode: vde_config::TunnelAppsMode::All,
};

struct Lab {
    connection: Connection,
    manager: Child,
    _outside: Vec<Child>,
}

impl Lab {
    fn new() -> Self {
        assert!(Path::new(IS_SEALED).exists());

        let outside = outside(&["leaks::what_answers_outside"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let manager = network_manager();
        let connection = block_on(Connection::system()).unwrap();

        ran("nmcli device set eth0 managed yes");
        ran(
            "nmcli connection add type ethernet ifname eth0 con-name wire \
             ipv4.method manual ipv4.addresses 192.168.77.2/24 ipv4.gateway 192.168.77.1 \
             ipv4.dns 192.168.77.1 ipv6.method manual ipv6.addresses 2001:db8:77::2/64 \
             ipv6.gateway 2001:db8:77::1",
        );
        ran("nmcli connection up wire");

        let lab = Self {
            connection,
            manager,
            _outside: vec![outside],
        };

        lab.comes("the way out", || OUTSIDE.into_iter().all(answers));
        lab
    }

    fn comes(&self, what: &str, is_so: impl Fn() -> bool) {
        const PATIENCE: Duration = Duration::from_secs(12);

        let until = Instant::now() + PATIENCE;

        while !is_so() {
            assert!(Instant::now() < until, "{what} does not come");

            thread::sleep(Duration::from_millis(100));
        }
    }

    fn kept(&self) -> KeptTunnel {
        block_on(KeptTunnel::read_over(
            &self.connection,
            self.tunnel().kept(),
        ))
        .unwrap()
    }

    fn tunnel(&self) -> Tunnel {
        block_on(tunnels(&self.connection))
            .unwrap()
            .into_iter()
            .find(|tunnel| tunnel.name == "office")
            .unwrap()
    }

    fn settings(&self) -> Settings {
        block_on(settings_at(&self.connection, self.tunnel().kept())).unwrap()
    }

    fn turn(&self, ways: Ways) -> KeptTunnel {
        block_on(self.kept().turned_over(&self.connection, ways)).unwrap()
    }

    fn open(&self) {
        block_on(self.tunnel().opened_over(&self.connection)).unwrap();
    }

    fn close(&self) {
        block_on(self.tunnel().closed_over(&self.connection)).unwrap();
    }

    fn starts_again(&mut self) {
        self.manager.kill().unwrap();
        self.manager.wait().unwrap();
        self.manager = network_manager();
    }

    fn servers_of_names(&self) -> Vec<String> {
        fs::read_to_string("/run/NetworkManager/resolv.conf")
            .unwrap()
            .lines()
            .filter_map(|line| line.strip_prefix("nameserver "))
            .map(str::to_owned)
            .collect()
    }

    fn adds_a_tunnel(&self) {
        let made = WireGuard {
            name: "office".to_owned(),
            private_key: Key::read(OURS).unwrap(),
            addresses: ["10.8.0.2/32", "fd08::2/128"]
                .iter()
                .filter_map(|address| Address::read(address))
                .collect(),
            dns: vec![IN_THE_TUNNEL.parse().unwrap()],
            peers: vec![Peer {
                public_key: Key::read(OF_THE_SERVER)
                    .and_then(|key| key.public())
                    .unwrap(),
                endpoint: Some("203.0.113.5:51820".to_owned()),
                allowed: ["0.0.0.0/0", "::/0"]
                    .iter()
                    .filter_map(|address| Address::read(address))
                    .collect(),
                ..Peer::default()
            }],
            ..WireGuard::default()
        };

        block_on(made.added_over(&self.connection)).unwrap();
    }

    fn nothing_gets_out(&self, when: &str) {
        let looks = OUTSIDE
            .into_iter()
            .chain(NAMES)
            .map(|to| thread::spawn(move || (to, answers(to))));
        let looks: Vec<_> = looks.collect();

        for look in looks {
            let (to, is_reached) = look.join().unwrap();

            assert!(!is_reached, "{to} is reached {when}");
        }
    }

    fn everything_gets_out(&self) {
        self.comes("the way out", || OUTSIDE.into_iter().all(answers));
    }

    fn trusts(&self, networks: &[&str]) {
        let folder = Path::new(SETTINGS_IN).join("vde");

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("settings.toml"),
            format!("[vpn]\ntrusted = {networks:?}\n"),
        )
        .unwrap();
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = self.manager.kill();
    }
}

fn network_manager() -> Child {
    let manager = Command::new("NetworkManager")
        .arg("--debug")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    while !Command::new("nmcli")
        .args(["general", "status"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
    {
        thread::sleep(Duration::from_millis(50));
    }

    manager
}

fn ran(line: &str) {
    let done = Command::new("sh").args(["-c", line]).output().unwrap();

    assert!(done.status.success(), "{line}: {done:?}");
}

fn outside(test: &[&str]) -> Command {
    let mut command = Command::new("ip");

    command
        .args(["netns", "exec", "outside"])
        .arg(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "--nocapture"])
        .args(test);
    command
}

fn answers(to: &str) -> bool {
    const PATIENCE: Duration = Duration::from_millis(400);

    let to: SocketAddr = to.parse().unwrap();
    let from = if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };

    let asked = || -> io::Result<()> {
        let socket = UdpSocket::bind(from)?;

        socket.set_read_timeout(Some(PATIENCE))?;
        socket.connect(to)?;
        socket.send(b"is anybody there")?;
        socket.recv(&mut [0; 32]).map(|_| ())
    };

    asked().is_ok()
}

fn server_comes() {
    ran("ip netns exec outside sh -ec '
         ip link add wgs type wireguard
         ip addr add 10.8.0.1/24 dev wgs
         ip addr add fd08::1/64 dev wgs nodad
         ip link set wgs up'");

    let set = outside(&["leaks::what_makes_the_server"]).output().unwrap();

    assert!(set.status.success(), "{set:?}");
}

fn server_goes() {
    ran("ip -n outside link del wgs");
}

fn attribute(kind: u16, told: &[u8]) -> Vec<u8> {
    let long = told.len() + 4;
    let mut made = [&(long as u16).to_ne_bytes()[..], &kind.to_ne_bytes(), told].concat();

    made.resize(long.next_multiple_of(4), 0);
    made
}

fn asked_of_the_kernel(family: u16, command: u8, attributes: &[u8]) -> Vec<u8> {
    const ASKS_AND_WAITS: u16 = 5;
    const HEAD: usize = 20;

    let socket = socket_with(
        AddressFamily::NETLINK,
        SocketType::RAW,
        SocketFlags::CLOEXEC,
        Some(GENERIC),
    )
    .unwrap();
    let message = [
        &((HEAD + attributes.len()) as u32).to_ne_bytes()[..],
        &family.to_ne_bytes(),
        &ASKS_AND_WAITS.to_ne_bytes(),
        &[0; 8],
        &[command, 1, 0, 0],
        attributes,
    ]
    .concat();

    sendto(
        &socket,
        &message,
        SendFlags::empty(),
        &SocketAddrNetlink::new(0, 0),
    )
    .unwrap();

    let mut room = vec![0; 16 * 1024];

    let (long, _) = recv(&socket, &mut room[..], RecvFlags::empty()).unwrap();

    room.truncate(long);
    room
}

fn refusal(answer: &[u8]) -> Option<Errno> {
    const ERROR: u16 = 2;

    let kind = u16::from_ne_bytes(answer[4..6].try_into().unwrap());
    let number = i32::from_ne_bytes(answer[16..20].try_into().unwrap());

    (kind == ERROR && number != 0).then(|| Errno::from_raw_os_error(-number))
}

fn sealed(test: &str) {
    let done = Command::new("unshare")
        .args(["-Urnmpf", "--mount-proc", "--kill-child", "sh", "-c"])
        .arg(format!("{SEALED}\nexec \"$@\""))
        .arg("sealed")
        .arg(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "--nocapture", test])
        .env("XDG_CONFIG_HOME", SETTINGS_IN)
        .env_remove("DBUS_SYSTEM_BUS_ADDRESS")
        .output()
        .unwrap();

    io::stdout().write_all(&done.stdout).unwrap();
    io::stderr().write_all(&done.stderr).unwrap();

    assert!(done.status.success());
}

#[test]
#[ignore = "needs unshare with user namespaces, NetworkManager and WireGuard"]
fn nothing_goes_past_a_tunnel_that_blocks() {
    sealed("leaks::a_tunnel_that_blocks");
}

#[test]
#[ignore = "needs unshare with user namespaces, NetworkManager and WireGuard"]
fn a_tunnel_follows_the_networks_it_trusts() {
    sealed("leaks::a_tunnel_by_itself");
}

#[test]
#[ignore = "needs unshare with user namespaces, NetworkManager and WireGuard"]
fn nothing_gets_out_before_the_tunnel_as_the_computer_starts() {
    sealed("leaks::a_start_of_the_computer");
}

#[test]
#[ignore = "only the tests above start it"]
fn a_tunnel_that_blocks() {
    let mut lab = Lab::new();

    lab.adds_a_tunnel();

    let before = lab.settings();
    let read = lab.turn(BLOCKS);

    assert_eq!(read.ways, BLOCKS);
    assert!(!lab.tunnel().is_turned_on());

    lab.open();

    assert!(lab.tunnel().is_open && lab.tunnel().is_blocking());
    assert!(answers(HOUSE));
    assert_eq!(lab.servers_of_names(), [IN_THE_TUNNEL]);

    lab.nothing_gets_out("while the server is silent");

    let mut pulses = Pulses::default();

    let mut felt = || -> Pulse { pulses.look(&[lab.tunnel()])["office"] };

    assert_eq!(felt().answer, Answer::Waits);

    server_comes();
    lab.everything_gets_out();

    let works = felt();

    assert_eq!(works.answer, Answer::Works);
    assert!(works.all.received > 0 && works.all.sent > 0);
    assert!(works.open_for.is_some());

    server_goes();
    lab.nothing_gets_out("once the server is gone");

    assert!(answers(HOUSE));

    lab.starts_again();
    lab.nothing_gets_out("after NetworkManager was killed");

    ran("nmcli connection down office");
    lab.nothing_gets_out("without the tunnel");

    assert_ne!(lab.servers_of_names(), ["192.168.77.1"]);

    lab.open();
    lab.turn(Ways {
        lets_the_house_through: false,
        ..BLOCKS
    });
    lab.comes("the silence of the house", || !answers(HOUSE));
    lab.nothing_gets_out("without the house");

    lab.close();
    lab.everything_gets_out();

    assert!(answers(HOUSE));
    assert_eq!(lab.servers_of_names(), ["192.168.77.1"]);

    lab.turn(Ways::default());

    let mut after = lab.settings();
    let mut before = before;

    for settings in [&mut before, &mut after] {
        settings.get_mut("connection").unwrap().remove("timestamp");
    }

    assert_eq!(after, before);
    assert!(lab.tunnel().block.is_none());

    lab.open();
    lab.turn(BLOCKS);
    lab.nothing_gets_out("once it blocks while it is open");

    block_on(lab.tunnel().removed_over(&lab.connection)).unwrap();
    lab.everything_gets_out();
}

#[test]
#[ignore = "only the tests above start it"]
fn a_tunnel_by_itself() {
    let lab = Lab::new();

    lab.adds_a_tunnel();
    server_comes();

    let around = || block_on(Around::read(&lab.connection)).unwrap();
    let wire = around().in_use[0].saved.uuid.clone();
    let directly = || lab.tunnel().stands_aside() == Some(Aside::Trusted);
    let through_it = || lab.tunnel().is_open && lab.tunnel().is_blocking();

    lab.trusts(&[]);
    keep_the_tunnels();
    lab.turn(Ways {
        by_itself: true,
        ..BLOCKS
    });
    lab.comes("the tunnel by itself", through_it);

    lab.trusts(&[&wire]);
    lab.comes("the trust", directly);
    server_goes();
    lab.everything_gets_out();

    assert!(!lab.tunnel().is_turned_on());

    ran("nmcli connection down wire");
    lab.comes("the tunnel without a network", through_it);

    ran("nmcli connection up wire");
    lab.comes("the trust again", directly);

    lab.trusts(&[]);
    lab.comes("the tunnel where nobody is trusted", through_it);
    lab.nothing_gets_out("where nobody is trusted");

    lab.tunnel()
        .let_the_person_sign_in(Duration::from_secs(3), |done| done.unwrap());
    lab.comes("the sign-in", || {
        lab.tunnel().stands_aside() == Some(Aside::SigningIn)
    });
    lab.everything_gets_out();
    lab.comes("the end of the sign-in", through_it);
    lab.nothing_gets_out("after the sign-in");

    ran("nmcli connection down office");
    lab.comes("the tunnel after it dropped", through_it);

    lab.close();
    lab.everything_gets_out();
    thread::sleep(Duration::from_secs(5));

    assert!(!lab.tunnel().is_turned_on());
}

#[test]
#[ignore = "only the tests above start it"]
fn a_start_of_the_computer() {
    let mut lab = Lab::new();

    lab.adds_a_tunnel();
    lab.turn(Ways {
        by_itself: true,
        ..BLOCKS
    });
    lab.comes("the tunnel", || lab.tunnel().is_open);

    for start in 0..5 {
        lab.manager.kill().unwrap();
        lab.manager.wait().unwrap();
        ran(
            "ip link del vde-guard; ip link del office; ip addr flush dev eth0; \
             ip link set eth0 down; rm -rf /run/NetworkManager/devices; \
             ip rule show | grep -o '^44[0-9]*' | while read p; do ip rule del pref $p; done; \
             ip -6 rule show | grep -o '^44[0-9]*' | while read p; do ip -6 rule del pref $p; done",
        );

        let looks = thread::spawn(|| {
            let until = Instant::now() + Duration::from_secs(4);
            let ways = OUTSIDE.map(|to| {
                thread::spawn(move || {
                    while Instant::now() < until {
                        if reaches_by_many_small_questions(to) {
                            return true;
                        }
                    }

                    false
                })
            });

            ways.map(|way| way.join().unwrap())
        });

        lab.manager = network_manager();

        assert_eq!(looks.join().unwrap(), [false; 2], "at start {start}");

        lab.comes("the house", || answers(HOUSE));

        assert!(lab.tunnel().is_blocking());
    }
}

fn reaches_by_many_small_questions(to: &str) -> bool {
    let to: SocketAddr = to.parse().unwrap();
    let from = if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let socket = UdpSocket::bind(from).unwrap();

    socket
        .set_read_timeout(Some(Duration::from_millis(1)))
        .unwrap();

    (0..200).any(|_| {
        let _ = socket.send_to(b"now", to);

        socket.recv(&mut [0; 8]).is_ok()
    })
}

#[test]
#[ignore = "only the tests above start it"]
fn what_answers_outside() {
    assert!(Path::new(IS_SEALED).exists());

    let answering: Vec<_> = OUTSIDE
        .into_iter()
        .chain(NAMES)
        .chain([HOUSE])
        .map(|at| {
            let socket = UdpSocket::bind(at).unwrap();

            thread::spawn(move || {
                let mut room = [0; 64];

                while let Ok((long, from)) = socket.recv_from(&mut room) {
                    let _ = socket.send_to(&room[..long], from);
                }
            })
        })
        .collect();

    for one in answering {
        one.join().unwrap();
    }
}

#[test]
#[ignore = "only the tests above start it"]
fn what_makes_the_server() {
    assert!(Path::new(IS_SEALED).exists());

    const CONTROL: u16 = 16;
    const GET_FAMILY: u8 = 3;
    const SET_DEVICE: u8 = 1;
    const NESTED: u16 = 0x8000;
    const IPV4: u16 = 2;
    const IPV6: u16 = 10;
    const PORT: u16 = 51820;

    let found = asked_of_the_kernel(CONTROL, GET_FAMILY, &attribute(2, b"wireguard\0"));
    let mut rest = &found[20..];

    let family = loop {
        let long = usize::from(u16::from_ne_bytes([rest[0], rest[1]]));

        if rest[2..4] == 1_u16.to_ne_bytes() {
            break u16::from_ne_bytes([rest[4], rest[5]]);
        }

        rest = &rest[long.next_multiple_of(4)..];
    };
    let allowed: Vec<u8> = ["10.8.0.2", "fd08::2"]
        .iter()
        .flat_map(|ip| {
            let (kind, bytes, long) = match ip.parse().unwrap() {
                IpAddr::V4(ip) => (IPV4, ip.octets().to_vec(), 32),
                IpAddr::V6(ip) => (IPV6, ip.octets().to_vec(), 128),
            };

            attribute(
                NESTED,
                &[
                    attribute(1, &kind.to_ne_bytes()),
                    attribute(2, &bytes),
                    attribute(3, &[long]),
                ]
                .concat(),
            )
        })
        .collect();
    let of_the_client = Key::read(OURS).and_then(|key| key.public()).unwrap();

    let peer = [
        attribute(1, &*decoded(of_the_client.reveal()).unwrap()),
        attribute(9 | NESTED, &allowed),
    ]
    .concat();
    let server = [
        attribute(2, b"wgs\0"),
        attribute(3, &*decoded(OF_THE_SERVER).unwrap()),
        attribute(6, &PORT.to_ne_bytes()),
        attribute(8 | NESTED, &attribute(NESTED, &peer)),
    ]
    .concat();

    assert_eq!(
        refusal(&asked_of_the_kernel(family, SET_DEVICE, &server)),
        None
    );
}

const DIRECT_V4: &str = "192.168.77.2";
const DIRECT_V6: &str = "2001:db8:77::2";
const TUNNEL_V4: &str = "10.8.0.2";
const TUNNEL_V6: &str = "fd08::2";
const LAN_DNS_V4: &str = "192.168.77.1:53";
const LAN_DNS_V6: &str = "[2001:db8:77::1]:53";
const TUN_DNS_V4: &str = "10.8.0.1:53";
const TUN_DNS_V6: &str = "[fd08::1]:53";
const STUB_DNS_V4: &str = "127.0.0.53:53";
const LOOPBACK_DNS_V4: &str = "127.0.0.1:53";
const LOOPBACK_DNS_V6: &str = "[::1]:53";
const MAPPED_STUB_DNS: &str = "[::ffff:127.0.0.53]:53";
const MAPPED_LOOPBACK_DNS: &str = "[::ffff:127.0.0.1]:53";
const MAPPED_TUN_DNS: &str = "[::ffff:10.8.0.1]:53";
const MAPPED_LAN_DNS: &str = "[::ffff:192.168.77.1]:53";

fn probe_mapped_v6(kind: &str, to: &str) -> io::Result<(String, SocketAddr)> {
    const SCRIPT: &str = "\
import errno, socket, sys
kind, host, port = sys.argv[1], sys.argv[2], int(sys.argv[3])
stype = socket.SOCK_STREAM if kind == 'tcp' else socket.SOCK_DGRAM
s = socket.socket(socket.AF_INET6, stype)
s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
s.settimeout(0.8)
try:
    if kind == 'tcp':
        s.connect((host, port))
        peer = s.getpeername()
        s.sendall(b'probe')
        s.shutdown(socket.SHUT_WR)
        data = s.recv(128)
    else:
        s.sendto(b'probe', (host, port))
        data, peer = s.recvfrom(128)
    print('OK|' + data.decode() + '|' + peer[0] + '|' + str(peer[1]))
except OSError as exc:
    print('ERR|' + str(exc.errno if exc.errno is not None else -1))
";

    let to: SocketAddr = to.parse().unwrap();
    let out = Command::new("python3")
        .args([
            "-c",
            SCRIPT,
            kind,
            &to.ip().to_string(),
            &to.port().to_string(),
        ])
        .output()?;

    if !out.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ));
    }

    let line = String::from_utf8_lossy(&out.stdout).trim().to_owned();

    if let Some(code) = line.strip_prefix("ERR|") {
        let raw = code.parse::<i32>().unwrap_or(-1);

        return Err(io::Error::from_raw_os_error(raw));
    }

    let rest = line
        .strip_prefix("OK|")
        .ok_or_else(|| io::Error::other(line.clone()))?;
    let mut parts = rest.splitn(3, '|');

    let reply = parts.next().unwrap_or_default().to_owned();
    let ip: IpAddr = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::other(line.clone()))?;
    let port: u16 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::other(line.clone()))?;

    Ok((reply, SocketAddr::new(ip, port)))
}

fn probe_marked(kind: &str, to: &str, mark: u32) -> io::Result<(String, SocketAddr)> {
    const SCRIPT: &str = "\
import socket, sys
kind, host, port, mark = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
family = socket.AF_INET6 if ':' in host else socket.AF_INET
stype = socket.SOCK_STREAM if kind == 'tcp' else socket.SOCK_DGRAM
s = socket.socket(family, stype)
s.setsockopt(socket.SOL_SOCKET, 36, mark)
s.settimeout(0.8)
if kind == 'tcp':
    s.connect((host, port))
    peer = s.getpeername()
    s.sendall(b'probe')
    s.shutdown(socket.SHUT_WR)
    data = s.recv(128)
else:
    s.sendto(b'probe', (host, port))
    data, peer = s.recvfrom(128)
print(data.decode() + '|' + peer[0] + '|' + str(peer[1]))
";

    let to: SocketAddr = to.parse().unwrap();
    let out = Command::new("python3")
        .args([
            "-c",
            SCRIPT,
            kind,
            &to.ip().to_string(),
            &to.port().to_string(),
            &mark.to_string(),
        ])
        .output()?;

    if !out.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ));
    }

    let line = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let mut parts = line.splitn(3, '|');

    let reply = parts.next().unwrap_or_default().to_owned();
    let ip: IpAddr = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::other(line.clone()))?;
    let port: u16 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::other(line.clone()))?;

    Ok((reply, SocketAddr::new(ip, port)))
}

fn probe_udp(to: &str, mark: Option<u32>) -> io::Result<(String, SocketAddr)> {
    const PATIENCE: Duration = Duration::from_millis(600);

    if let Some(mark) = mark {
        return probe_marked("udp", to, mark);
    }

    let to: SocketAddr = to.parse().unwrap();
    let from = if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let socket = UdpSocket::bind(from)?;

    socket.set_read_timeout(Some(PATIENCE))?;
    socket.send_to(b"probe", to)?;

    let mut buf = [0_u8; 128];

    let (len, peer) = socket.recv_from(&mut buf)?;

    Ok((String::from_utf8_lossy(&buf[..len]).into_owned(), peer))
}

fn probe_udp_connected(to: &str) -> io::Result<(String, SocketAddr)> {
    const PATIENCE: Duration = Duration::from_millis(600);

    let to: SocketAddr = to.parse().unwrap();
    let from = if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let socket = UdpSocket::bind(from)?;

    socket.set_read_timeout(Some(PATIENCE))?;
    socket.connect(to)?;
    socket.send(b"probe")?;

    let mut buf = [0_u8; 128];

    let len = socket.recv(&mut buf)?;
    let peer = socket.peer_addr()?;

    Ok((String::from_utf8_lossy(&buf[..len]).into_owned(), peer))
}

fn probe_tcp(to: &str, mark: Option<u32>) -> io::Result<(String, SocketAddr)> {
    const PATIENCE: Duration = Duration::from_millis(800);

    if let Some(mark) = mark {
        return probe_marked("tcp", to, mark);
    }

    let to: SocketAddr = to.parse().unwrap();
    let mut stream = TcpStream::connect_timeout(&to, PATIENCE)?;

    let peer = stream.peer_addr()?;

    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    stream.write_all(b"probe")?;
    stream.shutdown(std::net::Shutdown::Write)?;

    let mut out = String::new();

    stream.read_to_string(&mut out)?;

    Ok((out, peer))
}

fn add_dual_stack_tunnel(connection: &Connection) {
    let made = WireGuard {
        name: "office".to_owned(),
        private_key: Key::read(OURS).unwrap(),
        addresses: ["10.8.0.2/32", "fd08::2/128"]
            .iter()
            .filter_map(|address| Address::read(address))
            .collect(),
        dns: vec!["10.8.0.1".parse().unwrap(), "fd08::1".parse().unwrap()],
        peers: vec![Peer {
            public_key: Key::read(OF_THE_SERVER)
                .and_then(|key| key.public())
                .unwrap(),
            endpoint: Some("203.0.113.5:51820".to_owned()),
            allowed: ["0.0.0.0/0", "::/0"]
                .iter()
                .filter_map(|address| Address::read(address))
                .collect(),
            ..Peer::default()
        }],
        ..WireGuard::default()
    };

    block_on(made.added_over(connection)).unwrap();
}

fn spawn_tagged_listeners(extra: &[(&str, &str)]) -> Vec<thread::JoinHandle<()>> {
    let mut handles = Vec::new();

    for &(addr, tag) in extra {
        let tag_udp = tag.to_owned();
        let udp = UdpSocket::bind(addr).unwrap();

        handles.push(thread::spawn(move || {
            let mut buf = [0_u8; 64];

            while let Ok((_, from)) = udp.recv_from(&mut buf) {
                let reply = format!("{tag_udp}:{}", from.ip());
                let _ = udp.send_to(reply.as_bytes(), from);
            }
        }));

        let tag_tcp = tag.to_owned();
        let tcp = TcpListener::bind(addr).unwrap();

        handles.push(thread::spawn(move || {
            for stream in tcp.incoming() {
                let Ok(mut stream) = stream else {
                    continue;
                };
                let Ok(from) = stream.peer_addr() else {
                    continue;
                };
                let mut req = [0_u8; 5];

                let _ = stream.read_exact(&mut req);
                let reply = format!("{tag_tcp}:{}", from.ip());
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.shutdown(std::net::Shutdown::Write);
                let _ = stream.read_to_end(&mut Vec::new());
            }
        }));
    }

    handles
}

fn has_vde_ip_rules() -> bool {
    for args in [["rule", "show"].as_slice(), &["-6", "rule", "show"]] {
        let out = Command::new("ip").args(args).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);

        if text.lines().any(|line| {
            line.starts_with("4390:")
                || line.starts_with("4400:")
                || line.starts_with("4401:")
                || line.starts_with("4402:")
                || line.starts_with("4403:")
                || line.starts_with("4404:")
                || line.starts_with("4405:")
                || line.starts_with("4406:")
        }) {
            return true;
        }
    }

    false
}

#[test]
#[ignore = "only the tests below start it"]
fn what_tags_outside() {
    assert!(Path::new(IS_SEALED).exists());

    let handles = spawn_tagged_listeners(&[
        ("198.51.100.9:7", "out"),
        ("[2001:db8:9::9]:7", "out"),
        (LAN_DNS_V4, "lan"),
        (LAN_DNS_V6, "lan"),
    ]);

    for handle in handles {
        handle.join().unwrap();
    }
}

#[test]
#[ignore = "only the tests below start it"]
fn what_tags_tunnel_dns() {
    assert!(Path::new(IS_SEALED).exists());

    let handles = spawn_tagged_listeners(&[(TUN_DNS_V4, "tun"), (TUN_DNS_V6, "tun")]);

    for handle in handles {
        handle.join().unwrap();
    }
}

fn wait_until(what: &str, mut check: impl FnMut() -> bool) {
    const PATIENCE: Duration = Duration::from_secs(12);

    let until = Instant::now() + PATIENCE;

    while !check() {
        assert!(Instant::now() < until, "{what} did not settle");

        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "needs unshare with user namespaces, NetworkManager and WireGuard"]
fn per_app_routing_rules_work_across_all_modes_families_and_drops() {
    sealed("leaks::per_app_routing_in_unshare");
}

#[test]
#[ignore = "only the test above starts it"]
fn per_app_routing_in_unshare() {
    assert!(Path::new(IS_SEALED).exists());

    let mut tagged_out = outside(&["leaks::what_tags_outside"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut manager = network_manager();
    let connection = block_on(Connection::system()).unwrap();

    ran("nmcli device set eth0 managed yes");
    ran(
        "nmcli connection add type ethernet ifname eth0 con-name wire \
         ipv4.method manual ipv4.addresses 192.168.77.2/24 ipv4.gateway 192.168.77.1 \
         ipv4.dns 192.168.77.1 ipv6.method manual ipv6.addresses 2001:db8:77::2/64 \
         ipv6.gateway 2001:db8:77::1 ipv6.dns 2001:db8:77::1",
    );
    ran("nmcli connection up wire");

    wait_until("direct v4 and v6", || {
        probe_udp("198.51.100.9:7", None).is_ok_and(|(r, _)| r == format!("out:{DIRECT_V4}"))
            && probe_udp("[2001:db8:9::9]:7", None)
                .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V6}"))
    });

    add_dual_stack_tunnel(&connection);
    server_comes();

    let mut tun_dns = outside(&["leaks::what_tags_tunnel_dns"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();

    let tunnel_of = || {
        block_on(tunnels(&connection))
            .unwrap()
            .into_iter()
            .find(|tunnel| tunnel.name == "office")
            .unwrap()
    };
    let kept_of = || block_on(KeptTunnel::read_over(&connection, tunnel_of().kept())).unwrap();
    let turn_to = |ways: Ways| block_on(kept_of().turned_over(&connection, ways)).unwrap();
    let open = || block_on(tunnel_of().opened_over(&connection)).unwrap();
    let close = || block_on(tunnel_of().closed_over(&connection)).unwrap();

    let before = block_on(settings_at(&connection, tunnel_of().kept())).unwrap();

    open();

    for blocks in [false, true] {
        turn_to(Ways {
            by_itself: false,
            blocks,
            lets_the_house_through: true,
            apps_mode: TunnelAppsMode::All,
        });
        wait_until("all mode", || {
            probe_udp("198.51.100.9:7", None).is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
                && probe_tcp("[2001:db8:9::9]:7", None)
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V6}"))
                && probe_udp(TUN_DNS_V4, None).is_ok_and(|(r, _)| r == format!("tun:{TUNNEL_V4}"))
                && probe_tcp(TUN_DNS_V6, None).is_ok_and(|(r, _)| r == format!("tun:{TUNNEL_V6}"))
        });

        turn_to(Ways {
            by_itself: false,
            blocks,
            lets_the_house_through: true,
            apps_mode: TunnelAppsMode::Except,
        });
        wait_until("except mode", || {
            probe_udp("198.51.100.9:7", None).is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
                && probe_tcp("198.51.100.9:7", None)
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
                && probe_udp("[2001:db8:9::9]:7", None)
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V6}"))
                && probe_tcp("[2001:db8:9::9]:7", None)
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V6}"))
                && probe_udp("198.51.100.9:7", Some(BYPASS_MARK))
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V4}"))
                && probe_tcp("198.51.100.9:7", Some(BYPASS_MARK))
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V4}"))
                && probe_udp("[2001:db8:9::9]:7", Some(BYPASS_MARK))
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V6}"))
                && probe_tcp("[2001:db8:9::9]:7", Some(BYPASS_MARK))
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V6}"))
                && probe_udp(LAN_DNS_V4, Some(BYPASS_MARK))
                    .is_ok_and(|(r, _)| r == format!("lan:{DIRECT_V4}"))
                && probe_udp(LAN_DNS_V6, Some(BYPASS_MARK))
                    .is_ok_and(|(r, _)| r == format!("lan:{DIRECT_V6}"))
        });

        ran("nmcli connection down office");

        if blocks {
            assert!(probe_udp("198.51.100.9:7", None).is_err());
            assert!(probe_udp("[2001:db8:9::9]:7", None).is_err());
            assert!(probe_udp(LAN_DNS_V4, None).is_err());
            assert_eq!(
                probe_udp("198.51.100.9:7", Some(BYPASS_MARK)).unwrap().0,
                format!("out:{DIRECT_V4}")
            );
            assert_eq!(
                probe_udp("[2001:db8:9::9]:7", Some(BYPASS_MARK)).unwrap().0,
                format!("out:{DIRECT_V6}")
            );
            assert_eq!(
                probe_udp(LAN_DNS_V4, Some(BYPASS_MARK)).unwrap().0,
                format!("lan:{DIRECT_V4}")
            );
            assert_eq!(
                probe_udp(LAN_DNS_V6, Some(BYPASS_MARK)).unwrap().0,
                format!("lan:{DIRECT_V6}")
            );
        }

        open();

        turn_to(Ways {
            by_itself: false,
            blocks,
            lets_the_house_through: true,
            apps_mode: TunnelAppsMode::Only,
        });
        wait_until("only mode", || {
            probe_udp("198.51.100.9:7", None).is_ok_and(|(r, _)| r == format!("out:{DIRECT_V4}"))
                && probe_tcp("198.51.100.9:7", None)
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V4}"))
                && probe_udp("[2001:db8:9::9]:7", None)
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V6}"))
                && probe_tcp("[2001:db8:9::9]:7", None)
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V6}"))
                && probe_udp(LAN_DNS_V4, None).is_ok_and(|(r, _)| r == format!("lan:{DIRECT_V4}"))
                && probe_udp(LAN_DNS_V6, None).is_ok_and(|(r, _)| r == format!("lan:{DIRECT_V6}"))
                && probe_udp("198.51.100.9:7", Some(TUNNEL_APP_MARK))
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
                && probe_tcp("198.51.100.9:7", Some(TUNNEL_APP_MARK))
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
                && probe_udp("[2001:db8:9::9]:7", Some(TUNNEL_APP_MARK))
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V6}"))
                && probe_tcp("[2001:db8:9::9]:7", Some(TUNNEL_APP_MARK))
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V6}"))
                && probe_udp(TUN_DNS_V4, Some(TUNNEL_APP_MARK))
                    .is_ok_and(|(r, _)| r == format!("tun:{TUNNEL_V4}"))
                && probe_tcp(TUN_DNS_V6, Some(TUNNEL_APP_MARK))
                    .is_ok_and(|(r, _)| r == format!("tun:{TUNNEL_V6}"))
        });

        ran("nmcli connection down office");

        if blocks {
            assert!(probe_udp("198.51.100.9:7", Some(TUNNEL_APP_MARK)).is_err());
            assert!(probe_tcp("198.51.100.9:7", Some(TUNNEL_APP_MARK)).is_err());
            assert!(probe_udp("[2001:db8:9::9]:7", Some(TUNNEL_APP_MARK)).is_err());
            assert!(probe_tcp("[2001:db8:9::9]:7", Some(TUNNEL_APP_MARK)).is_err());
            assert!(probe_udp(TUN_DNS_V4, Some(TUNNEL_APP_MARK)).is_err());
            assert_eq!(
                probe_udp("198.51.100.9:7", None).unwrap().0,
                format!("out:{DIRECT_V4}")
            );
            assert_eq!(
                probe_udp("[2001:db8:9::9]:7", None).unwrap().0,
                format!("out:{DIRECT_V6}")
            );
        }

        open();
    }

    close();
    turn_to(Ways::default());

    let mut after = block_on(settings_at(&connection, tunnel_of().kept())).unwrap();
    let mut before = before;

    for settings in [&mut before, &mut after] {
        settings.get_mut("connection").unwrap().remove("timestamp");
    }

    assert_eq!(after, before);
    assert!(!has_vde_ip_rules());

    let _ = tun_dns.kill();
    let _ = tun_dns.wait();
    let _ = tagged_out.kill();
    let _ = tagged_out.wait();
    let _ = manager.kill();
    let _ = manager.wait();
}

fn call_helper_access(helper: &Path, uid: u32, allow: bool) -> Result<(), TunnelAppsTrouble> {
    let mut child = Command::new(helper)
        .args(["tunnel-apps-access", "en"])
        .env("PKEXEC_UID", uid.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let bytes = postcard::to_stdvec(&allow).unwrap();
    let mut asks = child.stdin.take().unwrap();
    let mut answer = Vec::new();

    asks.write_all(&(bytes.len() as u64).to_le_bytes()).unwrap();
    asks.write_all(&bytes).unwrap();
    drop(asks);
    child
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut answer)
        .unwrap();

    assert!(child.wait().unwrap().success());

    postcard::from_bytes(&answer[8..]).unwrap()
}

fn call_helper_steer(
    helper: &Path,
    uid: u32,
    action: TunnelAppsAction,
) -> Result<TunnelAppsOutcome, TunnelAppsTrouble> {
    let req = TunnelAppsRequest {
        version: TUNNEL_APPS_PROTOCOL_VERSION,
        action,
    };
    let mut child = Command::new(helper)
        .args(["tunnel-apps", "en"])
        .env("PKEXEC_UID", uid.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let bytes = postcard::to_stdvec(&req).unwrap();
    let mut asks = child.stdin.take().unwrap();
    let mut answer = Vec::new();

    asks.write_all(&(bytes.len() as u64).to_le_bytes()).unwrap();
    asks.write_all(&bytes).unwrap();
    drop(asks);
    child
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut answer)
        .unwrap();

    assert!(child.wait().unwrap().success());

    postcard::from_bytes(&answer[8..]).unwrap()
}

fn run_probe_in_cgroup(cgroup: &Path, kind: &str, addr: &str) -> Result<(String, String), String> {
    let mut child = Command::new(env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "--nocapture",
            "leaks::vm_probe_child",
        ])
        .env("VDE_PROBE_KIND", kind)
        .env("VDE_PROBE_ADDR", addr)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    fs::write(cgroup.join("cgroup.procs"), child.id().to_string()).unwrap();

    let cg = fs::read_to_string(format!("/proc/{}/cgroup", child.id())).unwrap();

    assert!(
        cg.contains(cgroup.file_name().unwrap().to_str().unwrap()),
        "child not in cgroup: {cg}"
    );

    drop(child.stdin.take());

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .find_map(|line| line.strip_prefix("PROBE:"))
        .unwrap_or("");

    if let Some(rest) = line.strip_prefix("OK:") {
        let (reply, peer) = rest.split_once('|').unwrap_or((rest, ""));

        Ok((reply.to_owned(), peer.to_owned()))
    } else {
        Err(line.to_owned())
    }
}

#[test]
#[ignore = "only the VM test starts it"]
fn vm_probe_child() {
    let _ = io::stdin().read_to_end(&mut Vec::new());

    let kind = env::var("VDE_PROBE_KIND").unwrap();
    let addr = env::var("VDE_PROBE_ADDR").unwrap();

    let outcome = match kind.as_str() {
        "udp" => probe_udp(&addr, None),
        "udp_conn" => probe_udp_connected(&addr),
        "tcp" => probe_tcp(&addr, None),
        "mapped_udp" => probe_mapped_v6("udp", &addr),
        "mapped_tcp" => probe_mapped_v6("tcp", &addr),
        "burst" => (0..10).try_fold(
            (String::new(), "0.0.0.0:0".parse::<SocketAddr>().unwrap()),
            |_, _| probe_udp(&addr, None),
        ),
        other => panic!("unknown probe kind {other}"),
    };

    match outcome {
        Ok((reply, peer)) => println!("PROBE:OK:{reply}|{peer}"),
        Err(err) => println!("PROBE:ERR:{}", err.raw_os_error().unwrap_or(-1)),
    }
}

#[test]
#[ignore = "runs as root in a VM with cgroup2, bpffs, NetworkManager and WireGuard"]
fn per_app_ebpf_steering_and_zero_gap_in_vm() {
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap();

    assert!(
        cmdline
            .split_ascii_whitespace()
            .any(|word| word == "vde.machine-of-its-own"),
        "only runs inside the isolated test VM"
    );

    let helper = PathBuf::from(env::var_os("VDE_HELPER").unwrap());
    let app_slice =
        PathBuf::from("/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/app.slice");
    let direct_slice = app_slice.join("app-vde_direct.slice");
    let tunnel_slice = app_slice.join("app-vde_tunnel.slice");
    let normal_scope = app_slice.join("app-VDE-normal.scope");
    let direct_scope = direct_slice.join("app-VDE-excluded.scope");
    let tunnel_scope = tunnel_slice.join("app-VDE-included.scope");
    let nogap_scope = tunnel_slice.join("app-VDE-nogap.scope");

    for dir in [&normal_scope, &direct_scope, &tunnel_scope, &nogap_scope] {
        fs::create_dir_all(dir).unwrap();
    }

    call_helper_access(&helper, 1000, true).unwrap();

    let _trap_stub = spawn_tagged_listeners(&[
        (STUB_DNS_V4, "stub"),
        (LOOPBACK_DNS_V4, "loop4"),
        (LOOPBACK_DNS_V6, "loop6"),
    ]);
    let mut tagged_out = outside(&["leaks::what_tags_outside"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut manager = network_manager();
    let connection = block_on(Connection::system()).unwrap();

    ran("nmcli device set eth0 managed yes");
    ran(
        "nmcli connection add type ethernet ifname eth0 con-name wire \
         ipv4.method manual ipv4.addresses 192.168.77.2/24 ipv4.gateway 192.168.77.1 \
         ipv4.dns 192.168.77.1 ipv6.method manual ipv6.addresses 2001:db8:77::2/64 \
         ipv6.gateway 2001:db8:77::1 ipv6.dns 2001:db8:77::1",
    );
    ran("nmcli connection up wire");

    wait_until("vm direct connectivity", || {
        probe_udp("198.51.100.9:7", None).is_ok_and(|(r, _)| r == format!("out:{DIRECT_V4}"))
            && probe_udp("[2001:db8:9::9]:7", None)
                .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V6}"))
    });

    add_dual_stack_tunnel(&connection);
    server_comes();

    let mut tun_dns = outside(&["leaks::what_tags_tunnel_dns"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();

    let tunnel_of = || {
        block_on(tunnels(&connection))
            .unwrap()
            .into_iter()
            .find(|tunnel| tunnel.name == "office")
            .unwrap()
    };
    let kept_of = || block_on(KeptTunnel::read_over(&connection, tunnel_of().kept())).unwrap();
    let turn_to = |ways: Ways| block_on(kept_of().turned_over(&connection, ways)).unwrap();
    let open = || block_on(tunnel_of().opened_over(&connection)).unwrap();
    let close = || block_on(tunnel_of().closed_over(&connection)).unwrap();
    let uuid = kept_of().uuid.clone();

    open();

    for blocks in [false, true] {
        turn_to(Ways {
            by_itself: false,
            blocks,
            lets_the_house_through: true,
            apps_mode: TunnelAppsMode::All,
        });
        call_helper_steer(&helper, 1000, TunnelAppsAction::Clear).unwrap();
        wait_until("vm all mode", || {
            run_probe_in_cgroup(&normal_scope, "udp", "198.51.100.9:7")
                .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
                && run_probe_in_cgroup(&normal_scope, "tcp", "[2001:db8:9::9]:7")
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V6}"))
        });

        turn_to(Ways {
            by_itself: false,
            blocks,
            lets_the_house_through: true,
            apps_mode: TunnelAppsMode::Except,
        });
        call_helper_steer(
            &helper,
            1000,
            TunnelAppsAction::Apply(TunnelAppsRule {
                tunnel_uuid: uuid.clone(),
                mode: SteerMode::Except,
                cgroup: direct_slice.clone(),
                mark: BYPASS_MARK,
                target_v4: Some(Ipv4Addr::new(192, 168, 77, 1)),
                target_v6: Some("2001:db8:77::1".parse::<Ipv6Addr>().unwrap()),
                match_v4: vec![Ipv4Addr::new(10, 8, 0, 1)],
                match_v6: vec!["fd08::1".parse::<Ipv6Addr>().unwrap()],
            }),
        )
        .unwrap();

        wait_until("vm except mode", || {
            run_probe_in_cgroup(&normal_scope, "udp", "198.51.100.9:7")
                .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
                && run_probe_in_cgroup(&normal_scope, "tcp", "[2001:db8:9::9]:7")
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V6}"))
                && run_probe_in_cgroup(&direct_scope, "udp", "198.51.100.9:7")
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V4}"))
                && run_probe_in_cgroup(&direct_scope, "tcp", "198.51.100.9:7")
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V4}"))
                && run_probe_in_cgroup(&direct_scope, "udp", "[2001:db8:9::9]:7")
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V6}"))
                && run_probe_in_cgroup(&direct_scope, "tcp", "[2001:db8:9::9]:7")
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V6}"))
        });

        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "udp", TUN_DNS_V4).unwrap(),
            (format!("lan:{DIRECT_V4}"), TUN_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "udp_conn", STUB_DNS_V4).unwrap(),
            (format!("lan:{DIRECT_V4}"), STUB_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "udp", STUB_DNS_V4).unwrap(),
            (format!("lan:{DIRECT_V4}"), STUB_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "tcp", STUB_DNS_V4).unwrap(),
            (format!("lan:{DIRECT_V4}"), STUB_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "udp", LOOPBACK_DNS_V4).unwrap(),
            (format!("lan:{DIRECT_V4}"), LOOPBACK_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "udp", LOOPBACK_DNS_V6).unwrap(),
            (format!("lan:{DIRECT_V6}"), LOOPBACK_DNS_V6.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "mapped_udp", MAPPED_STUB_DNS).unwrap(),
            (format!("lan:{DIRECT_V4}"), MAPPED_STUB_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "mapped_tcp", MAPPED_STUB_DNS).unwrap(),
            (format!("lan:{DIRECT_V4}"), MAPPED_STUB_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "mapped_udp", MAPPED_LOOPBACK_DNS).unwrap(),
            (format!("lan:{DIRECT_V4}"), MAPPED_LOOPBACK_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "mapped_udp", MAPPED_TUN_DNS).unwrap(),
            (format!("lan:{DIRECT_V4}"), MAPPED_TUN_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "mapped_tcp", MAPPED_TUN_DNS).unwrap(),
            (format!("lan:{DIRECT_V4}"), MAPPED_TUN_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "udp", TUN_DNS_V6).unwrap(),
            (format!("lan:{DIRECT_V6}"), TUN_DNS_V6.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&direct_scope, "tcp", TUN_DNS_V6).unwrap(),
            (format!("lan:{DIRECT_V6}"), TUN_DNS_V6.to_owned())
        );

        ran("nmcli connection down office");

        if blocks {
            assert!(run_probe_in_cgroup(&normal_scope, "udp", "198.51.100.9:7").is_err());
            assert_eq!(
                run_probe_in_cgroup(&direct_scope, "udp", "198.51.100.9:7")
                    .unwrap()
                    .0,
                format!("out:{DIRECT_V4}")
            );
            assert_eq!(
                run_probe_in_cgroup(&direct_scope, "udp", STUB_DNS_V4)
                    .unwrap()
                    .0,
                format!("lan:{DIRECT_V4}")
            );
        }

        open();

        turn_to(Ways {
            by_itself: false,
            blocks,
            lets_the_house_through: true,
            apps_mode: TunnelAppsMode::Only,
        });
        call_helper_steer(
            &helper,
            1000,
            TunnelAppsAction::Apply(TunnelAppsRule {
                tunnel_uuid: uuid.clone(),
                mode: SteerMode::Only,
                cgroup: tunnel_slice.clone(),
                mark: TUNNEL_APP_MARK,
                target_v4: Some(Ipv4Addr::new(10, 8, 0, 1)),
                target_v6: Some("fd08::1".parse::<Ipv6Addr>().unwrap()),
                match_v4: Vec::new(),
                match_v6: Vec::new(),
            }),
        )
        .unwrap();

        wait_until("vm only mode", || {
            run_probe_in_cgroup(&normal_scope, "udp", "198.51.100.9:7")
                .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V4}"))
                && run_probe_in_cgroup(&normal_scope, "tcp", "[2001:db8:9::9]:7")
                    .is_ok_and(|(r, _)| r == format!("out:{DIRECT_V6}"))
                && run_probe_in_cgroup(&tunnel_scope, "udp", "198.51.100.9:7")
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
                && run_probe_in_cgroup(&tunnel_scope, "tcp", "198.51.100.9:7")
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
                && run_probe_in_cgroup(&tunnel_scope, "udp", "[2001:db8:9::9]:7")
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V6}"))
                && run_probe_in_cgroup(&tunnel_scope, "tcp", "[2001:db8:9::9]:7")
                    .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V6}"))
        });

        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "udp", LAN_DNS_V4).unwrap(),
            (format!("tun:{TUNNEL_V4}"), LAN_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "udp_conn", STUB_DNS_V4).unwrap(),
            (format!("tun:{TUNNEL_V4}"), STUB_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "udp", STUB_DNS_V4).unwrap(),
            (format!("tun:{TUNNEL_V4}"), STUB_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "tcp", STUB_DNS_V4).unwrap(),
            (format!("tun:{TUNNEL_V4}"), STUB_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "udp", LOOPBACK_DNS_V4).unwrap(),
            (format!("tun:{TUNNEL_V4}"), LOOPBACK_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "tcp", LOOPBACK_DNS_V4).unwrap(),
            (format!("tun:{TUNNEL_V4}"), LOOPBACK_DNS_V4.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "udp", LOOPBACK_DNS_V6).unwrap(),
            (format!("tun:{TUNNEL_V6}"), LOOPBACK_DNS_V6.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "mapped_udp", MAPPED_STUB_DNS).unwrap(),
            (format!("tun:{TUNNEL_V4}"), MAPPED_STUB_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "mapped_tcp", MAPPED_STUB_DNS).unwrap(),
            (format!("tun:{TUNNEL_V4}"), MAPPED_STUB_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "mapped_udp", MAPPED_LOOPBACK_DNS).unwrap(),
            (format!("tun:{TUNNEL_V4}"), MAPPED_LOOPBACK_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "mapped_udp", MAPPED_LAN_DNS).unwrap(),
            (format!("tun:{TUNNEL_V4}"), MAPPED_LAN_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "mapped_tcp", MAPPED_LAN_DNS).unwrap(),
            (format!("tun:{TUNNEL_V4}"), MAPPED_LAN_DNS.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "udp", LAN_DNS_V6).unwrap(),
            (format!("tun:{TUNNEL_V6}"), LAN_DNS_V6.to_owned())
        );
        assert_eq!(
            run_probe_in_cgroup(&tunnel_scope, "tcp", LAN_DNS_V6).unwrap(),
            (format!("tun:{TUNNEL_V6}"), LAN_DNS_V6.to_owned())
        );

        assert_eq!(
            run_probe_in_cgroup(&nogap_scope, "burst", "198.51.100.9:7")
                .unwrap()
                .0,
            format!("out:{TUNNEL_V4}")
        );
        assert_eq!(
            run_probe_in_cgroup(&nogap_scope, "burst", "[2001:db8:9::9]:7")
                .unwrap()
                .0,
            format!("out:{TUNNEL_V6}")
        );

        ran("nmcli connection down office");

        if blocks {
            assert!(run_probe_in_cgroup(&tunnel_scope, "udp", "198.51.100.9:7").is_err());
            assert!(run_probe_in_cgroup(&tunnel_scope, "tcp", "198.51.100.9:7").is_err());
            assert!(run_probe_in_cgroup(&tunnel_scope, "udp", "[2001:db8:9::9]:7").is_err());
            assert!(run_probe_in_cgroup(&tunnel_scope, "udp", STUB_DNS_V4).is_err());
            assert_eq!(
                run_probe_in_cgroup(&normal_scope, "udp", "198.51.100.9:7")
                    .unwrap()
                    .0,
                format!("out:{DIRECT_V4}")
            );
        }

        open();

        wait_until("vm only mode recovered after new app start", || {
            run_probe_in_cgroup(&tunnel_scope, "udp", "198.51.100.9:7")
                .is_ok_and(|(r, _)| r == format!("out:{TUNNEL_V4}"))
        });
    }

    call_helper_steer(
        &helper,
        1000,
        TunnelAppsAction::Apply(TunnelAppsRule {
            tunnel_uuid: uuid.clone(),
            mode: SteerMode::Only,
            cgroup: tunnel_slice.clone(),
            mark: TUNNEL_APP_MARK,
            target_v4: Some(Ipv4Addr::new(10, 8, 0, 1)),
            target_v6: None,
            match_v4: Vec::new(),
            match_v6: Vec::new(),
        }),
    )
    .unwrap();

    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "udp", LOOPBACK_DNS_V6),
        Err(format!("ERR:{}", Errno::PERM.raw_os_error()))
    );
    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "udp", LOOPBACK_DNS_V4).unwrap(),
        (format!("tun:{TUNNEL_V4}"), LOOPBACK_DNS_V4.to_owned())
    );
    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "mapped_udp", MAPPED_LOOPBACK_DNS).unwrap(),
        (format!("tun:{TUNNEL_V4}"), MAPPED_LOOPBACK_DNS.to_owned())
    );

    call_helper_steer(
        &helper,
        1000,
        TunnelAppsAction::Apply(TunnelAppsRule {
            tunnel_uuid: uuid.clone(),
            mode: SteerMode::Only,
            cgroup: tunnel_slice.clone(),
            mark: TUNNEL_APP_MARK,
            target_v4: None,
            target_v6: Some("fd08::1".parse::<Ipv6Addr>().unwrap()),
            match_v4: Vec::new(),
            match_v6: Vec::new(),
        }),
    )
    .unwrap();

    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "udp", STUB_DNS_V4),
        Err(format!("ERR:{}", Errno::PERM.raw_os_error()))
    );
    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "udp", LOOPBACK_DNS_V4),
        Err(format!("ERR:{}", Errno::PERM.raw_os_error()))
    );
    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "mapped_udp", MAPPED_STUB_DNS),
        Err(format!("ERR:{}", Errno::PERM.raw_os_error()))
    );
    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "mapped_tcp", MAPPED_LOOPBACK_DNS),
        Err(format!("ERR:{}", Errno::PERM.raw_os_error()))
    );
    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "udp", LOOPBACK_DNS_V6).unwrap(),
        (format!("tun:{TUNNEL_V6}"), LOOPBACK_DNS_V6.to_owned())
    );

    let (sockets_checked, unmarked_sockets) = {
        const LOOP_SCRIPT: &str = "\
import select, socket, sys
expected = int(sys.argv[1])
sys.stdin.read(1)
sys.stdout.write('READY\\n')
sys.stdout.flush()
total = 0
unmarked = 0
pairs = [
    (socket.AF_INET, socket.SOCK_DGRAM),
    (socket.AF_INET, socket.SOCK_STREAM),
    (socket.AF_INET6, socket.SOCK_DGRAM),
    (socket.AF_INET6, socket.SOCK_STREAM),
]
while True:
    for fam, typ in pairs:
        s = socket.socket(fam, typ)
        mark = s.getsockopt(socket.SOL_SOCKET, 36)
        s.close()
        total += 1
        if mark != expected:
            unmarked += 1
    if total % 64 == 0:
        ready, _, _ = select.select([sys.stdin], [], [], 0)
        if ready:
            break
print(f'LOOP:{total}:{unmarked}')
";

        let mut loop_child = Command::new("python3")
            .args(["-u", "-c", LOOP_SCRIPT, &TUNNEL_APP_MARK.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();

        fs::write(
            nogap_scope.join("cgroup.procs"),
            loop_child.id().to_string(),
        )
        .unwrap();

        let mut loop_in = loop_child.stdin.take().unwrap();
        let mut loop_out = std::io::BufReader::new(loop_child.stdout.take().unwrap());

        loop_in.write_all(b"g").unwrap();
        loop_in.flush().unwrap();

        let mut ready_line = String::new();

        std::io::BufRead::read_line(&mut loop_out, &mut ready_line).unwrap();

        assert_eq!(ready_line.trim(), "READY");

        let state_path = Path::new(TUNNEL_APPS_STATE_ROOT).join("1000/state");
        let gen_before = fs::read_to_string(&state_path).unwrap();

        for i in 0..100_u32 {
            if i == 50 || i == 75 {
                let _ = fs::remove_file(&state_path);
            }

            let target_v4 = if i % 2 == 0 {
                Some(Ipv4Addr::new(10, 8, 0, 1))
            } else {
                Some(Ipv4Addr::new(10, 8, 0, 2))
            };

            call_helper_steer(
                &helper,
                1000,
                TunnelAppsAction::Apply(TunnelAppsRule {
                    tunnel_uuid: uuid.clone(),
                    mode: SteerMode::Only,
                    cgroup: tunnel_slice.clone(),
                    mark: TUNNEL_APP_MARK,
                    target_v4,
                    target_v6: Some("fd08::1".parse::<Ipv6Addr>().unwrap()),
                    match_v4: Vec::new(),
                    match_v6: Vec::new(),
                }),
            )
            .unwrap();

            if i == 49 {
                let gen_after_inplace = fs::read_to_string(&state_path).unwrap();

                assert_eq!(gen_after_inplace, gen_before);
            }
        }

        let gen_after_replace = fs::read_to_string(&state_path).unwrap();

        assert_ne!(gen_after_replace, gen_before);

        drop(loop_in);

        let mut result_line = String::new();

        std::io::BufRead::read_line(&mut loop_out, &mut result_line).unwrap();

        assert!(loop_child.wait().unwrap().success());

        let rest = result_line.trim().strip_prefix("LOOP:").unwrap();
        let (total, unmarked) = rest.split_once(':').unwrap();

        (
            total.parse::<u64>().unwrap(),
            unmarked.parse::<u64>().unwrap(),
        )
    };

    assert!(sockets_checked > 500, "only checked {sockets_checked}");
    assert_eq!(
        unmarked_sockets, 0,
        "found {unmarked_sockets} unmarked sockets out of {sockets_checked} during 100 rule updates"
    );

    println!(
        "vm: zero-gap update check passed ({sockets_checked} sockets across 100 applies, 0 unmarked)"
    );

    call_helper_access(&helper, 1000, false).unwrap();

    assert!(
        !Path::new(TUNNEL_APPS_BPF_PIN_ROOT)
            .join("uid-1000")
            .exists()
    );
    assert!(
        !Path::new(TUNNEL_APPS_STATE_ROOT)
            .join("1000/state")
            .exists()
    );

    close();
    turn_to(Ways::default());
    call_helper_steer(&helper, 1000, TunnelAppsAction::Clear).unwrap();

    assert!(
        !Path::new(TUNNEL_APPS_BPF_PIN_ROOT)
            .join("uid-1000")
            .exists()
    );
    assert!(
        !Path::new(TUNNEL_APPS_STATE_ROOT)
            .join("1000/state")
            .exists()
    );
    assert!(!has_vde_ip_rules());
    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "udp", "198.51.100.9:7")
            .unwrap()
            .0,
        format!("out:{DIRECT_V4}")
    );
    assert_eq!(
        run_probe_in_cgroup(&tunnel_scope, "udp", STUB_DNS_V4)
            .unwrap()
            .0,
        "stub:127.0.0.1"
    );

    let _ = fs::remove_dir(&nogap_scope);
    let _ = fs::remove_dir(&tunnel_scope);
    let _ = fs::remove_dir(&direct_scope);
    let _ = fs::remove_dir(&tunnel_slice);
    let _ = fs::remove_dir(&direct_slice);

    call_helper_steer(&helper, 1000, TunnelAppsAction::Clear).unwrap();

    assert!(
        !Path::new(TUNNEL_APPS_BPF_PIN_ROOT)
            .join("uid-1000")
            .exists()
    );
    assert!(
        !Path::new(TUNNEL_APPS_STATE_ROOT)
            .join("1000/state")
            .exists()
    );

    let _ = tun_dns.kill();
    let _ = tun_dns.wait();
    let _ = tagged_out.kill();
    let _ = tagged_out.wait();
    let _ = manager.kill();
    let _ = manager.wait();
}

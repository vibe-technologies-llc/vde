use std::{
    env, fs,
    io::{self, Write},
    net::{IpAddr, SocketAddr, UdpSocket},
    path::Path,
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

use std::{
    collections::HashMap,
    env, fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    os::unix::fs::MetadataExt,
    path::Path,
    process::{self, Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::counter::Counter;

const PERSON: &str = "/sys/fs/cgroup/user.slice/user-1000.slice";
const APP: &str = "/sys/fs/cgroup/user.slice/user-1000.slice/app-mail.scope";
const ANOTHERS: &str = "/sys/fs/cgroup/user.slice/user-1001.slice";
const FAR: [&str; 2] = ["10.9.0.2", "[fd09::2]"];
const TAKES: u16 = 80;
const GIVES: u16 = 81;
const HEARS: u16 = 53;
const AT_HOME: &str = "127.0.0.1:8080";
const PATIENCE: Duration = Duration::from_secs(5);

struct Ends(Child);

impl Drop for Ends {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn is_in_a_machine_of_its_own() {
    let said = fs::read_to_string("/proc/cmdline").unwrap();

    assert!(
        said.split_ascii_whitespace()
            .any(|word| word == "vde.machine-of-its-own"),
        "this counts for a whole computer and is only run in a virtual one"
    );
}

fn is_of_the_group(folder: &str) -> u64 {
    fs::create_dir_all(folder).unwrap();
    fs::write(
        Path::new(folder).join("cgroup.procs"),
        process::id().to_string(),
    )
    .unwrap();
    fs::metadata(folder).unwrap().ino()
}

fn the_far_computer() -> Ends {
    let far = Command::new("ip")
        .args(["netns", "exec", "far"])
        .arg(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "tests::answers_from_afar"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();

    Ends(far)
}

fn reached(address: &str) -> TcpStream {
    let until = Instant::now() + PATIENCE;

    loop {
        match TcpStream::connect(address) {
            Ok(stream) => return stream,
            Err(error) if Instant::now() > until => panic!("{address}: {error}"),
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn sends(address: &str, bytes: usize) {
    let mut stream = reached(address);

    stream.write_all(&vec![7; bytes]).unwrap();
    stream.shutdown(std::net::Shutdown::Write).unwrap();
    stream.read_to_end(&mut Vec::new()).unwrap();
}

fn takes(address: &str, bytes: usize) {
    let mut stream = reached(address);
    let mut taken = Vec::new();

    stream.write_all(&(bytes as u64).to_le_bytes()).unwrap();
    stream.read_to_end(&mut taken).unwrap();

    assert_eq!(taken.len(), bytes);
}

fn in_groups(counter: &mut Counter) -> HashMap<u64, [u64; 2]> {
    let mut groups: HashMap<u64, [u64; 2]> = HashMap::new();

    for counted in counter.read().unwrap() {
        let moved = groups.entry(counted.group).or_default();

        moved[0] += counted.inward;
        moved[1] += counted.outward;
    }

    groups
}

fn is_about(counted: u64, sent: usize, told: &str) {
    const HEADERS: f64 = 0.06;

    let share = counted as f64 / sent as f64;

    assert!(
        (1.0..1.0 + HEADERS).contains(&share),
        "{told}: {counted} were counted of {sent}"
    );
}

#[test]
#[ignore = "is the other computer, begun by the test that calls it"]
fn answers_from_afar() {
    is_in_a_machine_of_its_own();

    for address in FAR {
        let takes = TcpListener::bind(format!("{address}:{TAKES}")).unwrap();
        let gives = TcpListener::bind(format!("{address}:{GIVES}")).unwrap();
        let hears = UdpSocket::bind(format!("{address}:{HEARS}")).unwrap();

        thread::spawn(move || {
            for stream in takes.incoming() {
                let _ = std::io::copy(&mut stream.unwrap(), &mut std::io::sink());
            }
        });
        thread::spawn(move || {
            for stream in gives.incoming() {
                let mut stream = stream.unwrap();
                let mut wanted = [0; 8];

                stream.read_exact(&mut wanted).unwrap();

                let _ = stream.write_all(&vec![7; u64::from_le_bytes(wanted) as usize]);
            }
        });
        thread::spawn(move || while hears.recv(&mut [0; 2048]).is_ok() {});
    }

    thread::sleep(Duration::from_secs(60));
}

#[test]
fn all_a_person_sends_and_receives_is_counted_by_app_and_nothing_of_others() {
    const MEGABYTE: usize = 1_000_000;
    const DATAGRAMS: usize = 1_000;
    const SHORT_ONES: usize = 100;

    is_in_a_machine_of_its_own();

    let _far = the_far_computer();
    let own = TcpListener::bind(AT_HOME).unwrap();

    thread::spawn(move || {
        for stream in own.incoming() {
            let _ = std::io::copy(&mut stream.unwrap(), &mut std::io::sink());
        }
    });
    fs::create_dir_all(PERSON).unwrap();

    let mut counter = Counter::of_all_below(Path::new(PERSON)).unwrap();
    let app = is_of_the_group(APP);

    assert!(counter.read().unwrap().is_empty());

    for address in FAR {
        sends(&format!("{address}:{TAKES}"), 5 * MEGABYTE);
        takes(&format!("{address}:{GIVES}"), 3 * MEGABYTE);
    }

    let of_tcp = in_groups(&mut counter)[&app];

    is_about(of_tcp[1], 10 * MEGABYTE, "sent over TCP");
    is_about(of_tcp[0], 6 * MEGABYTE, "received over TCP");

    for (address, own) in FAR.into_iter().zip(["0.0.0.0:0", "[::]:0"]) {
        let calls = UdpSocket::bind(own).unwrap();

        for _ in 0..DATAGRAMS {
            calls
                .send_to(&[7; 1_000], format!("{address}:{HEARS}"))
                .unwrap();
        }
    }

    let of_udp = in_groups(&mut counter)[&app][1] - of_tcp[1];

    is_about(of_udp, 2 * DATAGRAMS * 1_000, "sent over UDP");

    for _ in 0..SHORT_ONES {
        sends(&format!("{}:{TAKES}", FAR[0]), 10_000);
    }

    let of_short_ones = in_groups(&mut counter)[&app][1] - of_tcp[1] - of_udp;

    is_about(of_short_ones, SHORT_ONES * 10_000, "sent in short calls");

    let before = in_groups(&mut counter)[&app];

    sends(AT_HOME, MEGABYTE);
    is_of_the_group(ANOTHERS);
    sends(&format!("{}:{TAKES}", FAR[0]), MEGABYTE);

    let after = in_groups(&mut counter);

    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!(after[&app], before);

    drop(counter);

    let mut counter = Counter::of_all_below(Path::new(PERSON)).unwrap();

    assert!(counter.read().unwrap().is_empty());
}

#[test]
fn the_helper_counts_for_who_was_allowed_with_one_right_alone_and_ends_when_left() {
    const TO_COUNT_ALONE: &str = "CapEff:\t0000008000000000";

    is_in_a_machine_of_its_own();

    let helper = env::var_os("VDE_HELPER").unwrap();
    let begun = || {
        let helper = Command::new(&helper)
            .args(["network", "en"])
            .env("PKEXEC_UID", "1000")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        Ends(helper)
    };

    fs::create_dir_all(PERSON).unwrap();

    let mut told = Vec::new();
    let mut refused = begun();

    refused
        .0
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut told)
        .unwrap();

    assert!(refused.0.wait().unwrap().success());
    assert_eq!(told.len(), 10, "{told:?}");

    fs::create_dir_all("/etc/vde").unwrap();
    fs::write("/etc/vde/network-of-apps", "1000\n").unwrap();

    let mut counts = begun();

    counts
        .0
        .stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut [0; 9])
        .unwrap();

    let held = fs::read_to_string(format!("/proc/{}/status", counts.0.id())).unwrap();

    assert!(held.lines().any(|line| line == TO_COUNT_ALONE), "{held}");

    drop(counts.0.stdin.take());

    let until = Instant::now() + PATIENCE;

    while counts.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < until, "it did not end");

        thread::sleep(Duration::from_millis(10));
    }
}

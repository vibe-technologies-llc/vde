use std::{
    collections::HashMap,
    env, fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{self, Child, Command, Stdio},
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};

use zbus::{Connection, OwnedVariant, block_on, connection::Builder, interface};

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_AT: &str = "/org/freedesktop/Notifications";

struct Told {
    name: String,
    title: String,
    why: String,
}

struct Shows(Sender<Told>);

#[interface(name = "org.freedesktop.Notifications")]
impl Shows {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        name: String,
        _replaces: u32,
        _icon: String,
        title: String,
        why: String,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedVariant>,
        _lasts: i32,
    ) -> u32 {
        let _ = self.0.send(Told { name, title, why });
        1
    }
}

struct Desktop {
    daemon: Child,
    address: String,
    folder: PathBuf,
    told: Receiver<Told>,
    _shows: Connection,
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Desktop {
    fn begun() -> Self {
        let folder = env::temp_dir().join(format!("vde-begin-tells-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .arg(format!(
                "--address=unix:path={}",
                folder.join("bus").display()
            ))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        let address = address.trim().to_owned();
        let (sender, told) = channel();

        let shows = block_on(async {
            Builder::address(address.as_str())
                .serve_at(NOTIFICATIONS_AT, Shows(sender))
                .name(NOTIFICATIONS)
                .build()
                .await
        })
        .unwrap();

        Self {
            daemon,
            address,
            folder,
            told,
            _shows: shows,
        }
    }

    fn program(&self, name: &str, holds: &[u8]) -> PathBuf {
        let path = self.folder.join(name);

        fs::write(&path, holds).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn begins(&self, name: &str, program: &Path, words: &[&str]) -> Duration {
        let began = Instant::now();
        let is_done = Command::new(env!("CARGO_BIN_EXE_vde-begin"))
            .args(["--watch", name, "", "sample"])
            .arg(program)
            .args(words)
            .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
            .stdin(Stdio::null())
            .status()
            .unwrap()
            .success();

        assert!(is_done);
        began.elapsed()
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn who_cannot_start_is_told_of_once_and_who_ran_is_not() {
    const LONGEST_WATCH: Duration = Duration::from_secs(20);

    let desktop = Desktop::begun();
    let whole = fs::read(env!("CARGO_BIN_EXE_vde-begin")).unwrap();
    let library = b"libgcc_s.so.1";

    let at = whole
        .windows(library.len())
        .position(|bytes| bytes == library)
        .unwrap();
    let mut broken = whole;

    broken[at..at + library.len()].copy_from_slice(b"libgtk2.so.01");

    let broken = desktop.program("filezilla", &broken);
    let script = desktop.program("script", b"#!/no/such/python2\nprint\n");
    let leaves = desktop.folder.join("left");
    let forks = desktop.program(
        "forks",
        format!(
            "#!/bin/sh\n(sleep 1; touch {}) &\nexit 0\n",
            leaves.display()
        )
        .as_bytes(),
    );

    desktop.begins("FileZilla", &broken, &[]);

    let told = desktop.told.recv_timeout(LONGEST_WATCH).unwrap();

    assert_eq!(told.name, "FileZilla");
    assert_eq!(told.title, "FileZilla could not start");
    assert!(
        told.why.starts_with("A library is missing: libgtk2.so.01"),
        "{}",
        told.why
    );

    desktop.begins("Old tool", &script, &[]);

    let told = desktop.told.recv_timeout(LONGEST_WATCH).unwrap();

    assert_eq!(told.title, "Old tool could not start");
    assert_eq!(told.why, "It needs python2, which is not installed");

    desktop.begins("Forks", &forks, &[]);
    desktop.begins("Fails", Path::new("/bin/sh"), &["-c", "exit 1"]);
    desktop.begins("Is killed", Path::new("/bin/sh"), &["-c", "kill -TERM $$"]);

    let watched = desktop.begins("Runs", Path::new("/bin/sleep"), &["6"]);

    assert!(watched >= Duration::from_secs(4) && watched < LONGEST_WATCH);
    assert!(desktop.told.try_recv().is_err());
    assert!(leaves.exists());
}

#[test]
fn a_program_that_is_not_watched_hears_what_it_is_given_and_one_that_is_hears_nothing() {
    let hears = |words: &[&str]| {
        let mut program = Command::new(env!("CARGO_BIN_EXE_vde-begin"))
            .args(words)
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        program.stdin.take().unwrap().write_all(b"hello").unwrap();

        let ended = program.wait_with_output().unwrap();

        assert!(ended.status.success());
        String::from_utf8(ended.stdout).unwrap()
    };

    assert_eq!(hears(&["sample", "/bin/cat"]), "hello");
    assert_eq!(hears(&["--watch", "Cat", "", "sample", "/bin/cat"]), "");
}

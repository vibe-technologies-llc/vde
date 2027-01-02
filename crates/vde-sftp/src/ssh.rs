use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read},
    net::Ipv6Addr,
    os::unix::{ffi::OsStrExt, process::CommandExt},
    path::PathBuf,
    process::{Child, ChildStderr, Command, Stdio},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::process::{Pid, Signal, kill_process_group};

use crate::sftp::Sftp;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    host: String,
    user: Option<String>,
    port: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unreached {
    #[error("{host} cannot be reached")]
    NotReached { host: String },
    #[error("no server is called {host}")]
    NotKnown { host: String },
    #[error("the host key of {host} has changed")]
    KeyChanged { host: String },
    #[error("the host key of {host} is not trusted")]
    NotTrusted { host: String },
    #[error("{host} refused the sign-in")]
    Refused { host: String },
    #[error("{host} does not offer SFTP")]
    NoSftp { host: String },
    #[error("ssh is not installed on this computer")]
    NoSsh { host: String },
    #[error("connecting to {host} was called off")]
    CalledOff { host: String },
}

#[derive(Clone, Debug)]
pub struct Ssh {
    pub program: PathBuf,
    pub first: Vec<OsString>,
    pub askpass: Option<OsString>,
    pub longest_to_connect: Duration,
}

impl Destination {
    pub fn new(host: &str, user: Option<&str>, port: Option<u16>) -> Option<Self> {
        let host = host.trim_matches(['[', ']']);
        let is_a_user = user.is_none_or(|user| is_a_word(user, "._-@+"));
        let is_a_host =
            host.parse::<Ipv6Addr>().is_ok() || (is_a_word(host, "._-") && !host.starts_with('.'));

        (is_a_host && is_a_user && port != Some(0)).then(|| Self {
            host: host.to_owned(),
            user: user.map(str::to_owned),
            port,
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn user(&self) -> Option<&str> {
        self.user.as_deref()
    }

    pub const fn port(&self) -> Option<u16> {
        self.port
    }
}

fn is_a_word(text: &str, beside_letters: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || beside_letters.contains(letter))
}

impl Ssh {
    pub fn of_the_system() -> Self {
        const LONGEST_TO_CONNECT: Duration = Duration::from_secs(30);

        let ours = || {
            env::current_exe()
                .ok()
                .map(|this| this.with_file_name("vde-askpass"))
                .filter(|ours| ours.is_file())
                .map(PathBuf::into_os_string)
        };

        Self {
            program: PathBuf::from("ssh"),
            first: Vec::new(),
            askpass: env::var_os("SSH_ASKPASS")
                .filter(|set| !set.is_empty())
                .or_else(ours),
            longest_to_connect: LONGEST_TO_CONNECT,
        }
    }

    pub fn dials(
        &self,
        target: &Destination,
        is_quiet: bool,
        is_called_off: &dyn Fn() -> bool,
    ) -> Result<Sftp, Unreached> {
        let host = || target.host().to_owned();
        let not_started = |error: io::Error| match error.kind() {
            io::ErrorKind::NotFound => Unreached::NoSsh { host: host() },
            _ => Unreached::NotReached { host: host() },
        };
        let mut command = self.command(target, is_quiet, self.is_careless(target));

        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(not_started)?;

        let ssh = Pid::from_child(&child);
        let said = child.stderr.take().map(kept);
        let (Some(into), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(Unreached::NotReached { host: host() });
        };
        let child = Arc::new(Mutex::new(child));
        let hung_up = Arc::clone(&child);
        let (greets, greeted) = mpsc::channel();

        thread::spawn(move || greets.send(Sftp::over(from, into, move || ends(&hung_up))));

        match self.awaited(&greeted, ssh, is_called_off) {
            Some(Ok(sftp)) => Ok(sftp),

            Some(Err(error)) => {
                let said = said
                    .and_then(|said| said.recv_timeout(Duration::from_secs(2)).ok())
                    .unwrap_or_default();

                let said = String::from_utf8_lossy(&said);
                let is_garbled = error.kind() == io::ErrorKind::InvalidData;

                ends(&child);

                let why = why(&said, is_garbled, host());

                if matches!(why, Unreached::NotReached { .. }) {
                    eprintln!("vde-sftp: ssh ended ({error}): {}", said.trim());
                }

                Err(why)
            }

            None => {
                ends(&child);

                Err(if is_called_off() {
                    Unreached::CalledOff { host: host() }
                } else {
                    Unreached::NotReached { host: host() }
                })
            }
        }
    }

    fn awaited(
        &self,
        greeted: &mpsc::Receiver<io::Result<Sftp>>,
        ssh: Pid,
        is_called_off: &dyn Fn() -> bool,
    ) -> Option<io::Result<Sftp>> {
        const BETWEEN_LOOKS: Duration = Duration::from_millis(100);

        let mut spent = Duration::ZERO;
        let mut looked = Instant::now();

        while spent < self.longest_to_connect && !is_called_off() {
            if let Ok(greeted) = greeted.recv_timeout(BETWEEN_LOOKS) {
                return Some(greeted);
            }

            if !self
                .askpass
                .as_deref()
                .is_some_and(|askpass| is_asking(ssh, askpass))
            {
                spent += looked.elapsed();
            }

            looked = Instant::now();
        }

        None
    }

    fn of_the_computer(&self, target: &Destination) -> Command {
        let mut command = Command::new(&self.program);

        command.args(&self.first);

        if let Some(person) = target.user() {
            command.arg("-l").arg(person);
        }

        if let Some(port) = target.port() {
            command.arg("-p").arg(port.to_string());
        }

        command
    }

    fn command(&self, target: &Destination, is_quiet: bool, is_careless: bool) -> Command {
        const ALWAYS: [&str; 10] = [
            "-oForwardX11=no",
            "-oForwardAgent=no",
            "-oPermitLocalCommand=no",
            "-oClearAllForwardings=yes",
            "-oRemoteCommand=none",
            "-oRequestTTY=no",
            "-oControlMaster=no",
            "-oConnectTimeout=15",
            "-oServerAliveInterval=10",
            "-oServerAliveCountMax=2",
        ];

        let mut command = self.of_the_computer(target);

        command.args(ALWAYS);

        if is_careless {
            command.arg("-oStrictHostKeyChecking=ask");
        }

        if is_quiet || self.askpass.is_none() {
            command.arg("-oBatchMode=yes");
        }

        if let Some(askpass) = &self.askpass {
            command
                .env("SSH_ASKPASS", askpass)
                .env("SSH_ASKPASS_REQUIRE", "force");
        }

        command.args(["-s", "--", target.host(), "sftp"]);
        command
    }

    fn is_careless(&self, target: &Destination) -> bool {
        let told = self
            .of_the_computer(target)
            .args(["-G", "--", target.host()])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();

        told.is_ok_and(|told| {
            told.stdout.split(|byte| *byte == b'\n').any(|line| {
                matches!(
                    line,
                    b"stricthostkeychecking false"
                        | b"stricthostkeychecking no"
                        | b"stricthostkeychecking off"
                )
            })
        })
    }
}

fn ends(child: &Mutex<Child>) {
    const GRACE: Duration = Duration::from_secs(2);
    const POLL: Duration = Duration::from_millis(20);

    let mut held = child.lock();

    if matches!(held.try_wait(), Ok(Some(_))) {
        return;
    }

    let group = Pid::from_child(&held);
    let _ = kill_process_group(group, Signal::TERM);
    let _ = kill_process_group(group, Signal::CONT);

    let began = Instant::now();

    while began.elapsed() < GRACE {
        if matches!(held.try_wait(), Ok(Some(_))) {
            return;
        }

        thread::sleep(POLL);
    }

    let _ = kill_process_group(group, Signal::KILL);

    if let Err(error) = held.wait() {
        eprintln!("vde-sftp: ssh is not waited for: {error}");
    }
}

fn kept(mut from: ChildStderr) -> mpsc::Receiver<Vec<u8>> {
    const MOST: usize = 16 << 10;

    let (says, said) = mpsc::channel();

    thread::spawn(move || {
        let mut kept = Vec::new();
        let mut piece = [0; 1024];

        while let Ok(read @ 1..) = from.read(&mut piece) {
            kept.extend_from_slice(&piece[..read]);

            if kept.len() > MOST {
                kept.drain(..kept.len() - MOST);
            }
        }

        says.send(kept)
    });
    said
}

fn is_asking(ssh: Pid, askpass: &OsStr) -> bool {
    let mut ahead = vec![ssh.as_raw_nonzero().get()];

    while let Some(process) = ahead.pop() {
        let children = fs::read_to_string(format!("/proc/{process}/task/{process}/children"))
            .unwrap_or_default();

        for child in children
            .split_whitespace()
            .filter_map(|child| child.parse().ok())
        {
            let child: i32 = child;
            let words = fs::read(format!("/proc/{child}/cmdline")).unwrap_or_default();

            if words
                .split(|byte| *byte == 0)
                .take(2)
                .any(|word| word == askpass.as_bytes())
            {
                return true;
            }

            ahead.push(child);
        }
    }

    false
}

fn why(said: &str, is_garbled: bool, host: String) -> Unreached {
    let says = |what: &str| said.contains(what);

    if says("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        Unreached::KeyChanged { host }
    } else if says("Host key verification failed") {
        Unreached::NotTrusted { host }
    } else if says("Could not resolve hostname") {
        Unreached::NotKnown { host }
    } else if says("Permission denied (") || says("Too many authentication failures") {
        Unreached::Refused { host }
    } else if says("subsystem request failed") || is_garbled {
        Unreached::NoSftp { host }
    } else {
        Unreached::NotReached { host }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        fs,
        net::{Ipv4Addr, TcpListener, TcpStream},
        path::Path,
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use super::{Destination, Ssh, Unreached, why};
    use crate::{sftp::Sftp, stand_in::Folder};

    const PASSPHRASE: &str = "secret words";

    struct Sshd {
        folder: Folder,
        daemon: Child,
        port: u16,
    }

    impl Sshd {
        fn started(name: &str, passphrase: &str, extra: &str) -> Self {
            let folder = Folder::new(&format!("sshd-{name}"));
            let at = |file: &str| folder.path().join(file);

            keygen(&at("host"), "");
            keygen(&at("key"), passphrase);
            fs::copy(at("key.pub"), at("authorized_keys")).unwrap();

            let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
                .unwrap()
                .local_addr()
                .unwrap()
                .port();
            let config = format!(
                "Port {port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\n\
                 PidFile none\nStrictModes no\nUsePAM no\nPasswordAuthentication no\n\
                 KbdInteractiveAuthentication no\n{extra}\n",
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
                .expect("the sshd of OpenSSH");
            let began = Instant::now();

            while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err() {
                assert!(began.elapsed() < Duration::from_secs(10), "sshd is silent");

                thread::sleep(Duration::from_millis(10));
            }

            Self {
                folder,
                daemon,
                port,
            }
        }

        fn target(&self) -> Destination {
            Destination::new("127.0.0.1", None, Some(self.port)).unwrap()
        }

        fn knows_the_host(&self, key: &str) {
            let public = fs::read_to_string(self.folder.path().join(format!("{key}.pub"))).unwrap();
            let line = format!("[127.0.0.1]:{} {public}", self.port);

            fs::write(self.folder.path().join("known_hosts"), line).unwrap();
        }

        fn ssh(&self, extra: &str) -> Ssh {
            let at = |file: &str| self.folder.path().join(file);
            let config = format!(
                "Host *\nIdentityFile {}\nIdentitiesOnly yes\nIdentityAgent none\n\
                 UserKnownHostsFile {}\nGlobalKnownHostsFile /dev/null\n\
                 UpdateHostKeys no\n{extra}\n",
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

        fn askpass(&self, does: &str) -> Ssh {
            let script = self.folder.path().join("askpass");
            let made = Command::new("sh")
                .args([
                    "-c",
                    "printf '#!/bin/sh\\n%s\\n' \"$0\" > \"$1\" && chmod 700 \"$1\"",
                ])
                .arg(does)
                .arg(&script)
                .status()
                .unwrap();

            assert!(made.success());

            Ssh {
                askpass: Some(script.into()),
                ..self.ssh("")
            }
        }
    }

    impl Drop for Sshd {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
        }
    }

    fn keygen(at: &Path, passphrase: &str) {
        let made = Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-C", "test", "-N", passphrase, "-f"])
            .arg(at)
            .stdin(Stdio::null())
            .status()
            .expect("the ssh-keygen of OpenSSH");

        assert!(made.success());
    }

    fn dialled(ssh: &Ssh, target: &Destination) -> Result<(), Unreached> {
        ssh.dials(target, false, &|| false).map(|_| ())
    }

    fn lists_the_top(sftp: &Sftp) -> bool {
        sftp.get(sftp.lstat(Path::new("/")))
            .and_then(crate::sftp::attrs)
            .is_ok()
    }

    const INTERNAL: &str = "Subsystem sftp internal-sftp";

    #[test]
    fn a_computer_is_reached_over_the_system_ssh_with_its_own_keys() {
        let sshd = Sshd::started("reached", "", INTERNAL);

        sshd.knows_the_host("host");

        let sftp = sshd
            .ssh("")
            .dials(&sshd.target(), false, &|| false)
            .unwrap_or_else(|why| panic!("{why}"));

        assert!(lists_the_top(&sftp));
        assert!(sftp.can.posix_rename && sftp.can.statvfs && sftp.can.limits);
    }

    #[test]
    fn a_host_that_is_not_known_is_asked_about_and_the_time_for_that_does_not_count() {
        let sshd = Sshd::started("asked", PASSPHRASE, INTERNAL);
        let ssh = Ssh {
            longest_to_connect: Duration::from_secs(2),
            ..sshd.askpass(&format!(
                "sleep 2\ncase \"$1\" in *yes/no*) echo yes ;; *) echo '{PASSPHRASE}' ;; esac"
            ))
        };
        let began = Instant::now();

        assert_eq!(dialled(&ssh, &sshd.target()), Ok(()));
        assert!(began.elapsed() >= Duration::from_secs(4));
    }

    #[test]
    fn a_key_that_is_not_accepted_keeps_the_computer_shut() {
        let sshd = Sshd::started("declined", "", INTERNAL);
        let ssh = sshd.askpass("echo no");

        assert!(matches!(
            dialled(&ssh, &sshd.target()),
            Err(Unreached::NotTrusted { .. })
        ));
    }

    #[test]
    fn a_changed_host_key_is_never_accepted_even_where_ssh_is_set_to() {
        let sshd = Sshd::started("changed", "", INTERNAL);

        keygen(&sshd.folder.path().join("other"), "");

        for set in [
            "",
            "StrictHostKeyChecking no",
            "StrictHostKeyChecking accept-new",
        ] {
            sshd.knows_the_host("other");

            let outcome = dialled(&sshd.ssh(set), &sshd.target());

            assert!(
                matches!(outcome, Err(Unreached::KeyChanged { .. })),
                "{set}: {outcome:?}"
            );
        }
    }

    #[test]
    fn a_key_the_computer_does_not_take_is_refused() {
        let sshd = Sshd::started("refused", "", INTERNAL);

        sshd.knows_the_host("host");
        keygen(&sshd.folder.path().join("authorized"), "");
        fs::copy(
            sshd.folder.path().join("authorized.pub"),
            sshd.folder.path().join("authorized_keys"),
        )
        .unwrap();

        assert!(matches!(
            dialled(&sshd.ssh(""), &sshd.target()),
            Err(Unreached::Refused { .. })
        ));
    }

    #[test]
    fn quietly_nobody_is_asked_and_a_key_that_needs_words_is_refused() {
        let sshd = Sshd::started("quiet", PASSPHRASE, INTERNAL);

        sshd.knows_the_host("host");

        let asked = sshd.folder.path().join("asked");
        let ssh = sshd.askpass(&format!("touch '{}'", asked.display()));
        let outcome = ssh.dials(&sshd.target(), true, &|| false).map(|_| ());

        assert!(
            matches!(outcome, Err(Unreached::Refused { .. })),
            "{outcome:?}"
        );
        assert!(!asked.exists());
    }

    #[test]
    fn a_computer_without_sftp_says_so() {
        let sshd = Sshd::started("bare", "", "");

        sshd.knows_the_host("host");

        assert!(matches!(
            dialled(&sshd.ssh(""), &sshd.target()),
            Err(Unreached::NoSftp { .. })
        ));
    }

    #[test]
    fn calling_it_off_while_the_person_is_asked_leaves_nothing_behind() {
        let sshd = Sshd::started("off", PASSPHRASE, INTERNAL);

        sshd.knows_the_host("host");

        let mark = sshd.folder.path().join("asking");
        let ssh = sshd.askpass(&format!("echo $$ > '{}'\nexec sleep 60", mark.display()));
        let looks = Cell::new(0);

        let is_called_off = || {
            looks.set(looks.get() + 1);
            mark.exists() && looks.get() > 3
        };
        let outcome = ssh.dials(&sshd.target(), false, &is_called_off).map(|_| ());

        assert!(
            matches!(outcome, Err(Unreached::CalledOff { .. })),
            "{outcome:?}"
        );

        let asking = fs::read_to_string(&mark).unwrap().trim().to_owned();
        let began = Instant::now();
        let is_running = || {
            fs::read_to_string(format!("/proc/{asking}/stat"))
                .is_ok_and(|stat| !stat.contains(") Z "))
        };

        while is_running() {
            assert!(began.elapsed() < Duration::from_secs(5), "it still asks");

            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_missing_ssh_and_a_closed_door_are_told_apart() {
        let folder = Folder::new("missing");
        let nowhere = Ssh {
            program: folder.path().join("ssh"),
            first: vec!["-F".into(), "/dev/null".into()],
            askpass: None,
            longest_to_connect: Duration::from_secs(20),
        };
        let target = Destination::new("127.0.0.1", None, Some(1)).unwrap();

        assert!(matches!(
            dialled(&nowhere, &target),
            Err(Unreached::NoSsh { .. })
        ));

        let closed = Ssh {
            program: "/usr/bin/ssh".into(),
            ..nowhere
        };

        assert!(matches!(
            dialled(&closed, &target),
            Err(Unreached::NotReached { .. })
        ));
    }

    #[test]
    fn a_name_that_cannot_be_found_is_told_as_that() {
        let said = "ssh: Could not resolve hostname box: Name or service not known\r\n";

        assert!(matches!(
            why(said, false, "box".to_owned()),
            Unreached::NotKnown { .. }
        ));
    }

    #[test]
    fn nothing_a_person_could_name_becomes_an_option_of_ssh() {
        let ssh = Ssh {
            program: "/usr/bin/ssh".into(),
            first: Vec::new(),
            askpass: None,
            longest_to_connect: Duration::from_secs(1),
        };
        let target = Destination::new("box", Some("ada"), Some(2222)).unwrap();

        let command = ssh.command(&target, true, true);
        let words: Vec<_> = command
            .get_args()
            .map(|word| word.to_string_lossy().into_owned())
            .collect();

        assert!(words.windows(2).any(|pair| pair == ["-l", "ada"]));
        assert!(words.windows(2).any(|pair| pair == ["-p", "2222"]));
        assert_eq!(words[words.len() - 4..], ["-s", "--", "box", "sftp"]);
        assert!(words.contains(&"-oStrictHostKeyChecking=ask".to_owned()));
        assert!(words.contains(&"-oBatchMode=yes".to_owned()));

        assert!(Destination::new("-oProxyCommand=sh", None, None).is_none());
        assert!(Destination::new("box", Some("-l"), None).is_none());
        assert!(Destination::new("box", None, Some(0)).is_none());
    }

    #[test]
    fn a_stopped_ssh_does_not_hang_and_is_ended_when_patience_runs_out() {
        let folder = Folder::new("stopped");
        let script = folder.path().join("fake-ssh");
        let made = Command::new("sh")
            .args([
                "-c",
                "printf '#!/bin/sh\\ncase \" $* \" in *\" -G \"*) exit 0 ;; esac\\nkill -STOP $$\\n' > \"$0\" && chmod 700 \"$0\"",
            ])
            .arg(&script)
            .status()
            .unwrap();

        assert!(made.success());

        let ssh = Ssh {
            program: script,
            first: Vec::new(),
            askpass: None,
            longest_to_connect: Duration::from_millis(300),
        };
        let target = Destination::new("127.0.0.1", None, Some(22)).unwrap();
        let began = Instant::now();

        let outcome = dialled(&ssh, &target);

        assert!(
            matches!(outcome, Err(Unreached::NotReached { .. })),
            "{outcome:?}"
        );
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "took {:?}",
            began.elapsed()
        );
    }

    #[test]
    fn without_askpass_an_unknown_host_fails_without_hanging() {
        let sshd = Sshd::started("no-askpass", "", INTERNAL);
        let began = Instant::now();
        let outcome = dialled(&sshd.ssh(""), &sshd.target());

        assert!(
            matches!(outcome, Err(Unreached::NotTrusted { .. })),
            "{outcome:?}"
        );
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "took {:?}",
            began.elapsed()
        );
    }
}

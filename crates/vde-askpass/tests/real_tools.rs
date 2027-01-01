#[path = "../src/stand_in.rs"]
mod stand_in;

use std::{
    env,
    fs::{self, File, Permissions},
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{self, Child, Command, Output, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_work::{Asker, Missed, Question, WantsAnAnswer};
use zbus::{Connection, block_on, connection::Builder};

use crate::stand_in::Shelf;

const PATIENCE: Duration = Duration::from_secs(20);
const STANDS_IN_FOR_THE_WINDOW: &str = r#"#!/bin/sh
here=${0%/*}
number=$(($(cat "$here/asked" 2>/dev/null || echo 0) + 1))
echo "$number" > "$here/asked"
cat > "$here/question.$number"
cat "$here/answer.$number" 2>/dev/null
"#;

struct Stage {
    folder: PathBuf,
    shelf: Shelf,
    bus: Child,
    agent: Child,
    _service: Connection,
}

impl Stage {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-askpass-{name}-{}", process::id()));

        for part in ["bin", "run", "home", "config"] {
            fs::create_dir_all(folder.join(part)).unwrap();
        }

        let program = folder.join("bin/vde-askpass");
        let window = folder.join("bin/vde-consent");

        fs::copy(env!("CARGO_BIN_EXE_vde-askpass"), &program).unwrap();
        fs::write(&window, STANDS_IN_FOR_THE_WINDOW).unwrap();
        fs::set_permissions(&window, Permissions::from_mode(0o755)).unwrap();

        let socket = folder.join("bus").display().to_string();
        let rules = folder.join("bus.conf");

        fs::write(
            &rules,
            format!(
                "<busconfig><type>session</type><listen>unix:path={socket}</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\"><allow own=\"*\"/>\
                 <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
                 </policy></busconfig>"
            ),
        )
        .unwrap();

        let mut bus = Command::new("dbus-daemon")
            .arg("--nofork")
            .arg("--print-address")
            .arg(format!("--config-file={}", rules.display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(bus.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        let shelf = Shelf::default();
        let service = block_on(
            shelf
                .served(Builder::address(address.trim()))
                .name("org.freedesktop.secrets")
                .build(),
        )
        .unwrap();
        let agent = Command::new("ssh-agent")
            .arg("-D")
            .arg("-a")
            .arg(folder.join("agent"))
            .stdout(Stdio::null())
            .spawn()
            .unwrap();

        wait_until(|| folder.join("agent").exists());

        Self {
            folder,
            shelf,
            bus,
            agent,
            _service: service,
        }
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        let at = |name: &str| self.folder.join(name);

        command
            .env_clear()
            .current_dir(&self.folder)
            .env("PATH", "/usr/bin")
            .env("LANG", "C")
            .env("HOME", at("home"))
            .env("XDG_RUNTIME_DIR", at("run"))
            .env("XDG_CONFIG_HOME", at("config"))
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", at("bus").display()),
            )
            .env("SSH_AUTH_SOCK", at("agent"))
            .env("SSH_ASKPASS", at("bin/vde-askpass"))
            .env("SSH_ASKPASS_REQUIRE", "force")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, program: &str, words: &[&str]) -> Output {
        self.command(program).args(words).output().unwrap()
    }

    fn succeeds(&self, program: &str, words: &[&str]) {
        let output = self.run(program, words);

        assert!(
            output.status.success(),
            "{program} {words:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn will_answer(&self, question: usize, is_remembered: bool, said: &str) {
        let mut answer = vec![u8::from(is_remembered)];

        answer.extend(said.as_bytes());
        fs::write(self.folder.join(format!("bin/answer.{question}")), answer).unwrap();
    }

    fn asked(&self) -> usize {
        fs::read_to_string(self.folder.join("bin/asked"))
            .map_or(0, |number| number.trim().parse().unwrap())
    }

    fn question(&self, number: usize) -> WantsAnAnswer {
        let path = self.folder.join(format!("bin/question.{number}"));

        WantsAnAnswer::heard(File::open(path).unwrap()).unwrap()
    }

    fn kept(&self) -> Vec<(String, String)> {
        let mut kept: Vec<(String, String)> = self
            .shelf
            .all()
            .into_iter()
            .map(|item| (item.label, String::from_utf8(item.value).unwrap()))
            .collect();

        kept.sort();
        kept
    }

    fn key(&self, name: &str, passphrase: &str) -> String {
        let key = self.folder.join(name).display().to_string();

        self.succeeds(
            "ssh-keygen",
            &["-q", "-t", "ed25519", "-N", passphrase, "-f", &key],
        );
        key
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        for child in [&mut self.agent, &mut self.bus] {
            let _ = child.kill();
            let _ = child.wait();
        }

        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn wait_until(is_so: impl Fn() -> bool) {
    let until = Instant::now() + PATIENCE;

    while !is_so() {
        assert!(Instant::now() < until, "it never came to be");

        thread::sleep(Duration::from_millis(10));
    }
}

fn pair(label: &str, value: &str) -> (String, String) {
    (label.to_owned(), value.to_owned())
}

fn passphrase(key: &str) -> Question {
    Question::Passphrase {
        key: key.to_owned(),
    }
}

#[test]
#[ignore = "needs dbus-daemon and OpenSSH"]
fn ssh_add_is_asked_once_and_again_only_when_what_is_remembered_no_longer_works() {
    let stage = Stage::new("ssh-add");
    let key = stage.key("id_work", "first pass");

    stage.will_answer(1, true, "first pass");
    stage.succeeds("ssh-add", &[&key]);

    assert_eq!(
        stage.question(1),
        WantsAnAnswer {
            asker: Asker::Ssh,
            question: passphrase(&key),
            can_be_remembered: true,
            missed: None,
        }
    );
    assert_eq!(stage.kept(), [pair("SSH key id_work", "first pass")]);

    stage.succeeds("ssh-add", &["-d", &key]);
    stage.succeeds("ssh-add", &["id_work"]);

    assert_eq!(stage.asked(), 1);

    stage.succeeds(
        "ssh-keygen",
        &[
            "-q",
            "-p",
            "-P",
            "first pass",
            "-N",
            "second one",
            "-f",
            &key,
        ],
    );
    stage.will_answer(2, true, "second one");
    stage.succeeds("ssh-add", &[&key]);

    assert_eq!(stage.question(2).missed, Some(Missed::KeyChanged));
    assert_eq!(stage.kept(), [pair("SSH key id_work", "second one")]);

    let written = fs::metadata(&key).unwrap().modified().unwrap();

    stage.succeeds(
        "ssh-keygen",
        &[
            "-q",
            "-p",
            "-P",
            "second one",
            "-N",
            "third pass",
            "-f",
            &key,
        ],
    );
    File::options()
        .write(true)
        .open(&key)
        .unwrap()
        .set_modified(written)
        .unwrap();
    stage.will_answer(3, false, "third pass");
    stage.succeeds("ssh-add", &[&key]);

    assert_eq!(stage.asked(), 3);
    assert_eq!(stage.question(3).missed, Some(Missed::Remembered));
    assert_eq!(stage.kept(), []);
}

#[test]
#[ignore = "needs dbus-daemon and OpenSSH"]
fn what_is_remembered_is_given_to_nobody_but_the_tool_that_reads_it_itself() {
    let stage = Stage::new("others");
    let key = stage.key("id_work", "kept secret");
    let program = stage.folder.join("bin/vde-askpass").display().to_string();
    let question = format!("Enter passphrase for {key}: ");

    stage.will_answer(1, true, "kept secret");
    stage.succeeds("ssh-add", &[&key]);

    stage.will_answer(2, true, "typed now");

    let direct = stage.run(&program, &[&question]);

    assert_eq!(direct.stdout, b"typed now\n");
    assert!(!stage.question(2).can_be_remembered);
    assert!(matches!(stage.question(2).asker, Asker::Program { .. }));

    stage.will_answer(3, true, "typed now");

    let through_a_shell = stage.run("sh", &["-c", "\"$0\" \"$1\"", &program, &question]);

    assert_eq!(through_a_shell.stdout, b"typed now\n");
    assert!(!stage.question(3).can_be_remembered);

    stage.will_answer(4, false, "kept secret");
    stage.succeeds("ssh-keygen", &["-y", "-f", &key]);

    assert_eq!(stage.question(4).asker, Asker::Ssh);
    assert!(!stage.question(4).can_be_remembered);

    let own_library = stage.folder.join("own.so");

    fs::copy("/usr/lib/libz.so.1", &own_library).unwrap();
    stage.succeeds("ssh-add", &["-d", &key]);
    stage.will_answer(5, false, "kept secret");

    let injected = stage
        .command("ssh-add")
        .arg(&key)
        .env("LD_PRELOAD", &own_library)
        .output()
        .unwrap();

    assert!(injected.status.success());
    assert!(!stage.question(5).can_be_remembered);

    stage.will_answer(6, false, "typed now");

    let becomes_ssh_add = "\"$0\" \"$1\" > given & asking=$!; kill -STOP $asking; \
                           (sleep 1; kill -CONT $asking) & exec ssh-add -";
    let mut swapped = stage
        .command("sh")
        .args(["-c", becomes_ssh_add, &program, &question])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let given = stage.folder.join("given");

    wait_until(|| fs::read(&given).is_ok_and(|said| said.ends_with(b"\n")));
    swapped.kill().unwrap();
    swapped.wait().unwrap();

    assert_eq!(fs::read(&given).unwrap(), b"typed now\n");
    assert_eq!(stage.question(6).asker, Asker::Ssh);
    assert!(!stage.question(6).can_be_remembered);
    assert_eq!(stage.kept(), [pair("SSH key id_work", "kept secret")]);
}

#[test]
#[ignore = "needs dbus-daemon and OpenSSH"]
fn a_commit_is_signed_with_a_passphrase_that_is_typed_once_and_no_other_use_of_the_key_gets_it() {
    let stage = Stage::new("signing");
    let key = stage.key("id_sign", "kept secret");
    let message = stage.folder.join("message").display().to_string();

    let signs = ["-Y", "sign", "-n", "git", "-f", &key, &message];
    let without_an_agent = |words: &[&str]| {
        fs::write(&message, "a commit").unwrap();

        let _ = fs::remove_file(format!("{message}.sig"));

        stage
            .command("ssh-keygen")
            .env_remove("SSH_AUTH_SOCK")
            .args(words)
            .output()
            .unwrap()
            .status
            .success()
    };

    stage.will_answer(1, true, "mistyped");

    assert!(!without_an_agent(&signs));
    assert_eq!(stage.kept(), []);

    stage.will_answer(2, true, "kept secret");

    assert!(without_an_agent(&signs));
    assert!(stage.question(2).can_be_remembered);
    assert_eq!(stage.kept(), [pair("SSH key id_sign", "kept secret")]);

    assert!(without_an_agent(&signs));
    assert_eq!(stage.asked(), 2);

    stage.will_answer(3, false, "no");

    assert!(!without_an_agent(&["-p", "-N", "", "-f", &key]));
    assert_eq!(stage.asked(), 3);
    assert!(!stage.question(3).can_be_remembered);
}

#[test]
#[ignore = "needs dbus-daemon and OpenSSH with its server"]
fn ssh_asks_about_an_unknown_host_and_the_passphrase_once() {
    let stage = Stage::new("ssh");
    let key = stage.key("id_work", "kept secret");
    let host_key = stage.key("host_key", "");
    let at = |name: &str| stage.folder.join(name).display().to_string();
    let server = format!(
        "HostKey {host_key}\nAuthorizedKeysFile {key}.pub\nStrictModes no\nUsePAM no\n\
         PidFile none\nPermitUserRC no\nSubsystem sftp internal-sftp\n"
    );

    fs::write(at("sshd_config"), server).unwrap();

    let through = format!("ProxyCommand=/usr/bin/sshd -i -f {} -e", at("sshd_config"));
    let known = format!("UserKnownHostsFile={}", at("known_hosts"));

    let connects = [
        "-F",
        "/dev/null",
        "-i",
        &key,
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "IdentityAgent=none",
        "-o",
        &known,
        "-o",
        "GlobalKnownHostsFile=/dev/null",
        "-o",
        &through,
        "-s",
        "files.example",
        "sftp",
    ];

    stage.will_answer(1, false, "");
    stage.will_answer(2, true, "kept secret");
    stage.succeeds("ssh", &connects);

    let unknown = stage.question(1);

    assert!(!unknown.can_be_remembered);
    assert!(matches!(
        unknown.question,
        Question::UnknownHost { ref host, ref kind, ref fingerprint }
            if host == "files.example" && kind == "ED25519" && fingerprint.starts_with("SHA256:")
    ));
    assert_eq!(stage.question(2).question, passphrase(&key));
    assert!(stage.question(2).can_be_remembered);

    stage.succeeds("ssh", &connects);

    assert_eq!(stage.asked(), 2);
}

fn in_base_64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    bytes
        .chunks(3)
        .flat_map(|chunk| {
            let mut three = [0; 3];

            three[..chunk.len()].copy_from_slice(chunk);

            let whole = u32::from_be_bytes([0, three[0], three[1], three[2]]);

            (0..4).map(move |place| {
                if place <= chunk.len() {
                    char::from(LETTERS[(whole >> (18 - 6 * place) & 63) as usize])
                } else {
                    '='
                }
            })
        })
        .collect()
}

fn served_to_whoever_has_the_token(token: Arc<Mutex<String>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut asked = Vec::new();
            let mut byte = [0];

            while !asked.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                asked.push(byte[0]);
            }

            let asked = String::from_utf8_lossy(&asked).into_owned();
            let right = format!(
                "Authorization: Basic {}",
                in_base_64(format!("ada:{}", token.lock()).as_bytes())
            );

            let status = if !asked.contains(&right) {
                "401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"repositories\""
            } else if asked.contains("/info/refs") {
                "200 OK\r\nContent-Type: text/plain"
            } else {
                "404 Not Found"
            };

            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
    });
    port
}

fn git(stage: &Stage) -> Command {
    let helper = format!(
        "!'{}' credential",
        stage.folder.join("bin/vde-askpass").display()
    );
    let mut git = stage.command("git");

    git.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "credential.helper")
        .env("GIT_CONFIG_VALUE_0", helper);
    git
}

#[test]
#[ignore = "needs dbus-daemon and git"]
fn git_is_asked_once_and_a_token_the_server_no_longer_takes_is_forgotten() {
    let stage = Stage::new("git");
    let token = Arc::new(Mutex::new("first-token".to_owned()));
    let port = served_to_whoever_has_the_token(Arc::clone(&token));
    let repository = format!("http://127.0.0.1:{port}/repository.git");
    let lists = |stage: &Stage| {
        git(stage)
            .args(["ls-remote", &repository])
            .output()
            .unwrap()
            .status
            .success()
    };

    stage.will_answer(1, true, "ada");
    stage.will_answer(2, true, "first-token");

    assert!(lists(&stage));
    assert_eq!(stage.question(1).asker, Asker::Git);
    assert!(matches!(
        stage.question(1).question,
        Question::GitName { .. }
    ));
    assert!(matches!(
        stage.question(2).question,
        Question::GitPassword { .. }
    ));
    assert_eq!(
        stage.kept(),
        [
            pair("git name for 127.0.0.1", "ada"),
            pair("git password for 127.0.0.1", "first-token"),
        ]
    );
    assert!(lists(&stage));
    assert_eq!(stage.asked(), 2);

    let mut filled = git(&stage)
        .args(["credential", "fill"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    write!(
        filled.stdin.take().unwrap(),
        "protocol=http\nhost=127.0.0.1:{port}\nusername=ada\n\n"
    )
    .unwrap();

    let filled = filled.wait_with_output().unwrap();

    assert!(!String::from_utf8_lossy(&filled.stdout).contains("first-token"));
    assert_eq!(stage.asked(), 3);
    assert!(!stage.question(3).can_be_remembered);

    let traced = git(&stage)
        .args(["ls-remote", &repository])
        .env("GIT_TRACE_REDACT", "0")
        .output()
        .unwrap();

    assert!(!traced.status.success());
    assert_eq!(stage.asked(), 4);
    assert!(!stage.question(4).can_be_remembered);
    assert_eq!(stage.kept().len(), 2);

    "second-token".clone_into(&mut token.lock());

    assert!(!lists(&stage));
    assert_eq!(stage.asked(), 4);
    assert_eq!(stage.kept(), []);

    stage.will_answer(5, true, "ada");
    stage.will_answer(6, true, "second-token");

    assert!(lists(&stage));
    assert_eq!(stage.asked(), 6);
}

#[test]
fn a_question_nobody_answers_ends_without_an_answer() {
    let folder = env::temp_dir().join(format!("vde-askpass-silent-{}", process::id()));
    let program = folder.join("vde-askpass");
    let window = folder.join("vde-consent");

    fs::create_dir_all(&folder).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_vde-askpass"), &program).unwrap();

    let asks = |said: &str, hint: Option<&str>| {
        fs::write(&window, format!("#!/bin/sh\ncat > /dev/null\n{said}\n")).unwrap();
        fs::set_permissions(&window, Permissions::from_mode(0o755)).unwrap();

        let mut command = Command::new(&program);

        command
            .arg("Enter lock password: ")
            .env_remove("SSH_ASKPASS_PROMPT")
            .env_remove("XDG_RUNTIME_DIR")
            .env("XDG_CONFIG_HOME", &folder)
            .envs(hint.map(|hint| ("SSH_ASKPASS_PROMPT", hint)));

        let output = command.output().unwrap();

        (output.status.code(), output.stdout)
    };

    assert_eq!(asks("exit 0", None), (Some(1), Vec::new()));
    assert_eq!(asks("exit 1", None), (Some(1), Vec::new()));
    assert_eq!(
        asks("printf '\\000word'", None),
        (Some(0), b"word\n".to_vec())
    );
    assert_eq!(
        asks("printf '\\000'", Some("confirm")),
        (Some(0), Vec::new())
    );
    assert_eq!(asks("exit 0", Some("confirm")), (Some(1), Vec::new()));
    assert_eq!(
        Command::new(&program).output().unwrap().status.code(),
        Some(1)
    );

    let _ = fs::remove_dir_all::<&Path>(&folder);
}

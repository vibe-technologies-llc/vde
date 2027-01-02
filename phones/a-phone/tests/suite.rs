use std::{
    env, fs,
    io::{BufRead as _, BufReader, Write as _},
    path::{Path, PathBuf},
    process::{self, Child, ChildStdin, Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(30);

struct Folder(PathBuf);

struct Program {
    name: &'static str,
    child: Child,
    orders: ChildStdin,
    said: Receiver<String>,
}

impl Folder {
    fn new() -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);

        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("a-phone-suite-{}-{number}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Program {
    fn spawn(name: &'static str, mut command: Command) -> Self {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let orders = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (says, said) = mpsc::channel();

        thread::spawn(move || {
            out.lines()
                .map_while(Result::ok)
                .try_for_each(|line| says.send(line))
        });

        Self {
            name,
            child,
            orders,
            said,
        }
    }

    fn asks(&mut self, order: &str) {
        writeln!(self.orders, "{order}").unwrap();
        self.orders.flush().unwrap();
    }

    fn says(&self, beginning: &str) -> String {
        let until = Instant::now() + PATIENCE;

        loop {
            let left = until.saturating_duration_since(Instant::now());
            let line = self
                .said
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("{} never said `{beginning}`", self.name));

            if let Some(rest) = line.strip_prefix(beginning) {
                return rest.trim_start().to_owned();
            }

            assert!(
                !line.starts_with("failed"),
                "{} said `{line}` before `{beginning}`",
                self.name
            );
        }
    }

    fn finish(mut self) {
        self.asks("quit");

        let status = self.child.wait().unwrap();

        assert!(status.success(), "{} exited with {status}", self.name);
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn computer_bin() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();

    PATH.get_or_init(|| {
        let phone = PathBuf::from(env!("CARGO_BIN_EXE_a-phone"));
        let sibling = phone
            .parent()
            .unwrap()
            .join(format!("a-computer{}", env::consts::EXE_SUFFIX));

        if sibling.is_file() {
            return sibling;
        }

        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("Cargo.toml");
        let status = Command::new(env!("CARGO"))
            .args(["build", "--manifest-path"])
            .arg(&manifest)
            .args(["--bin", "a-computer"])
            .status()
            .unwrap();

        assert!(status.success(), "building a-computer failed");
        assert!(sibling.is_file(), "{} not found", sibling.display());
        sibling
    })
}

fn computer(folder: &Folder, port: &str) -> Program {
    let mut command = Command::new(computer_bin());

    command
        .args(["--port", port, "--place", "127.0.0.1", "--name", "Desk"])
        .arg("--keep")
        .arg(folder.at("computer-kept"))
        .arg("--into")
        .arg(folder.at("computer-into"));

    Program::spawn("a-computer", command)
}

fn phone(folder: &Folder, extra: &[&str]) -> Program {
    let mut command = Command::new(env!("CARGO_BIN_EXE_a-phone"));

    command
        .args(["--name", "Laptop", "--kind", "laptop"])
        .arg("--keep")
        .arg(folder.at("phone-kept"))
        .arg("--into")
        .arg(folder.at("phone-into"))
        .args(extra);

    Program::spawn("a-phone", command)
}

fn escaped_for_computer(path: &Path) -> String {
    path.display().to_string().replace('\\', r"\\")
}

fn sample(size: usize, seed: u8) -> Vec<u8> {
    (0..size)
        .map(|at| ((at as u8).wrapping_mul(31)).wrapping_add(seed))
        .collect()
}

#[test]
fn a_phone_and_a_computer_pair_and_exchange_links_and_files_both_ways() {
    let folder = Folder::new();
    let mut desk = computer(&folder, "0");
    let mut laptop = phone(&folder, &[]);

    desk.says("ready ");
    laptop.says("ready ");

    desk.asks("invite");

    let code = desk.says("code ");

    laptop.asks(&format!("pair {code}"));

    assert!(laptop.says("paired ").ends_with(" Desk"));
    assert!(desk.says("paired ").ends_with(" Laptop"));

    laptop.says("near ");
    desk.says("near ");

    laptop.asks("link https://example.org/up");
    desk.asks("link https://example.org/down");

    assert_eq!(desk.says("link "), "https://example.org/up");
    assert_eq!(laptop.says("link "), "https://example.org/down");

    let up_file = folder.at("from-phone.bin");
    let up_bytes = sample(120_000, 3);
    let up_dir = folder.at("Album");

    fs::write(&up_file, &up_bytes).unwrap();
    fs::create_dir_all(up_dir.join("inner")).unwrap();
    fs::write(up_dir.join("inner/note.txt"), b"from laptop").unwrap();

    laptop.asks(&format!("send {}", up_file.display()));

    assert!(desk.says("arrived ").ends_with(" from-phone.bin"));

    laptop.says("sent ");

    laptop.asks(&format!("send {}", up_dir.display()));

    assert!(desk.says("arrived ").ends_with(" Album"));

    laptop.says("sent ");

    assert_eq!(
        fs::read(folder.at("computer-into").join("from-phone.bin")).unwrap(),
        up_bytes
    );
    assert_eq!(
        fs::read(folder.at("computer-into").join("Album/inner/note.txt")).unwrap(),
        b"from laptop"
    );

    let down_file = folder.at("from-computer.bin");
    let down_bytes = sample(150_000, 9);
    let down_dir = folder.at("Docs");

    fs::write(&down_file, &down_bytes).unwrap();
    fs::create_dir_all(&down_dir).unwrap();
    fs::write(down_dir.join("readme.txt"), b"from desk").unwrap();

    desk.asks(&format!("send {}", escaped_for_computer(&down_file)));

    assert!(laptop.says("arrived ").ends_with(" from-computer.bin"));

    desk.says("sent ");

    desk.asks(&format!("send {}", escaped_for_computer(&down_dir)));

    assert!(laptop.says("arrived ").ends_with(" Docs"));

    desk.says("sent ");

    assert_eq!(
        fs::read(folder.at("phone-into").join("from-computer.bin")).unwrap(),
        down_bytes
    );
    assert_eq!(
        fs::read(folder.at("phone-into").join("Docs/readme.txt")).unwrap(),
        b"from desk"
    );

    laptop.finish();
    desk.finish();
}

#[test]
fn a_phone_pairs_from_the_command_line_and_reconnects_after_a_restart() {
    let folder = Folder::new();
    let mut desk = computer(&folder, "0");

    let port = desk.says("ready ").split(' ').next().unwrap().to_owned();

    desk.asks("invite");

    let code = desk.says("code ");
    let laptop = phone(&folder, &["--pair", &code]);

    laptop.says("ready ");
    laptop.says("paired ");
    laptop.says("near ");
    desk.says("near ");
    laptop.finish();
    desk.says("away ");

    let mut laptop_again = phone(&folder, &[]);

    laptop_again.says("ready ");
    laptop_again.says("near ");
    desk.says("near ");

    let note = folder.at("after-restart.txt");

    fs::write(&note, b"still paired").unwrap();
    laptop_again.asks(&format!("send {}", note.display()));

    assert!(desk.says("arrived ").ends_with(" after-restart.txt"));

    laptop_again.says("sent ");

    assert_eq!(
        fs::read(folder.at("computer-into").join("after-restart.txt")).unwrap(),
        b"still paired"
    );

    desk.asks("go-away");
    desk.says("gone");
    laptop_again.says("away ");
    drop(desk);

    let mut desk_again = computer(&folder, &port);

    assert_eq!(desk_again.says("ready ").split(' ').next().unwrap(), port);

    laptop_again.asks("look-up");
    laptop_again.says("near ");
    desk_again.says("near ");

    let back = folder.at("back.txt");

    fs::write(&back, b"found again").unwrap();
    desk_again.asks(&format!("send {}", escaped_for_computer(&back)));

    assert!(laptop_again.says("arrived ").ends_with(" back.txt"));
    assert_eq!(
        fs::read(folder.at("phone-into").join("back.txt")).unwrap(),
        b"found again"
    );

    laptop_again.finish();
    desk_again.finish();
}

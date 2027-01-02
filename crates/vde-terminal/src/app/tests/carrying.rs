use std::{
    env, fs,
    net::{TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{self, Child, Command},
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};

use vde_core::{Key, Modifiers};
use vde_toolkit::{
    App, Desk, GridSaid, TabAsked,
    widgets::{Mark, PaneId, Shape, Working},
};

use super::{Window, at, says, strike, wait_for, wait_for_text, window, written};
use crate::{
    app::{Carry, Message},
    asked::Start,
    remote::tests::made_by,
    transfer::{Transfer, What},
};

struct Folder(PathBuf);

struct Server {
    child: Child,
    typed: String,
}

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);

        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            env::temp_dir().join(format!("vde-terminal-carrying-{}-{number}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn called(&self, name: &str) -> PathBuf {
        let program = self.0.join(name);

        fs::copy("/bin/sh", &program).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        program
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Server {
    fn in_folder(folder: &Path) -> Self {
        let at = |name: &str| folder.join(name).display().to_string();
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();

        for key in ["host", "person"] {
            let made = Command::new("ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-C", "", "-f", &at(key)])
                .status()
                .unwrap();

            assert!(made.success());
        }

        let public = fs::read_to_string(at("host.pub")).unwrap();

        fs::write(at("known"), format!("[127.0.0.1]:{port} {public}")).unwrap();
        fs::write(
            at("config"),
            format!(
                "ListenAddress 127.0.0.1\nPort {port}\nHostKey {}\nAuthorizedKeysFile {}\n\
                 StrictModes no\nUsePAM no\nPasswordAuthentication no\nPidFile none\n\
                 Subsystem sftp internal-sftp\n",
                at("host"),
                at("person.pub")
            ),
        )
        .unwrap();

        let child = Command::new("/usr/bin/sshd")
            .args(["-D", "-e", "-f", &at("config")])
            .stderr(fs::File::create(at("log")).unwrap())
            .spawn()
            .unwrap();
        let begun = Instant::now();

        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(
                begun.elapsed() < Duration::from_secs(5),
                "{}",
                fs::read_to_string(at("log")).unwrap()
            );

            thread::sleep(Duration::from_millis(20));
        }

        Self {
            child,
            typed: format!(
                "ssh -F /dev/null -i {} -p {port} -o IdentitiesOnly=yes \
                 -o UserKnownHostsFile={} 127.0.0.1",
                at("person"),
                at("known")
            ),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn connected(folder: &Folder, script: &str) -> Window {
    let ssh = folder.called("ssh");
    let typed = format!(
        "stty -echo; set -m; {} -c '{script}' me@box; echo back; read word",
        ssh.display()
    );

    let mut window = window(&typed);

    window.app_mut().path = folder.0.clone().into_os_string();
    window
}

fn is_connected(window: &Window) -> bool {
    let app = window.app();

    app.reached_by_ssh(app.tabs.focused().focused()).is_some()
}

fn carried(script: &str) -> Start {
    Start {
        command: ["/bin/sh", "-c", script].map(Into::into).to_vec(),
        ..Transfer {
            connection: made_by("ssh me@box"),
            what: What::Send {
                files: vec!["/etc/hostname".into()],
                to: None,
            },
        }
        .start()
    }
}

fn opens_behind(window: &mut Window, start: Start) -> PaneId {
    let first = window.app().tabs.focused().id;
    let fit = window.app().focused().unwrap().fit().unwrap();

    window.app_mut().opens_a_tab(start);

    let pane = window.app().tabs.focused().focused();

    window
        .app_mut()
        .tab_asked(TabAsked::Focus(first), &mut Desk::default());
    window.says(Message::Grid(pane, GridSaid::Fits(fit)));
    pane
}

#[test]
fn files_dropped_on_a_connection_are_asked_about_and_pasted_anywhere_else() {
    let folder = Folder::new();
    let mut away = connected(&folder, "echo there; read word; echo got $word; read word");

    wait_for(&mut away, |window| is_connected(window));

    let before = away.shapes().len();

    says(&mut away, GridSaid::Brought(vec!["/etc/hostname".into()]));
    away.waits(Duration::from_secs(1));

    assert!(away.shapes().len() > before);
    assert_eq!(written(&away)[1], "");

    let mut here = window("stty -echo; echo up; read word; echo got $word; read word");

    wait_for_text(&mut here, 0, "up");
    says(&mut here, GridSaid::Brought(vec!["/etc/hostname".into()]));
    says(&mut here, GridSaid::Written("\n".to_owned()));
    wait_for_text(&mut here, 1, "got /etc/hostname");
}

#[test]
fn what_is_sent_shows_how_far_it_is_and_its_tab_goes_once_it_is_done() {
    let mut window = window("stty -echo; echo up; read word");

    wait_for_text(&mut window, 0, "up");

    let pane = opens_behind(
        &mut window,
        carried(
            "printf 'hostname  42%%  1KB'; sleep 0.3; printf '\\rhostname  77%%  2KB'; sleep 0.3",
        ),
    );
    let working = |window: &Window| window.app().tabs.pane(pane).unwrap().working;

    assert_eq!(
        window.app().tabs.pane(pane).unwrap().title,
        "Sending hostname"
    );

    wait_for(&mut window, |window| {
        working(window) == Working::Somewhat(42)
    });
    wait_for(&mut window, |window| {
        working(window) == Working::Somewhat(77)
    });
    wait_for(&mut window, |window| window.app().tabs.open().len() == 1);

    assert_eq!(written(&window)[0], "up");
}

#[test]
fn what_is_sent_comes_to_the_front_only_to_ask_for_a_password() {
    let mut window = window("stty -echo; echo up; read word");

    wait_for_text(&mut window, 0, "up");

    let pane = opens_behind(
        &mut window,
        carried("sleep 0.2; stty -echo; printf \"me@box's password: \"; read word"),
    );

    assert_ne!(window.app().tabs.focused().focused(), pane);

    wait_for(&mut window, |window| {
        window.app().tabs.focused().focused() == pane
    });
}

#[test]
fn what_failed_says_so_and_is_tried_again_with_enter_and_closed_with_control_and_d() {
    let folder = Folder::new();
    let tried = folder.0.join("tried");
    let mut window = window("stty -echo; echo up; read word");

    wait_for_text(&mut window, 0, "up");

    let pane = opens_behind(
        &mut window,
        carried(&format!(
            "echo x >> {}; echo Connection refused; exit 1",
            tried.display()
        )),
    );
    let times = || {
        fs::read_to_string(&tried)
            .unwrap_or_default()
            .lines()
            .count()
    };

    wait_for(&mut window, |window| {
        window.app().panes[&pane].lost().is_some()
    });
    wait_for(&mut window, |window| {
        window.app().tabs.pane(pane).unwrap().mark == Some(Mark::Failed)
    });

    window.says(Message::NextTab);
    wait_for_text(&mut window, 0, "Connection refused");

    window.hears_what_is_posted();

    assert!(window.shapes().iter().any(|shape| matches!(
        shape,
        Shape::Text { text, .. } if text.starts_with("hostname could not be sent to me@box.")
    )));

    assert_eq!(times(), 1);

    strike(&mut window, Key::Letter('q'), Modifiers::NONE);
    strike(&mut window, Key::Enter, Modifiers::NONE);
    wait_for(&mut window, |_| times() == 2);
    wait_for(&mut window, |window| {
        window.app().panes[&pane].lost().is_some()
    });
    strike(&mut window, Key::Letter('d'), Modifiers::CONTROL);
    wait_for(&mut window, |window| window.app().tabs.open().len() == 1);
}

#[test]
fn a_path_on_another_computer_is_offered_to_be_downloaded() {
    let folder = Folder::new();
    let mut window = connected(&folder, "echo see src/lake.rs; read word");

    wait_for(&mut window, |window| is_connected(window));
    wait_for_text(&mut window, 0, "see src/lake.rs");
    says(&mut window, GridSaid::Pointed(Some(at(8.5, 0.5))));
    window.hears_what_is_posted();

    let menu = crate::view::menu_of(&window.app().focused().unwrap().offered());
    let fetched: Vec<&str> = menu
        .iter()
        .flatten()
        .filter_map(|entry| match &entry.means {
            Message::Carry(Carry::Fetch(_, path)) => Some(path.as_str()),
            _ => None,
        })
        .collect();

    assert_eq!(fetched, ["src/lake.rs"]);
}

#[test]
#[ignore = "needs sshd, no ssh-agent and a home without secrets"]
fn a_real_connection_carries_files_both_ways() {
    assert!(env::var_os("SSH_AUTH_SOCK").is_none());

    let folder = Folder::new();
    let server = Server::in_folder(&folder.0);
    let there = folder.0.join("over there");

    fs::create_dir_all(&there).unwrap();
    fs::write(folder.0.join("lake [1].txt"), "deep").unwrap();

    let mut window = window(&format!("set -m; {}; echo back; read word", server.typed));

    wait_for(&mut window, |window| is_connected(window));
    wait_for(&mut window, |window| {
        written(window).iter().any(|line| line.contains('$'))
    });
    says(
        &mut window,
        GridSaid::Written(format!(
            "cd '{}'; printf '\\033]7;file://elsewhere{}\\007'; echo is-there\n",
            there.display(),
            there.display().to_string().replace(' ', "%%20")
        )),
    );
    wait_for(&mut window, |window| {
        written(window).iter().any(|line| line == "is-there")
    });

    let pane = window.app().tabs.focused().focused();
    let shell = window.app().focused().unwrap().shell().unwrap().clone();
    let connection = window.app().connection_of(pane).unwrap();

    assert_eq!(shell.folder_there().as_deref(), there.to_str());

    let carries = |window: &mut Window, what: What| {
        let transfer = Transfer {
            connection: connection.clone(),
            what,
        };

        window.says(Message::Carry(Carry::Begin(Box::new(transfer))));

        assert_eq!(window.app().tabs.open().len(), 2);

        wait_for(window, |window| window.app().tabs.open().len() == 1);
    };

    carries(
        &mut window,
        What::Send {
            files: vec![folder.0.join("lake [1].txt")],
            to: shell.folder_there(),
        },
    );

    assert_eq!(
        fs::read_to_string(there.join("lake [1].txt")).unwrap(),
        "deep"
    );

    carries(
        &mut window,
        What::Fetch {
            path: there.join("lake [1].txt").display().to_string(),
            into: folder.0.join("back.txt"),
        },
    );

    assert_eq!(
        fs::read_to_string(folder.0.join("back.txt")).unwrap(),
        "deep"
    );

    says(&mut window, GridSaid::Written("exit\n".to_owned()));
    wait_for(&mut window, |window| !is_connected(window));
}

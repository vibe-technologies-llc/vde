use std::{
    fs,
    io::Read,
    os::{
        fd::OwnedFd,
        unix::net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process,
};

use rustix::process::{Pid, Signal, getpid, kill_process, set_child_subreaper};
use vde_supervisor::{Ended, Importance, Part, Supervisor};

fn scratch_folder(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);

    if folder.exists() {
        fs::remove_dir_all(&folder).expect("an earlier run's folder");
    }

    fs::create_dir_all(&folder).expect("a scratch folder");
    folder
}

fn part(name: &'static str, importance: Importance, folder: &Path, script: &str) -> Part {
    Part {
        name,
        program: "/bin/sh".into(),
        arguments: vec!["-c".into(), script.into()],
        environment: vec![("FOLDER", folder.into())],
        importance,
        stdin: None,
        own_socket: None,
    }
}

fn lines_of(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_part_that_crashes_is_started_again_and_the_others_never_notice() {
    let folder = scratch_folder("crashing");
    let compositor = part(
        "compositor",
        Importance::Vital,
        &folder,
        r#"echo $$ >> "$FOLDER/compositor"
           until [ "$(wc -l < "$FOLDER/panel")" -ge 3 ]; do sleep 0.02; done"#,
    );
    let panel = part(
        "panel",
        Importance::Replaceable,
        &folder,
        r#"echo $$ >> "$FOLDER/panel"; kill -KILL $$"#,
    );
    let wallpaper = part(
        "wallpaper",
        Importance::Replaceable,
        &folder,
        r#"echo $$ >> "$FOLDER/wallpaper"; exec sleep 60"#,
    );

    fs::write(folder.join("panel"), "").expect("a file");

    let ended = Supervisor::new(vec![compositor, panel, wallpaper])
        .expect("a supervisor")
        .run()
        .expect("a supervised session");

    assert_eq!(ended, Ended::LoggedOut);
    assert!(lines_of(&folder.join("panel")).len() >= 3);
    assert_eq!(lines_of(&folder.join("compositor")).len(), 1);
    assert_eq!(lines_of(&folder.join("wallpaper")).len(), 1);
}

#[test]
fn a_program_that_is_missing_costs_only_itself() {
    let folder = scratch_folder("absent");
    let compositor = part("compositor", Importance::Vital, &folder, "sleep 0.3");
    let absent = Part {
        program: folder.join("absent"),
        ..part("absent", Importance::Replaceable, &folder, "")
    };

    let ended = Supervisor::new(vec![absent, compositor])
        .expect("a supervisor")
        .run()
        .expect("a supervised session");

    assert_eq!(ended, Ended::LoggedOut);
}

#[test]
fn a_compositor_that_only_crashes_ends_the_session_and_takes_the_rest_with_it() {
    let folder = scratch_folder("hopeless");
    let compositor = part("compositor", Importance::Vital, &folder, "exit 1");
    let panel = part(
        "panel",
        Importance::Replaceable,
        &folder,
        r#"echo $$ > "$FOLDER/panel"; exec sleep 60"#,
    );

    let ended = Supervisor::new(vec![compositor, panel])
        .expect("a supervisor")
        .run()
        .expect("a supervised session");

    let left_behind = lines_of(&folder.join("panel"))
        .iter()
        .any(|pid| Path::new("/proc").join(pid).exists());

    assert_eq!(ended, Ended::GaveUp { part: "compositor" });
    assert!(!left_behind);
}

#[test]
fn keys_of_the_terminal_below_never_stop_a_session_that_goes_on() {
    let folder = scratch_folder("terminal");

    for (script, expected) in [
        ("kill -TSTP $PPID; sleep 0.1", Ended::LoggedOut),
        ("kill -QUIT $PPID; exec sleep 60", Ended::Asked),
    ] {
        let compositor = part("compositor", Importance::Vital, &folder, script);
        let ended = Supervisor::new(vec![compositor])
            .expect("a supervisor")
            .run()
            .expect("a supervised session");

        assert_eq!(ended, expected);
    }
}

#[test]
fn a_client_that_connects_while_the_compositor_is_down_is_served_by_the_next_one() {
    let folder = scratch_folder("socket");
    let path = folder.join("wayland");
    let listener = UnixListener::bind(&path).expect("a socket");
    let mut client = UnixStream::connect(&path).expect("a connection");

    let compositor = Part {
        name: "compositor",
        program: std::env::current_exe().expect("this program"),
        arguments: vec![
            "serves_one_client_when_started_as_a_compositor".into(),
            "--exact".into(),
            "--ignored".into(),
        ],
        environment: vec![(CRASHED_ONCE, folder.join("crashed").into())],
        importance: Importance::Vital,
        stdin: Some(OwnedFd::from(listener)),
        own_socket: None,
    };

    let ended = Supervisor::new(vec![compositor])
        .expect("a supervisor")
        .run()
        .expect("a supervised session");

    let mut heard = String::new();

    client.read_to_string(&mut heard).expect("a greeting");

    assert_eq!(ended, Ended::LoggedOut);
    assert_eq!(heard, "served");
    assert!(folder.join("crashed").exists());
}

const CRASHED_ONCE: &str = "VDE_TEST_CRASHED_ONCE";

#[test]
#[ignore = "a compositor for the test above"]
fn serves_one_client_when_started_as_a_compositor() {
    use std::{io::Write, os::fd::AsFd};

    let Some(crashed) = std::env::var_os(CRASHED_ONCE).map(PathBuf::from) else {
        return;
    };

    if !crashed.exists() {
        fs::write(&crashed, "").expect("a file");
        std::process::exit(1);
    }

    let inherited = std::io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .expect("a socket on stdin");
    let (mut client, _) = UnixListener::from(inherited).accept().expect("a client");

    client.write_all(b"served").expect("a greeting");
}

#[test]
fn what_a_part_leaves_behind_never_becomes_a_child_of_the_session() {
    let folder = scratch_folder("orphans");
    let compositor = part(
        "compositor",
        Importance::Vital,
        &folder,
        r#"sh -c 'sleep 30 >/dev/null 2>&1 & echo $! > "$FOLDER/orphan"'
           sleep 0.1
           cut -d ' ' -f 4 "/proc/$(cat "$FOLDER/orphan")/stat" > "$FOLDER/taken_in_by""#,
    );

    set_child_subreaper(Some(getpid())).expect("to stand for a session that takes orphans in");

    let ended = Supervisor::new(vec![compositor])
        .expect("a supervisor")
        .run()
        .expect("to run");
    let orphan: i32 = lines_of(&folder.join("orphan"))[0]
        .parse()
        .expect("a process");
    let taken_in_by: u32 = lines_of(&folder.join("taken_in_by"))[0]
        .parse()
        .expect("a process");

    kill_process(Pid::from_raw(orphan).expect("a process"), Signal::KILL).expect("to end it");

    assert_eq!(ended, Ended::LoggedOut);
    assert_ne!(taken_in_by, process::id());
}

#[test]
fn a_parts_own_socket_is_cleared_before_starting_and_a_plain_file_is_left_alone() {
    let folder = scratch_folder("own-socket");
    let socket = folder.join("service.sock");
    let plain = folder.join("plain");

    let _stale = UnixListener::bind(&socket).expect("a stale socket");

    drop(_stale);
    fs::write(&plain, "keep").expect("a plain file");

    let compositor = part("compositor", Importance::Vital, &folder, "sleep 0.25");
    let service = Part {
        own_socket: Some(socket.clone()),
        ..part(
            "service",
            Importance::Replaceable,
            &folder,
            r#"test ! -e "$FOLDER/service.sock" && echo started > "$FOLDER/ran""#,
        )
    };
    let refuses = Part {
        own_socket: Some(plain.clone()),
        ..part(
            "refuses",
            Importance::Replaceable,
            &folder,
            r#"echo ran > "$FOLDER/refused""#,
        )
    };

    let ended = Supervisor::new(vec![compositor, service, refuses])
        .expect("a supervisor")
        .run()
        .expect("a supervised session");

    assert_eq!(ended, Ended::LoggedOut);
    assert!(!socket.exists());
    assert_eq!(fs::read_to_string(folder.join("ran")).unwrap(), "started\n");
    assert_eq!(fs::read_to_string(&plain).unwrap(), "keep");
    assert!(!folder.join("refused").exists());
}

use std::{ffi::OsString, fs, os::unix::fs::PermissionsExt};

use serde_json::json;
use vde_holds::{Error, Said, Terminal};

use crate::world::{
    Daemon, Daemonised, Folder, Step, answer, empty, frame, gathered, refusal, response, until,
};

fn upgraded(body: &[u8]) -> Vec<u8> {
    response(101, "Connection: Upgrade\r\nUpgrade: tcp\r\n", body)
}

#[test]
fn a_command_inside_is_spoken_with_over_the_hijacked_connection() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| match asked.path() {
        "/containers/one/exec" => answer(201, &json!({"Id": "e1"})),

        "/exec/e1/start" => {
            let mut body = frame(1, b"hi");

            body.extend(frame(2, b"no"));

            vec![Step::Send(upgraded(&body)), Step::Hear]
        }

        "/exec/e1/json" => answer(200, &json!({"Running": false, "ExitCode": 3})),
        _ => empty(201),
    });

    let session = daemon
        .client()
        .run_inside("one", &["cat"], None)
        .expect("begun");
    let mut typing = session.typing().expect("a way in");

    typing.types(b"typed").expect("typed");
    typing.ends().expect("no more");

    let (pieces, ended) = gathered(|told| session.listen(told));
    let code = typing.exit_code().expect("its end");

    ended.expect("to the end");

    assert_eq!(
        pieces,
        [(Said::Out, b"hi".to_vec()), (Said::Error, b"no".to_vec())]
    );
    assert_eq!(code, Some(3));

    until(|| *daemon.typed.lock() == b"typed");

    let asked = daemon.asked.lock();
    let create = &asked[1];
    let start = &asked[2];

    assert_eq!(create.json()["Cmd"], json!(["cat"]));
    assert_eq!(create.json()["Tty"], json!(false));
    assert!(start.head.contains("Upgrade: tcp\r\n"));
}

#[test]
fn a_command_with_a_terminal_comes_as_it_is_and_is_given_its_size() {
    let daemon = Daemon::of(Daemonised::Podman, |asked| match asked.path() {
        "/containers/one/exec" => answer(201, &json!({"Id": "e1"})),
        "/exec/e1/start" => vec![Step::Send(upgraded(b"\x01\x00raw"))],
        _ => empty(201),
    });
    let size = Terminal {
        rows: 24,
        columns: 80,
    };

    let session = daemon
        .client()
        .run_inside("one", &["sh"], Some(size))
        .expect("begun");
    let (pieces, ended) = gathered(|told| session.listen(told));

    ended.expect("to the end");

    assert_eq!(pieces, [(Said::Out, b"\x01\x00raw".to_vec())]);
    assert!(
        daemon
            .lines()
            .contains(&"POST /exec/e1/resize?h=24&w=80".to_owned())
    );
}

#[test]
fn a_container_is_attached_to_and_a_frame_cut_there_is_said() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| {
        if asked.path().ends_with("/json") {
            answer(200, &json!({"Config": {"Tty": false}}))
        } else {
            vec![Step::Send(upgraded(&frame(1, b"whole")[..10]))]
        }
    });

    let session = daemon.client().attach("one").expect("attached");
    let (_, ended) = gathered(|told| session.listen(told));

    assert!(matches!(ended, Err(Error::CutOff)));
    assert_eq!(
        daemon.last().line(),
        "POST /containers/one/attach?stream=true&stdin=true&stdout=true&stderr=true"
    );
}

#[test]
fn a_command_in_a_container_that_is_not_running_is_not_begun() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| {
        if asked.path().contains("paused") {
            refusal(409, "container paused is already paused")
        } else {
            refusal(409, "container one is not running")
        }
    });
    let client = daemon.client();

    let stopped = client.run_inside("one", &["sh"], None).err();
    let paused = client.run_inside("paused", &["sh"], None).err();

    assert!(matches!(stopped, Some(Error::NotRunning)));
    assert!(matches!(paused, Some(Error::AlreadySo(_))));
}

fn having_shells(engine: Daemonised, sh: bool, bash: bool) -> Daemon {
    Daemon::of(engine, move |asked| match asked.path() {
        "/containers/one/exec" => {
            let command = asked.json()["Cmd"][0]
                .as_str()
                .unwrap_or_default()
                .to_owned();

            answer(201, &json!({"Id": command.replace('/', "_")}))
        }

        "/exec/_bin_sh/start" if sh => vec![Step::Send(upgraded(&frame(1, b"/bin/zsh\n")))],

        "/exec/_bin_bash/start" | "/exec/_usr_bin_bash/start" if bash => {
            vec![Step::Send(upgraded(b""))]
        }

        path if path.ends_with("/start") => refusal(500, "executable file not found in $PATH"),
        path if path.ends_with("/json") => answer(200, &json!({"Running": false, "ExitCode": 0})),
        _ => empty(201),
    })
}

#[test]
fn the_shell_inside_is_found_out() {
    let with_sh = having_shells(Daemonised::Docker, true, false);
    let without_sh = having_shells(Daemonised::Docker, false, true);
    let with_none = having_shells(Daemonised::Podman, false, false);

    let found = with_sh.client().shell_of("one").expect("a shell");
    let fallen_back = without_sh.client().shell_of("one").expect("a shell");
    let none = with_none.client().shell_of("one");

    assert_eq!(found, "/bin/zsh");
    assert_eq!(fallen_back, "/bin/bash");
    assert!(matches!(none, Err(Error::NoShell)));
}

#[test]
fn the_command_that_opens_a_shell_names_the_program_and_the_socket() {
    let folder = Folder::new();

    for program in ["docker", "podman"] {
        let path = folder.path().join(program);

        fs::write(&path, "").expect("a program");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("to be run");
    }

    for (engine, program, flag) in [
        (Daemonised::Docker, "docker", "--host"),
        (Daemonised::Podman, "podman", "--url"),
    ] {
        let daemon = having_shells(engine, true, false);
        let client = daemon
            .client()
            .looking_for_programs_in(vec![folder.path().to_owned()]);

        let command = client.shell_command("one").expect("a command");

        let address = format!("unix://{}", daemon.socket.display());
        let expected: Vec<OsString> = [
            folder.path().join(program).to_str().expect("text"),
            flag,
            &address,
            "exec",
            "--interactive",
            "--tty",
            "--",
            "one",
            "/bin/zsh",
        ]
        .map(OsString::from)
        .to_vec();

        assert_eq!(command, expected);
    }

    let daemon = having_shells(Daemonised::Docker, true, false);
    let without = daemon.client().looking_for_programs_in(Vec::new());

    assert!(matches!(
        without.shell_command("one"),
        Err(Error::NoCommandLine { program: "docker" })
    ));
}

#[test]
fn an_attached_terminal_is_given_its_size_and_a_session_that_is_gone_is_said() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| match asked.path() {
        "/containers/one/json" => answer(
            200,
            &json!({"Config": {"Tty": true}, "State": {"Running": false, "ExitCode": 2}}),
        ),
        "/containers/one/exec" => answer(201, &json!({"Id": "e1"})),
        "/exec/e1/json" => refusal(404, "no such exec session"),
        path if path.contains("resize") => empty(200),
        _ => vec![Step::Send(upgraded(b""))],
    });
    let client = daemon.client();

    let attached = client
        .attach("one")
        .expect("attached")
        .typing()
        .expect("a way in");

    attached
        .resize(Terminal {
            rows: 1,
            columns: 2,
        })
        .expect("resized");

    let code = attached.exit_code().expect("its end");
    let gone = client
        .run_inside("one", &["sh"], None)
        .expect("begun")
        .typing()
        .expect("a way in")
        .exit_code();

    assert_eq!(code, Some(2));
    assert!(
        daemon
            .lines()
            .contains(&"POST /containers/one/resize?h=1&w=2".to_owned())
    );
    assert!(matches!(gone, Err(Error::NoSuchSession)));
}

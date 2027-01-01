use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

use serde_json::json;
use vde_holds::{ApiVersion, Bound, Client, Engine, Error, Garbled, Patience};

use crate::world::{
    Daemon, Daemonised, Folder, Step, answer, bytes, chunk, chunked, refusal, response, version,
};

fn answering(steps: Vec<Step>) -> Daemon {
    Daemon::of(Daemonised::Podman, move |_| steps.clone())
}

fn sent(bytes: Vec<u8>) -> Daemon {
    answering(vec![Step::Send(bytes)])
}

fn listed(daemon: &Daemon) -> Error {
    daemon.client().containers().expect_err("the listing fails")
}

#[test]
fn the_lower_of_the_two_versions_is_used_and_the_engine_is_known() {
    let podman = Daemon::of(Daemonised::Podman, |_| answer(200, &json!([])));
    let docker = Daemon::of(Daemonised::Docker, |_| answer(200, &json!([])));

    let of_podman = podman.client();
    let of_docker = docker.client();

    of_podman.containers().expect("a list");
    of_docker.containers().expect("a list");

    assert_eq!(of_podman.engine(), Engine::Podman);
    assert_eq!(
        of_podman.version(),
        ApiVersion {
            major: 1,
            minor: 44
        }
    );
    assert_eq!(of_docker.engine(), Engine::Docker);
    assert_eq!(
        of_docker.version(),
        ApiVersion {
            major: 1,
            minor: 47
        }
    );
    assert_eq!(podman.last().target, "/v1.44/containers/json?all=true");
    assert_eq!(docker.last().target, "/v1.47/containers/json?all=true");
}

#[test]
fn a_daemon_too_old_too_new_or_without_a_version_is_said() {
    let old = Daemon::speaking(json!({"ApiVersion": "1.40"}), |_| Vec::new());
    let new = Daemon::speaking(
        json!({"ApiVersion": "1.60", "MinAPIVersion": "1.50"}),
        |_| Vec::new(),
    );
    let silent = Daemon::speaking(json!({"Version": "1"}), |_| Vec::new());

    let old = Client::connect(&old.socket).expect_err("too old");
    let new = Client::connect(&new.socket).expect_err("too new");
    let silent = Client::connect(&silent.socket).expect_err("no version");

    assert!(matches!(old, Error::TooOld { .. }));
    assert!(matches!(new, Error::TooNew { .. }));
    assert!(matches!(silent, Error::NotUnderstood(Garbled::Version)));
}

#[test]
fn a_socket_that_is_not_there_or_not_to_be_used_is_told_apart() {
    let folder = Folder::new();
    let daemon = Daemon::speaking(version(Daemonised::Docker), |_| Vec::new());

    let missing = Client::connect(folder.path().join("none")).expect_err("nothing there");

    fs::set_permissions(&daemon.socket, fs::Permissions::from_mode(0o000)).expect("closed");

    let closed = Client::connect(&daemon.socket).expect_err("not allowed");

    assert!(matches!(missing, Error::NotThere { .. }));
    assert!(matches!(closed, Error::NotAllowed { socket } if socket == daemon.socket));
}

#[test]
fn an_answer_of_a_stated_length_cut_at_any_byte_is_cut_off() {
    let whole = bytes(200, br#"[{"Id":"abc","Names":["/a"]}]"#);

    for length in 0..whole.len() {
        let daemon = sent(whole[..length].to_vec());

        let error = listed(&daemon);

        assert!(matches!(error, Error::CutOff), "{length}: {error:?}");
    }

    assert_eq!(sent(whole).client().containers().expect("whole").len(), 1);
}

#[test]
fn an_answer_in_chunks_cut_at_any_byte_is_cut_off() {
    let whole = chunked(&[b"[{\"Id\":", b"\"abc\"}]"]);

    for length in 0..whole.len() {
        let daemon = sent(whole[..length].to_vec());

        let error = listed(&daemon);

        assert!(matches!(error, Error::CutOff), "{length}: {error:?}");
    }

    assert_eq!(sent(whole).client().containers().expect("whole").len(), 1);
}

#[test]
fn an_answer_that_lies_about_its_length_is_not_believed() {
    let lying = [
        ("Content-Length: 500\r\n", "[]"),
        ("Content-Length: 1000000000000\r\n", "[]"),
        ("Content-Length: -1\r\n", "[]"),
        ("Content-Length: 2\r\nContent-Length: 3\r\n", "[]"),
        ("Content-Length: 1\r\n", "[]"),
        ("Transfer-Encoding: chunked\r\n", "zz\r\n[]\r\n0\r\n\r\n"),
        ("Transfer-Encoding: chunked\r\n", "1\r\n[]\r\n0\r\n\r\n"),
    ];
    let mut errors = lying
        .into_iter()
        .map(|(head, body)| listed(&sent(response(200, head, body.as_bytes()))));

    let mut next = || errors.next().expect("one for each");

    assert!(matches!(next(), Error::CutOff));
    assert!(matches!(next(), Error::TooMuch(Bound::Body)));
    assert!(matches!(next(), Error::NotUnderstood(Garbled::Length)));
    assert!(matches!(next(), Error::NotUnderstood(Garbled::Length)));
    assert!(matches!(next(), Error::NotUnderstood(Garbled::Json)));
    assert!(matches!(next(), Error::NotUnderstood(Garbled::Chunk)));
    assert!(matches!(next(), Error::NotUnderstood(Garbled::Chunk)));
}

#[test]
fn a_head_that_is_not_http_or_has_no_end_is_refused() {
    let many = "X: y\r\n".repeat(101);
    let long = format!("X: {}\r\n", "y".repeat(9000));

    let not_http = listed(&sent(b"SSH-2.0-nothing\r\n\r\n".to_vec()));
    let many = listed(&sent(response(200, &many, b"")));
    let long = listed(&sent(response(200, &long, b"")));
    let odd = listed(&sent(response(200, "no colon\r\n", b"")));

    assert!(matches!(
        not_http,
        Error::NotUnderstood(Garbled::StatusLine)
    ));
    assert!(matches!(many, Error::TooMuch(Bound::HeadLines)));
    assert!(matches!(long, Error::TooMuch(Bound::HeadLine)));
    assert!(matches!(odd, Error::NotUnderstood(Garbled::Header)));
}

#[test]
fn an_answer_that_is_slow_is_waited_for_and_one_slower_than_patience_is_not() {
    let whole = bytes(200, b"[]");
    let (first, second) = whole.split_at(9);

    let slow = answering(vec![
        Step::Send(first.to_vec()),
        Step::Wait(Duration::from_millis(100)),
        Step::Send(second.to_vec()),
    ]);
    let mut dripping = vec![Step::Send(response(200, "Content-Length: 1000\r\n", b""))];

    for _ in 0..100 {
        dripping.push(Step::Wait(Duration::from_millis(20)));
        dripping.push(Step::Send(b" ".to_vec()));
    }

    let impatient = Patience {
        answer: Duration::from_millis(300),
        long_work: Duration::from_millis(300),
    };
    let dripping = answering(dripping);
    let silent = answering(vec![Step::Hang]);

    slow.client().containers().expect("waited for");

    let dripped = Client::connect_with(&dripping.socket, impatient)
        .and_then(|client| client.containers())
        .expect_err("slower than patience");
    let hung = Client::connect_with(&silent.socket, impatient)
        .and_then(|client| client.containers())
        .expect_err("nothing at all");

    assert!(matches!(dripped, Error::TooSlow));
    assert!(matches!(hung, Error::TooSlow));
}

#[test]
fn an_answer_that_never_ends_is_given_up_once_it_is_too_long() {
    let mut endless = vec![Step::Send(response(
        200,
        "Transfer-Encoding: chunked\r\n",
        b"",
    ))];
    let piece = chunk(&[b' '; 64 * 1024]);

    endless.extend(std::iter::repeat_n(Step::Send(piece), 600));

    let error = listed(&answering(endless));

    assert!(matches!(error, Error::TooMuch(Bound::Body)));
}

#[test]
fn the_size_of_a_chunk_that_never_ends_is_refused() {
    let endless = "1".repeat(2000);

    let error = listed(&sent(response(
        200,
        "Transfer-Encoding: chunked\r\n",
        endless.as_bytes(),
    )));

    assert!(matches!(error, Error::TooMuch(Bound::ChunkLine)));
}

#[test]
fn json_too_deep_or_with_too_many_entries_is_refused() {
    let deep = format!("{}{}", "[".repeat(100), "]".repeat(100));
    let wide = format!("[{}0]", "0,".repeat(20_001));
    let brackets_in_text = json!([{"Id": "a", "Command": "[".repeat(200)}]);

    let deep = listed(&sent(bytes(200, deep.as_bytes())));
    let wide = listed(&sent(bytes(200, wide.as_bytes())));
    let kept = Daemon::of(Daemonised::Docker, move |_| answer(200, &brackets_in_text))
        .client()
        .containers()
        .expect("text is no nesting");

    assert!(matches!(deep, Error::TooMuch(Bound::Depth)));
    assert!(matches!(wide, Error::TooMuch(Bound::Entries)));
    assert_eq!(kept.len(), 1);
}

#[test]
fn text_for_people_passes_no_control_characters_on() {
    let told = json!([{
        "Id": "abc",
        "Names": ["/a\u{1b}[31mred\u{1b}]0;title\u{7}\u{202e}b\r\n"],
        "Status": "Up\u{0}\t2\u{9b} hours",
        "Labels": {"k\u{1b}": "v\u{7f}"},
    }]);
    let daemon = Daemon::of(Daemonised::Docker, move |_| answer(200, &told));

    let container = daemon.client().containers().expect("a list").remove(0);

    assert_eq!(container.name, "aredb ");
    assert_eq!(container.status.as_deref(), Some("Up 2 hours"));
    assert_eq!(container.labels.get("k").map(String::as_str), Some("v"));
}

#[test]
fn a_refusal_carries_what_was_said_even_when_it_is_no_json() {
    let plain = sent(bytes(500, b"something broke\x1b[2J"));
    let forbidden = answering(refusal(403, "authorization denied by plugin"));

    let plain = listed(&plain);
    let forbidden = listed(&forbidden);

    assert!(matches!(plain, Error::Refused { status: 500, said } if said == "something broke"));
    assert!(matches!(
        forbidden,
        Error::Refused { status: 403, said } if said == "authorization denied by plugin"
    ));
}

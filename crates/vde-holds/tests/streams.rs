use std::{os::unix::fs::PermissionsExt, sync::mpsc::channel, time::Duration};

use jiff::Timestamp;
use serde_json::{Value, json};
use vde_holds::{Action, Bound, Error, Garbled, Health, Heard, Kind, Line, LogOptions, Said, Told};

use crate::world::{
    Daemon, Daemonised, Step, answer, chunk, chunked, frame, gathered, next, refusal, response,
    until,
};

fn logging(terminal: bool, body: Vec<u8>) -> Daemon {
    Daemon::of(Daemonised::Podman, move |asked| {
        if asked.path().ends_with("/json") {
            answer(200, &json!({"Config": {"Tty": terminal}}))
        } else {
            vec![Step::Send(response(200, "", &body))]
        }
    })
}

fn logged(daemon: &Daemon, options: LogOptions) -> (Vec<Line>, Result<(), Error>) {
    let client = daemon.client();

    gathered(|told| client.logs("one", options, told))
}

fn texts(lines: &[Line]) -> Vec<(Said, &str)> {
    lines
        .iter()
        .map(|line| (line.said, line.text.as_str()))
        .collect()
}

fn frames() -> Vec<u8> {
    [
        frame(1, b"2027-01-02T02:41:01.733852+03:00 out\n"),
        frame(2, b"2027-01-02T02:41:01.74008+03:00 err\x1b[31m!\r\n"),
        frame(1, b"2027-01-02T02:41:02+03:00 a long "),
        frame(1, b"2027-01-02T02:41:03+03:00 line\n"),
        frame(1, b"2027-01-02T02:41:04+03:00 no end"),
    ]
    .concat()
}

#[test]
fn a_log_is_split_into_what_was_said_and_what_was_an_error() {
    let daemon = logging(false, frames());

    let (lines, ended) = logged(&daemon, LogOptions::default());

    ended.expect("the whole log");

    assert_eq!(
        texts(&lines),
        [
            (Said::Out, "out"),
            (Said::Error, "err!"),
            (Said::Out, "a long line"),
            (Said::Out, "no end"),
        ]
    );

    let at = |text: &str| text.parse::<Timestamp>().ok();

    assert_eq!(lines[0].at, at("2027-01-01T23:41:01.733852Z"));
    assert_eq!(lines[2].at, at("2027-01-01T23:41:02Z"));
    assert_eq!(
        daemon.last().path(),
        "/containers/one/logs?stdout=true&stderr=true&timestamps=true&follow=false&tail=10000"
    );
}

#[test]
fn the_log_of_a_terminal_comes_as_it_is_and_may_be_asked_from_a_time_on() {
    let body = b"2027-01-02T02:41:37+03:00 out\r\n2027-01-02T02:41:38+03:00 err\r\nraw\r\n";
    let daemon = logging(true, body.to_vec());
    let options = LogOptions {
        since: "2027-01-01T00:00:00.5Z".parse().ok(),
        tail: None,
        follow: true,
    };

    let (lines, ended) = logged(&daemon, options);

    ended.expect("the whole log");

    assert_eq!(
        texts(&lines),
        [(Said::Out, "out"), (Said::Out, "err"), (Said::Out, "raw")]
    );
    assert!(lines[1].at.is_some() && lines[2].at.is_none());
    assert_eq!(
        daemon.last().path(),
        "/containers/one/logs?stdout=true&stderr=true&timestamps=true&follow=true&since=1798761600.500000000"
    );
}

#[test]
fn a_log_cut_at_any_byte_keeps_what_came_and_says_where_a_frame_was_cut() {
    let whole = frames();
    let ends = [46, 95, 131, 167, whole.len()];
    let mut boundary = 0;

    let boundaries: Vec<usize> = std::iter::once(0)
        .chain(
            [
                frame(1, b"2027-01-02T02:41:01.733852+03:00 out\n").len(),
                frame(2, b"2027-01-02T02:41:01.74008+03:00 err\x1b[31m!\r\n").len(),
                frame(1, b"2027-01-02T02:41:02+03:00 a long ").len(),
                frame(1, b"2027-01-02T02:41:03+03:00 line\n").len(),
                frame(1, b"2027-01-02T02:41:04+03:00 no end").len(),
            ]
            .map(|length| {
                boundary += length;
                boundary
            }),
        )
        .collect();

    for length in 0..=whole.len() {
        let daemon = logging(false, whole[..length].to_vec());

        let (lines, ended) = logged(&daemon, LogOptions::default());

        assert!(lines.len() <= ends.len());
        if boundaries.contains(&length) {
            assert!(ended.is_ok(), "{length}: {ended:?}");
        } else {
            assert!(matches!(ended, Err(Error::CutOff)), "{length}: {ended:?}");
        }
    }
}

#[test]
fn a_log_arriving_a_byte_at_a_time_reads_the_same() {
    let whole = chunked(
        &frames()
            .iter()
            .map(std::slice::from_ref)
            .collect::<Vec<_>>(),
    );
    let daemon = Daemon::of(Daemonised::Docker, move |asked| {
        if asked.path().ends_with("/json") {
            answer(200, &json!({"Config": {"Tty": false}}))
        } else {
            whole
                .chunks(1)
                .map(|byte| Step::Send(byte.to_vec()))
                .collect()
        }
    });

    let (lines, ended) = logged(&daemon, LogOptions::default());

    ended.expect("the whole log");

    assert_eq!(lines.len(), 4);
    assert_eq!(lines[2].text, "a long line");
}

#[test]
fn a_line_too_long_is_cut_and_the_next_one_is_whole() {
    let mut body = vec![b'x'; 40_000];

    body.extend_from_slice(b"\nnext\n");

    let daemon = logging(true, body);

    let (lines, ended) = logged(&daemon, LogOptions::default());

    ended.expect("the whole log");

    assert_eq!(lines.len(), 2);
    assert!(lines[0].cut && lines[0].text.len() <= 16 * 1024);
    assert_eq!((lines[1].text.as_str(), lines[1].cut), ("next", false));
}

#[test]
fn a_log_of_nothing_there_or_of_broken_frames_ends_with_why() {
    let missing = Daemon::of(Daemonised::Docker, |_| {
        refusal(404, "No such container: one")
    });
    let broken = logging(false, vec![9, 0, 0, 0, 0, 0, 0, 1, b'x']);

    let (_, missing) = logged(&missing, LogOptions::default());
    let (_, broken) = logged(&broken, LogOptions::default());

    assert!(matches!(missing, Err(Error::NoSuchContainer { .. })));
    assert!(matches!(broken, Err(Error::NotUnderstood(Garbled::Frame))));
}

#[test]
fn dropping_what_listens_closes_the_connection_to_a_log_that_goes_on() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| {
        if asked.path().ends_with("/json") {
            answer(200, &json!({"Config": {"Tty": true}}))
        } else {
            vec![Step::Send(response(200, "", b"first\n")), Step::Hang]
        }
    });
    let (sender, receiver) = channel();

    let listening = daemon
        .client()
        .logs("one", LogOptions::default(), move |told| {
            sender.send(told).is_ok()
        });

    let first = next(&receiver);

    drop(listening);

    assert!(matches!(first, Told::Now(line) if line.text == "first"));

    until(|| daemon.closed.load(std::sync::atomic::Ordering::SeqCst) == 1);

    assert!(receiver.recv_timeout(Duration::from_millis(100)).is_err());
}

fn frame_of_usage(read: &str, total: u64, system: u64, before: (u64, u64)) -> Value {
    json!({
        "read": read,
        "cpu_stats": {
            "cpu_usage": {"total_usage": total},
            "system_cpu_usage": system,
            "online_cpus": 4,
        },
        "precpu_stats": {
            "cpu_usage": {"total_usage": before.0},
            "system_cpu_usage": before.1,
        },
        "memory_stats": {
            "usage": 10_000,
            "limit": 40_000,
            "stats": {"inactive_file": 3_000, "anon": 5},
        },
        "networks": {
            "eth0": {"rx_bytes": 10, "tx_bytes": 20},
            "eth1": {"rx_bytes": 1, "tx_bytes": 2},
        },
        "blkio_stats": {"io_service_bytes_recursive": [
            {"major": 8, "minor": 0, "op": "read", "value": 100},
            {"major": 8, "minor": 0, "op": "Write", "value": 7},
            {"major": 9, "minor": 0, "op": "Read", "value": 1},
        ]},
        "pids_stats": {"current": 3},
    })
}

#[test]
fn numbers_of_use_are_reckoned_as_docker_stats_does_for_cgroup_v2() {
    let frames = [
        json!({"read": "0001-01-01T00:00:00Z"}),
        frame_of_usage("2027-01-02T00:00:00Z", 100, 1_000, (0, 0)),
        frame_of_usage("2027-01-02T00:00:01Z", 600, 5_000, (100, 1_000)),
    ];
    let body: Vec<u8> = frames
        .iter()
        .flat_map(|frame| chunk(format!("{frame}\n").as_bytes()))
        .collect();
    let daemon = Daemon::of(Daemonised::Docker, move |_| {
        vec![
            Step::Send(response(200, "Transfer-Encoding: chunked\r\n", &body)),
            Step::Send(b"0\r\n\r\n".to_vec()),
        ]
    });
    let client = daemon.client();

    let (usages, ended) = gathered(|told| client.usage("one", told));

    ended.expect("to the end");

    assert_eq!(usages.len(), 2);
    assert_eq!(usages[0].processor, None);
    assert_eq!(usages[1].processor, Some(50.0));
    assert_eq!(usages[1].memory, 7_000);
    assert_eq!(usages[1].memory_limit, Some(40_000));
    assert_eq!((usages[1].received, usages[1].sent), (11, 22));
    assert_eq!((usages[1].read, usages[1].written), (101, 7));
    assert_eq!(usages[1].processes, Some(3));
    assert_eq!(daemon.last().path(), "/containers/one/stats?stream=true");
}

#[test]
fn podman_says_less_of_memory_and_refuses_the_numbers_of_a_stopped_container() {
    let frame = json!({
        "read": "2027-01-02T02:41:19.377506818+03:00",
        "cpu_stats": {"cpu_usage": {"total_usage": 2}, "system_cpu_usage": 20, "online_cpus": 16},
        "precpu_stats": {"cpu_usage": {"total_usage": 1}, "system_cpu_usage": 10, "cpu": 0.04},
        "memory_stats": {"usage": 249_856, "limit": 134_217_728},
        "blkio_stats": {"io_service_bytes_recursive": [], "io_serviced_recursive": null},
    });
    let daemon = Daemon::of(Daemonised::Podman, move |asked| {
        if asked.path().contains("stopped") {
            refusal(409, "container is stopped")
        } else {
            vec![Step::Send(chunked(&[format!("{frame}\n").as_bytes()]))]
        }
    });
    let client = daemon.client();

    let (usages, ended) = gathered(|told| client.usage("one", told));
    let (_, stopped) = gathered(|told| client.usage("stopped", told));

    ended.expect("to the end");

    assert_eq!(usages[0].memory, 249_856);
    assert_eq!(usages[0].processor, Some(160.0));
    assert!(matches!(stopped, Err(Error::NotRunning)));
}

#[test]
fn numbers_cut_in_the_middle_end_as_cut_off() {
    let daemon = Daemon::of(Daemonised::Docker, |_| {
        vec![Step::Send(response(200, "", b"{\"read\":\"20"))]
    });
    let client = daemon.client();

    let (usages, ended) = gathered(|told| client.usage("one", told));

    assert!(usages.is_empty());
    assert!(matches!(ended, Err(Error::CutOff)));
}

fn happening(kind: &str, action: &str, id: &str, nanoseconds: i64) -> Vec<u8> {
    let event = json!({
        "Type": kind,
        "Action": action,
        "Actor": {"ID": id, "Attributes": {"name": "the\u{7}name"}},
        "time": nanoseconds / 1_000_000_000,
        "timeNano": nanoseconds,
    });

    format!("{event}\n").into_bytes()
}

#[test]
fn events_begin_again_after_a_break_and_none_is_told_twice_or_lost() {
    const FUTURE: i64 = 4_000_000_000_000_000_000;

    let daemon = Daemon::of(Daemonised::Podman, {
        let times = std::sync::atomic::AtomicUsize::new(0);

        move |_| {
            let time = times.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let first = happening("container", "start", "a", FUTURE);
            let second = happening("container", "died", "a", FUTURE);
            let third = happening("volume", "create", "", FUTURE + 5);

            match time {
                0 => vec![Step::Send(chunked(&[&first, b"not json\n"]))],
                1 => refusal(500, "not now"),
                _ => vec![
                    Step::Send(response(200, "Transfer-Encoding: chunked\r\n", b"")),
                    Step::Send(chunk(&first)),
                    Step::Send(chunk(&second)),
                    Step::Send(chunk(&third)),
                    Step::Hang,
                ],
            }
        }
    });
    let (sender, receiver) = channel();

    let listening = daemon
        .client()
        .events(move |told| sender.send(told).is_ok());

    let mut heard = Vec::new();

    while heard.len() < 5 {
        match next(&receiver) {
            Told::Now(now) => heard.push(now),
            Told::Ended(ended) => panic!("ended: {ended:?}"),
        }
    }

    drop(listening);

    let mut heard = heard.into_iter();

    let mut next = || heard.next().expect("one more");

    assert!(matches!(next(), Heard::Happened(event) if event.action == Action::Started));
    assert!(matches!(next(), Heard::Broke(Error::CutOff)));
    assert!(matches!(next(), Heard::Resumed));
    assert!(matches!(next(), Heard::Happened(event) if event.action == Action::Died));

    let Heard::Happened(volume) = next() else {
        panic!("the volume");
    };

    assert_eq!(volume.kind, Kind::Volume);
    assert_eq!(volume.id, "thename");
    assert_eq!(volume.name.as_deref(), Some("thename"));

    let asked = daemon.asked.lock();
    let since: Vec<&str> = asked
        .iter()
        .filter(|asked| asked.path().starts_with("/events"))
        .map(|asked| asked.path())
        .collect();

    assert!(since[0].starts_with("/events?since="));
    assert_eq!(since[1], "/events?since=4000000000.000000000");
}

#[test]
fn events_say_what_both_call_differently_the_same() {
    let lines: Vec<u8> = [
        ("container", "destroy"),
        ("container", "remove"),
        ("container", "die"),
        ("container", "health_status: healthy"),
        ("image", "pull"),
        ("builder", "prune"),
    ]
    .iter()
    .zip(1..)
    .flat_map(|((kind, action), place)| {
        happening(kind, action, "x", 4_000_000_000_000_000_000 + place)
    })
    .collect();
    let daemon = Daemon::of(Daemonised::Docker, move |_| {
        vec![Step::Send(response(200, "", &lines)), Step::Hang]
    });
    let (sender, receiver) = channel();

    let _listening = daemon
        .client()
        .events(move |told| sender.send(told).is_ok());

    let actions: Vec<Action> = (0..6)
        .map(|_| match next(&receiver) {
            Told::Now(Heard::Happened(event)) => event.action,
            told => panic!("{told:?}"),
        })
        .collect();

    assert_eq!(
        actions,
        [
            Action::Removed,
            Action::Removed,
            Action::Died,
            Action::Health(Health::Healthy),
            Action::Pulled,
            Action::Other("prune".to_owned()),
        ]
    );
}

#[test]
fn an_image_is_fetched_with_the_progress_of_each_layer() {
    let lines = concat!(
        "{\"status\":\"Pulling fs layer\",\"progressDetail\":{},\"id\":\"da0a\"}\n",
        "{\"status\":\"Downloading\",\"progressDetail\":{\"current\":5,\"total\":10},\"id\":\"da0a\"}\n",
        "{\"status\":\"Download complete\",\"id\":\"da0a\"}\n",
        "{\"images\":[\"846\"],\"id\":\"846\"}\n",
    );
    let daemon = Daemon::of(Daemonised::Docker, move |_| {
        vec![Step::Send(chunked(&[lines.as_bytes()]))]
    });
    let client = daemon.client();

    for (reference, asked) in [
        ("alpine", "fromImage=alpine&tag=latest"),
        (
            "ghcr.io:443/a/b:1.2",
            "fromImage=ghcr.io%3A443%2Fa%2Fb&tag=1.2",
        ),
        ("a@sha256:00", "fromImage=a%40sha256%3A00"),
    ] {
        let (steps, ended) = gathered(|told| client.pull(reference, told));

        ended.expect("fetched");

        assert_eq!(steps.len(), 3);
        assert_eq!(steps[1].layer.as_deref(), Some("da0a"));
        assert_eq!((steps[1].current, steps[1].total), (Some(5), Some(10)));
        assert_eq!(daemon.last().line(), format!("POST /images/create?{asked}"));
    }
}

#[test]
fn an_image_that_cannot_be_fetched_is_said_why() {
    let daemon = Daemon::of(Daemonised::Podman, |asked| {
        if asked.path().contains("gone") {
            refusal(404, "no such image")
        } else if asked.path().contains("denied") {
            refusal(403, "denied: requested access to the resource is denied")
        } else {
            let line = b"{\"errorDetail\":{\"message\":\"manifest unknown\"},\"error\":\"x\"}\n";

            vec![Step::Send(chunked(&[line]))]
        }
    });
    let client = daemon.client();

    let (_, gone) = gathered(|told| client.pull("gone", told));
    let (_, denied) = gathered(|told| client.pull("denied", told));
    let (_, failed) = gathered(|told| client.pull("other", told));

    assert!(matches!(gone, Err(Error::NoSuchImage { name }) if name == "gone"));
    assert!(matches!(denied, Err(Error::Refused { status: 403, .. })));
    assert!(matches!(failed, Err(Error::PullFailed { said }) if said == "manifest unknown"));
}

#[test]
fn a_line_of_a_stream_that_never_ends_is_given_up() {
    let daemon = Daemon::of(Daemonised::Docker, |_| {
        vec![Step::Send(response(200, "", &vec![b'x'; 2 * 1024 * 1024]))]
    });
    let client = daemon.client();

    let (_, ended) = gathered(|told| client.usage("one", told));

    assert!(matches!(ended, Err(Error::TooMuch(Bound::StreamedLine))));
}

#[test]
fn a_listener_that_wants_no_more_is_told_no_more() {
    let daemon = Daemon::of(Daemonised::Docker, |_| {
        vec![
            Step::Send(response(
                200,
                "",
                b"{\"status\":\"a\"}\n{\"status\":\"b\"}\n",
            )),
            Step::Hang,
        ]
    });
    let (sender, receiver) = channel();

    let _listening = daemon.client().pull("alpine", move |told| {
        let _ = sender.send(told);

        false
    });

    assert!(matches!(next(&receiver), Told::Now(step) if step.status == "a"));

    until(|| daemon.closed.load(std::sync::atomic::Ordering::SeqCst) == 1);

    assert!(receiver.recv_timeout(Duration::from_millis(100)).is_err());
}

#[test]
fn events_end_where_the_socket_may_no_longer_be_used() {
    let daemon = Daemon::of(Daemonised::Docker, |_| Vec::new());
    let client = daemon.client();
    let (sender, receiver) = channel();

    std::fs::set_permissions(&daemon.socket, std::fs::Permissions::from_mode(0o000))
        .expect("closed");

    let _listening = client.events(move |told| sender.send(told).is_ok());

    assert!(matches!(
        next(&receiver),
        Told::Ended(Err(Error::NotAllowed { .. }))
    ));
}

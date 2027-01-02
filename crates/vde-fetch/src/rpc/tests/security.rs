use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream},
    os::unix::fs::{PermissionsExt, symlink},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::wire::{Reply, Served, home, write};
use crate::{behind::Listening, fetches::Stand, made_up::row, prefs::Prefs};

const EXTENSION: &str = "chrome-extension://mpkodccbngfoacfalldjimigbofkhgjn";

fn version(served: &Served, headers: &[(&str, &str)]) -> Reply {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "aria2.getVersion", "params": [served.token()] });

    served.asks("POST", headers, body.to_string().as_bytes())
}

fn added(served: &Served) -> usize {
    served.engine.added.lock().len()
}

fn refused(served: &Served, options: Value) -> String {
    let answer = served.call(
        "aria2.addUri",
        json!([["https://one.example/a.zip"], options]),
    );

    assert!(answer.get("result").is_none(), "{answer}");
    assert_eq!(added(served), 0);
    answer["error"]["message"].as_str().unwrap().to_owned()
}

#[test]
fn nothing_listens_while_the_setting_is_off_and_not_after_it_is_turned_off() {
    let served = Served::switched_off("off");

    assert_eq!(served.behind.listening(), Listening::Off);
    assert!(served.behind.addresses().is_empty() && served.behind.secret().is_none());
    assert!(!served.folder.join("state/secret").exists());

    served.prefers(|wanted| wanted.may_add = true);

    let port = served.port();
    let open = served.connects();

    served.prefers(|wanted| wanted.may_add = false);

    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    assert!(TcpStream::connect((Ipv6Addr::LOCALHOST, port)).is_err());
    assert!((&open).read(&mut [0]).is_ok_and(|read| read == 0));
}

#[test]
fn it_listens_on_the_loopback_addresses_and_nowhere_else() {
    let served = Served::new("loopback");
    let addresses = served.behind.addresses();

    assert!(!addresses.is_empty());
    assert!(addresses.iter().all(|address| address.ip().is_loopback()));
    assert!(TcpStream::connect((Ipv6Addr::LOCALHOST, served.port())).is_ok());
}

#[test]
fn a_port_that_is_taken_is_said_and_the_program_goes_on() {
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let served = Served::switched_off("taken");

    served.prefers(|wanted| {
        wanted.may_add = true;
        wanted.port = port;
    });

    assert_eq!(served.behind.listening(), Listening::PortTaken(port));

    drop(taken);

    let six = TcpListener::bind((Ipv6Addr::LOCALHOST, port)).unwrap();

    served.behind.serves();

    assert_eq!(served.behind.listening(), Listening::PortTaken(port));
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());

    drop(six);
    served.behind.serves();

    assert_eq!(served.behind.listening(), Listening::On(port));
}

#[test]
fn a_secret_of_128_bits_is_made_kept_for_its_owner_and_can_be_made_anew() {
    let served = Served::new("secret");
    let file = served.folder.join("state/secret");
    let first = served.secret();

    assert_eq!(first.len(), 32);
    assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );

    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    served.behind.serves();

    assert_eq!(served.secret(), first);
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );

    served.behind.makes_a_new_secret();

    assert_ne!(served.secret(), first);
    assert_eq!(fs::read_to_string(&file).unwrap(), served.secret());
    assert_eq!(
        served.post_json(
            &json!({ "id": 1, "method": "aria2.getVersion", "params": [format!("token:{first}")] })
        )["error"]["message"],
        "Unauthorized"
    );
    assert!(
        !toml::to_string(&served.behind.prefs())
            .unwrap()
            .contains(&served.secret())
    );
    assert!(
        !toml::to_string(&Prefs::default())
            .unwrap()
            .contains("secret")
    );
}

#[test]
fn a_call_without_the_secret_is_answered_after_a_pause_and_does_nothing() {
    let served = Served::new("token");
    let secret = served.secret();
    let uris = json!([["https://one.example/a.zip"]]);

    for token in [
        None,
        Some("token:".to_owned()),
        Some(format!("token:{secret}0")),
        Some(format!("token:{}", &secret[1..])),
        Some(secret.clone()),
    ] {
        let mut params = token.map(Value::String).into_iter().collect::<Vec<_>>();

        params.extend(uris.as_array().unwrap().iter().cloned());

        let begun = Instant::now();
        let answer = served.bare("aria2.addUri", Value::Array(params));

        assert_eq!(answer["error"]["message"], "Unauthorized", "{answer}");
        assert!(begun.elapsed() >= Duration::from_millis(200));
    }

    assert_eq!(added(&served), 0);

    let begun = Instant::now();

    assert!(
        served
            .call("aria2.getVersion", json!([]))
            .get("result")
            .is_some()
    );
    assert!(begun.elapsed() < Duration::from_millis(200));
}

#[test]
fn a_multicall_guesses_once_and_the_rest_of_it_is_refused_unread() {
    let served = Served::new("guess-once");
    let right = served.token();

    let answer = served.bare(
        "system.multicall",
        json!([[
            { "methodName": "aria2.getVersion", "params": ["token:wrong"] },
            { "methodName": "aria2.addUri", "params": [right, ["https://one.example/a.zip"]] },
        ]]),
    );

    assert_eq!(answer["result"][0]["message"], "Unauthorized");
    assert_eq!(answer["result"][1]["message"], "Unauthorized");
    assert_eq!(added(&served), 0);
}

#[test]
fn only_so_many_wrong_secrets_wait_at_once_and_the_right_one_is_not_held_up() {
    let served = Served::new("guesses");
    let body = json!({ "id": 1, "method": "aria2.getVersion", "params": ["token:no"] }).to_string();

    let statuses: Vec<u16> = std::thread::scope(|scope| {
        let guesses: Vec<_> = (0..24)
            .map(|_| scope.spawn(|| served.asks("POST", &[], body.as_bytes()).status))
            .collect();

        guesses
            .into_iter()
            .map(|guess| guess.join().unwrap())
            .collect()
    });

    assert!(statuses.contains(&429), "{statuses:?}");
    assert!(statuses.iter().filter(|status| **status == 400).count() <= 16);
    assert_eq!(version(&served, &[]).status, 200);
}

#[test]
fn a_name_that_is_not_this_computer_is_turned_away() {
    let served = Served::new("host");
    let port = served.port();

    for host in [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
    ] {
        assert_eq!(version(&served, &[("Host", &host)]).status, 200, "{host}");
    }

    for host in [
        format!("evil.example:{port}"),
        "evil.example".to_owned(),
        format!("localhost.evil.example:{port}"),
        format!("127.0.0.1.evil.example:{port}"),
        format!("10.0.0.5:{port}"),
        format!("0.0.0.0:{port}"),
        "127.0.0.1".to_owned(),
        format!("127.0.0.1:{}", port.wrapping_add(1)),
    ] {
        let reply = version(&served, &[("Host", &host)]);

        assert_eq!(reply.status, 403, "{host}");
        assert!(reply.body.is_empty());
    }

    let none = served.sends(b"POST /jsonrpc HTTP/1.1\r\nContent-Length: 0\r\n\r\n");

    assert_eq!(none.status, 400);
}

#[test]
fn a_web_page_is_refused_and_only_an_extension_is_told_it_may_read() {
    let served = Served::new("origin");

    for origin in [
        "http://evil.example",
        "https://evil.example",
        "http://localhost",
        "null",
        "file://",
        "chrome-extension://",
        "chrome-extension://a/../http://evil.example",
    ] {
        let reply = version(&served, &[("Origin", origin)]);

        assert_eq!(reply.status, 403, "{origin}");
        assert!(reply.allows().is_none() && reply.body.is_empty());

        let preflight = served.asks("OPTIONS", &[("Origin", origin)], b"");

        assert_eq!(preflight.status, 403);
        assert!(preflight.allows().is_none());
    }

    let rebound = format!("evil.example:{}", served.port());
    let reply = version(
        &served,
        &[("Host", &rebound), ("Origin", "http://evil.example")],
    );

    assert_eq!(reply.status, 403);

    for origin in [
        EXTENSION,
        "moz-extension://2f0e1a7c-64b1-4c3a-9d6a-1b2c3d4e5f60",
    ] {
        let reply = version(&served, &[("Origin", origin)]);

        assert_eq!(reply.status, 200);
        assert_eq!(reply.allows(), Some(origin));
    }

    assert!(version(&served, &[]).allows().is_none());
}

#[test]
fn a_preflight_of_an_extension_is_answered_also_for_a_private_network() {
    let served = Served::new("preflight");

    let reply = served.asks(
        "OPTIONS",
        &[
            ("Origin", EXTENSION),
            ("Access-Control-Request-Method", "POST"),
            ("Access-Control-Request-Headers", "content-type"),
            ("Access-Control-Request-Private-Network", "true"),
        ],
        b"",
    );

    assert_eq!(reply.status, 204);
    assert_eq!(reply.allows(), Some(EXTENSION));
    assert!(
        reply
            .head
            .contains("Access-Control-Allow-Methods: POST, OPTIONS\r\n")
    );
    assert!(
        reply
            .head
            .contains("Access-Control-Allow-Headers: Content-Type, Accept\r\n")
    );
    assert!(
        reply
            .head
            .contains("Access-Control-Allow-Private-Network: true\r\n")
    );
}

#[test]
fn other_ways_in_are_not_there() {
    let served = Served::new("ways");
    let host = served.host();
    let get = served.sends(
        format!(
            "GET /jsonrpc?method=aria2.getVersion&jsoncallback=cb HTTP/1.1\r\nHost: {host}\r\n\r\n"
        )
        .as_bytes(),
    );
    let xml = served.sends(
        format!("POST /rpc HTTP/1.1\r\nHost: {host}\r\nContent-Length: 0\r\n\r\n").as_bytes(),
    );

    assert_eq!((get.status, xml.status), (405, 404));
}

#[test]
fn a_head_a_body_a_batch_and_a_depth_past_their_limits_are_turned_away() {
    let served = Served::new("limits");
    let host = served.host();

    let long = format!(
        "POST /jsonrpc HTTP/1.1\r\nHost: {host}\r\nX: {}\r\n\r\n",
        "a".repeat(20_000)
    );
    let big = format!("POST /jsonrpc HTTP/1.1\r\nHost: {host}\r\nContent-Length: 90000000\r\n\r\n");
    let chunked =
        format!("POST /jsonrpc HTTP/1.1\r\nHost: {host}\r\nTransfer-Encoding: chunked\r\n\r\n");
    let unsaid = format!("POST /jsonrpc HTTP/1.1\r\nHost: {host}\r\n\r\n");

    assert_eq!(served.sends(long.as_bytes()).status, 431);
    assert_eq!(served.sends(big.as_bytes()).status, 413);
    assert_eq!(served.sends(chunked.as_bytes()).status, 411);
    assert_eq!(served.sends(unsaid.as_bytes()).status, 411);

    let call = json!({ "id": 1, "method": "system.listMethods" });
    let batch = served.post_json(&Value::Array(vec![call; 1001]));

    assert_eq!(batch["error"]["code"], -32600);

    let inner = json!({ "methodName": "system.listMethods" });
    let multicall = served.bare("system.multicall", json!([vec![inner; 1001]]));

    assert_eq!(multicall["error"]["code"], -32600);

    let deep = format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000));
    let answer = served.asks("POST", &[], deep.as_bytes()).json();

    assert_eq!(answer["error"]["code"], -32700);
    assert!(
        served
            .call("aria2.getVersion", json!([]))
            .get("result")
            .is_some()
    );
}

#[test]
fn connections_at_once_are_counted_and_a_slow_sender_is_cut_off() {
    let served = Served::new("slow");
    let mut slow = served.connects();
    let begun = Instant::now();

    slow.write_all(b"POST /jsonrpc HTTP/1.1\r\n").unwrap();

    let reply = Reply::read(&mut slow);

    assert_eq!(reply.status, 408);
    assert!(begun.elapsed() < Duration::from_secs(4));

    let held: Vec<TcpStream> = (0..32).map(|_| served.connects()).collect();

    std::thread::sleep(Duration::from_millis(200));

    let mut one_more = served.connects();

    assert_eq!(Reply::read(&mut one_more).status, 503);

    drop(held);
    std::thread::sleep(Duration::from_millis(200));

    assert_eq!(version(&served, &[]).status, 200);
}

#[test]
fn rubbish_gets_an_error_and_ends_nothing() {
    let served = Served::new("rubbish");

    for (body, code) in [
        (&b"not json"[..], -32700),
        (b"\xff\xfe", -32700),
        (b"", -32700),
        (b"[]", -32600),
        (b"7", -32600),
        (b"{}", -32600),
        (br#"{"id":1}"#, -32600),
        (br#"{"id":1,"method":5}"#, -32600),
        (
            br#"{"id":1,"method":"aria2.getVersion","params":{}}"#,
            -32600,
        ),
    ] {
        assert_eq!(
            served.asks("POST", &[], body).json()["error"]["code"],
            code,
            "{body:?}"
        );
    }

    for params in [
        json!([]),
        json!([5]),
        json!([[]]),
        json!([[5]]),
        json!([["https://one.example/a"], 5]),
        json!([["https://one.example/a"], { "max-download-limit": "-4" }]),
        json!([["https://one.example/a"], { "header": 5 }]),
        json!([["https://one.example/a"], { "checksum": "crc=1" }]),
        json!([["https://one.example/a"], {}, -1]),
    ] {
        let answer = served.call("aria2.addUri", params.clone());

        assert!(answer.get("error").is_some(), "{params}");
    }

    for request in [
        &b"\0\0\0\r\n\r\n"[..],
        b"GET\r\n\r\n",
        b"POST /jsonrpc HTTP/9\r\n\r\n",
    ] {
        assert_eq!(served.sends(request).status, 400, "{request:?}");
    }

    assert_eq!(added(&served), 0);
    assert_eq!(version(&served, &[]).status, 200);
}

#[test]
fn a_folder_may_not_leave_the_home_folder_or_hide() {
    let served = Served::new("dir");
    let home = home(&served);
    let outside = served.folder.join("outside");

    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(home.join(".config/autostart")).unwrap();
    symlink(&outside, home.join("away")).unwrap();
    symlink(home.join(".config"), home.join("settings")).unwrap();
    symlink(served.folder.join("nowhere"), home.join("dangling")).unwrap();

    for (dir, why) in [
        (home.join("Downloads/../.."), "go back up"),
        (home.join("Downloads/../.config"), "go back up"),
        (outside.clone(), "home folder"),
        ("/etc".into(), "home folder"),
        (home.join("away"), "home folder"),
        (home.join("away/further"), "home folder"),
        (home.join(".config/autostart"), "hidden"),
        (home.join("settings/autostart"), "hidden"),
        (home.join("Downloads/.new"), "hidden"),
        (home.join("dangling"), "no folder"),
        ("Downloads".into(), "from the root"),
    ] {
        let message = refused(&served, json!({ "dir": dir.display().to_string() }));

        assert!(message.contains(why), "{}: {message}", dir.display());
    }

    let answer = served.call(
        "aria2.addUri",
        json!([["https://one.example/a.zip"], { "dir": home.join("Films/new").display().to_string() }]),
    );

    assert!(answer.get("result").is_some(), "{answer}");
}

#[test]
fn a_name_may_not_lead_elsewhere_hide_or_meet_a_file() {
    let served = Served::new("out");

    write(&served.path("Downloads/taken.zip"), "mine");
    write(&served.path("Downloads/half.zip.part"), "mine");
    symlink(served.path(".bashrc"), served.path("Downloads/link.zip")).unwrap();

    for (out, why) in [
        ("sub/a.zip", "plain file name"),
        ("../a.zip", "hidden"),
        (".bashrc", "hidden"),
        ("..", "hidden"),
        ("a\\b", "plain file name"),
        ("a\nb", "plain file name"),
        ("-rf", "plain file name"),
        ("taken.zip", "already exists"),
        ("half.zip", "already exists"),
        ("link.zip", "already exists"),
    ] {
        let message = refused(&served, json!({ "out": out }));

        assert!(message.contains(why), "{out:?}: {message}");
    }

    assert_eq!(
        fs::read_to_string(served.path("Downloads/taken.zip")).unwrap(),
        "mine"
    );
}

#[test]
fn only_what_the_window_takes_is_a_link() {
    let served = Served::new("links");
    let list = served.path("Downloads/a.torrent");

    write(&list, "d4:infoe");

    for link in [
        "file:///etc/passwd".to_owned(),
        "/etc/passwd".to_owned(),
        list.display().to_string(),
        "gopher://one.example/a".to_owned(),
        "data:text/plain,a".to_owned(),
        "a.zip".to_owned(),
    ] {
        let answer = served.call("aria2.addUri", json!([[link]]));

        assert_eq!(answer["error"]["message"], "No URI to download.", "{link}");
    }

    assert!(
        served.call(
            "aria2.addUri",
            json!([["https://a.example/x", "file:///etc/passwd"]])
        )["error"]
            .is_object()
    );
    assert_eq!(added(&served), 0);
}

#[test]
fn options_that_run_programs_or_change_what_is_read_are_not_obeyed() {
    let served = Served::new("options");
    let ran = served.folder.join("ran");
    let log = served.folder.join("log");

    let answer = served.call(
        "aria2.addUri",
        json!([["https://one.example/a.zip"], {
            "on-download-start": format!("touch {}", ran.display()),
            "on-download-complete": "/bin/sh",
            "log": log.display().to_string(),
            "load-cookies": "/etc/passwd",
            "save-cookies": log.display().to_string(),
            "input-file": "/etc/passwd",
            "netrc-path": "/etc/passwd",
            "ca-certificate": "/etc/passwd",
            "check-certificate": "false",
            "conf-path": "/etc/passwd",
            "allow-overwrite": "true",
            "http-proxy": "http://evil.example:1",
        }]),
    );

    assert!(answer.get("result").is_some(), "{answer}");

    let wanted = served.engine.added.lock().remove(0);

    assert!(wanted.sign_in.is_none() && wanted.referrer.is_none() && wanted.name.is_none());
    assert_eq!(wanted.folder, home(&served).join("Downloads"));
    assert!(!ran.exists() && !log.exists());
    assert_eq!(
        result_of(&served, &answer)
            .as_object()
            .unwrap()
            .keys()
            .filter(|name| name.contains("log") || name.starts_with("on-"))
            .count(),
        0
    );

    served.has(vec![row(9, "z", Stand::Paused)]);

    assert!(
        served
            .call(
                "aria2.changeOption",
                json!(["2089b05e00000909", { "on-download-complete": "/bin/sh" }])
            )
            .get("result")
            .is_some()
    );
}

fn result_of(served: &Served, answer: &Value) -> Value {
    served.call("aria2.getOption", json!([answer["result"]]))["result"].clone()
}

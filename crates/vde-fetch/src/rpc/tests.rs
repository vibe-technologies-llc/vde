mod played;
mod security;
mod websocket;
mod wire;

use serde_json::{Value, json};

use self::wire::{Served, home};
use crate::{
    fetches::{Stand, Wish},
    made_up::{failed, row},
    rpc::{Inside, Link, Part},
};

const FIRST: &str = "2089b05e00000101";
const SECOND: &str = "2089b05e00000202";
const THIRD: &str = "2089b05e00000303";

fn finished() -> Stand {
    Stand::Finished {
        at: std::time::SystemTime::UNIX_EPOCH,
    }
}

fn three() -> Served {
    let served = Served::new("calls");

    served.has(vec![
        row(1, "kestrel.iso", Stand::Downloading),
        row(2, "atlas.zip", Stand::Waiting),
        row(3, "notes.pdf", Stand::Paused),
    ]);
    served
}

fn result(answer: &Value) -> Value {
    assert_eq!(answer["jsonrpc"], "2.0", "{answer}");
    assert!(answer.get("error").is_none(), "{answer}");
    answer["result"].clone()
}

fn message(answer: &Value) -> &str {
    answer["error"]["message"].as_str().unwrap()
}

fn gids(listed: &Value) -> Vec<String> {
    listed
        .as_array()
        .unwrap()
        .iter()
        .map(|status| status["gid"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_download_is_told_in_the_shape_of_the_manual() {
    let served = Served::new("shape");

    served.has(vec![row(1, "file", Stand::Downloading)]);
    served.engine.insides.lock().insert(
        1,
        Inside {
            uris: vec![
                "http://example.org/file".to_owned(),
                "http://mirror.example/file".to_owned(),
            ],
            links: vec![Link {
                host: "example.org".to_owned(),
                address: Some("10.0.0.9:80".parse().unwrap()),
                is_peer: false,
                down: 10_467,
                up: 0,
            }],
            finished: std::iter::once(0..4 * 1024 * 1024).collect(),
            ..Inside::default()
        },
    );

    let status = result(&served.call("aria2.tellStatus", json!([FIRST])));

    assert_eq!(
        status,
        json!({
            "gid": FIRST,
            "status": "active",
            "totalLength": "34896138",
            "completedLength": "901120",
            "downloadSpeed": "15158",
            "uploadSpeed": "0",
            "uploadLength": "0",
            "connections": "1",
            "dir": "/home/ines/Downloads",
            "pieceLength": "1048576",
            "numPieces": "34",
            "bitfield": "f000000000",
            "files": [{
                "index": "1",
                "path": "/home/ines/Downloads/file",
                "length": "34896138",
                "completedLength": "901120",
                "selected": "true",
                "uris": [
                    { "uri": "http://example.org/file", "status": "used" },
                    { "uri": "http://mirror.example/file", "status": "waiting" },
                ],
            }],
        })
    );
    assert_eq!(
        result(&served.call(
            "aria2.tellStatus",
            json!([FIRST, ["gid", "totalLength", "completedLength"]])
        )),
        json!({ "gid": FIRST, "totalLength": "34896138", "completedLength": "901120" })
    );
    assert_eq!(
        result(&served.call("aria2.getUris", json!([FIRST]))),
        status["files"][0]["uris"]
    );
    assert_eq!(
        result(&served.call("aria2.getFiles", json!([FIRST]))),
        status["files"]
    );
    assert_eq!(
        result(&served.call("aria2.getServers", json!([FIRST]))),
        json!([{ "index": "1", "servers": [{
            "uri": "http://example.org/file",
            "currentUri": "http://example.org/file",
            "downloadSpeed": "10467",
        }] }])
    );
    assert_eq!(
        result(&served.call("aria2.getPeers", json!([FIRST]))),
        json!([])
    );
}

#[test]
fn a_torrent_tells_its_files_peers_and_what_it_is_called() {
    let served = Served::new("torrent");
    let mut atlas = row(1, "Atlas", Stand::Sharing);

    atlas.is_torrent = true;
    served.has(vec![atlas]);
    served.engine.insides.lock().insert(
        1,
        Inside {
            info_hash: Some("0123456789abcdef0123456789abcdef01234567".to_owned()),
            trackers: vec!["udp://tracker.example:80".to_owned()],
            files: vec![
                Part {
                    path: "Maps/north.png".into(),
                    size: 10,
                    done: 10,
                    is_wanted: true,
                },
                Part {
                    path: "Maps/south.png".into(),
                    size: 20,
                    done: 0,
                    is_wanted: false,
                },
            ],
            links: vec![Link {
                host: "10.0.0.9".to_owned(),
                address: Some("10.0.0.9:6881".parse().unwrap()),
                is_peer: true,
                down: 10_602,
                up: 3,
            }],
            seeders: 2,
            sent: 77,
            ..Inside::default()
        },
    );

    let status = result(&served.call("aria2.tellStatus", json!([FIRST])));

    assert_eq!(
        status["infoHash"],
        "0123456789abcdef0123456789abcdef01234567"
    );
    assert_eq!(status["seeder"], "true");
    assert_eq!(status["numSeeders"], "2");
    assert_eq!(status["uploadLength"], "77");
    assert_eq!(
        status["bittorrent"],
        json!({
            "announceList": [["udp://tracker.example:80"]],
            "mode": "multi",
            "info": { "name": "Atlas" },
        })
    );
    assert_eq!(
        status["files"][1],
        json!({
            "index": "2",
            "path": "/home/ines/Downloads/Atlas/Maps/south.png",
            "length": "20",
            "completedLength": "0",
            "selected": "false",
            "uris": [],
        })
    );
    assert_eq!(
        result(&served.call("aria2.getPeers", json!([FIRST]))),
        json!([{
            "peerId": "",
            "ip": "10.0.0.9",
            "port": "6881",
            "bitfield": "",
            "amChoking": "false",
            "peerChoking": "false",
            "downloadSpeed": "10602",
            "uploadSpeed": "3",
            "seeder": "false",
        }])
    );
}

#[test]
fn what_runs_waits_and_has_stopped_is_listed_apart_and_counted() {
    let served = three();

    served.has(vec![
        row(1, "a", Stand::Downloading),
        row(2, "b", Stand::Waiting),
        row(3, "c", Stand::Paused),
        row(4, "d", finished()),
        row(5, "e", failed("File not found", "It is gone.")),
    ]);

    let listed = |method: &str, params: Value| gids(&result(&served.call(method, params)));
    let fifth = "2089b05e00000505";
    let fourth = "2089b05e00000404";

    assert_eq!(listed("aria2.tellActive", json!([])), [FIRST]);
    assert_eq!(listed("aria2.tellWaiting", json!([0, 10])), [SECOND, THIRD]);
    assert_eq!(listed("aria2.tellWaiting", json!([1, 2])), [THIRD]);
    assert_eq!(listed("aria2.tellWaiting", json!([-1, 2])), [THIRD, SECOND]);
    assert_eq!(
        listed("aria2.tellWaiting", json!([-3, 2])),
        Vec::<String>::new()
    );
    assert_eq!(listed("aria2.tellStopped", json!([0, 10])), [fourth, fifth]);
    assert_eq!(
        listed("aria2.tellStopped", json!([-1, 1000, ["gid"]])),
        [fifth, fourth]
    );

    let failure = result(&served.call("aria2.tellStatus", json!([fifth])));

    assert_eq!(failure["status"], "error");
    assert_eq!(failure["errorCode"], "0");
    assert_eq!(failure["errorMessage"], "File not found: It is gone.");
    assert_eq!(
        result(&served.call("aria2.getGlobalStat", json!([]))),
        json!({
            "downloadSpeed": "75790",
            "uploadSpeed": "0",
            "numActive": "1",
            "numWaiting": "2",
            "numStopped": "2",
            "numStoppedTotal": "2",
        })
    );
}

#[test]
fn downloads_are_paused_resumed_moved_and_removed() {
    let served = three();
    let stand = |number: u64| {
        served
            .engine
            .served
            .lock()
            .iter()
            .find(|row| row.number == number)
            .map(|row| row.stand.clone())
    };

    for method in ["aria2.pause", "aria2.forcePause"] {
        assert_eq!(result(&served.call(method, json!([FIRST]))), FIRST);
        assert_eq!(stand(1), Some(Stand::Paused));
        assert!(message(&served.call(method, json!([FIRST]))).contains("cannot be paused"));
        assert_eq!(result(&served.call("aria2.unpause", json!([FIRST]))), FIRST);
    }

    assert!(message(&served.call("aria2.unpause", json!([SECOND]))).contains("cannot be unpaused"));

    for method in ["aria2.pauseAll", "aria2.forcePauseAll"] {
        assert_eq!(result(&served.call(method, json!([]))), "OK");
        assert!((1..=3).all(|number| stand(number) == Some(Stand::Paused)));
        assert_eq!(result(&served.call("aria2.unpauseAll", json!([]))), "OK");
        assert!((1..=3).all(|number| stand(number) != Some(Stand::Paused)));
    }

    served.has(vec![
        row(1, "a", Stand::Waiting),
        row(2, "b", Stand::Waiting),
        row(3, "c", Stand::Waiting),
    ]);

    let order = || gids(&result(&served.call("aria2.tellWaiting", json!([0, 9]))));

    assert_eq!(
        result(&served.call("aria2.changePosition", json!([THIRD, 0, "POS_SET"]))),
        0
    );
    assert_eq!(order(), [THIRD, FIRST, SECOND]);
    assert_eq!(
        result(&served.call("aria2.changePosition", json!([THIRD, 1, "POS_CUR"]))),
        1
    );
    assert_eq!(order(), [FIRST, THIRD, SECOND]);
    assert_eq!(
        result(&served.call("aria2.changePosition", json!([FIRST, -1, "POS_END"]))),
        1
    );
    assert_eq!(order(), [THIRD, FIRST, SECOND]);
    assert_eq!(
        result(&served.call("aria2.changePosition", json!([THIRD, 99, "POS_CUR"]))),
        2
    );

    assert_eq!(result(&served.call("aria2.remove", json!([FIRST]))), FIRST);
    assert_eq!(
        result(&served.call("aria2.forceRemove", json!([SECOND]))),
        SECOND
    );
    assert!(served.engine.takes().contains(&Wish::Remove {
        numbers: vec![2],
        with_what_is_there: false
    }));

    let removed = result(&served.call("aria2.tellStatus", json!([FIRST])));

    assert_eq!(removed["status"], "removed");
    assert_eq!(removed["downloadSpeed"], "0");
    assert!(
        message(&served.call("aria2.remove", json!([FIRST]))).contains("Active Download not found")
    );
    assert_eq!(
        result(&served.call("aria2.removeDownloadResult", json!([FIRST]))),
        "OK"
    );
    assert!(message(&served.call("aria2.tellStatus", json!([FIRST]))).contains("No such download"));
    assert_eq!(
        result(&served.call("aria2.purgeDownloadResult", json!([]))),
        "OK"
    );
    assert!(
        message(&served.call("aria2.tellStatus", json!([SECOND]))).contains("No such download")
    );
    assert_eq!(
        gids(&result(&served.call("aria2.tellStopped", json!([0, 9])))).len(),
        0
    );
}

#[test]
fn a_finished_download_is_cleared_without_its_file_being_touched() {
    let served = Served::new("purge");

    served.has(vec![
        row(1, "a", finished()),
        row(2, "b", Stand::Downloading),
    ]);

    assert!(
        message(&served.call("aria2.removeDownloadResult", json!([SECOND])))
            .contains("Could not remove")
    );
    assert_eq!(
        result(&served.call("aria2.purgeDownloadResult", json!([]))),
        "OK"
    );
    assert_eq!(
        served.engine.takes(),
        [Wish::Remove {
            numbers: vec![1],
            with_what_is_there: false
        }]
    );
    assert_eq!(served.engine.served.lock().len(), 1);
}

#[test]
fn a_gid_is_given_by_its_beginning_while_that_names_one() {
    let served = three();

    assert_eq!(
        result(&served.call("aria2.tellStatus", json!(["2089b05e000002", ["gid"]]))),
        json!({ "gid": SECOND })
    );
    assert!(message(&served.call("aria2.tellStatus", json!(["2089"]))).contains("more than one"));
    assert!(
        message(&served.call("aria2.tellStatus", json!(["ffff"]))).contains("No such download")
    );
    assert!(message(&served.call("aria2.tellStatus", json!([""]))).contains("No such download"));
}

#[test]
fn links_torrents_and_metalinks_are_added_with_their_options() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use vde_fetching::{SignIn, Source};

    let served = Served::new("adds");
    let downloads = home(&served).join("Downloads");

    let added = result(&served.call(
        "aria2.addUri",
        json!([
            ["https://one.example/a.zip", "https://two.example/a.zip"],
            {
                "dir": downloads.join("new").display().to_string(),
                "out": "b.zip",
                "referer": "https://one.example/page",
                "header": ["Cookie: id=7; other=8", "X-Else: 1", "User-Agent: Browser"],
                "max-download-limit": "10K",
                "checksum": format!("sha-256={}", "ab".repeat(32)),
                "pause": "true",
                "split": "5",
            },
            0,
        ]),
    ));

    assert_eq!(added.as_str().unwrap().len(), 16);
    assert_eq!(
        result(&served.call("aria2.tellWaiting", json!([0, 1, ["gid"]]))),
        json!([{ "gid": added }])
    );

    let wanted = served.engine.added.lock().remove(0);

    let Source::Link(link) = &wanted.source else {
        panic!("{:?}", wanted.source);
    };

    assert_eq!(link.mirrors.len(), 1);
    assert_eq!(wanted.folder, downloads.join("new"));
    assert_eq!(wanted.name.as_deref(), Some("b.zip"));
    assert_eq!(wanted.referrer.as_deref(), Some("https://one.example/page"));
    assert_eq!(wanted.limits.down, Some(10 * 1024));
    assert!(wanted.checksum.is_some() && wanted.is_paused);

    let Some(SignIn::Cookies(cookies)) = &wanted.sign_in else {
        panic!("{:?}", wanted.sign_in);
    };

    assert_eq!(cookies.len(), 2);
    assert!(cookies.iter().all(|cookie| {
        cookie.domain == "one.example" && !cookie.with_subdomains && cookie.only_secure
    }));

    let options = result(&served.call("aria2.getOption", json!([added])));

    assert_eq!(options["out"], "b.zip");
    assert_eq!(options["max-download-limit"], "10240");
    assert!(options.get("header").is_none());

    assert_eq!(
        result(&served.call(
            "aria2.changeOption",
            json!([added, { "max-download-limit": "2M", "dir": "/" }])
        )),
        "OK"
    );
    assert_eq!(
        served.engine.served.lock()[0].limits.down,
        Some(2 * 1024 * 1024)
    );

    let torrent =
        b"d4:infod6:lengthi3e4:name3:abc12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee";
    let added = result(&served.call(
        "aria2.addTorrent",
        json!([STANDARD.encode(torrent), [], { "out": "ignored" }]),
    ));

    assert!(added.is_string());

    let wanted = served.engine.added.lock().remove(0);

    assert!(wanted.source.is_torrent() && wanted.name.is_none());

    let metalink = r#"<metalink xmlns="urn:ietf:params:xml:ns:metalink"><file name="a.iso"><url>http://a.example/a.iso</url></file><file name="b.iso"><url>http://b.example/b.iso</url></file></metalink>"#;
    let added = result(&served.call("aria2.addMetalink", json!([STANDARD.encode(metalink)])));

    assert_eq!(added.as_array().unwrap().len(), 2);
    assert!(message(&served.call("aria2.addTorrent", json!(["bm90IG9uZQ=="]))).contains("torrent"));
    assert!(
        message(&served.call("aria2.addMetalink", json!(["bm90IG9uZQ=="]))).contains("Metalink")
    );

    assert!(
        result(&served.call(
            "aria2.addUri",
            json!([["magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567"]])
        ))
        .is_string()
    );
}

#[test]
fn the_speed_limits_and_how_many_load_at_once_are_all_that_is_changed_for_all() {
    let served = Served::new("global");
    let before = served.behind.prefs();

    assert_eq!(
        result(&served.call(
            "aria2.changeGlobalOption",
            json!([{
                "max-overall-download-limit": "1500K",
                "max-overall-upload-limit": "0",
                "max-concurrent-downloads": "5",
                "dir": "/etc",
                "log": served.folder.join("log").display().to_string(),
                "on-download-complete": "/bin/sh",
                "max-connection-per-server": "1",
            }])
        )),
        "OK"
    );

    let after = served.behind.prefs();

    assert_eq!(
        (after.limits.down, after.limits.up, after.limits.at_once),
        (2, 0, 5)
    );
    assert_eq!(after.limits.by_server, before.limits.by_server);
    assert_eq!(after.folder, before.folder);
    assert!(!served.folder.join("log").exists());
    assert!(matches!(served.engine.takes().as_slice(), [Wish::Limit(limits)] if limits.down == 2));

    let options = result(&served.call("aria2.getGlobalOption", json!([])));

    assert_eq!(options["max-overall-download-limit"], "2000000");
    assert_eq!(options["max-concurrent-downloads"], "5");
    assert_eq!(
        options["dir"],
        home(&served).join("Downloads").display().to_string()
    );
}

#[test]
fn what_it_is_and_what_it_cannot_do_are_said() {
    let served = Served::new("version");

    let version = result(&served.call("aria2.getVersion", json!([])));

    assert_eq!(version["version"], "1.37.0");
    assert!(
        version["enabledFeatures"]
            .as_array()
            .unwrap()
            .contains(&json!("BitTorrent"))
    );
    assert_eq!(
        result(&served.call("aria2.getSessionInfo", json!([])))["sessionId"]
            .as_str()
            .unwrap()
            .len(),
        40
    );

    for method in ["aria2.shutdown", "aria2.forceShutdown", "aria2.saveSession"] {
        let answer = served.call(method, json!([]));

        assert_eq!(answer["error"]["code"], 1);
        assert!(message(&answer).contains("cannot shut down"), "{answer}");
    }

    let methods = result(&served.bare("system.listMethods", json!([])));
    let notifications = result(&served.bare("system.listNotifications", json!([])));

    assert!(methods.as_array().unwrap().contains(&json!("aria2.addUri")));
    assert_eq!(methods.as_array().unwrap().len(), 35);
    assert_eq!(notifications.as_array().unwrap().len(), 6);
    assert_eq!(
        served.call("aria2.changeUri", json!([]))["error"]["code"],
        -32601
    );
    assert_eq!(
        served.call("aria2.nothing", json!([]))["error"]["code"],
        -32601
    );
}

#[test]
fn a_batch_answers_each_call_under_its_id() {
    let served = three();
    let token = served.token();

    let answers = served.post_json(&json!([
        { "jsonrpc": "2.0", "id": "a", "method": "aria2.getVersion", "params": [token] },
        { "jsonrpc": "2.0", "id": 2, "method": "aria2.tellActive", "params": [token, ["gid"]] },
        { "jsonrpc": "2.0", "id": null, "method": "no.such" },
    ]));

    assert_eq!(answers[0]["id"], "a");
    assert_eq!(answers[1]["result"], json!([{ "gid": FIRST }]));
    assert_eq!(answers[2]["error"]["code"], -32601);
}

#[test]
fn a_multicall_checks_the_token_of_each_call_inside() {
    let served = three();
    let token = served.token();

    let answer = result(&served.bare(
        "system.multicall",
        json!([[
            { "methodName": "aria2.tellStatus", "params": [token, FIRST, ["gid"]] },
            { "methodName": "aria2.pause", "params": [token, "ffff"] },
            { "methodName": "system.multicall", "params": [[]] },
        ]]),
    ));

    assert_eq!(answer[0], json!([{ "gid": FIRST }]));
    assert_eq!(answer[1]["code"], 1);
    assert_eq!(answer[2]["code"], -32600);
}

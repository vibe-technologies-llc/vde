use serde_json::{Value, json};

use super::wire::Served;
use crate::{fetches::Stand, made_up::row};

const EXPLORER: &str = "chrome-extension://mpkodccbngfoacfalldjimigbofkhgjn";

#[test]
fn what_aria2_explorer_sends_to_hand_over_a_download_is_taken() {
    let served = Served::new("explorer");
    let dir = served.path("Downloads").display().to_string();

    let add = json!({
        "jsonrpc": "2.0",
        "method": "aria2.addUri",
        "id": 0,
        "params": [
            served.token(),
            ["https://releases.example/kestrel-26.12.iso"],
            {
                "header": [
                    "Cookie: session=4f2a; theme=dark",
                    "User-Agent: Mozilla/5.0 (X11; Linux x86_64) Chrome/140.0",
                ],
                "referer": "https://releases.example/download",
                "out": "kestrel-26.12.iso",
                "dir": dir,
            },
        ],
    });
    let reply = served.asks(
        "POST",
        &[
            ("Origin", EXPLORER),
            ("Accept", "application/json"),
            ("Content-Type", "application/json"),
        ],
        add.to_string().as_bytes(),
    );

    assert_eq!((reply.status, reply.allows()), (200, Some(EXPLORER)));

    let added = reply.json();

    assert_eq!(added["id"], 0);
    assert_eq!(added["result"].as_str().unwrap().len(), 16);

    for call in [
        json!({ "jsonrpc": "2.0", "method": "aria2.tellStatus", "id": 1, "params": [served.token(), added["result"]] }),
        json!({ "jsonrpc": "2.0", "method": "aria2.getGlobalStat", "id": 2, "params": [served.token()] }),
        json!({ "jsonrpc": "2.0", "method": "aria2.getFiles", "id": 3, "params": [served.token(), added["result"]] }),
    ] {
        assert!(
            served.post_json(&call)["result"].is_object() || call["method"] == "aria2.getFiles"
        );
    }
}

#[test]
fn what_ariang_asks_to_show_its_lists_is_answered() {
    let served = Served::new("ariang");

    served.has(vec![
        row(1, "a", Stand::Downloading),
        row(2, "b", Stand::Waiting),
    ]);

    let token = served.token();
    let full = json!([
        "gid",
        "totalLength",
        "completedLength",
        "uploadSpeed",
        "downloadSpeed",
        "connections",
        "numSeeders",
        "seeder",
        "status",
        "errorCode",
        "verifiedLength",
        "verifyIntegrityPending",
        "files",
        "bittorrent",
        "infoHash"
    ]);
    let asks = |id: &str, method: &str, params: Value| {
        let answer = served
            .post_json(&json!({ "jsonrpc": "2.0", "method": method, "id": id, "params": params }));

        assert!(answer["result"] != Value::Null, "{method}: {answer}");
        answer["result"].clone()
    };

    let active = asks("YXJpYU5n_1", "aria2.tellActive", json!([token, full]));

    assert_eq!(active[0]["files"][0]["index"], "1");

    asks(
        "YXJpYU5n_2",
        "aria2.tellWaiting",
        json!([token, 0, 1000, full]),
    );
    asks(
        "YXJpYU5n_3",
        "aria2.tellStopped",
        json!([token, -1, 1000, full]),
    );
    asks("YXJpYU5n_4", "aria2.getGlobalStat", json!([token]));
    asks("YXJpYU5n_5", "aria2.getVersion", json!([token]));
    asks("YXJpYU5n_6", "aria2.getGlobalOption", json!([token]));

    let paused = asks(
        "YXJpYU5n_7",
        "system.multicall",
        json!([[
            { "methodName": "aria2.forcePause", "params": [token, "2089b05e00000101"] },
            { "methodName": "aria2.forcePause", "params": [token, "2089b05e00000202"] },
        ]]),
    );

    assert_eq!(paused, json!([["2089b05e00000101"], ["2089b05e00000202"]]));

    let added = asks(
        "YXJpYU5n_8",
        "system.multicall",
        json!([[{
            "methodName": "aria2.addUri",
            "params": [token, ["https://one.example/a.zip"], { "header": ["X-A: 1"], "pause": "true" }],
        }]]),
    );

    assert!(added[0][0].is_string());
}

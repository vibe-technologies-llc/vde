use serde_json::{Value, json};
use vde_holds::{Error, Garbled, Lost, remade};

use crate::world::{Daemon, Daemonised, ID, answer, empty, refusal};

const ANONYMOUS: &str = "0123456789012345678901234567890123456789012345678901234567890123";

fn image() -> Value {
    json!({"Id": "sha256:old", "Config": {
        "Env": ["PATH=/usr/bin", "LANG=C"],
        "Cmd": ["serve"],
        "Entrypoint": ["/entry"],
        "WorkingDir": "/srv",
        "Labels": {"maker": "them", "changed": "old"},
        "ExposedPorts": {"80/tcp": {}},
        "Volumes": {"/var/lib/data": {}},
        "StopSignal": "SIGQUIT",
    }})
}

fn docker_container() -> Value {
    json!({
        "Id": ID,
        "Name": "/web",
        "Image": "sha256:old",
        "State": {"Running": true, "Paused": false},
        "Config": {
            "Hostname": &ID[..12],
            "Image": "nginx:latest",
            "Env": ["PATH=/usr/bin", "LANG=C", "A=1\nsecond line"],
            "Cmd": ["serve"],
            "Entrypoint": ["/entry"],
            "WorkingDir": "/srv",
            "Labels": {"maker": "them", "changed": "new", "mine": "yes"},
            "ExposedPorts": {"80/tcp": {}, "81/tcp": {}},
            "Volumes": {"/var/lib/data": {}},
            "StopSignal": "SIGQUIT",
            "User": "",
            "SomethingNew": {"kept": true},
        },
        "HostConfig": {
            "Binds": ["named:/etc/named:ro"],
            "NetworkMode": "front",
            "Links": ["/db:/web/database"],
            "PortBindings": {"80/tcp": [{"HostIp": "", "HostPort": "8080"}]},
            "Memory": 1024,
            "NanoCpus": 500_000_000,
            "CpuPeriod": 100_000,
            "CpuQuota": 50_000,
            "FieldOfTomorrow": [1, 2],
            "Nulled": null,
        },
        "Mounts": [
            {"Type": "volume", "Name": ANONYMOUS, "Destination": "/var/lib/data", "RW": true},
            {"Type": "volume", "Name": "named", "Destination": "/etc/named", "RW": false},
            {"Type": "bind", "Source": "/x", "Destination": "/x"},
        ],
        "NetworkSettings": {"Networks": {
            "front": {
                "IPAMConfig": {"IPv4Address": "10.1.0.5"},
                "Aliases": ["web", &ID[..12]],
                "MacAddress": "02:00:00:00:00:01",
                "IPAddress": "10.1.0.5",
            },
            "back": {"IPAMConfig": null, "Aliases": null, "IPAddress": "10.2.0.7"},
        }},
    })
}

#[test]
fn what_came_of_the_old_image_is_left_to_the_new_one_and_the_rest_is_kept() {
    let body = remade(&docker_container(), &image())
        .expect("a recipe")
        .body;

    assert_eq!(
        body,
        json!({
            "Image": "nginx:latest",
            "Env": ["A=1\nsecond line"],
            "Labels": {"changed": "new", "mine": "yes"},
            "ExposedPorts": {"81/tcp": {}},
            "Volumes": {},
            "SomethingNew": {"kept": true},
            "HostConfig": {
                "Binds": ["named:/etc/named:ro", format!("{ANONYMOUS}:/var/lib/data")],
                "NetworkMode": "front",
                "Links": ["db:database"],
                "PortBindings": {"80/tcp": [{"HostIp": "", "HostPort": "8080"}]},
                "Memory": 1024,
                "NanoCpus": 500_000_000,
                "FieldOfTomorrow": [1, 2],
            },
            "NetworkingConfig": {"EndpointsConfig": {
                "front": {"IPAMConfig": {"IPv4Address": "10.1.0.5"}, "Aliases": ["web"]},
                "back": {},
            }},
        })
    );
}

#[test]
fn a_command_goes_with_an_entry_point_that_was_changed() {
    let mut container = docker_container();

    container["Config"]["Entrypoint"] = json!(["/other"]);

    let body = remade(&container, &image()).expect("a recipe").body;

    assert_eq!(body["Entrypoint"], json!(["/other"]));
    assert_eq!(body["Cmd"], json!(["serve"]));
}

#[test]
fn a_container_in_the_network_of_another_or_of_the_host_joins_none_of_its_own() {
    for mode in ["container:abc", "host", "none"] {
        let mut container = docker_container();

        container["HostConfig"]["NetworkMode"] = json!(mode);
        container["Config"]["Hostname"] = json!("chosen");

        let body = remade(&container, &image()).expect("a recipe").body;

        assert!(body.get("NetworkingConfig").is_none());
        assert_eq!(
            body.get("Hostname").is_none(),
            mode.starts_with("container:")
        );
    }
}

#[test]
fn what_podman_added_by_itself_is_not_handed_back_to_it() {
    let container = json!({
        "Id": ID,
        "Config": {
            "Hostname": &ID[..12],
            "Image": "docker.io/library/alpine:latest",
            "Env": [
                "PATH=/usr/bin", "container=podman", "A=1", "HOME=/root",
                format!("HOSTNAME={}", &ID[..12]),
            ],
            "Cmd": ["sleep", "1"],
            "Entrypoint": [],
            "WorkingDir": "/",
            "StopSignal": "15",
            "StopTimeout": 10,
        },
        "HostConfig": {
            "NetworkMode": "bridge",
            "LogConfig": {"Type": "journald", "Config": null},
            "Annotations": {
                "io.container.manager": "libpod",
                "org.systemd.property.KillSignal": "15",
                "mine": "kept",
            },
        },
    });
    let image = json!({"Config": {"Env": ["PATH=/usr/bin"], "Cmd": ["/bin/sh"]}});

    let body = remade(&container, &image).expect("a recipe").body;

    assert_eq!(
        body,
        json!({
            "Image": "docker.io/library/alpine:latest",
            "Env": ["A=1"],
            "Cmd": ["sleep", "1"],
            "HostConfig": {"NetworkMode": "bridge", "Annotations": {"mine": "kept"}},
            "NetworkingConfig": {"EndpointsConfig": {}},
        })
    );
}

#[test]
fn what_says_no_image_is_not_made_anew() {
    let refused = remade(&json!({"Id": ID, "Config": {}}), &json!({}));

    assert_eq!(refused, Err(Garbled::Shape));
}

fn remaking(version: &str, fails: &'static str) -> Daemon {
    let mut told = crate::world::version(Daemonised::Docker);

    told["ApiVersion"] = json!(version);
    told["MinAPIVersion"] = json!("1.24");

    Daemon::speaking(told, move |asked| {
        if !fails.is_empty() && asked.line().starts_with(fails) {
            return refusal(500, "it would not");
        }

        match asked.path() {
            path if path.ends_with("/json") && path.starts_with("/containers/") => {
                answer(200, &docker_container())
            }

            "/images/sha256:old/json" => answer(200, &image()),

            path if path.starts_with("/containers/create") => {
                answer(201, &json!({"Id": "new", "Warnings": ["mind"]}))
            }

            _ => empty(204),
        }
    })
}

#[test]
fn a_container_is_made_anew_beside_the_old_one_which_goes_last() {
    let daemon = remaking("1.47", "");
    let aside = format!("web-before-{}", &ID[..12]);

    let remade = daemon.client().remake("web").expect("made anew");

    assert_eq!(remade.id, "new");
    assert_eq!(remade.warnings, ["mind"]);
    assert_eq!(remade.old_left_as, None);
    assert_eq!(
        daemon.lines(),
        [
            "GET /containers/web/json".to_owned(),
            "GET /images/sha256:old/json".to_owned(),
            format!("POST /containers/{ID}/rename?name={aside}"),
            "POST /containers/create?name=web".to_owned(),
            format!("POST /containers/{ID}/stop"),
            "POST /containers/new/start".to_owned(),
            format!("DELETE /containers/{ID}?force=true&v=false"),
        ]
    );
}

#[test]
fn where_the_new_one_cannot_be_made_or_begun_the_old_one_is_put_back() {
    for fails in ["POST /containers/create", "POST /containers/new/start"] {
        let daemon = remaking("1.47", fails);

        let error = daemon.client().remake("web").expect_err("it fails");
        let lines = daemon.lines();

        assert!(matches!(error, Error::NotRemade { left_as: None, .. }));
        assert!(lines.contains(&format!("POST /containers/{ID}/rename?name=web")));
        assert_eq!(lines.last(), Some(&format!("POST /containers/{ID}/start")));
        assert!(
            !lines
                .iter()
                .any(|line| line.starts_with(&format!("DELETE /containers/{ID}")))
        );
    }
}

#[test]
fn a_daemon_that_takes_one_network_at_a_time_is_given_the_others_after() {
    let daemon = remaking("1.43", "");

    daemon.client().remake("web").expect("made anew");

    let asked = daemon.asked.lock().clone();
    let create = asked
        .iter()
        .find(|asked| asked.path().starts_with("/containers/create"))
        .expect("created");
    let connect = asked
        .iter()
        .find(|asked| asked.path() == "/networks/front/connect")
        .expect("connected");

    let endpoints = &create.json()["NetworkingConfig"]["EndpointsConfig"];

    assert_eq!(endpoints.as_object().map(|fields| fields.len()), Some(1));
    assert_eq!(connect.json()["Container"], json!("new"));
    assert_eq!(connect.json()["EndpointConfig"]["Aliases"], json!(["web"]));
}

#[test]
fn a_container_that_would_lose_a_setting_of_podman_is_left_as_it_is() {
    let own = [
        (json!({"Pod": "abc"}), Lost::Pod),
        (
            json!({"HostConfig": {"IDMappings": {"UidMap": ["0:1:1000"]}}}),
            Lost::UserMapping,
        ),
        (
            json!({"Config": {"Secrets": [{"Name": "s"}]}}),
            Lost::Secrets,
        ),
    ];

    for (told, lost) in own {
        let daemon = Daemon::of(Daemonised::Podman, move |asked| {
            if asked.target.contains("/libpod/") {
                answer(200, &told)
            } else {
                answer(200, &docker_container())
            }
        });

        let error = daemon.client().remake("web").expect_err("left alone");

        assert!(
            matches!(error, Error::WouldLose(what) if what == lost),
            "{error:?}"
        );
        assert_eq!(daemon.last().target, "/v4.0.0/libpod/containers/web/json");
        assert_eq!(daemon.lines().len(), 2);
    }
}

#[test]
fn a_name_taken_in_the_meantime_is_why_it_was_not_made_anew() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| match asked.path() {
        "/containers/web/json" => answer(200, &docker_container()),
        "/images/sha256:old/json" => answer(200, &image()),
        path if path.starts_with("/containers/create") => refusal(
            409,
            "Conflict. The container name \"/web\" is already in use by container \"abc\".",
        ),
        _ => empty(204),
    });

    let error = daemon.client().remake("web").expect_err("taken");

    assert!(matches!(
        error,
        Error::NotRemade { why, .. } if matches!(*why, Error::NameTaken { ref name } if name == "web")
    ));
}

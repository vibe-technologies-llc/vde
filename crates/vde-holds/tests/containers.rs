use std::time::Duration;

use serde_json::{Value, json};
use vde_holds::{Already, Error, Health, Signal, State, by_project};

use crate::world::{Daemon, Daemonised, ID, answer, empty, refusal};

fn podman_summary() -> Value {
    json!({
        "Id": ID,
        "Names": ["/one"],
        "Image": "docker.io/library/alpine:latest",
        "ImageID": "sha256:846446f1570e",
        "Command": "sh -c sleep 600",
        "Created": 1_798_846_861,
        "Ports": [{"IP": "0.0.0.0", "PrivatePort": 80, "PublicPort": 18099, "Type": "tcp"}],
        "Labels": {"com.docker.compose.project": "p", "com.docker.compose.service": "one"},
        "State": "running",
        "Status": "Up Less than a second",
        "NetworkSettings": {"Networks": {"podman": {"IPAddress": "10.88.0.2", "Aliases": null}}},
        "Mounts": [{"Type": "volume", "Name": "vol1", "Destination": "/data", "RW": true}],
    })
}

#[test]
fn containers_are_listed_and_those_of_a_compose_project_belong_together() {
    let told = json!([
        {"Id": "ccc", "Names": ["/loose"], "State": "exited", "Unheard": {"of": 1}},
        podman_summary(),
        {"Id": "ddd", "Labels": {"io.podman.compose.project": "a"}, "State": "stopped"},
    ]);
    let daemon = Daemon::of(Daemonised::Podman, move |_| answer(200, &told));

    let containers = daemon.client().containers().expect("a list");
    let projects = by_project(&containers);

    let one = &containers[1];

    assert_eq!(one.name, "one");
    assert_eq!(one.state, State::Running);
    assert_eq!(one.ports[0].outside, Some(18099));
    assert_eq!(one.mounts[0].destination, "/data");
    assert_eq!(one.networks[0].address.as_deref(), Some("10.88.0.2"));
    assert_eq!(containers[2].name, "ddd");
    assert_eq!(containers[2].state, State::Exited);
    assert_eq!(containers[0].image, None);

    let names: Vec<_> = projects.iter().map(|project| project.name).collect();

    assert_eq!(names, [Some("a"), Some("p"), None]);
}

#[test]
fn a_container_is_looked_at_in_full() {
    let told = json!({
        "Id": ID,
        "Name": "/one",
        "Image": "sha256:846446f1570e",
        "Created": "2027-01-01T23:41:01.610190739Z",
        "State": {
            "Status": "exited",
            "ExitCode": 137,
            "OOMKilled": true,
            "StartedAt": "2027-01-01T23:41:01.733607233Z",
            "FinishedAt": "0001-01-01T00:00:00Z",
            "Health": {"Status": "unhealthy"},
        },
        "Config": {
            "Image": "alpine",
            "Cmd": ["sh", "-c", "sleep 600"],
            "Entrypoint": "init",
            "Env": ["A=1"],
            "Tty": true,
        },
        "HostConfig": {
            "Memory": 134_217_728,
            "RestartPolicy": {"Name": "on-failure"},
            "PortBindings": {"80/tcp": [{"HostIp": "127.0.0.1", "HostPort": "8080"}]},
        },
        "Extra": "\u{7f}",
    });
    let daemon = Daemon::of(Daemonised::Podman, move |_| answer(200, &told));

    let details = daemon.client().inspect("one").expect("looked at");

    assert_eq!(daemon.lines(), ["GET /containers/one/json"]);
    assert_eq!(details.name, "one");
    assert_eq!(details.state, State::Exited);
    assert_eq!(details.health, Some(Health::Unhealthy));
    assert_eq!(details.exit_code, Some(137));
    assert!(details.out_of_memory && details.has_terminal);
    assert!(details.started.is_some() && details.finished.is_none());
    assert_eq!(details.entry_point, ["init"]);
    assert_eq!(details.command.len(), 3);
    assert_eq!(details.memory_limit, Some(134_217_728));
    assert_eq!(details.restart_policy.as_deref(), Some("on-failure"));
    assert_eq!(details.ports[0].address.as_deref(), Some("127.0.0.1"));
    assert!(details.whole.contains("\"Extra\"") && !details.whole.contains('\u{7f}'));
}

#[test]
fn every_deed_is_asked_for_as_the_interface_has_it() {
    let daemon = Daemon::of(Daemonised::Docker, |_| empty(204));
    let client = daemon.client();

    client.start("one").expect("started");
    client
        .stop("one", Some(Duration::from_secs(3)))
        .expect("stopped");
    client.stop("one", None).expect("stopped");
    client.restart("one", Some(Duration::ZERO)).expect("again");
    client.pause("one").expect("paused");
    client.unpause("one").expect("going on");
    client.kill("one", Signal::Hangup).expect("told");
    client.rename("one", "two words").expect("renamed");
    client.remove("two/../x", true, false).expect("removed");

    assert_eq!(
        daemon.lines(),
        [
            "POST /containers/one/start",
            "POST /containers/one/stop?t=3",
            "POST /containers/one/stop",
            "POST /containers/one/restart?t=0",
            "POST /containers/one/pause",
            "POST /containers/one/unpause",
            "POST /containers/one/kill?signal=SIGHUP",
            "POST /containers/one/rename?name=two%20words",
            "DELETE /containers/two%2F..%2Fx?force=true&v=false",
        ]
    );
}

#[test]
fn what_is_so_already_is_said_by_both_with_their_own_statuses() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| match asked.path() {
        "/containers/a/start" | "/containers/a/stop" => empty(304),
        "/containers/a/pause" => refusal(409, "Container a is already paused"),
        "/containers/a/unpause" => refusal(500, "Container a is not paused"),

        "/containers/b/pause" => {
            refusal(500, "\"d60f\" is already paused: container state improper")
        }

        "/containers/b/unpause" => refusal(
            500,
            "\"d60f\" is not paused, can't unpause: container state improper",
        ),
        _ => empty(204),
    });
    let client = daemon.client();

    let started = client.start("a").expect_err("running already");
    let stopped = client.stop("a", None).expect_err("stopped already");

    assert!(matches!(started, Error::AlreadySo(Already::Running)));
    assert!(matches!(stopped, Error::AlreadySo(Already::Stopped)));

    for name in ["a", "b"] {
        let paused = client.pause(name).expect_err("paused already");
        let going = client.unpause(name).expect_err("not paused");

        assert!(matches!(paused, Error::AlreadySo(Already::Paused)));
        assert!(matches!(going, Error::AlreadySo(Already::NotPaused)));
    }
}

#[test]
fn a_container_that_is_not_there_running_or_not_is_told_by_name() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| match asked.path() {
        "/containers/none/json" | "/containers/none/start" => refusal(
            404,
            "no container with name or ID \"none\" found: no such container",
        ),

        "/containers/d/kill?signal=SIGKILL" => {
            refusal(409, "cannot kill container: d: container d is not running")
        }

        "/containers/p/kill?signal=SIGKILL" => refusal(
            409,
            "can only kill running containers. p is in state exited: container state improper",
        ),
        "/containers/p/pause" => refusal(
            500,
            "\"exited\" is not running, can't pause: container state improper",
        ),
        "/containers/d?force=false&v=false" => refusal(
            409,
            "cannot remove container \"/d\": container is running: stop the container before removing",
        ),
        "/containers/p?force=false&v=false" => refusal(
            500,
            "cannot remove container p as it is running - running or paused containers cannot be removed without force: container state improper",
        ),
        _ => empty(204),
    });
    let client = daemon.client();

    let looked = client.inspect("none").expect_err("no such");
    let started = client.start("none").expect_err("no such");

    assert!(matches!(looked, Error::NoSuchContainer { name } if name == "none"));
    assert!(matches!(started, Error::NoSuchContainer { name } if name == "none"));

    for name in ["d", "p"] {
        let killed = client.kill(name, Signal::Kill).expect_err("stopped");
        let removed = client.remove(name, false, false).expect_err("running");

        assert!(matches!(killed, Error::NotRunning), "{killed:?}");
        assert!(matches!(removed, Error::StillRunning), "{removed:?}");
    }

    assert!(matches!(client.pause("p"), Err(Error::NotRunning)));
}

#[test]
fn a_name_that_is_taken_is_said_as_both_say_it() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| match asked.path() {
        "/containers/a/rename?name=b" => refusal(
            409,
            "Conflict. The container name \"/b\" is already in use by container \"d60f\".",
        ),
        "/containers/c/rename?name=b" => refusal(
            500,
            "renaming container c: updating container config table: UNIQUE constraint failed: ContainerConfig.Name",
        ),
        _ => refusal(404, "no such container"),
    });
    let client = daemon.client();

    for name in ["a", "c"] {
        let error = client.rename(name, "b").expect_err("taken");

        assert!(matches!(error, Error::NameTaken { name } if name == "b"));
    }

    let missing = client.rename("d", "b").expect_err("no such");

    assert!(matches!(missing, Error::NoSuchContainer { name } if name == "d"));
}

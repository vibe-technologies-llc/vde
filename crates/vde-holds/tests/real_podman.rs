use std::{
    fs,
    io::Write,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
};

use serde_json::Value;
use vde_holds::{
    Action, Already, Client, Engine, Error, Event, Heard, LogOptions, Lost, Rubbish, Said, Signal,
    State, Told, Untagged,
};

use crate::world::{Folder, gathered, next, until};

const PODMAN: &str = "/usr/bin/podman";
const IMAGE: &str = "docker.io/library/alpine:latest";

struct Own {
    folder: Folder,
    service: Child,
}

impl Own {
    fn begun() -> Self {
        let folder = Folder::new();

        for name in ["home", "config/containers", "data", "rt", "tmp", "net"] {
            fs::create_dir_all(folder.path().join(name)).expect("a folder of its own");
        }

        fs::copy(
            "/etc/containers/policy.json",
            folder.path().join("config/containers/policy.json"),
        )
        .expect("a policy");

        let service = Self::podman_in(folder.path())
            .process_group(0)
            .args([
                "system",
                "service",
                "--time=0",
                &Self::address(folder.path()),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("a service of its own");
        let own = Self { folder, service };

        until(|| Client::connect(own.socket()).is_ok());
        own
    }

    fn address(folder: &Path) -> String {
        format!("unix://{}", folder.join("s").display())
    }

    fn podman_in(folder: &Path) -> Command {
        let mut command = Command::new(PODMAN);

        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", folder.join("home"))
            .env("XDG_CONFIG_HOME", folder.join("config"))
            .env("XDG_DATA_HOME", folder.join("data"))
            .env("XDG_RUNTIME_DIR", folder.join("rt"))
            .env("TMPDIR", folder.join("tmp"))
            .arg("--root")
            .arg(folder.join("root"))
            .arg("--runroot")
            .arg(folder.join("run"))
            .arg("--tmpdir")
            .arg(folder.join("rt/libpod-tmp"))
            .arg("--network-config-dir")
            .arg(folder.join("net"))
            .args(["--cgroup-manager", "cgroupfs", "--events-backend", "file"]);
        command
    }

    fn socket(&self) -> PathBuf {
        self.folder.path().join("s")
    }

    fn remote(&self, arguments: &[&str]) -> String {
        let told = Command::new(PODMAN)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.folder.path().join("home"))
            .env("XDG_CONFIG_HOME", self.folder.path().join("config"))
            .env("XDG_RUNTIME_DIR", self.folder.path().join("rt"))
            .arg("--url")
            .arg(Self::address(self.folder.path()))
            .args(arguments)
            .output()
            .expect("podman runs");

        assert!(
            told.status.success(),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&told.stderr)
        );
        String::from_utf8_lossy(&told.stdout).into_owned()
    }

    fn inspected(&self, name: &str) -> Value {
        let told: Value =
            serde_json::from_str(&self.remote(&["inspect", name])).expect("an answer in JSON");

        told[0].clone()
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = Self::podman_in(self.folder.path())
            .args(["rm", "--all", "--force", "--time=0"])
            .output();
        let _ = Command::new("/usr/bin/kill")
            .args(["--signal", "KILL", "--", &format!("-{}", self.service.id())])
            .status();
        let _ = self.service.wait();
        let _ = Self::podman_in(self.folder.path())
            .args(["unshare", "rm", "-rf"])
            .arg(self.folder.path().join("root"))
            .arg(self.folder.path().join("run"))
            .output();
        let _ = Self::podman_in(self.folder.path())
            .args(["system", "migrate"])
            .output();
        let _ = Command::new("/usr/bin/pkill")
            .args(["--signal", "KILL", "--full"])
            .arg(format!("{}/", self.folder.path().display()))
            .status();
    }
}

fn heard_until(receiver: &Receiver<Told<Heard>>, action: Action, name: &str) -> Event {
    loop {
        if let Told::Now(Heard::Happened(event)) = next(receiver)
            && event.action == action
            && event.name.as_deref() == Some(name)
        {
            return event;
        }
    }
}

const KEPT: [&str; 31] = [
    "/Config/Env",
    "/Config/Cmd",
    "/Config/Entrypoint",
    "/Config/Labels",
    "/Config/User",
    "/Config/WorkingDir",
    "/Config/Hostname",
    "/Config/StopSignal",
    "/Config/StopTimeout",
    "/Config/Healthcheck",
    "/HostConfig/Binds",
    "/HostConfig/PortBindings",
    "/HostConfig/Memory",
    "/HostConfig/NanoCpus",
    "/HostConfig/CpuShares",
    "/HostConfig/PidsLimit",
    "/HostConfig/RestartPolicy",
    "/HostConfig/CapAdd",
    "/HostConfig/CapDrop",
    "/HostConfig/Dns",
    "/HostConfig/ExtraHosts",
    "/HostConfig/GroupAdd",
    "/HostConfig/ReadonlyRootfs",
    "/HostConfig/SecurityOpt",
    "/HostConfig/ShmSize",
    "/HostConfig/Tmpfs",
    "/HostConfig/UsernsMode",
    "/HostConfig/NetworkMode",
    "/HostConfig/Devices",
    "/HostConfig/Ulimits",
    "/HostConfig/LogConfig/Type",
];

fn settled(told: Option<&Value>) -> Option<Value> {
    told.cloned().map(|mut told| {
        if let Value::Array(items) = &mut told {
            items.sort_by_key(Value::to_string);
        }

        told
    })
}

#[test]
#[ignore = "runs a Podman of its own, which loads an image from the net"]
fn a_podman_of_its_own_is_seen_and_steered() {
    if !Path::new(PODMAN).exists() {
        println!("no Podman is installed here");
        return;
    }

    let own = Own::begun();
    let client = Client::connect(own.socket()).expect("connected");

    assert_eq!(client.engine(), Engine::Podman);

    let (sender, happened) = channel();
    let _events = client.events(move |told| sender.send(told).is_ok());

    let (progress, pulled) = gathered(|told| client.pull(IMAGE, told));

    pulled.expect("fetched");

    assert!(progress.iter().any(|step| step.layer.is_some()));

    let images = client.images().expect("images");

    assert_eq!(images[0].tags, [IMAGE]);

    own.remote(&["network", "create", "--disable-dns", "front"]);
    own.remote(&["network", "create", "--disable-dns", "spare"]);
    own.remote(&["volume", "create", "named"]);
    own.remote(&[
        "create",
        "--name=web",
        "--label=com.docker.compose.project=shop",
        "--env=A=1",
        "--env=HOME=/tmp",
        "--publish=127.0.0.1:18431:80",
        "--volume=named:/data",
        "--volume=/var/lib/anon",
        "--memory=64m",
        "--cpus=0.5",
        "--cpu-shares=512",
        "--pids-limit=77",
        "--restart=on-failure:3",
        "--hostname=chosen",
        "--user=1000",
        "--workdir=/tmp",
        "--cap-add=NET_ADMIN",
        "--cap-drop=CHOWN",
        "--dns=10.9.9.9",
        "--add-host=other:10.9.9.8",
        "--group-add=100",
        "--read-only",
        "--security-opt=no-new-privileges",
        "--shm-size=32m",
        "--tmpfs=/scratch",
        "--stop-signal=SIGINT",
        "--stop-timeout=2",
        "--network=front",
        "--network-alias=shopfront",
        IMAGE,
        "sh",
        "-c",
        "trap 'exit 0' INT TERM; echo out; echo err >&2; sleep 600 & wait",
    ]);

    client.start("web").expect("started");

    assert!(matches!(
        client.start("web"),
        Err(Error::AlreadySo(Already::Running))
    ));

    heard_until(&happened, Action::Started, "web");

    let listed = client.containers().expect("listed");

    assert_eq!(listed[0].name, "web");
    assert_eq!(listed[0].state, State::Running);
    assert_eq!(
        listed[0]
            .compose
            .as_ref()
            .map(|compose| compose.project.as_str()),
        Some("shop")
    );

    let details = client.inspect("web").expect("looked at");

    assert_eq!(details.memory_limit, Some(64 * 1024 * 1024));

    let (lines, ended) = gathered(|told| client.logs("web", LogOptions::default(), told));

    ended.expect("the log");

    let mut said: Vec<(Said, &str)> = lines
        .iter()
        .map(|line| (line.said, line.text.as_str()))
        .collect();

    said.sort_by_key(|(_, text)| text.len());

    assert!(said.contains(&(Said::Out, "out")) && said.contains(&(Said::Error, "err")));
    assert!(lines.iter().all(|line| line.at.is_some()));

    let (sender, usage) = channel();
    let listening = client.usage("web", move |told| sender.send(told).is_ok());
    let Told::Now(first) = next(&usage) else {
        panic!("no numbers");
    };

    drop(listening);

    assert!(first.memory > 0);

    let shell = client.shell_of("web").expect("a shell");

    assert!(shell.ends_with("sh"), "{shell}");

    let session = client
        .run_inside("web", &["sh", "-c", "cat; exit 7"], None)
        .expect("begun");
    let mut typing = session.typing().expect("a way in");

    typing.types(b"through\n").expect("typed");
    typing.ends().expect("no more");

    let (pieces, ended) = gathered(|told| session.listen(told));

    ended.expect("to its end");

    assert_eq!(pieces[0], (Said::Out, b"through\n".to_vec()));

    until(|| typing.exit_code().expect("asked") == Some(7));

    let command = client.shell_command("web").expect("a command");
    let mut opened = Command::new(&command[0])
        .args(command[1..].iter().filter(|word| *word != "--tty"))
        .env_clear()
        .env("HOME", own.folder.path().join("home"))
        .env("XDG_RUNTIME_DIR", own.folder.path().join("rt"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the command runs");

    opened
        .stdin
        .take()
        .expect("a way in")
        .write_all(b"echo inside\n")
        .expect("typed");

    let opened = opened.wait_with_output().expect("it ends");

    assert_eq!(String::from_utf8_lossy(&opened.stdout), "inside\n");

    client.pause("web").expect("paused");

    assert!(matches!(
        client.pause("web"),
        Err(Error::AlreadySo(Already::Paused))
    ));

    client.unpause("web").expect("going on");

    assert!(matches!(
        client.unpause("web"),
        Err(Error::AlreadySo(Already::NotPaused))
    ));
    assert!(matches!(
        client.remove("web", false, false),
        Err(Error::StillRunning)
    ));
    assert!(matches!(
        client.remove_image(IMAGE, false),
        Err(Error::InUse { .. })
    ));
    assert!(matches!(
        client.remove_volume("named", false),
        Err(Error::InUse { .. })
    ));
    assert!(matches!(
        client.remove_network("front"),
        Err(Error::InUse { .. })
    ));

    let before = own.inspected("web");
    let remade = client.remake("web").expect("made anew");
    let after = own.inspected("web");

    println!("warnings: {:?}", remade.warnings);

    assert_eq!(remade.old_left_as, None);
    assert_ne!(before["Id"], after["Id"]);
    assert_eq!(after["State"]["Status"], "running");

    let differing: Vec<String> = KEPT
        .iter()
        .filter(|path| settled(before.pointer(path)) != settled(after.pointer(path)))
        .map(|path| {
            format!(
                "{path}: {:?} became {:?}",
                before.pointer(path),
                after.pointer(path)
            )
        })
        .collect();

    assert!(differing.is_empty(), "{differing:#?}");

    let volumes = |told: &Value| -> Vec<(String, String)> {
        let mut volumes: Vec<(String, String)> = told["Mounts"]
            .as_array()
            .expect("mounts")
            .iter()
            .map(|mount| (mount["Destination"].to_string(), mount["Name"].to_string()))
            .collect();

        volumes.sort();
        volumes
    };

    assert_eq!(volumes(&before), volumes(&after));

    let aliases =
        |told: &Value| told["NetworkSettings"]["Networks"]["front"]["Aliases"].to_string();

    assert!(aliases(&after).contains("shopfront"), "{}", aliases(&after));

    client.stop("web", None).expect("stopped");

    assert!(matches!(
        client.stop("web", None),
        Err(Error::AlreadySo(Already::Stopped))
    ));
    assert!(matches!(
        client.kill("web", Signal::Kill),
        Err(Error::NotRunning)
    ));
    assert!(matches!(client.pause("web"), Err(Error::NotRunning)));

    heard_until(&happened, Action::Died, "web");

    let (_, stopped) = gathered(|told| client.usage("web", told));

    assert!(matches!(stopped, Err(Error::NotRunning)), "{stopped:?}");

    own.remote(&[
        "create",
        "--name=other",
        "--tty",
        "--log-driver=k8s-file",
        IMAGE,
        "sh",
        "-c",
        "echo tty; sleep 1",
    ]);
    client.start("other").expect("started");

    let follow = LogOptions {
        follow: true,
        ..LogOptions::default()
    };
    let (lines, ended) = gathered(|told| client.logs("other", follow, told));

    ended.expect("followed to its end");

    assert_eq!(lines[0].text, "tty");

    assert!(matches!(
        client.rename("other", "web"),
        Err(Error::NameTaken { .. })
    ));

    client.rename("other", "renamed").expect("renamed");

    assert!(matches!(
        client.inspect("other"),
        Err(Error::NoSuchContainer { .. })
    ));
    assert!(matches!(
        client.remove_volume("none", false),
        Err(Error::NoSuchVolume { .. })
    ));
    assert!(matches!(
        client.remove_network("none"),
        Err(Error::NoSuchNetwork { .. })
    ));
    assert!(matches!(
        client.remove_image("none", false),
        Err(Error::NoSuchImage { .. })
    ));

    own.remote(&["create", "--name=kept", "--userns=keep-id", IMAGE, "true"]);

    assert!(matches!(
        client.remake("kept"),
        Err(Error::WouldLose(Lost::UserMapping))
    ));

    client.remove("kept", false, false).expect("removed");

    let volumes_there = client.volumes().expect("volumes");

    assert!(volumes_there.iter().any(|volume| volume.name == "named"));
    assert!(
        client
            .networks()
            .expect("networks")
            .iter()
            .any(|network| network.name == "front")
    );

    until(|| client.inspect("renamed").expect("looked at").state == State::Exited);
    client.remove("web", false, false).expect("removed");
    heard_until(&happened, Action::Removed, "web");

    let reclaimable = client.reclaimable().expect("reckoned");

    println!("reclaimable: {reclaimable:?}");

    for rubbish in [
        Rubbish::StoppedContainers,
        Rubbish::UnusedNetworks,
        Rubbish::UnusedVolumes,
        Rubbish::BuildCache,
        Rubbish::DanglingImages,
    ] {
        let thrown = client.throw_away(rubbish).expect("thrown away");

        println!("{rubbish:?}: {thrown:?}");
    }

    assert!(client.containers().expect("listed").is_empty());
    assert!(client.volumes().expect("listed").is_empty());
    assert!(
        client
            .remove_image(IMAGE, false)
            .expect("removed")
            .iter()
            .any(|removed| matches!(removed, Untagged::Deleted(_)))
    );
}

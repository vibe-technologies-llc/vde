use std::{collections::BTreeMap, time::Duration};

use jiff::Timestamp;
use serde_json::Value;

use crate::{
    client::{Client, encoded},
    error::{About, Already, Error, Garbled},
    json::{self, Fields, clean},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Created,
    Running,
    Paused,
    Restarting,
    Stopping,
    Removing,
    Exited,
    Dead,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Starting,
    Healthy,
    Unhealthy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Hangup,
    Interrupt,
    Quit,
    Kill,
    User1,
    User2,
    Terminate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub address: Option<String>,
    pub inside: u16,
    pub outside: Option<u16>,
    pub protocol: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub kind: Option<String>,
    pub name: Option<String>,
    pub source: Option<String>,
    pub destination: String,
    pub writable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    pub address: Option<String>,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compose {
    pub project: String,
    pub service: Option<String>,
    pub number: Option<u32>,
    pub folder: Option<String>,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: Option<String>,
    pub image_id: Option<String>,
    pub command: Option<String>,
    pub created: Option<Timestamp>,
    pub state: State,
    pub status: Option<String>,
    pub ports: Vec<Port>,
    pub labels: BTreeMap<String, String>,
    pub compose: Option<Compose>,
    pub networks: Vec<Network>,
    pub mounts: Vec<Mount>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project<'a> {
    pub name: Option<&'a str>,
    pub containers: Vec<&'a Container>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Details {
    pub id: String,
    pub name: String,
    pub image: Option<String>,
    pub image_id: Option<String>,
    pub created: Option<Timestamp>,
    pub state: State,
    pub health: Option<Health>,
    pub exit_code: Option<i64>,
    pub out_of_memory: bool,
    pub started: Option<Timestamp>,
    pub finished: Option<Timestamp>,
    pub restarts: Option<u64>,
    pub command: Vec<String>,
    pub entry_point: Vec<String>,
    pub environment: Vec<String>,
    pub folder: Option<String>,
    pub user: Option<String>,
    pub has_terminal: bool,
    pub restart_policy: Option<String>,
    pub memory_limit: Option<u64>,
    pub privileged: bool,
    pub ports: Vec<Port>,
    pub mounts: Vec<Mount>,
    pub networks: Vec<Network>,
    pub labels: BTreeMap<String, String>,
    pub whole: String,
}

impl State {
    fn named(name: &str) -> Self {
        match name {
            "created" | "configured" | "initialized" => Self::Created,
            "running" => Self::Running,
            "paused" => Self::Paused,
            "restarting" => Self::Restarting,
            "stopping" => Self::Stopping,
            "removing" => Self::Removing,
            "exited" | "stopped" => Self::Exited,
            "dead" => Self::Dead,
            _ => Self::Unknown,
        }
    }

    pub fn is_up(self) -> bool {
        matches!(self, Self::Running | Self::Paused | Self::Restarting)
    }
}

impl Health {
    pub(crate) fn named(name: &str) -> Option<Self> {
        match name {
            "starting" => Some(Self::Starting),
            "healthy" => Some(Self::Healthy),
            "unhealthy" => Some(Self::Unhealthy),
            _ => None,
        }
    }
}

impl Signal {
    pub fn name(self) -> &'static str {
        match self {
            Self::Hangup => "SIGHUP",
            Self::Interrupt => "SIGINT",
            Self::Quit => "SIGQUIT",
            Self::Kill => "SIGKILL",
            Self::User1 => "SIGUSR1",
            Self::User2 => "SIGUSR2",
            Self::Terminate => "SIGTERM",
        }
    }
}

pub fn by_project(containers: &[Container]) -> Vec<Project<'_>> {
    let mut grouped: BTreeMap<Option<&str>, Vec<&Container>> = BTreeMap::new();

    for container in containers {
        let project = container
            .compose
            .as_ref()
            .map(|compose| compose.project.as_str());

        grouped.entry(project).or_default().push(container);
    }

    let loose = grouped.remove(&None);

    grouped
        .into_iter()
        .chain(loose.map(|containers| (None, containers)))
        .map(|(name, containers)| Project { name, containers })
        .collect()
}

fn compose(labels: &BTreeMap<String, String>) -> Option<Compose> {
    let told = |name: &str| {
        labels
            .get(&format!("com.docker.compose.{name}"))
            .or_else(|| labels.get(&format!("io.podman.compose.{name}")))
            .filter(|value| !value.is_empty())
            .cloned()
    };

    Some(Compose {
        project: told("project")?,
        service: told("service"),
        number: told("container-number").and_then(|number| number.parse().ok()),
        folder: told("project.working_dir"),
        files: told("project.config_files")
            .map(|files| files.split(',').map(str::to_owned).collect())
            .unwrap_or_default(),
    })
}

fn port(told: &Value, inside: &str, address: &str, outside: &str) -> Option<Port> {
    Some(Port {
        address: told.text(address),
        inside: u16::try_from(told.whole(inside)?).ok()?,
        outside: told
            .whole(outside)
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port > 0),
        protocol: told.text("Type").unwrap_or_else(|| "tcp".to_owned()),
    })
}

fn mounts(told: &Value) -> Vec<Mount> {
    told.items("Mounts")
        .iter()
        .filter_map(|mount| {
            Some(Mount {
                kind: mount.text("Type"),
                name: mount.text("Name"),
                source: mount.text("Source"),
                destination: mount.text("Destination")?,
                writable: mount.flag("RW").unwrap_or(true),
            })
        })
        .collect()
}

fn networks(told: &Value) -> Vec<Network> {
    told.at("NetworkSettings")
        .entries("Networks")
        .into_iter()
        .map(|(name, network)| Network {
            name,
            address: network.text("IPAddress"),
            aliases: network.texts("Aliases"),
        })
        .collect()
}

fn summary(told: &Value) -> Option<Container> {
    let id = told.text("Id")?;
    let labels = told.labels("Labels");
    let name = told
        .texts("Names")
        .first()
        .map(|name| name.trim_start_matches('/').to_owned())
        .unwrap_or_else(|| id.chars().take(12).collect());

    Some(Container {
        name,
        image: told.text("Image"),
        image_id: told.text("ImageID"),
        command: told.text("Command"),
        created: told
            .signed("Created")
            .and_then(|seconds| Timestamp::from_second(seconds).ok()),
        state: State::named(&told.text("State").unwrap_or_default()),
        status: told.text("Status"),
        ports: told
            .items("Ports")
            .iter()
            .filter_map(|told| port(told, "PrivatePort", "IP", "PublicPort"))
            .collect(),
        compose: compose(&labels),
        networks: networks(told),
        mounts: mounts(told),
        labels,
        id,
    })
}

fn moment(told: &Value, name: &str) -> Option<Timestamp> {
    told.text(name)
        .and_then(|text| text.parse::<Timestamp>().ok())
        .filter(|moment| moment.as_second() > 0)
}

fn words(told: &Value, name: &str) -> Vec<String> {
    match told.at(name) {
        Value::String(word) => vec![clean(word)],
        _ => told.texts(name),
    }
}

fn bound_ports(host: &Value) -> Vec<Port> {
    host.entries("PortBindings")
        .into_iter()
        .flat_map(|(key, bindings)| {
            let (inside, protocol) = key.split_once('/').unwrap_or((&key, "tcp"));
            let inside = inside.parse::<u16>().ok();
            let protocol = protocol.to_owned();

            bindings
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |binding| {
                    Some(Port {
                        address: binding.text("HostIp"),
                        inside: inside?,
                        outside: binding.text("HostPort").and_then(|port| port.parse().ok()),
                        protocol: protocol.clone(),
                    })
                })
        })
        .collect()
}

fn details(told: &Value) -> Result<Details, Error> {
    let id = told
        .text("Id")
        .ok_or(Error::NotUnderstood(Garbled::Shape))?;
    let (config, host, state) = (told.at("Config"), told.at("HostConfig"), told.at("State"));
    let whole = serde_json::to_string_pretty(told)
        .map_err(|_| Error::NotUnderstood(Garbled::Json))?
        .chars()
        .filter(|letter| *letter == '\n' || json::is_shown(*letter))
        .collect();

    Ok(Details {
        name: told
            .text("Name")
            .map(|name| name.trim_start_matches('/').to_owned())
            .unwrap_or_default(),
        image: config.text("Image"),
        image_id: told.text("Image"),
        created: moment(told, "Created"),
        state: State::named(&state.text("Status").unwrap_or_default()),
        health: state
            .at("Health")
            .text("Status")
            .and_then(|name| Health::named(&name)),
        exit_code: state.signed("ExitCode"),
        out_of_memory: state.flag("OOMKilled").unwrap_or(false),
        started: moment(state, "StartedAt"),
        finished: moment(state, "FinishedAt"),
        restarts: told.whole("RestartCount"),
        command: words(config, "Cmd"),
        entry_point: words(config, "Entrypoint"),
        environment: config.texts("Env"),
        folder: config.text("WorkingDir"),
        user: config.text("User"),
        has_terminal: config.flag("Tty").unwrap_or(false),
        restart_policy: host.at("RestartPolicy").text("Name"),
        memory_limit: host.whole("Memory").filter(|limit| *limit > 0),
        privileged: host.flag("Privileged").unwrap_or(false),
        ports: bound_ports(host),
        mounts: mounts(told),
        networks: networks(told),
        labels: config.labels("Labels"),
        whole,
        id,
    })
}

impl Client {
    pub fn containers(&self) -> Result<Vec<Container>, Error> {
        let told = self.json("/containers/json?all=true", &About::Nothing)?;

        Ok(json::listed(&told)?.iter().filter_map(summary).collect())
    }

    pub fn inspect(&self, container: &str) -> Result<Details, Error> {
        details(&self.inspected(container)?)
    }

    pub(crate) fn inspected(&self, container: &str) -> Result<Value, Error> {
        self.json(
            &format!("/containers/{}/json", encoded(container)),
            &About::Container(container.to_owned()),
        )
    }

    fn told_to(
        &self,
        container: &str,
        what: &str,
        wait: Duration,
        unchanged: Already,
    ) -> Result<(), Error> {
        let path = format!("/containers/{}/{what}", encoded(container));
        let patience = self.patience().answer.saturating_add(wait);
        let about = About::Container(container.to_owned());

        match self.done("POST", &path, patience, &about)? {
            304 => Err(Error::AlreadySo(unchanged)),
            _ => Ok(()),
        }
    }

    pub fn start(&self, container: &str) -> Result<(), Error> {
        self.told_to(container, "start", Duration::ZERO, Already::Running)
    }

    pub fn stop(&self, container: &str, grace: Option<Duration>) -> Result<(), Error> {
        let what = match grace {
            Some(grace) => format!("stop?t={}", grace.as_secs()),
            None => "stop".to_owned(),
        };
        let wait = grace.unwrap_or(self.patience().long_work);

        self.told_to(container, &what, wait, Already::Stopped)
    }

    pub fn restart(&self, container: &str, grace: Option<Duration>) -> Result<(), Error> {
        let what = match grace {
            Some(grace) => format!("restart?t={}", grace.as_secs()),
            None => "restart".to_owned(),
        };
        let wait = grace.unwrap_or(self.patience().long_work);

        self.told_to(container, &what, wait, Already::Running)
    }

    pub fn pause(&self, container: &str) -> Result<(), Error> {
        self.told_to(container, "pause", Duration::ZERO, Already::Paused)
    }

    pub fn unpause(&self, container: &str) -> Result<(), Error> {
        self.told_to(container, "unpause", Duration::ZERO, Already::NotPaused)
    }

    pub fn kill(&self, container: &str, signal: Signal) -> Result<(), Error> {
        let what = format!("kill?signal={}", signal.name());

        self.told_to(container, &what, Duration::ZERO, Already::Stopped)
    }

    pub fn rename(&self, container: &str, name: &str) -> Result<(), Error> {
        let path = format!(
            "/containers/{}/rename?name={}",
            encoded(container),
            encoded(name)
        );
        let about = About::Renaming {
            container: container.to_owned(),
            to: name.to_owned(),
        };

        self.done("POST", &path, self.patience().answer, &about)?;

        Ok(())
    }

    pub fn remove(&self, container: &str, force: bool, own_volumes: bool) -> Result<(), Error> {
        let path = format!(
            "/containers/{}?force={force}&v={own_volumes}",
            encoded(container)
        );
        let about = About::Container(container.to_owned());

        self.done("DELETE", &path, self.patience().long_work, &about)?;

        Ok(())
    }
}

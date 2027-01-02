use serde_json::{Map, Value, json};

use crate::{
    client::{ApiVersion, Client, Engine, encoded, encoded_reference},
    error::{About, Already, Error, Garbled, Lost},
    json::Fields,
};

const MANY_NETWORKS_AT_ONCE: ApiVersion = ApiVersion {
    major: 1,
    minor: 44,
};
const PODMAN_STOP_SIGNALS: [&str; 2] = ["15", "SIGTERM"];
const PODMAN_STOP_TIMEOUT: u64 = 10;
const PODMAN_ANNOTATIONS: [&str; 2] = ["io.container.manager", "io.podman."];
const PODMAN_ANNOTATIONS_OF_IMAGES: [&str; 2] =
    ["org.opencontainers.image.", "org.systemd.property."];
const ANONYMOUS_NAME: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub body: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remade {
    pub id: String,
    pub warnings: Vec<String>,
    pub old_left_as: Option<String>,
}

fn object(value: &Value) -> Map<String, Value> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn word<'a>(value: &'a Value, name: &str) -> &'a str {
    value.at(name).as_str().unwrap_or_default()
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    }
}

fn drop_if_inherited(config: &mut Map<String, Value>, image: &Value, name: &str) {
    let Some(held) = config.get(name) else {
        return;
    };

    if held == image.at(name) || (is_empty(held) && is_empty(image.at(name))) {
        config.remove(name);
    }
}

fn runs_under_podman(host: &Value) -> bool {
    host.at("Annotations").at("io.container.manager").as_str() == Some("libpod")
}

fn own_environment(config: &Value, image: &Value, podman: bool) -> Vec<Value> {
    let inherited = strings(image.at("Env"));
    let host_name = format!("HOSTNAME={}", word(config, "Hostname"));

    strings(config.at("Env"))
        .into_iter()
        .filter(|entry| !inherited.contains(entry))
        .filter(|entry| {
            !podman
                || !(*entry == "container=podman"
                    || *entry == "HOME=/root"
                    || *entry == "HOME=/"
                    || *entry == host_name)
        })
        .map(Value::from)
        .collect()
}

fn own_config(container: &Value, image: &Value, podman: bool) -> Map<String, Value> {
    let told = container.at("Config");
    let mut config = object(told);
    let short: String = word(container, "Id").chars().take(12).collect();

    let environment = own_environment(told, image, podman);

    config.insert("Env".to_owned(), Value::Array(environment));

    if word(told, "Hostname") == short {
        config.remove("Hostname");
    }

    if config.get("Entrypoint").is_some_and(is_empty) {
        config.remove("Entrypoint");
    }

    drop_if_inherited(&mut config, image, "Entrypoint");

    if !config.contains_key("Entrypoint") {
        drop_if_inherited(&mut config, image, "Cmd");
    }

    for name in ["WorkingDir", "User", "StopSignal", "Healthcheck", "Shell"] {
        drop_if_inherited(&mut config, image, name);
    }

    if podman {
        let signal = word(told, "StopSignal");

        if image.at("StopSignal").is_null() && PODMAN_STOP_SIGNALS.contains(&signal) {
            config.remove("StopSignal");
        }

        if told.at("StopTimeout").as_u64() == Some(PODMAN_STOP_TIMEOUT) {
            config.remove("StopTimeout");
        }

        if image
            .at("WorkingDir")
            .as_str()
            .unwrap_or_default()
            .is_empty()
            && word(told, "WorkingDir") == "/"
        {
            config.remove("WorkingDir");
        }
    }

    if let Some(Value::Object(labels)) = config.get_mut("Labels") {
        labels.retain(|key, value| image.at("Labels").get(key) != Some(value));
    }

    for name in ["ExposedPorts", "Volumes"] {
        if let Some(Value::Object(held)) = config.get_mut(name) {
            held.retain(|key, _| image.at(name).get(key).is_none());
        }
    }

    config
}

fn is_anonymous(name: &str) -> bool {
    name.len() == ANONYMOUS_NAME && name.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn kept_volumes(container: &Value, host: &Map<String, Value>) -> Vec<Value> {
    let mut taken: Vec<&str> = strings(host.get("Binds").unwrap_or(&Value::Null))
        .into_iter()
        .filter_map(|bind| bind.split(':').nth(1))
        .collect();

    if let Some(Value::Array(mounts)) = host.get("Mounts") {
        taken.extend(mounts.iter().map(|mount| word(mount, "Target")));
    }

    if let Some(Value::Object(tmpfs)) = host.get("Tmpfs") {
        taken.extend(tmpfs.keys().map(String::as_str));
    }

    container
        .items("Mounts")
        .iter()
        .filter(|mount| word(mount, "Type") == "volume")
        .filter(|mount| is_anonymous(word(mount, "Name")))
        .filter(|mount| !taken.contains(&word(mount, "Destination")))
        .map(|mount| {
            let access = if mount.flag("RW") == Some(false) {
                ":ro"
            } else {
                ""
            };

            Value::from(format!(
                "{}:{}{access}",
                word(mount, "Name"),
                word(mount, "Destination")
            ))
        })
        .collect()
}

fn link(told: &str) -> String {
    match told.split_once(':') {
        Some((other, alias)) => format!(
            "{}:{}",
            other.trim_start_matches('/'),
            alias.rsplit('/').next().unwrap_or(alias)
        ),
        None => told.to_owned(),
    }
}

fn own_host(container: &Value, podman: bool) -> Map<String, Value> {
    let told = container.at("HostConfig");
    let mut host = object(told);

    if podman {
        if let Some(Value::Object(annotations)) = host.get_mut("Annotations") {
            annotations.retain(|key, _| {
                !PODMAN_ANNOTATIONS
                    .iter()
                    .chain(&PODMAN_ANNOTATIONS_OF_IMAGES)
                    .any(|ours| key.starts_with(ours))
            });
        }

        let log = told.at("LogConfig");

        if word(log, "Type") == "journald" && is_empty(log.at("Config")) {
            host.remove("LogConfig");
        }
    }

    if host
        .get("NanoCpus")
        .and_then(Value::as_u64)
        .is_some_and(|cpus| cpus > 0)
    {
        host.remove("CpuPeriod");
        host.remove("CpuQuota");
    }

    if let Some(links) = host.get("Links") {
        let links = strings(links)
            .into_iter()
            .map(link)
            .map(Value::from)
            .collect();

        host.insert("Links".to_owned(), Value::Array(links));
    }

    let kept = kept_volumes(container, &host);

    if !kept.is_empty() {
        let mut binds: Vec<Value> = host
            .get("Binds")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        binds.extend(kept);
        host.insert("Binds".to_owned(), Value::Array(binds));
    }

    host
}

fn endpoints(container: &Value) -> Map<String, Value> {
    let short: String = word(container, "Id").chars().take(12).collect();
    let pinned = !word(container.at("Config"), "MacAddress").is_empty();

    container
        .at("NetworkSettings")
        .at("Networks")
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, told)| {
            let mut endpoint = Map::new();

            for field in ["IPAMConfig", "Links", "DriverOpts"] {
                if !is_empty(told.at(field)) {
                    endpoint.insert(field.to_owned(), told.at(field).clone());
                }
            }

            let aliases: Vec<Value> = strings(told.at("Aliases"))
                .into_iter()
                .filter(|alias| *alias != short)
                .map(Value::from)
                .collect();

            if !aliases.is_empty() {
                endpoint.insert("Aliases".to_owned(), Value::Array(aliases));
            }

            if told
                .signed("GwPriority")
                .is_some_and(|priority| priority != 0)
            {
                endpoint.insert("GwPriority".to_owned(), told.at("GwPriority").clone());
            }

            if pinned && !word(told, "MacAddress").is_empty() {
                endpoint.insert("MacAddress".to_owned(), told.at("MacAddress").clone());
            }

            (name.clone(), Value::Object(endpoint))
        })
        .collect()
}

pub fn remade(container: &Value, image: &Value) -> Result<Recipe, Garbled> {
    let told = container.at("Config");

    if word(told, "Image").is_empty() || word(container, "Id").is_empty() {
        return Err(Garbled::Shape);
    }

    let image = image.at("Config");
    let podman = runs_under_podman(container.at("HostConfig"));

    let mut body = own_config(container, image, podman);
    let host = own_host(container, podman);
    let mode = host
        .get("NetworkMode")
        .and_then(Value::as_str)
        .unwrap_or_default();

    if let Some(Value::Object(volumes)) = body.get_mut("Volumes") {
        for bind in strings(host.get("Binds").unwrap_or(&Value::Null)) {
            if let Some(destination) = bind.split(':').nth(1) {
                volumes.remove(destination);
            }
        }
    }

    let shares_another = mode.starts_with("container:");
    let has_networks = !(shares_another || mode == "host" || mode == "none");

    if shares_another {
        for name in ["Hostname", "Domainname", "ExposedPorts", "MacAddress"] {
            body.remove(name);
        }
    }

    if has_networks {
        body.insert(
            "NetworkingConfig".to_owned(),
            json!({ "EndpointsConfig": endpoints(container) }),
        );
    }

    body.insert("HostConfig".to_owned(), Value::Object(host));

    Ok(Recipe {
        body: Value::Object(body),
    })
}

fn split_networks(body: &mut Value) -> Vec<(String, Value)> {
    let Some(Value::Object(endpoints)) = body
        .get_mut("NetworkingConfig")
        .and_then(|config| config.get_mut("EndpointsConfig"))
    else {
        return Vec::new();
    };

    let mode = endpoints.keys().next().cloned();
    let later: Vec<String> = endpoints
        .keys()
        .filter(|name| Some(*name) != mode.as_ref())
        .cloned()
        .collect();

    later
        .into_iter()
        .filter_map(|name| endpoints.remove(&name).map(|endpoint| (name, endpoint)))
        .collect()
}

impl Client {
    fn create(
        &self,
        name: &str,
        image: &str,
        mut body: Value,
    ) -> Result<(String, Vec<String>), Error> {
        let later = if self.version() < MANY_NETWORKS_AT_ONCE {
            split_networks(&mut body)
        } else {
            Vec::new()
        };
        let about = About::Creating {
            image: image.to_owned(),
            name: name.to_owned(),
        };
        let told = self.answered(
            "POST",
            &format!("/containers/create?name={}", encoded(name)),
            Some(&body),
            self.patience().long_work,
            &about,
        )?;

        let id = told
            .text("Id")
            .ok_or(Error::NotUnderstood(Garbled::Shape))?;
        let warnings = told.texts("Warnings");

        for (network, endpoint) in later {
            let connected = self.answered(
                "POST",
                &format!("/networks/{}/connect", encoded(&network)),
                Some(&json!({ "Container": id, "EndpointConfig": endpoint })),
                self.patience().answer,
                &About::Network(network.clone()),
            );

            if let Err(error) = connected {
                let _ = self.remove(&id, true, false);

                return Err(error);
            }
        }

        Ok((id, warnings))
    }

    fn refuse_what_would_be_lost(&self, container: &str) -> Result<(), Error> {
        if self.engine() != Engine::Podman {
            return Ok(());
        }

        let told = self.own_of_podman(
            &format!("/libpod/containers/{}/json", encoded(container)),
            &About::Container(container.to_owned()),
        )?;
        let mapping = told.at("HostConfig").at("IDMappings");

        if told.text("Pod").is_some() {
            Err(Error::WouldLose(Lost::Pod))
        } else if !mapping.items("UidMap").is_empty() || !mapping.items("GidMap").is_empty() {
            Err(Error::WouldLose(Lost::UserMapping))
        } else if !told.at("Config").items("Secrets").is_empty() {
            Err(Error::WouldLose(Lost::Secrets))
        } else {
            Ok(())
        }
    }

    pub fn remake(&self, container: &str) -> Result<Remade, Error> {
        let told = self.inspected(container)?;

        self.refuse_what_would_be_lost(container)?;

        let old_image = word(&told, "Image").to_owned();
        let image = self.json(
            &format!("/images/{}/json", encoded_reference(&old_image)),
            &About::Image(old_image),
        )?;
        let recipe = remade(&told, &image).map_err(Error::NotUnderstood)?;

        let id = word(&told, "Id").to_owned();
        let name = word(&told, "Name").trim_start_matches('/').to_owned();
        let wanted = word(told.at("Config"), "Image").to_owned();
        let state = told.at("State");
        let was_running = state.flag("Running") == Some(true);
        let was_paused = state.flag("Paused") == Some(true);
        let short: String = id.chars().take(12).collect();
        let aside = format!("{name}-before-{short}");

        self.rename(&id, &aside)?;

        let begun = self
            .create(&name, &wanted, recipe.body)
            .and_then(|(new, warnings)| {
                let brought_up = if was_running {
                    self.brought_up(&id, &new, was_paused)
                } else {
                    Ok(())
                };

                match brought_up {
                    Ok(()) => Ok((new, warnings)),

                    Err(error) => {
                        let _ = self.remove(&new, true, false);

                        Err(error)
                    }
                }
            });

        match begun {
            Ok((new, mut warnings)) => {
                let old_left_as = match self.remove(&id, true, false) {
                    Ok(()) | Err(Error::NoSuchContainer { .. }) => None,

                    Err(error) => {
                        warnings.push(error.to_string());
                        Some(aside)
                    }
                };

                Ok(Remade {
                    id: new,
                    warnings,
                    old_left_as,
                })
            }

            Err(why) => {
                let renamed_back = self.rename(&id, &name);

                if was_running {
                    let _ = self.start(&id);
                }

                if was_paused {
                    let _ = self.pause(&id);
                }

                Err(Error::NotRemade {
                    why: Box::new(why),
                    left_as: renamed_back.is_err().then_some(aside),
                })
            }
        }
    }

    fn brought_up(&self, old: &str, new: &str, paused: bool) -> Result<(), Error> {
        if paused {
            self.unpause(old)?;
        }

        match self.stop(old, None) {
            Ok(()) | Err(Error::AlreadySo(Already::Stopped)) => {}
            Err(error) => return Err(error),
        }

        self.start(new)?;

        if paused {
            self.pause(new)?;
        }

        Ok(())
    }
}

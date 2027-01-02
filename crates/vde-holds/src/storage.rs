use std::collections::BTreeMap;

use jiff::Timestamp;
use serde_json::Value;

use crate::{
    client::{Client, encoded},
    error::{About, Error},
    json::{self, Fields},
};

const PREDEFINED: [&str; 4] = ["bridge", "host", "none", "podman"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub name: String,
    pub driver: Option<String>,
    pub folder: Option<String>,
    pub created: Option<Timestamp>,
    pub labels: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub id: String,
    pub name: String,
    pub driver: Option<String>,
    pub internal: bool,
    pub subnets: Vec<String>,
    pub labels: BTreeMap<String, String>,
    pub predefined: bool,
}

fn volume(told: &Value) -> Option<Volume> {
    Some(Volume {
        name: told.text("Name")?,
        driver: told.text("Driver"),
        folder: told.text("Mountpoint"),
        created: told
            .text("CreatedAt")
            .and_then(|created| created.parse().ok()),
        labels: told.labels("Labels"),
    })
}

fn network(told: &Value) -> Option<Network> {
    let name = told.text("Name")?;

    Some(Network {
        id: told.text("Id")?,
        driver: told.text("Driver"),
        internal: told.flag("Internal").unwrap_or(false),
        subnets: told
            .at("IPAM")
            .items("Config")
            .iter()
            .filter_map(|config| config.text("Subnet"))
            .collect(),
        labels: told.labels("Labels"),
        predefined: PREDEFINED.contains(&name.as_str()),
        name,
    })
}

impl Client {
    pub fn volumes(&self) -> Result<Vec<Volume>, Error> {
        let told = self.json("/volumes", &About::Nothing)?;

        Ok(json::listed(told.at("Volumes"))?
            .iter()
            .filter_map(volume)
            .collect())
    }

    pub fn remove_volume(&self, name: &str, force: bool) -> Result<(), Error> {
        let path = format!("/volumes/{}?force={force}", encoded(name));
        let about = About::Volume(name.to_owned());

        self.done("DELETE", &path, self.patience().long_work, &about)?;

        Ok(())
    }

    pub fn networks(&self) -> Result<Vec<Network>, Error> {
        let told = self.json("/networks", &About::Nothing)?;

        Ok(json::listed(&told)?.iter().filter_map(network).collect())
    }

    pub fn remove_network(&self, network: &str) -> Result<(), Error> {
        let path = format!("/networks/{}", encoded(network));
        let about = About::Network(network.to_owned());

        self.done("DELETE", &path, self.patience().answer, &about)?;

        Ok(())
    }
}

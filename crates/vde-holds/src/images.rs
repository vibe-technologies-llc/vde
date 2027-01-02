use std::collections::BTreeMap;

use jiff::Timestamp;
use serde_json::Value;

use crate::{
    client::{Client, encoded, encoded_reference},
    error::{About, Error},
    json::{self, Fields},
    listening::{Listening, Told},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub id: String,
    pub tags: Vec<String>,
    pub created: Option<Timestamp>,
    pub size: u64,
    pub shared: Option<u64>,
    pub containers: Option<u64>,
    pub labels: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub layer: Option<String>,
    pub status: String,
    pub current: Option<u64>,
    pub total: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Untagged {
    Name(String),
    Deleted(String),
}

impl Image {
    pub fn is_dangling(&self) -> bool {
        self.tags.is_empty()
    }
}

pub(crate) fn image(told: &Value) -> Option<Image> {
    Some(Image {
        id: told.text("Id")?,
        tags: told
            .texts("RepoTags")
            .into_iter()
            .filter(|tag| tag != "<none>:<none>")
            .collect(),
        created: told
            .signed("Created")
            .and_then(|seconds| Timestamp::from_second(seconds).ok()),
        size: told.whole("Size").unwrap_or(0),
        shared: told.whole("SharedSize"),
        containers: told.whole("Containers"),
        labels: told.labels("Labels"),
    })
}

fn pulled_from(reference: &str) -> String {
    if reference.contains('@') {
        return format!("fromImage={}", encoded(reference));
    }

    let last = reference.rsplit('/').next().unwrap_or(reference);
    let (name, tag) = match last.split_once(':') {
        Some((_, tag)) => (&reference[..reference.len() - tag.len() - 1], tag),
        None => (reference, "latest"),
    };

    format!("fromImage={}&tag={}", encoded(name), encoded(tag))
}

fn progress(line: &[u8]) -> Result<Option<Progress>, Error> {
    let told = json::parsed(line).map_err(|_| Error::CutOff)?;
    let failed = told
        .at("errorDetail")
        .text("message")
        .or_else(|| told.text("error"));

    if let Some(said) = failed {
        return Err(Error::PullFailed { said });
    }

    let detail = told.at("progressDetail");

    Ok(told.text("status").map(|status| Progress {
        layer: told.text("id"),
        status,
        current: detail.whole("current"),
        total: detail.whole("total").filter(|total| *total > 0),
    }))
}

impl Client {
    pub fn images(&self) -> Result<Vec<Image>, Error> {
        let told = self.json("/images/json", &About::Nothing)?;

        Ok(json::listed(&told)?.iter().filter_map(image).collect())
    }

    pub fn pull(
        &self,
        reference: &str,
        told: impl FnMut(Told<Progress>) -> bool + Send + 'static,
    ) -> Listening {
        let client = self.clone();
        let reference = reference.to_owned();

        Listening::telling(told, move |ear, tell| {
            let path = format!("/images/create?{}", pulled_from(&reference));
            let about = About::Image(reference.clone());

            let Some(answer) = client.streamed(ear, "POST", &path, &about)? else {
                return Ok(());
            };

            answer.each_line(|line| {
                let Some(progress) = progress(line)? else {
                    return Ok(true);
                };

                Ok(tell(progress))
            })
        })
    }

    pub fn remove_image(&self, reference: &str, force: bool) -> Result<Vec<Untagged>, Error> {
        let path = format!("/images/{}?force={force}", encoded_reference(reference));
        let about = About::Image(reference.to_owned());

        let told = self.answered("DELETE", &path, None, self.patience().long_work, &about)?;

        Ok(json::listed(&told)?
            .iter()
            .filter_map(|entry| {
                entry
                    .text("Untagged")
                    .map(Untagged::Name)
                    .or_else(|| entry.text("Deleted").map(Untagged::Deleted))
            })
            .collect())
    }
}

use std::collections::BTreeSet;

use serde_json::Value;

use crate::{
    client::{ApiVersion, Client, encoded},
    error::{About, Error},
    images::{self, Image},
    json::Fields,
};

const ONLY_ANONYMOUS_VOLUMES_BY_DEFAULT: ApiVersion = ApiVersion {
    major: 1,
    minor: 42,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rubbish {
    StoppedContainers,
    DanglingImages,
    UnusedImages,
    UnusedVolumes,
    UnusedNetworks,
    BuildCache,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Amount {
    pub count: usize,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Thrown {
    pub items: Vec<String>,
    pub freed: u64,
}

impl Amount {
    fn of(sizes: impl Iterator<Item = u64>) -> Self {
        sizes.fold(Self::default(), |sum, size| Self {
            count: sum.count + 1,
            bytes: sum.bytes.saturating_add(size),
        })
    }
}

fn size_of(told: &Value, name: &str) -> u64 {
    told.whole(name).unwrap_or(0)
}

fn own_size(image: &Image) -> u64 {
    image.size.saturating_sub(image.shared.unwrap_or(0))
}

fn unused_images(told: &Value, dangling_only: bool) -> Amount {
    Amount::of(
        told.items("Images")
            .iter()
            .filter_map(images::image)
            .filter(|image| image.containers == Some(0))
            .filter(|image| !dangling_only || image.is_dangling())
            .map(|image| own_size(&image)),
    )
}

impl Client {
    pub fn reclaimable(&self) -> Result<Vec<(Rubbish, Amount)>, Error> {
        let told = self.slow_json("/system/df", &About::Nothing)?;
        let stopped = Amount::of(
            told.items("Containers")
                .iter()
                .filter(|container| {
                    !matches!(
                        container.text("State").as_deref(),
                        Some("running" | "paused" | "restarting")
                    )
                })
                .map(|container| size_of(container, "SizeRw")),
        );
        let volumes = Amount::of(
            told.items("Volumes")
                .iter()
                .filter(|volume| volume.at("UsageData").signed("RefCount") == Some(0))
                .map(|volume| size_of(volume.at("UsageData"), "Size")),
        );
        let cache = Amount::of(
            told.items("BuildCache")
                .iter()
                .filter(|entry| entry.flag("InUse") != Some(true))
                .map(|entry| size_of(entry, "Size")),
        );

        let used: BTreeSet<String> = self
            .containers()?
            .into_iter()
            .flat_map(|container| container.networks)
            .map(|network| network.name)
            .collect();
        let networks = Amount::of(
            self.networks()?
                .iter()
                .filter(|network| !network.predefined && !used.contains(&network.name))
                .map(|_| 0),
        );

        Ok(vec![
            (Rubbish::StoppedContainers, stopped),
            (Rubbish::DanglingImages, unused_images(&told, true)),
            (Rubbish::UnusedImages, unused_images(&told, false)),
            (Rubbish::UnusedVolumes, volumes),
            (Rubbish::UnusedNetworks, networks),
            (Rubbish::BuildCache, cache),
        ])
    }

    pub fn throw_away(&self, rubbish: Rubbish) -> Result<Thrown, Error> {
        let filtered = |path: &str, filter: &str| format!("{path}?filters={}", encoded(filter));
        let (path, listed) = match rubbish {
            Rubbish::StoppedContainers => ("/containers/prune".to_owned(), "ContainersDeleted"),
            Rubbish::DanglingImages => ("/images/prune".to_owned(), "ImagesDeleted"),
            Rubbish::UnusedImages => (
                filtered("/images/prune", r#"{"dangling":["false"]}"#),
                "ImagesDeleted",
            ),

            Rubbish::UnusedVolumes if self.version() < ONLY_ANONYMOUS_VOLUMES_BY_DEFAULT => {
                ("/volumes/prune".to_owned(), "VolumesDeleted")
            }

            Rubbish::UnusedVolumes => (
                filtered("/volumes/prune", r#"{"all":["true"]}"#),
                "VolumesDeleted",
            ),
            Rubbish::UnusedNetworks => ("/networks/prune".to_owned(), "NetworksDeleted"),
            Rubbish::BuildCache => ("/build/prune".to_owned(), "CachesDeleted"),
        };

        let patience = self.patience().long_work;
        let told = match self.answered("POST", &path, None, patience, &About::Nothing) {
            Err(Error::Refused { status: 404, .. }) if rubbish == Rubbish::BuildCache => {
                return Ok(Thrown::default());
            }

            told => told?,
        };

        Ok(Thrown {
            items: told
                .items(listed)
                .iter()
                .filter_map(|item| {
                    item.as_str()
                        .map(crate::json::clean)
                        .or_else(|| item.text("Deleted"))
                        .or_else(|| item.text("Untagged"))
                })
                .collect(),
            freed: size_of(&told, "SpaceReclaimed"),
        })
    }
}

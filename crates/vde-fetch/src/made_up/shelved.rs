use std::{env, fs, path::PathBuf, process, sync::Arc};

use vde_core::Secret;
use vde_services::{Asked, InMemory, Keys, Services, Shelf, listed};

use crate::{
    app::{FetchApp, Message},
    providers::{Places, trade},
};

pub struct Shelved {
    folder: PathBuf,
    places: Places,
}

impl Shelved {
    pub fn empty(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-fetch-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);

        Self {
            places: Places {
                shelf: Shelf::at(folder.clone()),
                keys: Keys::in_a("vde-pictures", Arc::new(InMemory::default())),
            },
            folder,
        }
    }

    pub fn with_three(name: &str) -> Self {
        let shelved = Self::empty(name);
        let Places { shelf, keys } = &shelved.places;
        let hosts = |host: &str| [format!("api.{host}")];

        for (id, name, host) in [
            ("atoll", "Atoll", "atoll.example"),
            ("reef", "Reef and shallows", "reef.example"),
        ] {
            shelf.keeps(id, &named(name, host)).unwrap();
        }

        shelf
            .keeps("old", "name = \"Old harbour\"\nerror = \n")
            .unwrap();
        shelf.turns("reef", false).unwrap();
        keys.keeps(
            "Atoll".to_owned(),
            ("atoll", "key", &hosts("atoll.example")),
            &Secret::of("tern-4711-gull"),
        )
        .unwrap();
        shelved
    }

    pub fn stands_in(&self, app: &mut FetchApp) {
        app.services = Some(Services::of(trade(self.places.clone())));
    }

    pub fn told(&self) -> Message {
        Message::Providers(Asked::Listed(listed(&trade(self.places.clone()))))
    }
}

impl Drop for Shelved {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn named(name: &str, host: &str) -> String {
    include_str!("../providers/example.toml")
        .replace("My provider", name)
        .replace("example.com", host)
}

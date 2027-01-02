use vde_asking::{Uploader, Value, Values};

use crate::{Keys, OnTheShelf, Shelf};

#[derive(Clone, Debug)]
pub struct Uploaders {
    pub shelf: Shelf,
    pub keys: Keys,
}

#[derive(Clone, Debug)]
pub struct Usual {
    pub id: String,
    pub uploader: Uploader,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoKey {
    Missing { label: String },
    KeyringClosed,
}

impl Uploaders {
    pub fn of_the_person() -> Option<Self> {
        const SHELF: &str = "vde/uploaders";
        const APPLICATION: &str = "vde-uploader";

        Some(Self {
            shelf: Shelf::of_the_person(SHELF)?,
            keys: Keys::of_the_person(APPLICATION),
        })
    }

    pub fn usual(&self, wanted: Option<&str>) -> Option<Usual> {
        let chosen = wanted
            .and_then(|id| self.shelf.one(id))
            .as_ref()
            .and_then(usable);

        chosen.or_else(|| {
            self.shelf
                .all()
                .iter()
                .filter_map(usable)
                .min_by_key(|usual| usual.uploader.name.to_lowercase())
        })
    }

    pub fn secrets_of(&self, usual: &Usual) -> Result<Values, NoKey> {
        let hosts = usual.uploader.hosts();

        usual
            .uploader
            .secrets
            .iter()
            .map(|(name, label)| {
                let secret = self
                    .keys
                    .value(&usual.id, name, &hosts)
                    .map_err(|_| NoKey::KeyringClosed)?
                    .ok_or_else(|| NoKey::Missing {
                        label: label.clone(),
                    })?;

                Ok((name.clone(), Value::Secret(secret)))
            })
            .collect()
    }
}

fn usable(kept: &OnTheShelf) -> Option<Usual> {
    kept.is_on.then_some(())?;

    Some(Usual {
        id: kept.id.clone(),
        uploader: Uploader::read(&kept.text).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, sync::Arc};

    use vde_core::Secret;

    use super::{NoKey, Uploaders};
    use crate::{InMemory, Keys, Shelf};

    fn text(name: &str, host: &str) -> String {
        format!(
            "name = \"{name}\"\nsecrets.key = \"API key\"\n[upload]\nurl = \"https://{host}/\"\nraw = \"{{picture}}\"\nheaders.X-Key = \"{{key}}\"\nfinds.link = \"link\"\n"
        )
    }

    #[test]
    fn the_usual_uploader_is_the_chosen_one_or_the_first_that_can_be_used() {
        let folder = env::temp_dir().join("vde-uploaders-usual");
        let _ = fs::remove_dir_all(&folder);
        let uploaders = Uploaders {
            shelf: Shelf::at(folder.clone()),
            keys: Keys::in_a("vde-test", Arc::new(InMemory::default())),
        };
        let usual = |wanted| uploaders.usual(wanted).map(|usual| usual.id);

        assert_eq!(usual(None), None);

        for (id, name) in [("one", "Reef"), ("two", "Beach")] {
            uploaders
                .shelf
                .keeps(id, &text(name, "up.example"))
                .unwrap();
        }

        uploaders.shelf.keeps("bad", "name = \"A\"").unwrap();

        assert_eq!(usual(None).as_deref(), Some("two"));
        assert_eq!(usual(Some("one")).as_deref(), Some("one"));
        assert_eq!(usual(Some("bad")).as_deref(), Some("two"));

        uploaders.shelf.turns("two", false).unwrap();

        assert_eq!(usual(Some("two")).as_deref(), Some("one"));

        let one = uploaders.usual(None).unwrap();

        assert_eq!(
            uploaders.secrets_of(&one).unwrap_err(),
            NoKey::Missing {
                label: "API key".to_owned()
            }
        );

        uploaders
            .keys
            .keeps(
                "Reef".to_owned(),
                ("one", "key", &["up.example".to_owned()]),
                &Secret::of("gull"),
            )
            .unwrap();

        assert_eq!(
            uploaders
                .secrets_of(&one)
                .unwrap()
                .written("key")
                .as_deref(),
            Some("gull")
        );

        fs::remove_dir_all(folder).unwrap();
    }
}

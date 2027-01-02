use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use vde_asking::{Value, Values};
use vde_fetching::{Id, safe_name};

use crate::fetches::Why;

pub type Exact = BTreeMap<String, serde_json::Value>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Stage {
    #[default]
    Sends,
    Waits,
    GetsItsLinks,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Errand {
    pub id: u64,
    pub link: String,
    pub provider: String,
    pub provider_name: String,
    pub way: String,
    pub name: String,
    pub folder: PathBuf,
    pub begins_paused: bool,
    pub unwanted: Vec<(String, u64)>,
    pub stage: Stage,
    pub found: Exact,
    pub is_chosen: bool,
    pub began: u64,
    pub looks: u32,
    pub troubles: u32,
    pub size: Option<u64>,
    pub percent: Option<u8>,
    pub word: String,
    pub files: Vec<Offered>,
    pub are_several: bool,
    pub is_paused: bool,
    pub trouble: Option<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Offered {
    pub values: Exact,
    pub name: Option<String>,
    pub size: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Given {
    pub id: Id,
    pub link: String,
    pub provider: String,
    pub provider_name: String,
    pub way: String,
    pub values: Exact,
    pub since: u64,
}

impl Errand {
    pub fn why(&self) -> Option<Why> {
        self.trouble.as_ref().map(|(short, about)| Why {
            short: short.clone(),
            about: about.clone(),
        })
    }

    pub const fn is_asked_about(&self) -> bool {
        !self.is_paused && self.trouble.is_none()
    }

    pub fn lasts(&self) -> Duration {
        Duration::from_secs(now().saturating_sub(self.began))
    }

    pub fn is_wanted(&self, file: &Offered) -> bool {
        let last = |name: &str| {
            name.rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        let name = file.name.as_deref().map(last).unwrap_or_default();

        !self
            .unwanted
            .iter()
            .any(|(other, size)| *other == name && file.size.is_none_or(|known| known == *size))
    }

    pub fn place_of(&self, name: &str) -> (PathBuf, Option<String>) {
        let mut steps: Vec<String> = name.split(['/', '\\']).filter_map(safe_name).collect();
        let own = safe_name(&self.name);

        let last = steps.pop();

        if !self.are_several {
            return (self.folder.clone(), last);
        }

        if steps.first() == own.as_ref() && !steps.is_empty() {
            steps.remove(0);
        }

        let whole = own.map_or_else(|| self.folder.clone(), |own| self.folder.join(own));

        (
            steps.iter().fold(whole, |folder, step| folder.join(step)),
            last,
        )
    }
}

pub fn values_of(exact: &Exact) -> Values {
    exact
        .iter()
        .filter_map(|(name, value)| Some((name.clone(), Value::found(value)?)))
        .collect()
}

pub fn exact_of(values: &Values) -> Exact {
    values
        .iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value.in_json()?)))
        .collect()
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn name_of_a_file(link: &str) -> Option<String> {
    Some(Path::new(link).file_stem()?.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Errand, Offered};

    fn errand(are_several: bool) -> Errand {
        Errand {
            are_several,
            unwanted: vec![("b.txt".to_owned(), 7)],
            ..super::super::tests::errand("Atlas", Path::new("/home/ines/Downloads"))
        }
    }

    #[test]
    fn files_lie_in_a_folder_of_their_name_and_never_outside_of_it() {
        let place = |are_several, name: &str| {
            let (folder, name) = errand(are_several).place_of(name);

            folder.join(name.unwrap_or_default()).display().to_string()
        };

        assert_eq!(place(true, "a.txt"), "/home/ines/Downloads/Atlas/a.txt");
        assert_eq!(
            place(true, "/Atlas/maps/a.txt"),
            "/home/ines/Downloads/Atlas/maps/a.txt"
        );
        assert_eq!(place(false, "Atlas/a.txt"), "/home/ines/Downloads/a.txt");

        for out in ["../../x", "..\\..\\x", "/../x", "a/../../../x"] {
            let place = place(true, out);

            assert!(
                place.starts_with("/home/ines/Downloads/Atlas/") && !place.contains(".."),
                "{place}"
            );
        }
    }

    #[test]
    fn a_file_that_was_not_ticked_is_known_by_its_name_and_size() {
        let offered = |name: &str, size| Offered {
            name: Some(name.to_owned()),
            size,
            ..Offered::default()
        };
        let errand = errand(true);

        assert!(!errand.is_wanted(&offered("x/b.txt", Some(7))));
        assert!(!errand.is_wanted(&offered("b.txt", None)));
        assert!(errand.is_wanted(&offered("b.txt", Some(8))));
        assert!(errand.is_wanted(&offered("a.txt", Some(7))));
    }
}

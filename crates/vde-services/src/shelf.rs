use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use vde_programs::written_whole;

use crate::words;

const ON: &str = "toml";
const OFF: &str = "toml.off";
const MOST: usize = 200;
const LARGEST: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    folder: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnTheShelf {
    pub id: String,
    pub is_on: bool,
    pub text: String,
}

#[derive(Debug, thiserror::Error)]
pub enum NotKept {
    #[error("{}", words::not_written(path.display()))]
    NotWritten {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::too_many(limit))]
    TooMany { limit: usize },
    #[error("{}", words::is_gone())]
    Gone { id: String },
}

impl Shelf {
    pub const fn at(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn of_the_person(name: &str) -> Option<Self> {
        let absolute = |variable| {
            env::var_os(variable)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };

        absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".config")))
            .map(|folder| Self::at(folder.join(name)))
    }

    pub fn all(&self) -> Vec<OnTheShelf> {
        let mut all: Vec<OnTheShelf> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| read(&entry.path()))
            .take(MOST)
            .collect();

        all.sort_by(|one, other| (&one.id, !one.is_on).cmp(&(&other.id, !other.is_on)));
        all.dedup_by(|one, other| one.id == other.id);
        all
    }

    pub fn one(&self, id: &str) -> Option<OnTheShelf> {
        [ON, OFF]
            .into_iter()
            .find_map(|ending| read(&self.path_of(id, ending)?))
    }

    pub fn adds(&self, name: &str, text: &str) -> Result<String, NotKept> {
        let taken: Vec<String> = self.all().into_iter().map(|kept| kept.id).collect();

        if taken.len() >= MOST {
            return Err(NotKept::TooMany { limit: MOST });
        }

        let plain = plain_name(name);
        let id = std::iter::once(plain.clone())
            .chain((2_u32..).map(|number| format!("{plain}-{number}")))
            .find(|id| !taken.contains(id))
            .unwrap_or(plain);

        self.keeps(&id, text)?;
        Ok(id)
    }

    pub fn keeps(&self, id: &str, text: &str) -> Result<(), NotKept> {
        let gone = || NotKept::Gone { id: id.to_owned() };
        let is_off = self.one(id).is_some_and(|kept| !kept.is_on);

        let path = self
            .path_of(id, if is_off { OFF } else { ON })
            .ok_or_else(gone)?;

        written_whole(&path, text).map_err(|source| NotKept::NotWritten { path, source })
    }

    pub fn turns(&self, id: &str, is_on: bool) -> Result<(), NotKept> {
        let gone = || NotKept::Gone { id: id.to_owned() };
        let (from, to) = if is_on { (OFF, ON) } else { (ON, OFF) };

        let (from, to) = self
            .path_of(id, from)
            .zip(self.path_of(id, to))
            .ok_or_else(gone)?;

        if to.exists() && !from.exists() {
            return Ok(());
        }

        fs::rename(&from, &to).map_err(|source| NotKept::NotWritten { path: to, source })
    }

    pub fn removes(&self, id: &str) -> Result<(), NotKept> {
        for path in [ON, OFF]
            .into_iter()
            .filter_map(|ending| self.path_of(id, ending))
        {
            match fs::remove_file(&path) {
                Err(source) if source.kind() != io::ErrorKind::NotFound => {
                    return Err(NotKept::NotWritten { path, source });
                }

                _ => {}
            }
        }

        Ok(())
    }

    fn path_of(&self, id: &str, ending: &str) -> Option<PathBuf> {
        is_an_id(id).then(|| self.folder.join(format!("{id}.{ending}")))
    }
}

fn read(path: &Path) -> Option<OnTheShelf> {
    let name = path.file_name()?.to_str()?;
    let (id, ending) = name.split_once('.')?;
    let is_on = ending == ON;
    let known = fs::metadata(path).ok()?;

    if !is_an_id(id) || !is_on && ending != OFF || !known.is_file() || known.len() > LARGEST {
        return None;
    }

    Some(OnTheShelf {
        id: id.to_owned(),
        is_on,
        text: fs::read_to_string(path).ok()?,
    })
}

fn is_an_id(id: &str) -> bool {
    const LONGEST: usize = 80;

    (1..=LONGEST).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn plain_name(name: &str) -> String {
    const LONGEST: usize = 48;
    const WITHOUT_A_NAME: &str = "service";

    let plain = name
        .to_lowercase()
        .split(|letter: char| !letter.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let plain = plain.get(..LONGEST).unwrap_or(&plain).trim_end_matches('-');

    if plain.is_empty() {
        WITHOUT_A_NAME.to_owned()
    } else {
        plain.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::Shelf;

    #[test]
    fn files_are_added_turned_off_written_over_and_removed() {
        let folder = env::temp_dir().join(format!("vde-shelf-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);
        let shelf = Shelf::at(folder.clone());

        assert!(shelf.all().is_empty());

        let first = shelf.adds("Köln & Box!", "a = 1").unwrap();
        let second = shelf.adds("k ln box", "b = 1").unwrap();

        assert_eq!(
            (first.as_str(), second.as_str()),
            ("k-ln-box", "k-ln-box-2")
        );

        shelf.turns(&first, false).unwrap();
        shelf.keeps(&first, "a = 2").unwrap();

        let kept = shelf.one(&first).unwrap();

        assert!(!kept.is_on && kept.text == "a = 2");
        assert!(folder.join("k-ln-box.toml.off").exists());

        shelf.turns(&first, true).unwrap();

        assert!(shelf.all().iter().all(|kept| kept.is_on));

        shelf.removes(&first).unwrap();

        assert_eq!(shelf.all().len(), 1);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn no_id_leads_out_of_the_folder() {
        let shelf = Shelf::at(env::temp_dir());

        for id in ["../a", "a/b", "", ".", "a.b"] {
            assert!(
                shelf.one(id).is_none() && shelf.keeps(id, "x").is_err(),
                "{id}"
            );
        }

        assert_eq!(super::plain_name("../../etc"), "etc");
        assert_eq!(super::plain_name("港"), "service");
    }
}

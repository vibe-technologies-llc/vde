use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use zeroize::Zeroizing;

use crate::{
    error::{Error, Result},
    people::Person,
    written::{self, Unread},
};

const KEPT_IN: &str = "/etc/vde/without-a-password";
const SEED_AT: &str = "/etc/vde/polkit-seed";
const ROOT: u32 = 0;
const KEY_SIGNS_IN: &str = "security key signs in";
const FINGER_SIGNS_IN: &str = "finger signs in";
const KEY_ANSWERS_POLKIT: &str = "security key answers polkit";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ways {
    pub key_signs_in: bool,
    pub finger_signs_in: bool,
    pub key_answers_polkit: bool,
}

#[derive(Clone, Debug)]
pub struct KeptWays {
    folder: PathBuf,
    owner: u32,
}

impl Ways {
    fn written(self) -> String {
        [
            (self.key_signs_in, KEY_SIGNS_IN),
            (self.finger_signs_in, FINGER_SIGNS_IN),
            (self.key_answers_polkit, KEY_ANSWERS_POLKIT),
        ]
        .into_iter()
        .filter(|(is_on, _)| *is_on)
        .map(|(_, line)| format!("{line}\n"))
        .collect()
    }

    fn read<'a>(lines: impl Iterator<Item = &'a str> + Clone) -> Self {
        let has = |wanted| lines.clone().any(|line| line == wanted);

        Self {
            key_signs_in: has(KEY_SIGNS_IN),
            finger_signs_in: has(FINGER_SIGNS_IN),
            key_answers_polkit: has(KEY_ANSWERS_POLKIT),
        }
    }
}

impl KeptWays {
    pub fn of_the_system() -> Self {
        Self::kept_in(PathBuf::from(KEPT_IN), ROOT)
    }

    pub const fn kept_in(folder: PathBuf, owner: u32) -> Self {
        Self { folder, owner }
    }

    pub fn of(&self, person: &Person) -> Result<Ways> {
        let said = self.said_at(&self.folder.join(person.number.to_string()))?;
        let said = said.unwrap_or_default();
        let mut lines = said.lines();

        let is_theirs =
            lines.next().and_then(|line| line.strip_prefix("of ")) == Some(&person.name);

        Ok(if is_theirs {
            Ways::read(lines)
        } else {
            Ways::default()
        })
    }

    pub fn keep(&self, person: &Person, ways: Ways) -> Result<()> {
        let path = self.folder.join(person.number.to_string());
        let not_kept = |source| Error::WaysNotKept { source };

        if ways == Ways::default() {
            return match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(not_kept(error)),
                _ => Ok(()),
            };
        }

        written::for_all_to_read(&path, &format!("of {}\n{}", person.name, ways.written()))
            .map_err(not_kept)
    }

    pub fn does_any_key_answer_polkit(&self) -> Result<bool> {
        let folder = match fs::read_dir(&self.folder) {
            Ok(folder) => folder,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(source) => return Err(Error::WaysNotRead { source }),
        };

        for kept in folder {
            let path = kept.map_err(|source| Error::WaysNotRead { source })?.path();
            let said = self.said_at(&path)?.unwrap_or_default();

            if Ways::read(said.lines().skip(1)).key_answers_polkit {
                return Ok(true);
            }
        }

        Ok(false)
    }

    fn said_at(&self, path: &Path) -> Result<Option<String>> {
        const LONGEST: u64 = 4096;

        written::of_the_owner_alone(path, self.owner, LONGEST).map_err(|unread| match unread {
            Unread::Failed(source) => Error::WaysNotRead { source },
            Unread::NotTrusted => Error::WaysNotTrusted,
        })
    }
}

pub fn seed_for_polkit() -> Result<Option<Zeroizing<String>>> {
    seed_at(Path::new(SEED_AT), ROOT)
}

pub fn with_a_seed_for_polkit(seed: &str) -> Result<()> {
    seed_written_at(Path::new(SEED_AT), ROOT, seed)
}

fn seed_at(path: &Path, owner: u32) -> Result<Option<Zeroizing<String>>> {
    const SEEN_BY_OTHERS: u32 = 0o077;

    let not_read = |source| Error::WaysNotRead { source };
    let said = match fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        said => Zeroizing::new(said.map_err(not_read)?),
    };
    let held = fs::symlink_metadata(path).map_err(not_read)?;
    let is_secret =
        held.is_file() && held.uid() == owner && held.permissions().mode() & SEEN_BY_OTHERS == 0;

    if is_secret {
        Ok(Some(said))
    } else {
        Err(Error::WaysNotTrusted)
    }
}

fn seed_written_at(path: &Path, owner: u32, seed: &str) -> Result<()> {
    const READ_BY_THE_OWNER: u32 = 0o600;

    if matches!(seed_at(path, owner), Ok(Some(_))) {
        return Ok(());
    }

    let written = || {
        let beside = path.with_added_extension("new");

        match fs::remove_file(&beside) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }

        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(READ_BY_THE_OWNER)
            .open(&beside)?;

        file.write_all(seed.as_bytes())?;
        file.sync_all()?;
        fs::rename(&beside, path)
    };

    written().map_err(|source| Error::WaysNotKept { source })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::PermissionsExt, path::PathBuf, process};

    use rustix::process::getuid;

    use super::{KeptWays, Ways, seed_at, seed_written_at};
    use crate::{error::Error, people::People};

    const BY_A_KEY: Ways = Ways {
        key_signs_in: true,
        finger_signs_in: false,
        key_answers_polkit: false,
    };

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-ways-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn kept_in(folder: &std::path::Path) -> KeptWays {
        KeptWays::kept_in(folder.join("ways"), getuid().as_raw())
    }

    #[test]
    fn nobody_signs_in_without_a_password_until_they_turned_it_on_for_themselves() {
        let folder = folder("each");
        let kept = kept_in(&folder);
        let people =
            People::read("ada:x:1000:1000::/home/ada:/bin/sh\nbea:x:1001:1001::/home/bea:/bin/sh");
        let (ada, bea) = (people.named("ada").unwrap(), people.named("bea").unwrap());

        assert_eq!(kept.of(ada).unwrap(), Ways::default());

        kept.keep(ada, BY_A_KEY).unwrap();

        assert_eq!(kept.of(ada).unwrap(), BY_A_KEY);
        assert_eq!(kept.of(bea).unwrap(), Ways::default());
        assert!(!kept.does_any_key_answer_polkit().unwrap());

        let all = Ways {
            key_signs_in: true,
            finger_signs_in: true,
            key_answers_polkit: true,
        };

        kept.keep(bea, all).unwrap();

        assert_eq!(kept.of(bea).unwrap(), all);
        assert!(kept.does_any_key_answer_polkit().unwrap());

        for person in [ada, bea] {
            kept.keep(person, Ways::default()).unwrap();
            kept.keep(person, Ways::default()).unwrap();

            assert_eq!(kept.of(person).unwrap(), Ways::default());
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_number_given_to_another_person_brings_no_way_in_along() {
        let folder = folder("number");
        let kept = kept_in(&folder);
        let before = People::read("ada:x:1000:1000::/home/ada:/bin/sh");
        let after = People::read("cleo:x:1000:1000::/home/cleo:/bin/sh");

        kept.keep(before.named("ada").unwrap(), BY_A_KEY).unwrap();

        assert_eq!(
            kept.of(after.named("cleo").unwrap()).unwrap(),
            Ways::default()
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_others_could_have_written_lets_nobody_in() {
        let folder = folder("not-trusted");
        let kept = kept_in(&folder);
        let people = People::read("ada:x:1000:1000::/home/ada:/bin/sh");
        let ada = people.named("ada").unwrap();

        kept.keep(ada, BY_A_KEY).unwrap();
        fs::set_permissions(folder.join("ways/1000"), fs::Permissions::from_mode(0o666)).unwrap();

        assert!(matches!(kept.of(ada), Err(Error::WaysNotTrusted)));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_seed_is_written_once_and_believed_only_while_nobody_else_can_read_it() {
        let folder = folder("seed");
        let path = folder.join("seed");
        let owner = getuid().as_raw();

        assert!(seed_at(&path, owner).unwrap().is_none());

        seed_written_at(&path, owner, "first").unwrap();
        seed_written_at(&path, owner, "second").unwrap();

        assert_eq!(seed_at(&path, owner).unwrap().unwrap().as_str(), "first");

        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        assert!(matches!(seed_at(&path, owner), Err(Error::WaysNotTrusted)));

        seed_written_at(&path, owner, "third").unwrap();

        assert_eq!(seed_at(&path, owner).unwrap().unwrap().as_str(), "third");

        fs::remove_dir_all(folder).unwrap();
    }
}

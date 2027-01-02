use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write as _},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::{
    bytes::Bytes,
    content::Content,
    door::worded,
    error::{Error, Result},
    index::Index,
    key::{Key, Recipe, fill},
};

const BEGINS: &[u8; 8] = b"VDEVAULT";
const VERSION: u8 = 1;
const FRONT: usize = BEGINS.len() + size_of::<u8>() + size_of::<u32>();
const FORMER: &str = "before";

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum By {
    Login,
    Password,
}

#[derive(Clone, Debug)]
pub struct Closed {
    beside: Vec<u8>,
    head: Head,
    sealed: Vec<u8>,
}

#[derive(Debug)]
pub struct Vault {
    key: Key,
    locks: Vec<Lock>,
    pub content: Content,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Head {
    locks: Vec<Lock>,
    index: Index,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Lock {
    by: By,
    recipe: Recipe,
    holds: Bytes,
}

impl Lock {
    fn new(by: By, recipe: Recipe, outer: &Key, inner: &Key) -> Result<Self> {
        let holds = outer.seals(inner.reveal(), &bound_to(by, &recipe)?)?;

        Ok(Self {
            by,
            recipe,
            holds: Bytes::owned(holds),
        })
    }

    fn opened_by(&self, with: &Key) -> Result<Option<Key>> {
        Ok(with
            .opens(self.holds.reveal(), &bound_to(self.by, &self.recipe)?)
            .and_then(|key| Key::from_bytes(&key)))
    }
}

impl Closed {
    pub fn read(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).map_err(|source| Error::NotRead {
            path: path.to_path_buf(),
            source,
        })?;

        Self::understood(&bytes)
    }

    pub fn former(path: &Path) -> Result<Self> {
        Self::read(&path.with_added_extension(FORMER))
    }

    pub fn forgets_the_former(path: &Path) -> Result<()> {
        let former = path.with_added_extension(FORMER);

        is_gone(&former).map_err(|source| Error::NotWritten {
            path: former,
            source,
        })
    }

    pub fn puts_the_former_aside(path: &Path, named: &str) -> Result<()> {
        let former = path.with_added_extension(FORMER);

        match fs::rename(&former, path.with_added_extension(named)) {
            Err(source) if source.kind() != io::ErrorKind::NotFound => Err(Error::NotWritten {
                path: former,
                source,
            }),

            _ => Ok(()),
        }
    }

    pub fn understood(bytes: &[u8]) -> Result<Self> {
        let version = *bytes
            .strip_prefix(BEGINS)
            .and_then(<[u8]>::first)
            .ok_or(Error::NoVault)?;

        if version != VERSION {
            return Err(Error::Newer { version });
        }

        let long = bytes
            .get(FRONT - size_of::<u32>()..FRONT)
            .and_then(|long| long.try_into().ok())
            .map(u32::from_le_bytes)
            .ok_or(Error::NoVault)?;
        let ends = FRONT + long as usize;
        let head = bytes.get(FRONT..ends).ok_or(Error::NoVault)?;

        Ok(Self {
            beside: bytes[..ends].to_vec(),
            head: serde_json::from_slice(head)
                .map_err(|source| Error::HeadNotUnderstood { source })?,
            sealed: bytes[ends..].to_vec(),
        })
    }

    pub const fn index(&self) -> &Index {
        &self.head.index
    }

    pub fn recipe(&self, by: By) -> Option<Recipe> {
        self.lock(by).map(|lock| lock.recipe)
    }

    pub fn opened(&self, by: By, with: &Key) -> Result<Vault> {
        let lock = self.lock(by).ok_or(Error::NoSuchLock)?;
        let key = lock.opened_by(with)?.ok_or(Error::WrongKey)?;
        let plain = key
            .opens(&self.sealed, &self.beside)
            .ok_or(Error::Damaged)?;

        Ok(Vault {
            key,
            locks: self.head.locks.clone(),
            content: serde_json::from_slice(&plain)
                .map_err(|source| Error::NotUnderstood { source })?,
        })
    }

    fn lock(&self, by: By) -> Option<&Lock> {
        self.head.locks.iter().find(|lock| lock.by == by)
    }
}

impl Vault {
    pub fn new(by: By, recipe: Recipe, with: &Key) -> Result<Self> {
        let mut vault = Self {
            key: Key::random()?,
            locks: Vec::new(),
            content: Content::default(),
        };

        vault.is_locked_by(by, recipe, with)?;
        Ok(vault)
    }

    pub fn is_locked_by(&mut self, by: By, recipe: Recipe, with: &Key) -> Result<()> {
        let mut locks: Vec<Lock> = self
            .locks
            .iter()
            .filter(|known| known.by != by)
            .cloned()
            .collect();

        let key = if locks.is_empty() {
            Key::random()?
        } else {
            self.key.clone()
        };

        locks.push(Lock::new(by, recipe, with, &key)?);

        self.key = key;
        self.locks = locks;
        Ok(())
    }

    pub fn is_opened_by(&self, by: By, with: &Key) -> Result<bool> {
        self.locks
            .iter()
            .filter(|lock| lock.by == by)
            .map(|lock| lock.opened_by(with))
            .next()
            .transpose()
            .map(|key| key.flatten().is_some())
    }

    pub fn recipe(&self, by: By) -> Option<Recipe> {
        self.locks
            .iter()
            .find(|lock| lock.by == by)
            .map(|lock| lock.recipe)
    }

    pub fn copied(&self, by: By, recipe: Recipe, with: &Key) -> Result<Vec<u8>> {
        let mut copy = Self::new(by, recipe, with)?;

        copy.content.clone_from(&self.content);
        copy.closed().map(|(bytes, _)| bytes)
    }

    pub fn closed(&self) -> Result<(Vec<u8>, Index)> {
        let head = Head {
            locks: self.locks.clone(),
            index: Index::of(&self.content)?,
        };
        let (told, plain) = (worded(&head)?, worded(&self.content)?);

        let mut bytes = Vec::with_capacity(FRONT + told.len());

        bytes.extend(BEGINS);
        bytes.push(VERSION);
        bytes.extend((told.len() as u32).to_le_bytes());
        bytes.extend(told.iter());

        let sealed = self.key.seals(&plain, &bytes)?;

        bytes.extend(sealed);
        Ok((bytes, head.index))
    }

    pub fn is_kept_at(&mut self, path: &Path) -> Result<Index> {
        if self.content.vault.is_empty() {
            self.content.vault = named_by_chance()?;
        }

        self.content.saved += 1;

        let (bytes, index) = self.closed()?;

        written(path, &bytes, keep_the_former).map_err(|source| Error::NotWritten {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(index)
    }
}

fn bound_to(by: By, recipe: &Recipe) -> Result<Vec<u8>> {
    serde_json::to_vec(&(VERSION, by, recipe)).map_err(|source| Error::NotWorded { source })
}

fn named_by_chance() -> Result<Bytes> {
    const LONG: usize = 16;

    let mut name = [0; LONG];

    fill(&mut name)?;
    Ok(Bytes::of(&name))
}

pub(crate) fn written(
    path: &Path,
    bytes: &[u8],
    before_it_is_there: fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    const ONLY_THE_OWNER: u32 = 0o600;
    const ONLY_THE_OWNER_ENTERS: u32 = 0o700;

    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    let beside = path.with_added_extension("new");

    fs::DirBuilder::new()
        .recursive(true)
        .mode(ONLY_THE_OWNER_ENTERS)
        .create(folder)?;
    is_gone(&beside)?;

    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(ONLY_THE_OWNER)
        .open(&beside)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| before_it_is_there(path))
        .and_then(|()| fs::rename(&beside, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&beside);
        })?;
    File::open(folder)?.sync_all()
}

fn keep_the_former(path: &Path) -> io::Result<()> {
    const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

    let former: PathBuf = path.with_added_extension(FORMER);
    let is_young = fs::metadata(&former)
        .and_then(|former| former.modified())
        .is_ok_and(|then| then.elapsed().is_ok_and(|age| age < A_DAY));

    if is_young || !path.exists() {
        return Ok(());
    }

    let next = former.with_added_extension("new");

    is_gone(&next)?;
    fs::hard_link(path, &next)
        .or_else(|_| fs::copy(path, &next).map(drop))
        .and_then(|()| fs::rename(&next, &former))
        .inspect_err(|_| {
            let _ = fs::remove_file(&next);
        })
}

fn is_gone(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::PermissionsExt, path::PathBuf, process};

    use vde_core::Secret;

    use super::{By, Closed, FORMER, Vault, keep_the_former, written};
    use crate::{
        bytes::Bytes,
        content::USUAL,
        error::Error,
        item::Item,
        key::{Key, Recipe},
    };

    fn key(recipe: &Recipe, password: &str) -> Key {
        recipe.makes(&Secret::of(password)).unwrap()
    }

    fn vault(recipe: Recipe) -> Vault {
        let mut vault = Vault::new(By::Login, recipe, &key(&recipe, "open")).unwrap();

        vault
            .content
            .keeps(
                USUAL,
                Item {
                    label: "A token".to_owned(),
                    value: Bytes::of(b"hunter2"),
                    ..Item::default()
                },
                true,
                1,
            )
            .unwrap();
        vault
    }

    fn folder(name: &str) -> PathBuf {
        env::temp_dir().join(format!("vde-vault-{name}-{}", process::id()))
    }

    #[test]
    fn a_vault_comes_back_from_the_disk_only_with_its_password() {
        let recipe = Recipe::fresh().unwrap();
        let folder = folder("back");
        let path = folder.join("deeper").join("secrets");
        let mut vault = vault(recipe);

        vault.is_kept_at(&path).unwrap();

        let closed = Closed::read(&path).unwrap();
        let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode();

        assert_eq!(mode(&path) & 0o777, 0o600);
        assert_eq!(mode(path.parent().unwrap()) & 0o777, 0o700);
        assert_eq!(closed.recipe(By::Login), Some(recipe));
        assert_eq!(closed.recipe(By::Password), None);
        assert_eq!(closed.index().known.len(), 1);
        assert_eq!(
            closed
                .opened(By::Login, &key(&recipe, "open"))
                .unwrap()
                .content,
            vault.content
        );
        assert!(matches!(
            closed.opened(By::Login, &key(&recipe, "wrong")),
            Err(Error::WrongKey)
        ));
        assert!(matches!(
            closed.opened(By::Password, &key(&recipe, "open")),
            Err(Error::NoSuchLock)
        ));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_of_what_is_kept_can_be_read_in_the_file() {
        let (bytes, _) = vault(Recipe::fresh().unwrap()).closed().unwrap();
        let holds = |text: &[u8]| bytes.windows(text.len()).any(|part| part == text);

        assert!(holds(b"VDEVAULT"));
        assert!(!holds(b"hunter2"));
        assert!(!holds(b"A token"));
        assert!(!holds(b"68756e74657232"));
    }

    #[test]
    fn a_new_password_opens_what_the_old_one_no_longer_does() {
        let (old, new) = (Recipe::fresh().unwrap(), Recipe::fresh().unwrap());
        let mut vault = vault(old);

        vault
            .is_locked_by(By::Login, new, &key(&new, "sesame"))
            .unwrap();

        let closed = Closed::understood(&vault.closed().unwrap().0).unwrap();

        assert!(closed.opened(By::Login, &key(&new, "sesame")).is_ok());
        assert!(closed.opened(By::Login, &key(&old, "open")).is_err());
    }

    #[test]
    fn who_held_the_key_under_the_old_password_reads_nothing_kept_under_the_new_one() {
        let (old, new) = (Recipe::fresh().unwrap(), Recipe::fresh().unwrap());
        let mut vault = vault(old);

        let before = Closed::understood(&vault.closed().unwrap().0).unwrap();
        let held = before.opened(By::Login, &key(&old, "open")).unwrap().key;

        vault
            .is_locked_by(By::Login, new, &key(&new, "sesame"))
            .unwrap();

        let after = Closed::understood(&vault.closed().unwrap().0).unwrap();

        assert!(held.opens(&before.sealed, &before.beside).is_some());
        assert!(held.opens(&after.sealed, &after.beside).is_none());
    }

    #[test]
    fn a_copy_has_a_password_of_its_own() {
        let recipe = Recipe::fresh().unwrap();
        let vault = vault(Recipe::fresh().unwrap());

        let copy = vault
            .copied(By::Password, recipe, &key(&recipe, "travels"))
            .unwrap();
        let copy = Closed::understood(&copy).unwrap();

        assert_eq!(copy.recipe(By::Login), None);
        assert_eq!(
            copy.opened(By::Password, &key(&recipe, "travels"))
                .unwrap()
                .content,
            vault.content
        );
    }

    #[test]
    fn a_vault_that_was_touched_or_cut_never_opens() {
        let recipe = Recipe::fresh().unwrap();
        let with = key(&recipe, "open");
        let (bytes, _) = vault(recipe).closed().unwrap();

        for at in (0..bytes.len()).step_by(7) {
            let mut touched = bytes.clone();

            touched[at] ^= 1;

            let opened =
                Closed::understood(&touched).and_then(|closed| closed.opened(By::Login, &with));

            assert!(opened.is_err(), "byte {at}");

            let cut =
                Closed::understood(&bytes[..at]).and_then(|closed| closed.opened(By::Login, &with));

            assert!(cut.is_err(), "cut at {at}");
        }
    }

    #[test]
    fn a_vault_of_a_newer_vde_is_told_apart_from_no_vault() {
        let (mut bytes, _) = vault(Recipe::fresh().unwrap()).closed().unwrap();

        bytes[8] = 2;

        assert!(matches!(
            Closed::understood(&bytes),
            Err(Error::Newer { version: 2 })
        ));
        assert!(matches!(
            Closed::understood(b"something else"),
            Err(Error::NoVault)
        ));
    }

    #[test]
    fn each_time_it_is_written_a_vault_counts_on_and_keeps_its_name() {
        let folder = folder("counts");
        let path = folder.join("secrets");
        let recipe = Recipe::fresh().unwrap();
        let mut vault = vault(recipe);

        vault.is_kept_at(&path).unwrap();

        let name = vault.content.vault.clone();

        vault.is_kept_at(&path).unwrap();

        let content = Closed::read(&path)
            .unwrap()
            .opened(By::Login, &key(&recipe, "open"))
            .unwrap()
            .content;

        assert!(!name.is_empty());
        assert_eq!((content.saved, content.vault), (2, name));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_vault_of_an_older_vde_is_read_with_all_it_holds() {
        let recipe = Recipe::fresh().unwrap();
        let mut vault = vault(recipe);

        let told = serde_json::to_value(&vault.content).unwrap();
        let mut older = told.as_object().unwrap().clone();

        for newer in ["asks", "heed", "saved", "vault"] {
            assert!(older.remove(newer).is_some());
        }

        let read: crate::content::Content =
            serde_json::from_value(serde_json::Value::Object(older)).unwrap();

        assert_eq!(read, vault.content);
        assert_eq!(read.asks, None);

        vault.content = read;

        let closed = Closed::understood(&vault.closed().unwrap().0).unwrap();

        assert!(closed.opened(By::Login, &key(&recipe, "open")).is_ok());
    }

    #[test]
    fn the_vault_of_the_day_before_lies_beside_it() {
        let folder = folder("former");
        let path = folder.join("secrets");
        let recipe = Recipe::fresh().unwrap();
        let mut vault = vault(recipe);

        vault.is_kept_at(&path).unwrap();

        assert!(Closed::former(&path).is_err());

        for now in 2..4 {
            vault
                .content
                .keeps(USUAL, Item::default(), false, now)
                .unwrap();
            vault.is_kept_at(&path).unwrap();
        }

        let many = |closed: Closed| closed.index().known.len();

        assert_eq!(many(Closed::read(&path).unwrap()), 3);
        assert_eq!(many(Closed::former(&path).unwrap()), 1);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_keyring_that_cannot_be_written_leaves_the_one_there_was_and_its_former_alone() {
        let folder = env::temp_dir().join(format!("vde-vault-full-{}", process::id()));
        let path = folder.join("keyring");
        let former = path.with_added_extension(FORMER);

        written(&path, b"first", keep_the_former).unwrap();
        written(&path, b"second", keep_the_former).unwrap();

        assert_eq!(fs::read(&former).unwrap(), b"first");

        fs::remove_file(&former).unwrap();
        fs::create_dir(former.with_added_extension("new")).unwrap();

        assert!(written(&path, b"third", keep_the_former).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert!(!path.with_added_extension("new").exists());

        fs::remove_dir_all(&folder).unwrap();
    }
}

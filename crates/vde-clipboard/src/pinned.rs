use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process,
    sync::Arc,
    time::SystemTime,
};

use sha2::{Digest, Sha256};
use vde_toolkit::wayland::Copied;

const MARK: &[u8] = b"vde-kept-1\n";
const ENDING: &str = "kept";

#[derive(Clone, Debug)]
pub struct Pinned {
    folder: Option<PathBuf>,
}

impl Default for Pinned {
    fn default() -> Self {
        let said = |name: &str| env::var_os(name).map(PathBuf::from);
        let folder = said("XDG_STATE_HOME")
            .filter(|folder| folder.is_absolute())
            .or_else(|| Some(env::home_dir()?.join(".local/state")));

        Self {
            folder: folder.map(|folder| folder.join("vde/clipboard")),
        }
    }
}

impl Pinned {
    #[cfg(test)]
    pub const fn nowhere() -> Self {
        Self { folder: None }
    }

    pub fn latest_first(&self) -> Vec<(SystemTime, Arc<Copied>)> {
        let Some(files) = self
            .folder
            .as_ref()
            .and_then(|folder| fs::read_dir(folder).ok())
        else {
            return Vec::new();
        };
        let mut found: Vec<(SystemTime, Arc<Copied>)> = files
            .flatten()
            .filter(|file| {
                file.path()
                    .extension()
                    .is_some_and(|ending| ending == ENDING)
            })
            .filter_map(|file| {
                let since = file.metadata().ok()?.modified().ok()?;
                let copied = read(&fs::read(file.path()).ok()?)?;

                self.goes_by_its_name(&file.path(), &copied);
                Some((since, Arc::new(copied)))
            })
            .collect();

        found.sort_by_key(|(since, _)| std::cmp::Reverse(*since));
        found
    }

    pub fn keep(&self, copied: &Copied, since: SystemTime) -> io::Result<()> {
        const ONLY_THE_OWNER: u32 = 0o600;
        const ONLY_THEIR_FOLDER: u32 = 0o700;

        let Some(path) = self.place_of(copied) else {
            return Ok(());
        };
        let beside = path.with_added_extension(format!("{}.new", process::id()));

        if let Some(folder) = path.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(ONLY_THEIR_FOLDER)
                .create(folder)?;
        }

        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(ONLY_THE_OWNER)
            .open(&beside)
            .and_then(|mut file| {
                file.write_all(&written(copied))?;
                file.set_modified(since)?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&beside, &path))
            .inspect_err(|_| {
                let _ = fs::remove_file(&beside);
            })?;

        if let Some(folder) = path.parent() {
            let _ = fs::File::open(folder).and_then(|folder| folder.sync_all());
        }

        Ok(())
    }

    pub fn forget(&self, copied: &Copied) -> io::Result<()> {
        match self.place_of(copied).map(fs::remove_file) {
            Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn goes_by_its_name(&self, file: &Path, copied: &Copied) {
        if let Some(path) = self.place_of(copied).filter(|path| path != file) {
            let _ = fs::rename(file, path);
        }
    }

    fn place_of(&self, copied: &Copied) -> Option<PathBuf> {
        let sum = Sha256::digest(written(copied));
        let sum: String = sum[..16].iter().map(|byte| format!("{byte:02x}")).collect();
        let name = format!("{sum}.{ENDING}");

        self.folder
            .as_ref()
            .map(|folder| Path::new(folder).join(name))
    }
}

fn written(copied: &Copied) -> Vec<u8> {
    let mut bytes = MARK.to_vec();

    for (kind, said) in &copied.kinds {
        for part in [kind.as_bytes(), said] {
            bytes.extend((part.len() as u64).to_le_bytes());
            bytes.extend(part);
        }
    }

    bytes
}

fn read(bytes: &[u8]) -> Option<Copied> {
    let mut rest = bytes.strip_prefix(MARK)?;
    let mut kinds = Vec::new();

    while !rest.is_empty() {
        let kind = String::from_utf8(taken(&mut rest)?.to_vec()).ok()?;

        kinds.push((kind, taken(&mut rest)?.to_vec()));
    }

    (!kinds.is_empty()).then_some(Copied { kinds })
}

fn taken<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, after) = rest.split_first_chunk()?;
    let length = usize::try_from(u64::from_le_bytes(*length)).ok()?;

    let (part, after) = after.split_at_checked(length)?;

    *rest = after;
    Some(part)
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::PermissionsExt,
        process,
        time::{Duration, SystemTime},
    };

    use vde_toolkit::wayland::Copied;

    use super::{Pinned, read, written};

    fn copied(said: &str) -> Copied {
        Copied {
            kinds: vec![
                ("text/plain".to_owned(), said.as_bytes().to_vec()),
                ("image/png".to_owned(), vec![0, 1, 2]),
            ],
        }
    }

    #[test]
    fn what_is_pinned_is_there_again_and_read_by_nobody_else() {
        let folder = env::temp_dir().join(format!("vde-pinned-{}", process::id()));
        let pinned = Pinned {
            folder: Some(folder.join("clipboard")),
        };

        let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);

        assert!(pinned.latest_first().is_empty());

        pinned.keep(&copied("one"), long_ago).unwrap();
        pinned.keep(&copied("one"), long_ago).unwrap();
        pinned.keep(&copied("two"), SystemTime::now()).unwrap();

        assert_eq!(*pinned.latest_first()[0].1, copied("two"));
        assert_eq!(pinned.latest_first()[1].0, long_ago);

        pinned.forget(&copied("two")).unwrap();

        let file = fs::read_dir(folder.join("clipboard"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap();

        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);

        pinned.forget(&copied("one")).unwrap();
        pinned.forget(&copied("one")).unwrap();

        assert!(pinned.latest_first().is_empty());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_with_a_name_of_before_is_taken_over_and_can_be_let_go_of() {
        let folder = env::temp_dir().join(format!("vde-pinned-before-{}", process::id()));
        let pinned = Pinned {
            folder: Some(folder.clone()),
        };
        let all = || fs::read_dir(&folder).unwrap().count();

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("0123456789abcdef.kept"),
            written(&copied("one")),
        )
        .unwrap();

        assert_eq!(*pinned.latest_first()[0].1, copied("one"));

        pinned.keep(&copied("one"), SystemTime::now()).unwrap();

        assert_eq!(all(), 1);

        pinned.forget(&copied("one")).unwrap();

        assert_eq!(all(), 0);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_was_cut_short_is_left_aside() {
        let whole = written(&copied("one"));

        assert_eq!(read(&whole), Some(copied("one")));

        for end in 0..whole.len() {
            let cut = read(&whole[..end]);

            assert!(cut.is_none_or(|cut| cut.kinds.len() == 1), "{end}");
        }
    }
}

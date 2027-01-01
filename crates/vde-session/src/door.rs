use std::{
    env,
    fs::{self, File, OpenOptions},
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::{
            fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
            net::UnixListener,
        },
    },
    path::{Path, PathBuf},
};

use rustix::{
    fs::{FlockOperation, flock},
    io::Errno,
    process::getuid,
};

use crate::error::{Error, Result};

const NAMES: u32 = 32;
const ONLY_THE_OWNER: u32 = 0o600;

pub struct Door {
    name: String,
    path: PathBuf,
    listener: UnixListener,
    _lock: File,
}

impl Door {
    pub fn opened(folder: &Path) -> Result<Self> {
        for number in 0..NAMES {
            let name = format!("wayland-{number}");
            let path = folder.join(&name);

            let opened =
                Self::opened_as(&name, &path).map_err(|source| Error::Display { path, source })?;

            if let Some(door) = opened {
                return Ok(door);
            }
        }

        Err(Error::NoFreeDisplay {
            folder: folder.to_path_buf(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_open_while_there_is(&self) -> PathBuf {
        open_of(&self.path)
    }

    pub fn is_locked(&self) -> bool {
        !self.is_open_while_there_is().try_exists().unwrap_or(false)
    }

    pub fn begins_locked(&self) -> Result<()> {
        let path = self.is_open_while_there_is();

        fs::remove_file(&path).map_err(|source| Error::Display { path, source })
    }

    pub fn keeps_the_windows_at(&self) -> PathBuf {
        windows_of(&self.path)
    }

    pub fn keeps_what_began_at(&self) -> PathBuf {
        began_of(&self.path)
    }

    pub fn keeps_the_looks_at(&self) -> PathBuf {
        looks_of(&self.path)
    }

    pub fn handed_over(&self) -> Result<OwnedFd> {
        self.listener
            .as_fd()
            .try_clone_to_owned()
            .map_err(|source| Error::Display {
                path: self.path.clone(),
                source,
            })
    }

    fn opened_as(name: &str, path: &Path) -> io::Result<Option<Self>> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(ONLY_THE_OWNER)
            .open(path.with_added_extension("lock"))?;

        match flock(&lock, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => {}
            Err(Errno::WOULDBLOCK) => return Ok(None),
            Err(errno) => return Err(errno.into()),
        }

        for left in [path, &open_of(path), &windows_of(path), &began_of(path)] {
            match fs::remove_file(left) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }

        without(&looks_of(path))?;

        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(ONLY_THE_OWNER)
            .open(open_of(path))?;

        Ok(Some(Self {
            name: name.to_owned(),
            path: path.to_path_buf(),
            listener: UnixListener::bind(path)?,
            _lock: lock,
        }))
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.is_open_while_there_is());
        let _ = fs::remove_file(self.keeps_the_windows_at());
        let _ = fs::remove_file(self.keeps_what_began_at());
        let _ = without(&self.keeps_the_looks_at());

        if let Err(error) = fs::remove_file(&self.path) {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "the display was left behind"
            );
        }
    }
}

fn open_of(path: &Path) -> PathBuf {
    path.with_added_extension("open")
}

fn windows_of(path: &Path) -> PathBuf {
    path.with_added_extension("windows")
}

fn began_of(path: &Path) -> PathBuf {
    path.with_added_extension("began")
}

fn looks_of(path: &Path) -> PathBuf {
    path.with_added_extension("looks")
}

fn without(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub fn of_the_keyring(folder: &Path) -> Result<OwnedFd> {
    const NAME: &str = "vde-secrets";
    const OTHERS: u32 = 0o077;

    let path = folder.join(NAME);
    let failed = |source| Error::Secrets {
        path: path.clone(),
        source,
    };
    let about = fs::metadata(folder).map_err(failed)?;

    if about.uid() != getuid().as_raw() || about.mode() & OTHERS != 0 {
        return Err(Error::OpenToOthers {
            folder: folder.to_path_buf(),
        });
    }

    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(error)),
        _ => {}
    }

    let listener = UnixListener::bind(&path).map_err(failed)?;

    fs::set_permissions(&path, fs::Permissions::from_mode(ONLY_THE_OWNER)).map_err(failed)?;
    Ok(listener.into())
}

pub fn runtime_folder() -> Result<PathBuf> {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .ok_or(Error::NoRuntimeFolder)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, Permissions},
        os::unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
        path::PathBuf,
        process,
    };

    use rustix::{net::sockopt::socket_peercred, process::getpid};

    use super::{Door, of_the_keyring};
    use crate::error::Error;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("vde-{name}-{}", process::id()));

            fs::create_dir_all(&folder).expect("a scratch folder");
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("the scratch folder");
        }
    }

    #[test]
    fn two_sessions_never_share_a_display() {
        let folder = Folder::new("shared");

        let first = Door::opened(&folder.0).unwrap();
        let second = Door::opened(&folder.0).unwrap();

        assert_eq!(first.name(), "wayland-0");
        assert_eq!(second.name(), "wayland-1");
        assert!(UnixStream::connect(folder.0.join("wayland-0")).is_ok());
    }

    #[test]
    fn the_door_of_the_keyring_is_the_sessions_own_in_a_folder_of_the_person_alone() {
        let folder = Folder::new("keyring");
        let path = folder.0.join("vde-secrets");
        let opens_to = |mode| fs::set_permissions(&folder.0, Permissions::from_mode(mode)).unwrap();

        opens_to(0o755);

        assert!(matches!(
            of_the_keyring(&folder.0),
            Err(Error::OpenToOthers { .. })
        ));
        assert!(!path.exists());

        opens_to(0o700);

        let _left_by_another = UnixListener::bind(&path).unwrap();
        let door = UnixListener::from(of_the_keyring(&folder.0).unwrap());
        let come = UnixStream::connect(&path).unwrap();

        assert!(door.accept().is_ok());
        assert_eq!(socket_peercred(&come).unwrap().pid, getpid());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn a_display_a_dead_session_left_is_taken_over() {
        let folder = Folder::new("stale");

        fs::write(folder.0.join("wayland-0"), "").unwrap();
        fs::write(folder.0.join("wayland-0.lock"), "").unwrap();

        let door = Door::opened(&folder.0).unwrap();

        assert_eq!(door.name(), "wayland-0");
        assert!(!door.is_locked());

        door.begins_locked().unwrap();

        assert!(door.is_locked());
    }
}

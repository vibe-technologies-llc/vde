use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
            net::UnixListener,
        },
    },
    path::{Path, PathBuf},
    process,
};

use rustix::{
    fs::OFlags,
    io::Errno,
    net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType, bind, socket_with},
    process::Pid,
};

use crate::error::{Error, Result};

const FOLDER: &str = "/tmp";
const NUMBERS: u32 = 64;

pub struct X11Door {
    number: u32,
    listener: UnixListener,
    socket: PathBuf,
    lock: PathBuf,
    _name_kept_from_others: OwnedFd,
}

impl X11Door {
    pub fn opened() -> Result<Self> {
        Self::opened_in(Path::new(FOLDER))
    }

    fn opened_in(folder: &Path) -> Result<Self> {
        let sockets = folder.join(".X11-unix");

        is_there_for_all(&sockets).map_err(|source| Error::X11Display {
            path: sockets.clone(),
            source,
        })?;

        for number in 0..NUMBERS {
            let lock = folder.join(format!(".X{number}-lock"));
            let socket = sockets.join(format!("X{number}"));

            let opened =
                Self::opened_as(number, &socket, &lock).map_err(|source| Error::X11Display {
                    path: socket.clone(),
                    source,
                })?;

            if let Some(door) = opened {
                return Ok(door);
            }
        }

        Err(Error::NoFreeDisplay { folder: sockets })
    }

    pub fn name(&self) -> String {
        format!(":{}", self.number)
    }

    pub fn handed_over(&self) -> Result<OwnedFd> {
        self.listener
            .as_fd()
            .try_clone_to_owned()
            .map_err(|source| Error::X11Display {
                path: self.socket.clone(),
                source,
            })
    }

    fn opened_as(number: u32, socket: &Path, lock: &Path) -> io::Result<Option<Self>> {
        const ONLY_THE_OWNER: u32 = 0o600;

        if !is_locked_by_us(lock)? {
            return Ok(None);
        }

        let kept = match name_kept_from_others(socket) {
            Ok(kept) => kept,

            Err(error) => {
                let _ = fs::remove_file(lock);

                return match error.kind() {
                    io::ErrorKind::AddrInUse => Ok(None),
                    _ => Err(error),
                };
            }
        };

        let listener = match fs::remove_file(socket) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => UnixListener::bind(socket),
        };
        let listener = listener.and_then(|listener| {
            fs::set_permissions(socket, fs::Permissions::from_mode(ONLY_THE_OWNER))?;
            Ok(listener)
        });

        match listener {
            Ok(listener) => Ok(Some(Self {
                number,
                listener,
                socket: socket.to_path_buf(),
                lock: lock.to_path_buf(),
                _name_kept_from_others: kept,
            })),

            Err(error) => {
                let _ = fs::remove_file(lock);

                match error.kind() {
                    io::ErrorKind::PermissionDenied | io::ErrorKind::AddrInUse => Ok(None),
                    _ => Err(error),
                }
            }
        }
    }
}

impl Drop for X11Door {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket);
        let _ = fs::remove_file(&self.lock);
    }
}

fn name_kept_from_others(socket: &Path) -> io::Result<OwnedFd> {
    let name = SocketAddrUnix::new_abstract_name(socket.as_os_str().as_bytes())?;
    let kept = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC,
        None,
    )?;

    bind(&kept, &name)?;
    Ok(kept)
}

fn is_there_for_all(sockets: &Path) -> io::Result<()> {
    const FOR_ALL: u32 = 0o1777;

    match fs::DirBuilder::new().mode(FOR_ALL).create(sockets) {
        Ok(()) => return fs::set_permissions(sockets, fs::Permissions::from_mode(FOR_ALL)),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }

    let told = fs::symlink_metadata(sockets)?;
    let is_ours = told.uid() == 0 || told.uid() == rustix::process::getuid().as_raw();
    let is_kept_apart = told.mode() & 0o1000 != 0 || told.mode() & 0o022 == 0;

    if told.is_dir() && is_ours && is_kept_apart {
        Ok(())
    } else {
        Err(io::Error::from(Errno::PERM))
    }
}

fn is_locked_by_us(lock: &Path) -> io::Result<bool> {
    const TRIES: usize = 2;

    for _ in 0..TRIES {
        let made = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o444)
            .open(lock);

        match made {
            Ok(mut made) => {
                writeln!(made, "{:>10}", process::id())?;
                return Ok(true);
            }

            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }

        if is_still_held(lock) || fs::remove_file(lock).is_err() {
            return Ok(false);
        }
    }

    Ok(false)
}

fn is_still_held(lock: &Path) -> bool {
    const LONGEST: u64 = 64;

    let mut text = String::new();

    let opened = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed())
        .open(lock);
    let read = opened.and_then(|file| {
        if !file.metadata()?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        io::Read::read_to_string(&mut io::Read::take(file, LONGEST), &mut text)
    });

    if let Err(error) = read {
        return error.kind() != io::ErrorKind::NotFound;
    }

    text.trim()
        .parse()
        .ok()
        .and_then(Pid::from_raw)
        .is_none_or(|holder| rustix::process::test_kill_process(holder) != Err(Errno::SRCH))
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        io::ErrorKind,
        os::unix::{
            fs::{PermissionsExt, symlink},
            net::UnixStream,
        },
        path::PathBuf,
        process,
    };

    use rustix::fs::{CWD, FileType, Mode, mknodat};

    use super::{X11Door, name_kept_from_others};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-x11-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn each_session_has_a_number_of_its_own_and_gives_it_back() {
        let folder = Folder::new("numbers");
        let first = X11Door::opened_in(&folder.0).unwrap();
        let second = X11Door::opened_in(&folder.0).unwrap();

        assert_eq!((first.name(), second.name()), (":0".into(), ":1".into()));
        assert!(UnixStream::connect(folder.0.join(".X11-unix/X1")).is_ok());

        drop(first);

        assert!(!folder.0.join(".X0-lock").exists());
        assert_eq!(X11Door::opened_in(&folder.0).unwrap().name(), ":0");
    }

    #[test]
    fn the_name_by_which_other_servers_look_for_a_free_number_is_kept_from_them() {
        let folder = Folder::new("kept");
        let door = X11Door::opened_in(&folder.0).unwrap();
        let socket = folder.0.join(".X11-unix/X0");
        let taken = || name_kept_from_others(&socket).map(drop);

        assert_eq!(taken().unwrap_err().kind(), ErrorKind::AddrInUse);

        drop(door);

        assert!(taken().is_ok());
    }

    #[test]
    fn a_number_left_by_a_server_that_died_is_taken_and_one_in_use_is_not() {
        let folder = Folder::new("left");
        let sockets = folder.0.join(".X11-unix");

        fs::create_dir(&sockets).unwrap();
        fs::write(
            folder.0.join(".X0-lock"),
            format!("{:>10}\n", process::id()),
        )
        .unwrap();
        fs::write(folder.0.join(".X1-lock"), format!("{:>10}\n", i32::MAX)).unwrap();
        fs::write(sockets.join("X1"), "").unwrap();

        assert_eq!(X11Door::opened_in(&folder.0).unwrap().name(), ":1");
    }

    #[test]
    fn what_another_person_leaves_in_place_of_a_lock_holds_up_nobody() {
        let folder = Folder::new("pipes");
        let at = |name: &str| folder.0.join(name);

        mknodat(CWD, at(".X0-lock"), FileType::Fifo, Mode::RUSR, 0).unwrap();
        symlink("/dev/zero", at(".X1-lock")).unwrap();

        assert_eq!(X11Door::opened_in(&folder.0).unwrap().name(), ":2");
    }

    #[test]
    fn a_folder_that_others_may_change_is_not_trusted() {
        let folder = Folder::new("others");
        let sockets = folder.0.join(".X11-unix");

        fs::create_dir(&sockets).unwrap();
        fs::set_permissions(&sockets, fs::Permissions::from_mode(0o777)).unwrap();

        assert!(X11Door::opened_in(&folder.0).is_err());
    }
}

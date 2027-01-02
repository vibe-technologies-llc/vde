use std::{
    env, fs, io,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use fuser::{Config, MountOption, Session, SessionACL};
use rustix::io::Errno;
use vde_shares::{Joined, SUBTYPE, let_go};

use crate::{fuse::Fuse, served::Served};

pub fn is_fuse_here() -> bool {
    let has_a_helper = env::var_os("PATH").is_some_and(|path| {
        env::split_paths(&path).any(|folder| folder.join("fusermount3").is_file())
    });

    has_a_helper && Path::new("/dev/fuse").exists()
}

pub fn clears_what_is_dead() {
    const PATIENCE: Duration = Duration::from_millis(500);

    for joined in Joined::now() {
        let (Joined::Computer { at, .. } | Joined::Phone { at, .. }) = joined else {
            continue;
        };
        let (says, heard) = mpsc::channel();
        let asked = at.clone();

        thread::spawn(move || says.send(rustix::fs::statvfs(&asked).err()));

        if heard.recv_timeout(PATIENCE) == Ok(Some(Errno::NOTCONN)) {
            match let_go(&at) {
                Ok(()) => removes(&at),
                Err(error) => eprintln!("vde-afar: {error}"),
            }
        }
    }
}

pub fn is_mounted(at: &Path) -> bool {
    Joined::now().iter().any(|joined| joined.at() == at)
}

pub fn made(at: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(at)
}

pub fn removes(at: &Path) {
    if let Err(error) = fs::remove_dir(at)
        && !matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::ResourceBusy
        )
    {
        eprintln!("vde-afar: {} is left: {error}", at.display());
    }
}

pub fn mounted<S: Served>(
    served: &Arc<S>,
    source: &str,
    at: &Path,
) -> io::Result<Session<Fuse<S>>> {
    let mut config = Config::default();

    config.acl = SessionACL::Owner;
    config.mount_options = vec![
        MountOption::FSName(source.to_owned()),
        MountOption::Subtype(SUBTYPE.to_owned()),
        MountOption::NoSuid,
        MountOption::NoDev,
        MountOption::NoAtime,
        MountOption::DefaultPermissions,
        MountOption::AutoUnmount,
    ];

    match Session::new(Fuse::over(Arc::clone(served)), at, &config) {
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
            config
                .mount_options
                .retain(|option| *option != MountOption::AutoUnmount);
            Session::new(Fuse::over(Arc::clone(served)), at, &config)
        }

        session => session,
    }
}

pub fn shown_in(at: &Path, below: &Path) -> PathBuf {
    at.join(below.strip_prefix("/").unwrap_or(below))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::shown_in;

    #[test]
    fn a_folder_of_the_other_computer_is_shown_below_where_it_is_mounted() {
        let at = Path::new("/run/a");

        assert_eq!(
            shown_in(at, Path::new("/home/ada")),
            PathBuf::from("/run/a/home/ada")
        );
        assert_eq!(shown_in(at, Path::new("/")), PathBuf::from("/run/a/"));
    }
}

use std::{
    fs,
    os::fd::OwnedFd,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    fs::{FlockOperation, Mode, OFlags, flock, open},
    io::Errno,
};

use crate::{
    error::{Error, Result},
    screens::PROFILES,
    settings::{Settings, place},
    trial::Trial,
};

const PATIENCE: Duration = Duration::from_secs(2);
const PAUSE: Duration = Duration::from_millis(5);

pub struct Lock {
    given: PathBuf,
    path: PathBuf,
    _file: Option<OwnedFd>,
}

impl Lock {
    pub fn on_settings() -> Result<Self> {
        Self::on(&place()?)
    }

    pub fn on(path: &Path) -> Result<Self> {
        Self::on_for(path, PATIENCE)
    }

    pub fn on_for(path: &Path, at_most: Duration) -> Result<Self> {
        let given = path.to_path_buf();
        let real = fs::canonicalize(path).unwrap_or_else(|_| given.clone());
        let folder = real.parent().unwrap_or(Path::new("/"));

        fs::create_dir_all(folder).map_err(|source| Error::Write {
            path: real.clone(),
            source,
        })?;

        let lock = lock_of(&real);
        let file = open(
            &lock,
            OFlags::RDONLY | OFlags::CREATE | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|errno| Error::Write {
            path: lock.clone(),
            source: errno.into(),
        })?;
        let until = Instant::now() + at_most;

        loop {
            match flock(&file, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => {
                    return Ok(Self {
                        given,
                        path: real,
                        _file: Some(file),
                    });
                }

                Err(Errno::OPNOTSUPP | Errno::NOLCK | Errno::INVAL) => {
                    return Ok(Self {
                        given,
                        path: real,
                        _file: None,
                    });
                }

                Err(Errno::INTR) => {}

                Err(Errno::WOULDBLOCK) => {
                    let left = until.saturating_duration_since(Instant::now());

                    if left.is_zero() {
                        return Err(Error::Busy { path: real });
                    }

                    thread::sleep(left.min(PAUSE));
                }

                Err(errno) => {
                    return Err(Error::Write {
                        path: lock,
                        source: errno.into(),
                    });
                }
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn trial(&self) -> Trial {
        Trial::of(&self.given)
    }

    pub fn profiles_folder(&self) -> PathBuf {
        self.given.with_file_name(PROFILES)
    }

    pub fn read(&self) -> Result<Settings> {
        Settings::read(&self.path)
    }

    pub fn write(&self, settings: &Settings) -> Result<()> {
        settings.write(&self.path)
    }

    pub fn change(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut settings = self.read()?;

        change(&mut settings);
        self.write(&settings)?;
        Ok(settings)
    }
}

pub(crate) fn lock_of(settings: &Path) -> PathBuf {
    settings.with_added_extension("lock")
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::PathBuf,
        process::{self, Command},
        sync::{Arc, Barrier},
        thread,
        time::Duration,
    };

    use vde_core::Edge;
    use vde_theme::Appearance;

    use super::Lock;
    use crate::{Error, Settings};

    const CHILD_PATH: &str = "VDE_LOCK_TEST_PATH";

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-lock-{name}-{}", process::id()));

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
    fn many_threads_changing_different_settings_at_once_lose_none() {
        let folder = Folder::new("threads");
        let path = Arc::new(folder.0.join("settings.toml"));
        let start = Arc::new(Barrier::new(8));
        let changes: [fn(&mut Settings); 8] = [
            |settings| settings.appearance = Appearance::Light,
            |settings| settings.desks.count = 7,
            |settings| settings.panel.edge = Edge::Top,
            |settings| settings.panel.thickness = 60,
            |settings| settings.clipboard.keeps = 42,
            |settings| settings.notifications.at_most = 9,
            |settings| settings.rest.darkens_after = 25,
            |settings| settings.files.icon_size = 128,
        ];

        let threads: Vec<_> = changes
            .into_iter()
            .map(|change| {
                let path = Arc::clone(&path);
                let start = Arc::clone(&start);

                thread::spawn(move || {
                    start.wait();
                    Settings::change_at(&path, change).unwrap();
                })
            })
            .collect();

        for handle in threads {
            handle.join().unwrap();
        }

        let settings = Settings::read(&path).unwrap();

        assert_eq!(settings.appearance, Appearance::Light);
        assert_eq!(settings.desks.count, 7);
        assert_eq!(settings.panel.edge, Edge::Top);
        assert_eq!(settings.panel.thickness, 60);
        assert_eq!(settings.clipboard.keeps, 42);
        assert_eq!(settings.notifications.at_most, 9);
        assert_eq!(settings.rest.darkens_after, 25);
        assert_eq!(settings.files.icon_size, 128);
    }

    #[test]
    fn a_second_process_changing_the_file_at_once_loses_nothing() {
        let folder = Folder::new("process");
        let path = folder.0.join("settings.toml");
        let held = Lock::on(&path).unwrap();

        let mut child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "lock::tests::second_process_helper",
                "--nocapture",
            ])
            .env(CHILD_PATH, &path)
            .spawn()
            .unwrap();

        thread::sleep(Duration::from_millis(50));
        held.change(|settings| settings.desks.count = 6).unwrap();
        drop(held);

        let status = child.wait().unwrap();

        assert!(status.success());

        let settings = Settings::read(&path).unwrap();

        assert_eq!(settings.desks.count, 6);
        assert_eq!(settings.panel.edge, Edge::Left);
    }

    #[test]
    fn second_process_helper() {
        let Ok(path) = env::var(CHILD_PATH) else {
            return;
        };

        Settings::change_at(&PathBuf::from(path), |settings| {
            settings.panel.edge = Edge::Left;
        })
        .unwrap();
    }

    #[test]
    fn a_lock_held_by_another_fails_after_its_time_and_leaves_the_file_untouched() {
        let folder = Folder::new("busy");
        let path = folder.0.join("settings.toml");

        fs::write(&path, "version = 1\nappearance = \"dark\"\n").unwrap();

        let held = Lock::on(&path).unwrap();
        let outcome = Lock::on_for(&path, Duration::from_millis(40));

        assert!(matches!(outcome, Err(Error::Busy { .. })));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "version = 1\nappearance = \"dark\"\n"
        );

        drop(held);
    }

    #[test]
    fn a_lock_let_go_in_time_is_waited_for() {
        let folder = Folder::new("waited");
        let path = folder.0.join("settings.toml");
        let held = Lock::on(&path).unwrap();
        let releaser = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            drop(held);
        });

        let lock = Lock::on_for(&path, Duration::from_secs(1)).unwrap();

        lock.change(|settings| settings.clipboard.keeps = 12)
            .unwrap();
        releaser.join().unwrap();

        assert_eq!(Settings::read(&path).unwrap().clipboard.keeps, 12);
    }

    #[test]
    fn a_link_to_the_settings_is_locked_beside_what_it_leads_to_and_stays_a_link() {
        let folder = Folder::new("link");
        let target = folder.0.join("target");
        let link_folder = folder.0.join("link");
        let kept = target.join("kept.toml");
        let path = link_folder.join("settings.toml");

        fs::create_dir_all(&target).unwrap();
        fs::create_dir_all(&link_folder).unwrap();
        fs::write(&kept, "").unwrap();
        symlink(&kept, &path).unwrap();

        Settings::change_at(&path, |settings| settings.appearance = Appearance::Light).unwrap();

        let lock = target.join("kept.toml.lock");
        let mode = fs::metadata(&lock).unwrap().permissions().mode() & 0o777;

        assert!(path.is_symlink());
        assert!(lock.exists());
        assert_eq!(mode, 0o600);
        assert!(!link_folder.join("settings.toml.lock").exists());
        assert_eq!(Settings::read(&kept).unwrap().appearance, Appearance::Light);
    }

    #[test]
    fn what_the_person_wrote_beside_it_survives_a_change() {
        let folder = Folder::new("comments");
        let path = folder.0.join("settings.toml");

        fs::write(
            &path,
            "# mine\nappearance = \"light\" # at night\nof-the-future = 3\n",
        )
        .unwrap();

        Settings::change_at(&path, |settings| settings.desks.count = 7).unwrap();

        let text = fs::read_to_string(&path).unwrap();

        assert!(text.contains("# mine\nappearance = \"light\" # at night\nof-the-future = 3"));
        assert_eq!(Settings::read(&path).unwrap().desks.count, 7);
    }

    #[test]
    fn a_folder_that_cannot_be_written_fails_to_change() {
        let folder = Folder::new("readonly");
        let path = folder.0.join("settings.toml");

        fs::set_permissions(&folder.0, fs::Permissions::from_mode(0o500)).unwrap();

        let outcome = Settings::change_at(&path, |settings| settings.desks.count = 5);

        fs::set_permissions(&folder.0, fs::Permissions::from_mode(0o700)).unwrap();

        assert!(matches!(outcome, Err(Error::Write { .. })));
    }
}

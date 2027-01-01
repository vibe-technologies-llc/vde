use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use rustix::fs::OFlags;

use crate::{Result, Settings, Wallpaper, error::Error, settings::place};

const TOLD: &str = "settings.toml";
const PICTURE: &str = "picture-";

impl Settings {
    pub fn is_shown_at_the_login(&self, folder: &Path) -> Result<()> {
        if !folder.is_dir() {
            return Ok(());
        }

        let mut shown = Self::default();

        shown.looks_like(self);
        shown.screens.clone_from(&self.screens);

        for screen in shown.screens.values_mut() {
            screen.profile = None;
        }

        let mut copied = HashMap::new();

        for picture in pictures_of(&mut shown.wallpaper) {
            let at = copied.len();

            picture.clone_from(copied.entry(picture.clone()).or_insert_with(|| {
                let copy = folder.join(format!("{PICTURE}{at}"));

                copied_when_it_changed(picture, &copy).map_or_else(|_| PathBuf::new(), |()| copy)
            }));
        }

        without_empty_pictures(&mut shown.wallpaper);

        let is_of_no_use = |name: &str| {
            name.strip_prefix(PICTURE)
                .and_then(|at| at.parse::<usize>().ok())
                .is_some_and(|at| at >= copied.len())
        };

        for left in fs::read_dir(folder).into_iter().flatten().flatten() {
            if left.file_name().to_str().is_some_and(is_of_no_use) {
                let _ = fs::remove_file(left.path());
            }
        }

        let at = folder.join(TOLD);

        Self::change_at(&at, |settings| *settings = shown)?;
        may_be_read(&at).map_err(|source| Error::Write { path: at, source })
    }

    pub fn wears_the_look_in(folder: &Path, with_its_screens: bool) -> Result<Self> {
        Self::wears_at(&place()?, folder, with_its_screens)
    }

    fn wears_at(own: &Path, folder: &Path, with_its_screens: bool) -> Result<Self> {
        const LONGEST: u64 = 256 * 1024;

        let at = folder.join(TOLD);
        let unread = |source| Error::Read {
            path: at.clone(),
            source,
        };

        let mut text = String::new();

        a_plain_file(&at)
            .map_err(unread)?
            .take(LONGEST)
            .read_to_string(&mut text)
            .map_err(unread)?;

        let mut look = Self::parsed(&at, &text)?;

        for picture in pictures_of(&mut look.wallpaper) {
            let is_theirs = picture.parent() == Some(folder) && a_plain_file(picture).is_ok();

            if !is_theirs {
                *picture = PathBuf::new();
            }
        }

        without_empty_pictures(&mut look.wallpaper);

        Self::change_at(own, |settings| {
            settings.looks_like(&look);

            if with_its_screens {
                settings.screens = look.screens;
            }
        })
    }

    fn looks_like(&mut self, other: &Self) {
        self.appearance = other.appearance;
        self.accent = other.accent.clone();
        self.language = other.language;
        self.text = other.text.clone();
        self.icons = other.icons.clone();
        self.pointer = other.pointer.clone();
        self.motion = other.motion.clone();
        self.glass = other.glass.clone();
        self.time = other.time.clone();
        self.wallpaper = other.wallpaper.clone();
    }
}

fn pictures_of(wallpaper: &mut Wallpaper) -> impl Iterator<Item = &mut PathBuf> {
    wallpaper.picture.iter_mut().chain(
        wallpaper
            .screens
            .values_mut()
            .filter_map(|screen| screen.picture.as_mut()),
    )
}

fn without_empty_pictures(wallpaper: &mut Wallpaper) {
    let is_one = |picture: &PathBuf| !picture.as_os_str().is_empty();

    wallpaper.picture = wallpaper.picture.take().filter(is_one);

    for screen in wallpaper.screens.values_mut() {
        screen.picture = screen.picture.take().filter(is_one);
    }
}

fn a_plain_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed())
        .open(path)?;

    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

fn may_be_read(path: &Path) -> io::Result<()> {
    const BY_WHO_MAY_ENTER_THE_FOLDER: u32 = 0o644;

    fs::set_permissions(
        path,
        fs::Permissions::from_mode(BY_WHO_MAY_ENTER_THE_FOLDER),
    )
}

fn copied_when_it_changed(picture: &Path, copy: &Path) -> io::Result<()> {
    const LARGEST: u64 = 64 * 1024 * 1024;

    let told = fs::metadata(picture)?;
    let changed_at = told.modified()?;

    let is_the_same = fs::metadata(copy).is_ok_and(|copied| {
        copied.len() == told.len() && copied.modified().is_ok_and(|at| at == changed_at)
    });

    if is_the_same {
        return Ok(());
    }

    if !told.is_file() || told.len() > LARGEST {
        return Err(io::ErrorKind::FileTooLarge.into());
    }

    let beside = copy.with_added_extension("new");

    fs::copy(picture, &beside)?;
    File::options()
        .write(true)
        .open(&beside)?
        .set_modified(changed_at)?;
    may_be_read(&beside)?;
    fs::rename(&beside, copy)
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::symlink, path::PathBuf, process};

    use vde_theme::Appearance;

    use crate::{Screen, Settings};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-login-look-{name}-{}", process::id()));

            fs::create_dir_all(folder.join("look")).unwrap();
            Self(folder)
        }

        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn of_a_person(folder: &Folder) -> Settings {
        let picture = folder.at("hills.jpg");
        let mut settings = Settings {
            appearance: Appearance::Light,
            ..Settings::default()
        };

        fs::write(&picture, "hills").unwrap();
        settings.wallpaper.picture = Some(picture);
        settings.keyboard.layout = Some("pl".to_owned());
        settings.screens.insert(
            "DP-1".to_owned(),
            Screen {
                is_main: true,
                profile: Some("mine.icc".to_owned()),
                ..Screen::default()
            },
        );
        settings
    }

    #[test]
    fn the_login_screen_looks_like_the_desktop_of_the_person() {
        let folder = Folder::new("worn");
        let (look, own) = (folder.at("look"), folder.at("own.toml"));

        Settings::change_at(&own, |settings| {
            settings.keyboard.layout = Some("de".to_owned());
        })
        .unwrap();
        of_a_person(&folder).is_shown_at_the_login(&look).unwrap();

        let worn = Settings::wears_at(&own, &look, true).unwrap();
        let picture = worn.wallpaper.picture.unwrap();

        assert_eq!(worn.appearance, Appearance::Light);
        assert_eq!(picture.parent(), Some(look.as_path()));
        assert_eq!(fs::read_to_string(picture).unwrap(), "hills");
        assert_eq!(worn.keyboard.layout.as_deref(), Some("de"));
        assert!(worn.screens["DP-1"].is_main);
        assert_eq!(worn.screens["DP-1"].profile, None);
    }

    #[test]
    fn a_picture_that_is_no_longer_shown_is_not_kept() {
        let folder = Folder::new("left");
        let look = folder.at("look");
        let mut settings = of_a_person(&folder);

        settings.is_shown_at_the_login(&look).unwrap();

        assert!(look.join("picture-0").exists());

        settings.wallpaper.picture = None;
        settings.is_shown_at_the_login(&look).unwrap();

        assert!(!look.join("picture-0").exists());
    }

    #[test]
    fn a_picture_that_leads_out_of_the_folder_of_the_person_is_not_shown() {
        let folder = Folder::new("led");
        let (look, own) = (folder.at("look"), folder.at("own.toml"));

        of_a_person(&folder).is_shown_at_the_login(&look).unwrap();
        fs::remove_file(look.join("picture-0")).unwrap();
        symlink("/etc/hostname", look.join("picture-0")).unwrap();

        let worn = Settings::wears_at(&own, &look, false).unwrap();

        assert_eq!(worn.wallpaper.picture, None);
        assert!(worn.screens.is_empty());

        fs::remove_file(look.join("settings.toml")).unwrap();
        symlink("/etc/hostname", look.join("settings.toml")).unwrap();

        assert!(Settings::wears_at(&own, &look, false).is_err());
    }

    #[test]
    fn nothing_is_told_where_no_login_screen_of_this_desktop_is() {
        let folder = Folder::new("none");
        let nowhere = folder.at("nowhere");

        of_a_person(&folder)
            .is_shown_at_the_login(&nowhere)
            .unwrap();

        assert!(!nowhere.exists());
    }
}

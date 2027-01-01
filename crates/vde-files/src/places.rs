use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use vde_core::{address_of, path_of};
use vde_programs::{own_folder_said_in, own_folders, written_whole};
use vde_toolkit::widgets::Icon;
use vde_work::{Bin, name_of};

use crate::words;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub key: &'static str,
    pub path: PathBuf,
    pub name: String,
    pub icon: &'static str,
    pub sign: Icon,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    pub own: Vec<Place>,
    pub favourites: Vec<Place>,
}

impl Places {
    pub fn known() -> Self {
        Self {
            own: own(&home(), "", |_| false),
            favourites: Vec::new(),
        }
    }

    pub fn here() -> Self {
        Self {
            own: own(&home(), &own_folders(), Path::is_dir),
            favourites: favourites_in(&fs::read_to_string(bookmarks()).unwrap_or_default()),
        }
    }

    pub fn icon_of(&self, path: &Path) -> Option<&'static str> {
        self.own
            .iter()
            .find(|place| place.path == path)
            .map(|place| place.icon)
    }

    pub fn bin(&self) -> Option<&Path> {
        self.own
            .iter()
            .find(|place| place.sign == Icon::Trash)
            .map(|place| place.path.as_path())
    }

    pub fn is_a_favourite(&self, path: &Path) -> bool {
        self.favourites.iter().any(|place| place.path == path)
    }

    pub fn keep(&mut self, path: &Path, is_kept: bool) {
        self.favourites.retain(|place| place.path != path);

        if is_kept {
            self.favourites.push(favourite(path.to_path_buf(), ""));
        }
    }
}

pub fn write_a_favourite(path: &Path, is_kept: bool) -> io::Result<()> {
    write_into(&bookmarks(), path, is_kept)
}

fn write_into(file: &Path, path: &Path, is_kept: bool) -> io::Result<()> {
    let before = match fs::read_to_string(file) {
        Ok(before) => before,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let is_of_it = |line: &str| {
        let address = line.split_once(' ').map_or(line, |(address, _)| address);

        path_of(address).is_some_and(|known| known == path)
    };

    let after: String = before
        .lines()
        .filter(|line| !is_of_it(line))
        .map(str::to_owned)
        .chain(is_kept.then(|| address_of(path)))
        .map(|line| format!("{line}\n"))
        .collect();

    written_whole(file, &after)
}

fn home() -> PathBuf {
    env::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

fn favourite(path: PathBuf, name: &str) -> Place {
    Place {
        name: if name.is_empty() {
            name_of(&path)
        } else {
            name.to_owned()
        },
        key: "",
        path,
        icon: "folder",
        sign: Icon::Folder,
    }
}

fn of_settings() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".config")))
        .unwrap_or_default()
}

fn bookmarks() -> PathBuf {
    of_settings().join("gtk-3.0/bookmarks")
}

fn own(home: &Path, said: &str, is_there: impl Fn(&Path) -> bool) -> Vec<Place> {
    type Label = fn() -> &'static str;

    const KNOWN: [(&str, &str, &str, Label, &str, Icon); 7] = [
        (
            "desktop",
            "XDG_DESKTOP_DIR",
            "Desktop",
            words::place_desktop,
            "user-desktop",
            Icon::Screen,
        ),
        (
            "documents",
            "XDG_DOCUMENTS_DIR",
            "Documents",
            words::place_documents,
            "folder-documents",
            Icon::File,
        ),
        (
            "downloads",
            "XDG_DOWNLOAD_DIR",
            "Downloads",
            words::place_downloads,
            "folder-download",
            Icon::Fetch,
        ),
        (
            "music",
            "XDG_MUSIC_DIR",
            "Music",
            words::place_music,
            "folder-music",
            Icon::Music,
        ),
        (
            "pictures",
            "XDG_PICTURES_DIR",
            "Pictures",
            words::place_pictures,
            "folder-pictures",
            Icon::Image,
        ),
        (
            "videos",
            "XDG_VIDEOS_DIR",
            "Videos",
            words::place_videos,
            "folder-videos",
            Icon::Strip,
        ),
        (
            "public",
            "XDG_PUBLICSHARE_DIR",
            "Public",
            words::place_public,
            "folder-publicshare",
            Icon::Person,
        ),
    ];

    let place = |key, path: PathBuf, name: &str, icon, sign| Place {
        key,
        path,
        name: name.to_owned(),
        icon,
        sign,
    };
    let of_the_person = KNOWN
        .into_iter()
        .filter_map(|(key, told_as, usual, name, icon, sign)| {
            let path = own_folder_said_in(said, home, told_as, usual);

            (path != home && is_there(&path)).then(|| place(key, path, name(), icon, sign))
        });

    std::iter::once(place(
        "home",
        home.to_path_buf(),
        words::place_home(),
        "user-home",
        Icon::House,
    ))
    .chain(of_the_person)
    .chain([place(
        "bin",
        Bin::of_the_person().files(),
        words::place_bin(),
        "user-trash",
        Icon::Trash,
    )])
    .collect()
}

fn favourites_in(text: &str) -> Vec<Place> {
    text.lines()
        .filter_map(|line| {
            let (address, name) = line.split_once(' ').unwrap_or((line, ""));

            Some(favourite(path_of(address)?, name))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process,
    };

    use super::{favourites_in, own, write_into};

    #[test]
    fn a_favourite_is_kept_and_dropped_without_touching_what_others_wrote() {
        let folder = env::temp_dir().join(format!("vde-files-places-{}", process::id()));
        let file = folder.join("bookmarks");

        write_into(&file, Path::new("/a b"), true).unwrap();

        assert_eq!(fs::read_to_string(&file).unwrap(), "file:///a%20b\n");

        fs::write(&file, "smb://host/x\nfile:///srv/c Work\nfile:///a%20b\n").unwrap();
        write_into(&file, Path::new("/a b"), false).unwrap();

        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "smb://host/x\nfile:///srv/c Work\n"
        );

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn favourites_are_those_of_every_other_program() {
        let named: Vec<(String, PathBuf)> =
            favourites_in("file:///srv/a%20b\nfile:///srv/c Work\nsmb://host/x\n")
                .into_iter()
                .map(|place| (place.name, place.path))
                .collect();

        assert_eq!(
            named,
            [
                ("a b".to_owned(), PathBuf::from("/srv/a b")),
                ("Work".to_owned(), PathBuf::from("/srv/c"))
            ]
        );
    }

    #[test]
    fn folders_of_the_person_are_where_they_say_they_are() {
        let places = own(
            Path::new("/"),
            "# made up\nXDG_DOWNLOAD_DIR=\"/usr\"\nXDG_MUSIC_DIR=\"$HOME/etc\"\nXDG_VIDEOS_DIR=\"/none\"\n",
            Path::is_dir,
        );
        let of = |name: &str| {
            places
                .iter()
                .find(|place| place.name == name)
                .map(|place| place.path.clone())
        };

        assert_eq!(of("Home"), Some(PathBuf::from("/")));
        assert_eq!(of("Downloads"), Some(PathBuf::from("/usr")));
        assert_eq!(of("Music"), Some(PathBuf::from("/etc")));
        assert_eq!(of("Videos"), None);
    }
}

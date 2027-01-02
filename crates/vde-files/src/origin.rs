use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

use vde_programs::{found, is_an_app_id, of_data, said_in};
use vde_sqlite::Database;

use crate::{rpm, squashfs};

const MOST_OF_AN_ENTRY: u64 = 64 << 10;
const MOST_OF_A_LIST: u64 = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum From {
    Package(String),
    Flatpak(Option<String>),
    Snap,
    AppImage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub version: Option<String>,
    pub from: From,
}

#[derive(Clone, Debug)]
pub struct Installed {
    pub pacman: PathBuf,
    pub dpkg: PathBuf,
    pub rpms: Vec<PathBuf>,
    pub flatpaks: Vec<PathBuf>,
    pub snaps: Vec<PathBuf>,
}

impl Installed {
    pub fn here() -> Self {
        let own = of_data().first().map(|data| data.join("flatpak"));

        Self {
            pacman: PathBuf::from("/var/lib/pacman/local"),
            dpkg: PathBuf::from("/var/lib/dpkg"),
            rpms: ["/usr/lib/sysimage/rpm", "/var/lib/rpm"]
                .map(|folder| Path::new(folder).join("rpmdb.sqlite"))
                .to_vec(),
            flatpaks: own
                .into_iter()
                .chain([PathBuf::from("/var/lib/flatpak")])
                .collect(),
            snaps: ["/snap", "/var/lib/snapd/snap"].map(PathBuf::from).to_vec(),
        }
    }

    pub fn program(&self, path: &Path, is_run: bool) -> Option<Program> {
        if path.extension().is_some_and(|ending| ending == "desktop") {
            return self.of_an_entry(path);
        }

        let start = start_of(path)?;

        if is_an_app_image(&start) {
            let version = (start.get(10) == Some(&2))
                .then(|| squashfs::said_in(path))
                .flatten()
                .and_then(|said| said.version);

            return Some(Program {
                version,
                from: From::AppImage,
            });
        }

        let is_a_program = is_run && (start.starts_with(b"\x7fELF") || start.starts_with(b"#!"));

        is_a_program.then(|| self.in_a_snap(path).or_else(|| self.packaged(path)))?
    }

    fn of_an_entry(&self, path: &Path) -> Option<Program> {
        let text = read_at_most(path, MOST_OF_AN_ENTRY)?;
        let said = said_in(&text);

        if let Some(id) = said.get("X-Flatpak") {
            return self.flatpak(id);
        }

        if let Some(name) = said.get("X-SnapInstanceName") {
            return self.snap(name);
        }

        if let Some(version) = said.get("X-AppImage-Version") {
            return Some(Program {
                version: Some((*version).to_owned()),
                from: From::AppImage,
            });
        }

        let started = || {
            let command = said.get("TryExec").or_else(|| said.get("Exec"))?;
            let name = match command.strip_prefix('"') {
                Some(quoted) => quoted.split('"').next(),
                None => command.split_whitespace().next(),
            }?;

            found(name)
        };

        self.packaged(path)
            .or_else(|| self.program(&started()?, true))
    }

    fn packaged(&self, path: &Path) -> Option<Program> {
        let places = places_of(path);

        self.of_pacman(&places)
            .or_else(|| self.of_dpkg(&places))
            .or_else(|| self.of_rpm(&places))
    }

    fn of_rpm(&self, places: &[PathBuf]) -> Option<Program> {
        let database = self.rpms.iter().find(|database| database.is_file())?;
        let owner = rpm::owner(&Database::open_by_pages(database).ok()?, places)?;

        Some(Program {
            version: Some(owner.version),
            from: From::Package(owner.name),
        })
    }

    fn in_a_snap(&self, path: &Path) -> Option<Program> {
        places_of(path).iter().find_map(|place| {
            let mut parts = self
                .snaps
                .iter()
                .find_map(|root| place.strip_prefix(root).ok())?
                .components()
                .map(|part| part.as_os_str().to_str());

            let first = parts.next()??;
            let below = parts.next()?;

            if first == "bin" {
                self.snap(below?.split('.').next()?)
            } else {
                self.snap(first)
            }
        })
    }

    fn snap(&self, name: &str) -> Option<Program> {
        if !is_a_snap_name(name) {
            return None;
        }

        let version = self.snaps.iter().find_map(|root| {
            let about = root.join(name).join("current/meta/snap.yaml");

            version_in_the_yaml(&read_at_most(&about, MOST_OF_A_LIST)?)
        });

        Some(Program {
            version,
            from: From::Snap,
        })
    }

    fn of_pacman(&self, places: &[PathBuf]) -> Option<Program> {
        let listed: Vec<&str> = places
            .iter()
            .filter_map(|place| place.to_str()?.strip_prefix('/'))
            .collect();

        let held = fs::read_dir(&self.pacman)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|package| has_a_line(&package.join("files"), &listed))?;
        let about = read_at_most(&held.join("desc"), MOST_OF_AN_ENTRY)?;
        let told = |heading| {
            about
                .lines()
                .skip_while(|line| *line != heading)
                .nth(1)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
        };

        Some(Program {
            version: told("%VERSION%"),
            from: From::Package(told("%NAME%")?),
        })
    }

    fn of_dpkg(&self, places: &[PathBuf]) -> Option<Program> {
        let listed: Vec<&str> = places
            .iter()
            .filter_map(|place| place.to_str())
            .flat_map(|place| {
                [
                    Some(place),
                    place
                        .strip_prefix("/usr")
                        .filter(|_| place.starts_with("/usr/")),
                ]
            })
            .flatten()
            .collect();

        let held = fs::read_dir(self.dpkg.join("info"))
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|list| list.extension().is_some_and(|ending| ending == "list"))
            .find(|list| has_a_line(list, &listed))?;
        let name = held.file_stem()?.to_str()?.split(':').next()?.to_owned();

        Some(Program {
            version: version_in_the_status(&self.dpkg.join("status"), &name),
            from: From::Package(name),
        })
    }

    fn flatpak(&self, id: &str) -> Option<Program> {
        if !is_an_app_id(id) {
            return None;
        }

        let installed = self
            .flatpaks
            .iter()
            .find(|root| root.join("app").join(id).is_dir());
        let version = installed.and_then(|root| {
            let files = root.join("app").join(id).join("current/active/files/share");

            ["metainfo", "appdata"]
                .iter()
                .flat_map(|folder| {
                    ["metainfo.xml", "appdata.xml"]
                        .map(|ending| files.join(folder).join(format!("{id}.{ending}")))
                })
                .find_map(|about| newest_release(&read_at_most(&about, MOST_OF_A_LIST)?))
        });
        let remote = installed.and_then(|root| {
            fs::read_dir(root.join("repo/refs/remotes"))
                .ok()?
                .filter_map(Result::ok)
                .find(|remote| remote.path().join("app").join(id).is_dir())
                .and_then(|remote| remote.file_name().into_string().ok())
        });

        Some(Program {
            version,
            from: From::Flatpak(remote),
        })
    }
}

fn places_of(path: &Path) -> Vec<PathBuf> {
    let mut places = vec![path.to_path_buf()];

    if let Ok(real) = fs::canonicalize(path)
        && real != path
    {
        places.push(real);
    }

    places
}

fn is_a_snap_name(name: &str) -> bool {
    let (snap, instance) = name
        .split_once('_')
        .map_or((name, None), |(snap, instance)| (snap, Some(instance)));
    let is_made_of = |part: &str, also: &[u8]| {
        !part.is_empty()
            && part.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || also.contains(&byte)
            })
    };

    is_made_of(snap, b"-") && instance.is_none_or(|instance| is_made_of(instance, b""))
}

fn version_in_the_yaml(yaml: &str) -> Option<String> {
    let said = yaml
        .lines()
        .find_map(|line| line.strip_prefix("version:"))?
        .trim();
    let quoted = |mark| said.strip_prefix(mark)?.split(mark).next();

    let version = quoted('"')
        .or_else(|| quoted('\''))
        .or_else(|| said.split(" #").next())?
        .trim();

    (!version.is_empty() && !version.starts_with('#')).then(|| version.to_owned())
}

fn start_of(path: &Path) -> Option<Vec<u8>> {
    let (file, _) = vde_picture::opened(path).ok()?;
    let mut start = Vec::new();

    file.take(16).read_to_end(&mut start).ok()?;
    Some(start)
}

fn is_an_app_image(start: &[u8]) -> bool {
    start.starts_with(b"\x7fELF") && matches!(start.get(8..11), Some([b'A', b'I', 1 | 2]))
}

fn read_at_most(path: &Path, most: u64) -> Option<String> {
    let (file, _) = vde_picture::opened(path).ok()?;
    let mut text = String::new();

    file.take(most).read_to_string(&mut text).ok()?;
    Some(text)
}

fn has_a_line(list: &Path, wanted: &[&str]) -> bool {
    let Ok(file) = File::open(list) else {
        return false;
    };

    BufReader::new(file.take(MOST_OF_A_LIST))
        .lines()
        .map_while(Result::ok)
        .any(|line| wanted.contains(&line.as_str()))
}

fn version_in_the_status(status: &Path, name: &str) -> Option<String> {
    let file = File::open(status).ok()?;
    let mut is_of_the_package = false;

    for line in BufReader::new(file.take(MOST_OF_A_LIST))
        .lines()
        .map_while(Result::ok)
    {
        if let Some(package) = line.strip_prefix("Package: ") {
            is_of_the_package = package == name;
        } else if is_of_the_package && let Some(version) = line.strip_prefix("Version: ") {
            return Some(version.to_owned());
        }
    }

    None
}

fn newest_release(about: &str) -> Option<String> {
    let release = about.split("<release ").nth(1)?.split('>').next()?;
    let version = release.split("version=").nth(1)?;
    let quote = version
        .chars()
        .next()
        .filter(|mark| ['"', '\''].contains(mark))?;

    version[1..]
        .split(quote)
        .next()
        .filter(|version| !version.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::symlink,
        path::{Path, PathBuf},
        process,
    };

    use super::{From, Installed, Program, newest_release, version_in_the_yaml};
    use crate::{
        rpm::tests::{DATABASE, LOG},
        squashfs::tests::{Builder, Kind, minimal_elf64},
    };

    struct Machine(PathBuf);

    impl Machine {
        fn new(name: &str) -> Self {
            let root = env::temp_dir().join(format!("vde-files-origin-{name}-{}", process::id()));

            fs::create_dir_all(&root).unwrap();
            Self(fs::canonicalize(root).unwrap())
        }

        fn put(&self, path: &str, holds: impl AsRef<[u8]>) -> PathBuf {
            let path = self.0.join(path);

            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, holds).unwrap();
            path
        }

        fn installed(&self) -> Installed {
            Installed {
                pacman: self.0.join("pacman"),
                dpkg: self.0.join("dpkg"),
                rpms: vec![self.0.join("rpm/rpmdb.sqlite")],
                flatpaks: vec![self.0.join("flatpak")],
                snaps: vec![self.0.join("snap"), self.0.join("snapd/snap")],
            }
        }

        fn program(&self, path: &Path) -> Option<Program> {
            self.installed().program(path, true)
        }

        fn packaged_by_pacman(&self, name: &str, version: &str, files: &[&Path]) {
            let listed: String = files
                .iter()
                .map(|file| format!("{}\n", file.to_str().unwrap().trim_start_matches('/')))
                .collect();

            self.put(
                &format!("pacman/{name}-{version}/files"),
                format!("%FILES%\n{listed}"),
            );
            self.put(
                &format!("pacman/{name}-{version}/desc"),
                format!("%NAME%\n{name}\n\n%VERSION%\n{version}\n\n%URL%\nhttps://example.org\n"),
            );
        }
    }

    impl Drop for Machine {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn package(name: &str, version: &str) -> Option<Program> {
        Some(Program {
            version: Some(version.to_owned()),
            from: From::Package(name.to_owned()),
        })
    }

    #[test]
    fn a_program_is_known_by_the_package_that_put_it_there() {
        let machine = Machine::new("packages");
        let program = machine.put("usr/bin/draw", b"\x7fELF and more");
        let script = machine.put("usr/bin/tidy", "#!/bin/sh\n");
        let own = machine.put("home/mine", "#!/bin/sh\n");
        let words = machine.put("usr/share/draw/words", "words");
        let link = machine.0.join("link");

        symlink(&program, &link).unwrap();
        machine.packaged_by_pacman("draw", "2.1-1", &[&program, &words]);
        machine.put(
            "dpkg/info/tidy:amd64.list",
            format!("/.\n{}\n", script.display()),
        );
        machine.put(
            "dpkg/status",
            "Package: tidier\nVersion: 9\n\nPackage: tidy\nStatus: install ok\nVersion: 1:5.6-2\n",
        );

        assert_eq!(machine.program(&program), package("draw", "2.1-1"));
        assert_eq!(machine.program(&link), package("draw", "2.1-1"));
        assert_eq!(machine.program(&script), package("tidy", "1:5.6-2"));
        assert_eq!(machine.program(&own), None);
        assert_eq!(machine.program(&words), None);
        assert_eq!(machine.installed().program(&script, false), None);
    }

    #[test]
    fn an_entry_of_the_menu_tells_of_the_program_it_starts() {
        let machine = Machine::new("entries");
        let program = machine.put("usr/bin/draw", b"\x7fELF and more");
        let entry = |name: &str, lines: &str| {
            machine.put(
                name,
                format!("[Desktop Entry]\nType=Application\n{lines}\n"),
            )
        };

        machine.packaged_by_pacman("draw", "2.1-1", &[&program]);

        let by_its_program = entry("mine.desktop", &format!("Exec={} %f", program.display()));
        let by_a_quoted_one = entry("quoted.desktop", &format!("Exec=\"{}\"", program.display()));
        let of_an_image = entry("image.desktop", "Exec=x\nX-AppImage-Version=7.4");
        let of_nothing = entry("gone.desktop", "Exec=/nowhere/at/all");

        assert_eq!(machine.program(&by_its_program), package("draw", "2.1-1"));
        assert_eq!(machine.program(&by_a_quoted_one), package("draw", "2.1-1"));
        assert_eq!(
            machine.program(&of_an_image),
            Some(Program {
                version: Some("7.4".to_owned()),
                from: From::AppImage
            })
        );
        assert_eq!(machine.program(&of_nothing), None);
    }

    #[test]
    fn a_flatpak_tells_its_newest_release_and_where_it_was_fetched_from() {
        let machine = Machine::new("flatpak");
        let id = "org.example.Draw";

        machine.put(
            &format!("flatpak/app/{id}/current/active/files/share/metainfo/{id}.metainfo.xml"),
            "<releases>\n<release date=\"2026-01-02\" version=\"3.0\">\n</release>\n\
             <release version=\"2.0\"/></releases>",
        );
        machine.put(
            &format!("flatpak/repo/refs/remotes/flathub/app/{id}/x86_64/stable"),
            "",
        );

        let entry = machine.put(
            "draw.desktop",
            format!("[Desktop Entry]\nExec=flatpak run {id}\nX-Flatpak={id}\n"),
        );
        let wrong = machine.put("wrong.desktop", "[Desktop Entry]\nX-Flatpak=../../etc\n");

        assert_eq!(
            machine.program(&entry),
            Some(Program {
                version: Some("3.0".to_owned()),
                from: From::Flatpak(Some("flathub".to_owned()))
            })
        );
        assert_eq!(machine.program(&wrong), None);
    }

    #[test]
    fn an_app_image_is_known_by_its_first_bytes() {
        let machine = Machine::new("image");
        let image = machine.put("Draw.AppImage", b"\x7fELF\x02\x01\x01\0AI\x02\0");

        assert_eq!(
            machine.installed().program(&image, false),
            Some(Program {
                version: None,
                from: From::AppImage
            })
        );
    }

    fn of_a_snap(version: &str) -> Option<Program> {
        Some(Program {
            version: Some(version.to_owned()),
            from: From::Snap,
        })
    }

    #[test]
    fn a_program_is_known_by_the_package_of_rpm_that_put_it_there() {
        let machine = Machine::new("rpm");
        let entry = machine.put("shell.desktop", "[Desktop Entry]\nExec=/usr/bin/sh\n");

        machine.put("rpm/rpmdb.sqlite", DATABASE);
        machine.put("rpm/rpmdb.sqlite-wal", LOG);

        assert_eq!(
            machine.program(Path::new("/usr/bin/sh")),
            package("shell", "5.3-3.fc44")
        );
        assert_eq!(machine.program(&entry), package("shell", "5.3-3.fc44"));
    }

    #[test]
    fn an_entry_of_a_snap_tells_the_version_the_snap_says_of_itself() {
        let machine = Machine::new("snap-entries");
        let entry = |name: &str, snap: &str| {
            machine.put(
                name,
                format!("[Desktop Entry]\nExec=x\nX-SnapInstanceName={snap}\n"),
            )
        };

        machine.put(
            "snap/draw/current/meta/snap.yaml",
            "name: draw\napps:\n  draw:\n    version: 1\nversion: '3.2'\n",
        );
        machine.put(
            "snapd/snap/ruler_two/current/meta/snap.yaml",
            "version: 2026.1 # of this year\n",
        );

        assert_eq!(
            machine.program(&entry("draw.desktop", "draw")),
            of_a_snap("3.2")
        );
        assert_eq!(
            machine.program(&entry("ruler.desktop", "ruler_two")),
            of_a_snap("2026.1")
        );
        assert_eq!(
            machine.program(&entry("gone.desktop", "gone")),
            Some(Program {
                version: None,
                from: From::Snap
            })
        );

        for wrong in ["..", "../draw", "draw/../draw", "", "Draw", "draw_", "a.b"] {
            assert_eq!(
                machine.program(&entry("wrong.desktop", wrong)),
                None,
                "{wrong}"
            );
        }
    }

    #[test]
    fn a_program_below_the_folder_of_snaps_is_of_the_snap_whose_folder_it_is_in() {
        let machine = Machine::new("snap-paths");
        let elf = b"\x7fELF and more";

        let inside = machine.put("snap/draw/7/usr/bin/draw", elf);
        let snapd = machine.put("usr/bin/snap", elf);
        let older = machine.put("snapd/snap/ruler/current/bin/ruler", elf);
        let plain = machine.0.join("snap/bin/draw");
        let of_an_app = machine.0.join("snap/bin/draw.paint");
        let own = machine.0.join("mine");

        fs::create_dir_all(plain.parent().unwrap()).unwrap();
        symlink(&snapd, &plain).unwrap();
        symlink(&snapd, &of_an_app).unwrap();
        symlink(&inside, &own).unwrap();
        machine.packaged_by_pacman("snapd", "2.70-1", &[&snapd]);
        machine.put("snap/draw/current/meta/snap.yaml", "version: \"3.2\"\n");

        for path in [&inside, &plain, &of_an_app, &own] {
            assert_eq!(
                machine.program(path),
                of_a_snap("3.2"),
                "{}",
                path.display()
            );
        }

        assert_eq!(
            machine.program(&older),
            Some(Program {
                version: None,
                from: From::Snap
            })
        );
        assert_eq!(machine.program(&snapd), package("snapd", "2.70-1"));
    }

    #[test]
    fn the_version_of_a_snap_is_the_line_at_the_top_quoted_or_not() {
        for (yaml, version) in [
            ("version: 1.2\n", Some("1.2")),
            ("version: '1.2'\n", Some("1.2")),
            ("version: \"1.2 beta\" # said\n", Some("1.2 beta")),
            ("  version: 1.2\n", None),
            ("version:\n", None),
            ("version: ''\n", None),
            ("version: # none\n", None),
            ("name: draw\n", None),
        ] {
            assert_eq!(version_in_the_yaml(yaml).as_deref(), version, "{yaml}");
        }
    }

    #[test]
    fn a_release_is_read_from_either_kind_of_quotes_and_none_from_nothing() {
        assert_eq!(
            newest_release("<release version='1.5' />").as_deref(),
            Some("1.5")
        );

        for about in [
            "",
            "<release >",
            "<release version=",
            "<release version=\"\"/>",
        ] {
            assert_eq!(newest_release(about), None, "{about}");
        }
    }

    #[test]
    fn a_type_2_app_image_tells_its_version_and_type_1_or_plain_elf_are_told_as_before() {
        let machine = Machine::new("appimage-details");
        let with_version = machine.put(
            "Draw.AppImage",
            Builder::new(Kind::Gzip)
                .file_in_fragment(
                    "draw.desktop",
                    "[Desktop Entry]\nVersion=1.5\nName=Draw\nX-AppImage-Version=4.2.1\n",
                )
                .build(),
        );
        let without_version = machine.put(
            "NoVer.AppImage",
            Builder::new(Kind::Zstd)
                .file_in_fragment("draw.desktop", "[Desktop Entry]\nVersion=1.5\nName=Draw\n")
                .build(),
        );
        let without_desktop = machine.put(
            "Empty.AppImage",
            Builder::new(Kind::Lz4)
                .file_in_fragment("readme.txt", "nothing")
                .build(),
        );
        let type_one = machine.put("Old.AppImage", minimal_elf64(b"AI\x01"));
        let plain_packaged = machine.put("usr/bin/draw", minimal_elf64(b"\0\0\0"));
        let plain_own = machine.put("home/own", minimal_elf64(b"\0\0\0"));

        machine.packaged_by_pacman("draw", "2.1-1", &[&plain_packaged]);

        assert_eq!(
            machine.installed().program(&with_version, false),
            Some(Program {
                version: Some("4.2.1".to_owned()),
                from: From::AppImage,
            })
        );
        assert_eq!(
            machine.installed().program(&without_version, false),
            Some(Program {
                version: None,
                from: From::AppImage,
            })
        );
        assert_eq!(
            machine.installed().program(&without_desktop, false),
            Some(Program {
                version: None,
                from: From::AppImage,
            })
        );
        assert_eq!(
            machine.installed().program(&type_one, false),
            Some(Program {
                version: None,
                from: From::AppImage,
            })
        );
        assert_eq!(machine.program(&plain_packaged), package("draw", "2.1-1"));
        assert_eq!(machine.program(&plain_own), None);
    }

    #[test]
    fn an_app_image_below_a_package_or_snap_is_still_told_as_an_app_image() {
        let machine = Machine::new("appimage-precedence");
        let image = Builder::new(Kind::Gzip)
            .file_in_fragment(
                "draw.desktop",
                "[Desktop Entry]\nName=Draw\nX-AppImage-Version=4.2.1\n",
            )
            .build();

        let in_snap = machine.put("snap/draw/7/usr/bin/draw", &image);
        let in_package = machine.put("usr/bin/draw.AppImage", &image);

        machine.put("snap/draw/current/meta/snap.yaml", "version: 9.9\n");
        machine.packaged_by_pacman("draw-appimage", "1.0-1", &[&in_package]);

        let expected = Some(Program {
            version: Some("4.2.1".to_owned()),
            from: From::AppImage,
        });

        assert_eq!(machine.program(&in_snap), expected);
        assert_eq!(machine.program(&in_package), expected);
    }
}

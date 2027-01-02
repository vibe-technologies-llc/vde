use std::{
    fmt::Write as _,
    fs, io,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

use xtask::{Error, Result};

const DARK: &str = "VDE";
const LIGHT: &str = "VDE-Light";
const KINDS: &str = "mimetypes";
const SHARED: [&str; 2] = ["places", "devices"];
const SIZES: [(&str, &str); 5] = [
    ("16", "-16"),
    ("20", "-20"),
    ("24", "-24"),
    ("32", "-32"),
    ("scalable", ""),
];

pub fn lay_the_icons(icons: &Path) -> Result<()> {
    let drawings = drawings();

    for (drawing, names) in known(&read(&drawings.join("names"))?) {
        let themes = if folder_of(drawing) == KINDS {
            vec![
                (DARK, drawing.to_owned()),
                (LIGHT, format!("{drawing}-light")),
            ]
        } else {
            vec![(DARK, drawing.to_owned())]
        };

        for (theme, drawing) in themes {
            for (size, ending) in SIZES {
                let from = drawings.join(format!("{drawing}{ending}.svg"));
                let into = icons.join(theme).join(folder_of(&drawing)).join(size);

                lay(&from, &into, &names)?;
            }
        }
    }

    for shared in SHARED {
        link(
            &format!("../{DARK}/{shared}"),
            &icons.join(LIGHT).join(shared),
        )?;
    }

    for (theme, after) in [
        (DARK, "Papirus-Dark,breeze-dark,Adwaita,hicolor"),
        (LIGHT, "Papirus-Light,breeze,Adwaita,hicolor"),
    ] {
        write(
            &icons.join(theme).join("index.theme"),
            about(theme, after).as_bytes(),
        )?;
    }

    Ok(())
}

fn drawings() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../vde-programs/assets/theme")
}

fn known(text: &str) -> Vec<(&str, Vec<&str>)> {
    text.lines()
        .filter_map(|line| line.split_once(": "))
        .map(|(drawing, names)| (drawing, names.split(' ').collect()))
        .collect()
}

fn folder_of(drawing: &str) -> &'static str {
    let [places, devices] = SHARED;

    if drawing.starts_with("folder") || drawing.starts_with("device-trash") {
        places
    } else if drawing.starts_with("device-") {
        devices
    } else {
        KINDS
    }
}

fn about(theme: &str, after: &str) -> String {
    let folders: Vec<(String, &str)> = SHARED
        .into_iter()
        .chain([KINDS])
        .flat_map(|folder| SIZES.map(|(size, _)| (format!("{folder}/{size}"), size)))
        .collect();
    let names: Vec<&str> = folders.iter().map(|(name, _)| name.as_str()).collect();
    let is_hidden = theme == LIGHT;

    let mut text = format!(
        "[Icon Theme]\nName={theme}\nComment=The icons and pointers of VDE\nInherits={after}\nHidden={is_hidden}\nDirectories={}\n",
        names.join(",")
    );

    for (name, size) in &folders {
        let context = match name.split('/').next() {
            Some("places") => "Places",
            Some("devices") => "Devices",
            _ => "MimeTypes",
        };
        let fits = match size.parse::<u32>() {
            Ok(size) => format!("Size={size}\nType=Fixed"),
            Err(_) => "Size=64\nMinSize=40\nMaxSize=512\nType=Scalable".to_owned(),
        };
        let _ = write!(text, "\n[{name}]\nContext={context}\n{fits}\n");
    }

    text
}

fn lay(from: &Path, into: &Path, names: &[&str]) -> Result<()> {
    let Some((first, others)) = names.split_first() else {
        return Ok(());
    };
    let first = format!("{first}.svg");

    write(&into.join(&first), read(from)?.as_bytes())?;

    others
        .iter()
        .try_for_each(|name| link(&first, &into.join(format!("{name}.svg"))))
}

fn link(to: &str, at: &Path) -> Result<()> {
    let linked = match fs::remove_file(at) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => symlink(to, at),
    };

    linked.map_err(|source| Error::Write {
        path: at.to_path_buf(),
        source,
    })
}

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let failed = |source| Error::Write {
        path: path.to_path_buf(),
        source,
    };

    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }

    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed(error)),
        _ => fs::write(path, bytes).map_err(failed),
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, env, fs, process};

    use super::{SIZES, about, drawings, known, lay_the_icons, read};

    #[test]
    fn every_drawing_is_named_once_and_every_icon_has_one_drawing() {
        let text = read(&drawings().join("names")).unwrap();
        let known = known(&text);

        let named: HashSet<&str> = known.iter().map(|(drawing, _)| *drawing).collect();
        let drawn: HashSet<String> = fs::read_dir(drawings())
            .unwrap()
            .filter_map(|file| {
                file.unwrap()
                    .path()
                    .file_stem()?
                    .to_str()
                    .map(str::to_owned)
            })
            .map(|stem| {
                let bare = SIZES
                    .iter()
                    .filter(|(_, ending)| !ending.is_empty())
                    .find_map(|(_, ending)| stem.strip_suffix(ending))
                    .unwrap_or(&stem);

                bare.strip_suffix("-light").unwrap_or(bare).to_owned()
            })
            .filter(|drawing| drawing != "names")
            .collect();
        let icons: Vec<&str> = known.iter().flat_map(|(_, icons)| icons.clone()).collect();

        assert_eq!(named.len(), known.len());
        assert_eq!(named, drawn.iter().map(String::as_str).collect());
        assert_eq!(icons.iter().collect::<HashSet<_>>().len(), icons.len());
    }

    #[test]
    fn the_theme_is_laid_out_for_dark_and_light_and_again_over_itself() {
        let icons = env::temp_dir().join(format!("vde-icon-theme-{}", process::id()));

        lay_the_icons(&icons).unwrap();
        lay_the_icons(&icons).unwrap();

        for theme in ["VDE", "VDE-Light"] {
            for icon in [
                "places/16/folder.svg",
                "places/scalable/user-trash-full.svg",
                "devices/24/drive-harddisk.svg",
                "mimetypes/20/text-rust.svg",
                "mimetypes/scalable/unknown.svg",
            ] {
                let path = icons.join(theme).join(icon);

                assert!(path.is_file(), "{}", path.display());
            }
        }

        let paper = |theme: &str| {
            fs::read_to_string(icons.join(theme).join("mimetypes/16/application-pdf.svg")).unwrap()
        };

        assert_ne!(paper("VDE"), paper("VDE-Light"));

        fs::remove_dir_all(icons).unwrap();
    }

    #[test]
    fn the_theme_says_which_folders_it_has() {
        let text = about("VDE", "hicolor");

        assert!(text.contains("Inherits=hicolor\n"));
        assert!(text.contains("\n[places/16]\nContext=Places\nSize=16\nType=Fixed\n"));
        assert!(text.contains("\n[mimetypes/scalable]\nContext=MimeTypes\nSize=64\n"));
    }
}

use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    env, fs,
    path::{Path, PathBuf},
};

use vde_core::{Drawing, Picture, Pixels, Rgb, Size, scaled};

use crate::{folders::of_data, own_icons, own_theme};

const KINDS: [&str; 3] = ["svg", "png", "webp"];
const FALLBACK: &str = "hicolor";
const ON_DARK: [&str; 2] = ["Papirus-Dark", "breeze-dark"];
const ON_LIGHT: [&str; 2] = ["Papirus-Light", "breeze"];
const USUAL: [&str; 3] = ["Papirus", "breeze", "Adwaita"];
const MOST_DRAWN: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fits {
    least: u32,
    most: u32,
}

type Listed = HashMap<String, PathBuf>;

#[derive(Debug, Default)]
struct Theme {
    is_a_pack: bool,
    folders: Vec<(Fits, PathBuf)>,
    listed: RefCell<HashMap<u32, Listed>>,
    colours_folders: OnceCell<bool>,
}

#[derive(Debug, Default)]
pub struct Icons {
    is_on_dark: bool,
    accent: Option<Rgb>,
    folders: Option<String>,
    themes: Vec<Theme>,
    drawn: HashMap<(String, u32), Option<Picture>>,
    order: VecDeque<(String, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dress {
    pub theme: Option<String>,
    pub folders: Option<String>,
    pub is_on_dark: bool,
    pub accent: Option<Rgb>,
}

#[derive(Debug, Default)]
pub struct Shelf {
    kept: Option<(Dress, Icons)>,
}

impl Shelf {
    pub fn icons(&mut self, dress: &Dress) -> &mut Icons {
        let kept = self.kept.take_if(|(known, _)| {
            known.theme == dress.theme && known.is_on_dark == dress.is_on_dark
        });
        let icons = kept.map_or_else(
            || Icons::of(dress.theme.as_deref(), dress.is_on_dark),
            |(_, icons)| icons,
        );
        let (_, icons) = self.kept.insert((dress.clone(), icons));

        icons.colour(dress.folders.as_deref(), dress.accent);
        icons
    }
}

impl Fits {
    const fn away_from(self, size: u32) -> u32 {
        if size < self.least {
            (self.least - size) * 2
        } else {
            size.saturating_sub(self.most) * 3
        }
    }
}

impl Icons {
    fn of(theme: Option<&str>, is_on_dark: bool) -> Self {
        let folders = folders_of_themes();
        let loose: Vec<PathBuf> = of_data()
            .into_iter()
            .map(|folder| folder.join("pixmaps"))
            .chain(folders.iter().cloned())
            .collect();

        Self::within(&folders, &loose, theme, is_on_dark)
    }

    fn within(
        folders: &[PathBuf],
        loose: &[PathBuf],
        chosen: Option<&str>,
        is_on_dark: bool,
    ) -> Self {
        let [first, second] = if is_on_dark { ON_DARK } else { ON_LIGHT };
        let [papirus, breeze, others] = USUAL;
        let own = vde_config::Icons::own(is_on_dark);

        let usual = [own, first, papirus, second, breeze, others, FALLBACK];
        let mut names: Vec<String> = chosen
            .filter(|chosen| *chosen != vde_config::Icons::OWN)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let mut at = 0;

        while let Some(name) = names.get(at) {
            for from in taken_after(name, folders) {
                if from != FALLBACK && !names.contains(&from) {
                    names.push(from);
                }
            }

            at += 1;
        }

        for name in usual {
            if !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
        }

        let mut themes: Vec<Theme> = names
            .iter()
            .map(|name| Theme::named(name, folders))
            .collect();
        let beside = Theme {
            folders: loose
                .iter()
                .map(|folder| {
                    let fits = Fits {
                        least: 48,
                        most: 48,
                    };

                    (fits, folder.clone())
                })
                .collect(),
            ..Theme::default()
        };

        themes.push(beside);

        Self {
            themes,
            is_on_dark,
            accent: None,
            folders: None,
            drawn: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn colour(&mut self, folders: Option<&str>, accent: Option<Rgb>) {
        if self.folders.as_deref() != folders || self.accent != accent {
            self.folders = folders.map(str::to_owned);
            self.accent = accent;
            self.drawn.clear();
            self.order.clear();
        }
    }

    pub fn find(&self, name: &str, size: u32) -> Option<PathBuf> {
        if name.starts_with('/') {
            return Some(PathBuf::from(name)).filter(|path| path.is_file());
        }

        let bare = bare(name);
        let coloured = self
            .folders
            .as_deref()
            .and_then(|colour| coloured(bare, colour));

        let known_to = |theme: &Theme| {
            coloured
                .as_deref()
                .filter(|_| theme.is_a_pack && theme.colours_folders(size))
                .and_then(|name| theme.find(name, size))
                .or_else(|| theme.find(bare, size))
        };
        let (packs, others): (Vec<&Theme>, Vec<&Theme>) =
            self.themes.iter().partition(|theme| theme.is_a_pack);

        packs
            .iter()
            .find_map(|theme| known_to(theme))
            .or_else(|| {
                let guesses = guesses_from(bare);

                packs
                    .iter()
                    .find_map(|theme| theme.find_alike(&guesses, size))
            })
            .or_else(|| others.iter().find_map(|theme| known_to(theme)))
    }

    pub fn drawn_from(&mut self, folder: Option<&Path>, name: &str, size: u32) -> Option<Picture> {
        let picture = folder
            .and_then(|folder| below(folder, bare(name), size))
            .and_then(|path| picture_of(&path, size))
            .or_else(|| self.drawn(name, size))?;

        Some(if bare(name).ends_with("-symbolic") {
            inked(&picture, self.is_on_dark)
        } else {
            picture
        })
    }

    pub fn drawn_for(
        &mut self,
        folder: Option<&Path>,
        name: &str,
        sides: &[u32],
    ) -> Option<Picture> {
        let largest = self.drawn_from(folder, name, *sides.iter().max()?)?;
        let Size { width, height } = largest.size;

        if largest.is_a_drawing() || width != height {
            return Some(largest);
        }

        let fitted: Vec<Picture> = sides
            .iter()
            .filter(|side| side.cast_signed() < width)
            .filter_map(|side| self.drawn_from(folder, name, *side))
            .collect();

        Picture::of_a_drawing(
            width,
            Drawing {
                fitted: &[],
                draw: Box::new(move |side| {
                    let size = Size {
                        width: side,
                        height: side,
                    };
                    let as_drawn = fitted.iter().find(|picture| picture.size == size);

                    Some(scaled(as_drawn.unwrap_or(&largest), size))
                }),
            },
        )
    }

    pub fn drawn(&mut self, name: &str, size: u32) -> Option<Picture> {
        let key = (name.to_owned(), size);

        if let Some(known) = self.drawn.get(&key) {
            return known.clone();
        }

        let drawn = own_icons::drawn(name, size, self.accent).or_else(|| {
            let path = self.find(name, size)?;

            if own_theme::has(&path) {
                own_theme::drawn(&path, size, self.folders.as_deref(), self.accent)
            } else {
                picture_of(&path, size)
            }
        });

        if self.drawn.len() >= MOST_DRAWN
            && let Some(oldest) = self.order.pop_front()
        {
            self.drawn.remove(&oldest);
        }

        self.order.push_back(key.clone());
        self.drawn.insert(key, drawn.clone());
        drawn
    }
}

impl Theme {
    fn named(name: &str, folders: &[PathBuf]) -> Self {
        let roots: Vec<PathBuf> = folders
            .iter()
            .map(|folder| folder.join(name))
            .filter(|root| root.is_dir())
            .collect();
        let mut taken = HashSet::new();
        let mut within = Vec::new();

        for described in &roots {
            let Ok(text) = fs::read_to_string(described.join("index.theme")) else {
                continue;
            };

            for (folder, fits) in folders_in(&text) {
                if taken.insert(folder.clone()) {
                    within.extend(roots.iter().map(|root| (fits, root.join(&folder))));
                }
            }
        }

        Self {
            is_a_pack: name != FALLBACK,
            folders: within,
            ..Self::default()
        }
    }

    fn listed<T>(&self, size: u32, sought: impl FnOnce(&Listed) -> T) -> T {
        let mut listed = self.listed.borrow_mut();

        sought(listed.entry(size).or_insert_with(|| {
            let nearest = self.nearest_to(size);
            let mut icons = Listed::new();

            for (_, folder) in self
                .folders
                .iter()
                .filter(|(fits, _)| Some(fits.away_from(size)) == nearest)
            {
                take_in(folder, &mut icons);
            }

            icons
        }))
    }

    fn nearest_to(&self, size: u32) -> Option<u32> {
        self.folders
            .iter()
            .map(|(fits, _)| fits.away_from(size))
            .min()
    }

    fn find(&self, name: &str, size: u32) -> Option<PathBuf> {
        self.listed(size, |listed| listed.get(name).cloned())
            .or_else(|| {
                let nearest = self.nearest_to(size);
                let mut others: Vec<(u32, &PathBuf)> = self
                    .folders
                    .iter()
                    .map(|(fits, folder)| (fits.away_from(size), folder))
                    .filter(|(away, _)| Some(*away) != nearest)
                    .collect();

                others.sort_by_key(|(away, _)| *away);
                others.into_iter().find_map(|(_, folder)| {
                    KINDS
                        .iter()
                        .map(|kind| folder.join(format!("{name}.{kind}")))
                        .find(|path| path.is_file())
                })
            })
    }

    fn find_alike(&self, guesses: &[String], size: u32) -> Option<PathBuf> {
        self.listed(size, |listed| {
            let mut alike: Vec<(usize, &String, &PathBuf)> = listed
                .iter()
                .filter_map(|(name, path)| {
                    let squeezed = squeezed(name);
                    let place = guesses.iter().position(|guess| *guess == squeezed)?;

                    Some((place, name, path))
                })
                .collect();

            alike.sort_unstable();
            alike.first().map(|(_, _, path)| (*path).clone())
        })
    }

    fn colours_folders(&self, size: u32) -> bool {
        const IS_THERE: &str = "folder-violet-documents";

        *self
            .colours_folders
            .get_or_init(|| self.find(IS_THERE, size).is_some())
    }
}

fn take_in(folder: &Path, icons: &mut Listed) {
    for path in fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| file.path())
    {
        let is_an_icon = path
            .extension()
            .is_some_and(|kind| KINDS.iter().any(|known| kind == *known));

        if let Some(name) = path.file_stem().filter(|_| is_an_icon) {
            let name = name.to_string_lossy().into_owned();

            icons.entry(name).or_insert(path);
        }
    }
}

fn coloured(name: &str, colour: &str) -> Option<String> {
    match name {
        "folder" | "inode-directory" => Some(format!("folder-{colour}")),
        "folder-publicshare" => Some(format!("folder-{colour}-public")),
        "user-home" => Some(format!("user-{colour}-home")),
        "user-desktop" => Some(format!("user-{colour}-desktop")),
        _ => name
            .strip_prefix("folder-")
            .map(|kind| format!("folder-{colour}-{kind}")),
    }
}

fn squeezed(name: &str) -> String {
    name.chars()
        .filter(|letter| letter.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn guesses_from(name: &str) -> Vec<String> {
    const ENDINGS: [&str; 7] = [
        "-launcher",
        "-next",
        "-linux",
        "-desktop",
        "-stable",
        "-bin",
        "_app",
    ];

    let is_hash =
        |text: &str| text.len() >= 8 && text.bytes().all(|letter| letter.is_ascii_hexdigit());
    let mut left = name
        .strip_prefix("appimagekit_")
        .and_then(|rest| rest.split_once('_'))
        .filter(|(hash, _)| is_hash(hash))
        .map_or(name, |(_, rest)| rest);
    let is_a_uuid =
        |text: &str| text.len() == 36 && text.split('-').map(str::len).eq([8, 4, 4, 4, 12]);

    if let Some(at) = left.len().checked_sub(37)
        && let (Some(before), Some(uuid)) = (left.get(..at), left.get(at + 1..))
        && is_a_uuid(uuid)
    {
        left = before;
    }

    let mut guesses = vec![squeezed(left)];

    while let Some(shorter) = ENDINGS
        .iter()
        .find_map(|ending| left.strip_suffix(ending))
        .or_else(|| left.strip_prefix("jetbrains-"))
        .filter(|shorter| !shorter.is_empty())
    {
        left = shorter;
        guesses.push(squeezed(left));
    }

    guesses
}

fn bare(name: &str) -> &str {
    KINDS
        .iter()
        .find_map(|kind| name.strip_suffix(&format!(".{kind}")))
        .unwrap_or(name)
}

fn below(folder: &Path, name: &str, size: u32) -> Option<PathBuf> {
    const DEEPEST: usize = 5;

    let mut folders = vec![(folder.to_path_buf(), 0)];
    let mut found: Vec<(u32, PathBuf)> = Vec::new();

    while let Some((folder, deep)) = folders.pop() {
        for file in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = file.path();

            if file.file_type().is_ok_and(|kind| kind.is_dir()) {
                if deep < DEEPEST {
                    folders.push((path, deep + 1));
                }
            } else if path.file_stem().is_some_and(|stem| stem == name)
                && let Some(kind) = path.extension().and_then(|kind| kind.to_str())
                && KINDS.contains(&kind)
            {
                let is_drawn_anew = kind == "svg";
                let away = path
                    .iter()
                    .filter_map(|part| part.to_str()?.split('x').next()?.parse::<u32>().ok())
                    .next_back()
                    .map_or(size, |side| side.abs_diff(size));

                found.push((if is_drawn_anew { 0 } else { away + 1 }, path));
            }
        }
    }

    found.into_iter().min().map(|(_, path)| path)
}

fn inked(picture: &Picture, is_on_dark: bool) -> Picture {
    const LIGHT: u8 = 0xe6;
    const DARK: u8 = 0x2c;

    let ink = u16::from(if is_on_dark { LIGHT } else { DARK });

    Pixels {
        size: picture.size,
        bytes: picture
            .bytes
            .as_chunks()
            .0
            .iter()
            .flat_map(|&[.., alpha]: &[u8; 4]| {
                let laid = (ink * u16::from(alpha) / 255) as u8;

                [laid, laid, laid, alpha]
            })
            .collect(),
    }
    .into()
}

pub fn icon_of(name: &str, dress: &Dress, size: u32) -> Option<Picture> {
    Shelf::default().icons(dress).drawn(name, size)
}

pub fn icon_themes() -> Vec<String> {
    let mut names: Vec<String> = folders_of_themes()
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flat_map(|themes| themes.flatten())
        .filter(|theme| {
            fs::read_to_string(theme.path().join("index.theme")).is_ok_and(|text| {
                !folders_in(&text).is_empty() && said_of_the_theme(&text, "Hidden") != Some("true")
            })
        })
        .filter_map(|theme| theme.file_name().into_string().ok())
        .filter(|name| name != FALLBACK)
        .collect();

    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup();
    names
}

pub fn pointer_themes() -> Vec<String> {
    let mut names: Vec<String> = folders_of_themes()
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flat_map(|themes| themes.flatten())
        .filter(|theme| theme.path().join("cursors").is_dir())
        .filter_map(|theme| theme.file_name().into_string().ok())
        .collect();

    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup();
    names
}

fn folders_of_themes() -> Vec<PathBuf> {
    env::home_dir()
        .map(|home| home.join(".icons"))
        .into_iter()
        .chain(of_data().into_iter().map(|folder| folder.join("icons")))
        .collect()
}

fn taken_after(theme: &str, folders: &[PathBuf]) -> Vec<String> {
    folders
        .iter()
        .find_map(|folder| fs::read_to_string(folder.join(theme).join("index.theme")).ok())
        .and_then(|text| said_of_the_theme(&text, "Inherits").map(str::to_owned))
        .unwrap_or_default()
        .split(',')
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}

fn said_of_the_theme<'text>(text: &'text str, key: &str) -> Option<&'text str> {
    text.lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Icon Theme]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(known, _)| known.trim_end() == key)
        .map(|(_, value)| value.trim_start())
}

fn picture_of(path: &Path, size: u32) -> Option<Picture> {
    vde_picture::icon(path, size).ok().map(Picture::from)
}

fn folders_in(text: &str) -> Vec<(String, Fits)> {
    let mut folders = Vec::new();
    let mut lines = text.lines().map(str::trim).peekable();

    while let Some(line) = lines.next() {
        let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        else {
            continue;
        };
        let mut said = HashMap::new();

        while let Some(line) = lines.next_if(|line| !line.starts_with('[')) {
            if let Some((key, value)) = line.split_once('=') {
                said.insert(key.trim(), value.trim());
            }
        }

        let number = |key: &str| said.get(key).and_then(|value| value.parse::<u32>().ok());
        let Some(size) = number("Size") else {
            continue;
        };
        let scale = number("Scale").unwrap_or(1);

        let fits = match said.get("Type").copied() {
            Some("Scalable") => Fits {
                least: number("MinSize").unwrap_or(size) * scale,
                most: number("MaxSize").unwrap_or(size) * scale,
            },
            Some("Fixed") => Fits {
                least: size * scale,
                most: size * scale,
            },

            _ => {
                let around = number("Threshold").unwrap_or(2);

                Fits {
                    least: size.saturating_sub(around) * scale,
                    most: (size + around) * scale,
                }
            }
        };

        folders.push((scale, name.to_owned(), fits));
    }

    folders.sort_by_key(|(scale, ..)| *scale);
    folders
        .into_iter()
        .map(|(_, name, fits)| (name, fits))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use super::{Icons, MOST_DRAWN};

    const SQUARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1">
        <rect width="1" height="1" fill="#00ff00"/></svg>"##;
    const INDEX: &str = "[Icon Theme]
Name=Hicolor

[16x16/apps]
Size=16
Type=Fixed

[48x48/apps]
Size=48

[scalable/apps]
Size=128
MinSize=8
MaxSize=512
Type=Scalable
";

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str, files: &[&str]) -> Self {
            let folder = env::temp_dir().join(format!("vde-icons-{name}-{}", process::id()));

            for file in files {
                let path = folder.join(file);

                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, SQUARE).unwrap();
            }

            fs::write(folder.join("hicolor/index.theme"), INDEX).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_icon_nearest_in_size_is_found_in_a_theme_and_else_beside_it() {
        let folder = Folder::new(
            "sizes",
            &[
                "hicolor/16x16/apps/sample.svg",
                "hicolor/48x48/apps/sample.svg",
                "hicolor/16x16/apps/other.svg",
                "hicolor/scalable/apps/other.svg",
                "loose/lone.svg",
            ],
        );
        let icons = Icons::within(
            std::slice::from_ref(&folder.0),
            &[folder.0.join("loose")],
            None,
            true,
        );

        let found = |name: &str, size: u32| {
            icons.find(name, size).map(|path| {
                path.strip_prefix(&folder.0)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
        };

        for (name, size, path) in [
            ("sample", 16, "hicolor/16x16/apps/sample.svg"),
            ("sample.png", 40, "hicolor/48x48/apps/sample.svg"),
            ("sample", 256, "hicolor/48x48/apps/sample.svg"),
            ("other", 48, "hicolor/scalable/apps/other.svg"),
            ("lone", 48, "loose/lone.svg"),
        ] {
            assert_eq!(found(name, size).as_deref(), Some(path), "{name} {size}");
        }

        assert_eq!(found("missing", 48), None);
        assert_eq!(icons.find("/no/such/icon.png", 48), None);
    }

    #[test]
    fn a_chosen_theme_comes_first_and_then_those_it_takes_after() {
        let folder = Folder::new(
            "chosen",
            &[
                "hicolor/scalable/apps/one.svg",
                "hicolor/scalable/apps/two.svg",
                "hicolor/scalable/apps/three.svg",
                "Fine/scalable/apps/one.svg",
                "Finer/scalable/apps/two.svg",
            ],
        );
        let others = INDEX.split_once("\n\n").unwrap().1;

        for (name, after) in [("Fine", "Finer,hicolor"), ("Finer", "Fine")] {
            fs::write(
                folder.0.join(name).join("index.theme"),
                format!("[Icon Theme]\nName={name}\nInherits={after}\n\n{others}"),
            )
            .unwrap();
        }

        let icons = Icons::within(std::slice::from_ref(&folder.0), &[], Some("Fine"), false);

        for (name, theme) in [("one", "Fine"), ("two", "Finer"), ("three", "hicolor")] {
            let path = icons.find(name, 48).unwrap();

            assert!(path.starts_with(folder.0.join(theme)), "{}", path.display());
        }
    }

    #[test]
    fn a_program_the_pack_knows_by_another_name_has_the_icon_of_the_pack() {
        let folder = Folder::new(
            "alike",
            &[
                "hicolor/scalable/apps/spotify-launcher.svg",
                "hicolor/scalable/apps/own.svg",
                "Papirus/scalable/apps/spotify.svg",
                "Papirus/scalable/apps/rider.svg",
                "Papirus/scalable/apps/epic-games-launcher.svg",
                "Papirus/scalable/apps/folder.svg",
                "Papirus/scalable/apps/folder-violet.svg",
                "Papirus/scalable/apps/folder-violet-documents.svg",
                "Papirus/scalable/apps/folder-other.svg",
            ],
        );

        fs::write(folder.0.join("Papirus/index.theme"), INDEX).unwrap();

        let mut icons = Icons::within(std::slice::from_ref(&folder.0), &[], None, true);

        icons.colour(Some("violet"), None);

        let found = |icons: &Icons, name: &str| {
            icons
                .find(name, 48)
                .and_then(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
        };

        for (name, known_as) in [
            ("spotify-launcher", "spotify"),
            (
                "jetbrains-rider-24e0ce81-6748-4c9f-b4b8-34d74d5a3e16",
                "rider",
            ),
            (
                "appimagekit_55b54198414a948491c74b2db5ae1c2b_EpicGamesLauncher",
                "epic-games-launcher",
            ),
            ("own", "own"),
            ("folder", "folder-violet"),
            ("folder-other", "folder-other"),
        ] {
            assert_eq!(found(&icons, name).as_deref(), Some(known_as), "{name}");
        }

        icons.colour(None, None);

        assert_eq!(found(&icons, "folder").as_deref(), Some("folder"));
    }

    #[test]
    fn the_own_theme_comes_first_where_nobody_chose_another_and_wears_the_accent() {
        let places = ["16", "20", "24", "32", "scalable"].map(|size| {
            [
                format!("VDE/places/{size}/folder.svg"),
                format!("VDE-Light/places/{size}/folder.svg"),
            ]
        });
        let mut files = vec![
            "hicolor/scalable/apps/folder.svg",
            "Papirus/scalable/apps/folder.svg",
        ];

        files.extend(places.iter().flatten().map(String::as_str));

        let folder = Folder::new("own", &files);

        fs::write(folder.0.join("Papirus/index.theme"), INDEX).unwrap();

        for own in ["VDE", "VDE-Light"] {
            let sizes: String = [16, 20, 24, 32]
                .map(|size| format!("\n[places/{size}]\nSize={size}\nType=Fixed\n"))
                .concat();

            fs::write(
                folder.0.join(own).join("index.theme"),
                format!("[Icon Theme]\nName={own}\n{sizes}"),
            )
            .unwrap();
            fs::write(
                folder.0.join(own).join("places/16/folder.svg"),
                SQUARE.replace("#00ff00", "#a485da"),
            )
            .unwrap();
        }

        let from = |chosen, is_on_dark| {
            Icons::within(std::slice::from_ref(&folder.0), &[], chosen, is_on_dark)
        };
        let found = |chosen, is_on_dark| from(chosen, is_on_dark).find("folder", 16).unwrap();

        assert!(found(None, true).starts_with(folder.0.join("VDE")));
        assert!(found(None, false).starts_with(folder.0.join("VDE-Light")));
        assert!(found(Some("VDE"), false).starts_with(folder.0.join("VDE-Light")));
        assert!(found(Some("Papirus"), true).starts_with(folder.0.join("Papirus")));

        let mut icons = from(None, true);

        let plain = icons.drawn("folder", 16).unwrap();

        icons.colour(Some("green"), None);

        assert_ne!(icons.drawn("folder", 16).unwrap().bytes, plain.bytes);
    }

    #[test]
    fn an_icon_is_drawn_once_and_as_large_as_it_is_asked_for() {
        let folder = Folder::new("drawn", &["hicolor/scalable/apps/sample.svg"]);
        let mut icons = Icons::within(std::slice::from_ref(&folder.0), &[], None, false);

        let drawn = icons.drawn("sample", 24).unwrap();

        assert_eq!((drawn.size.width, drawn.size.height), (24, 24));
        assert_eq!(drawn.bytes[..4], [0, 255, 0, 255]);
        assert_eq!(icons.drawn("sample", 24), Some(drawn));
        assert_eq!(icons.drawn("missing", 24), None);
    }

    #[test]
    fn only_so_many_drawn_icons_are_kept_and_the_oldest_go_first() {
        let folder = Folder::new("bound", &["hicolor/scalable/apps/sample.svg"]);
        let mut icons = Icons::within(std::slice::from_ref(&folder.0), &[], None, false);

        for number in 0..MOST_DRAWN + 50 {
            let _ = icons.drawn(&format!("icon-{number}"), 24);
        }

        assert_eq!(icons.drawn.len(), MOST_DRAWN);
        assert_eq!(icons.order.len(), MOST_DRAWN);
        assert!(!icons.drawn.contains_key(&("icon-0".to_owned(), 24)));
        assert!(
            icons
                .drawn
                .contains_key(&(format!("icon-{}", MOST_DRAWN + 49), 24))
        );
    }
}

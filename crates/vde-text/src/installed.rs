use std::{
    collections::HashSet,
    env, fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process, thread,
};

use cosmic_text::{
    Stretch, Style, Weight,
    fontdb::{Database, FaceInfo, ID, Language, Source},
};
use fontconfig_parser::{
    Alias, ConfigPart, Expression, FontConfig, FontMatch, Property, SelectFont, Value,
    parse_config_parts,
};

use crate::{
    faces::covers,
    shelf::{Reader, Writer},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watched {
    pub path: PathBuf,
    pub changed: Option<(i64, i64)>,
}

#[derive(Clone, Debug, Default)]
pub struct Discovered {
    pub files: Vec<PathBuf>,
    pub dirs: Vec<PathBuf>,
    pub watched: Vec<Watched>,
    pub aliases: Vec<Alias>,
    pub select_fonts: Vec<SelectFont>,
    pub included_dirs: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Installed {
    pub plain: Option<String>,
    pub fixed: Option<String>,
    pub faces: Vec<FaceInfo>,
    watched: Vec<Watched>,
}

#[derive(Default)]
struct Found {
    watched: Vec<Watched>,
    files: Vec<PathBuf>,
    seen: HashSet<PathBuf>,
}

impl Watched {
    pub fn now(path: PathBuf) -> Self {
        let changed = fs::metadata(&path)
            .ok()
            .map(|about| (about.mtime(), about.mtime_nsec()));

        Self { path, changed }
    }

    pub fn is_as_it_was(&self) -> bool {
        Self::now(self.path.clone()) == *self
    }
}

impl Found {
    fn look_into(&mut self, folder: &Path) {
        self.watched.push(Watched::now(folder.to_owned()));

        let Ok(folder) = folder.canonicalize() else {
            return;
        };

        if !self.seen.insert(folder.clone()) {
            return;
        }

        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();

        paths.sort_unstable();

        for path in paths {
            if is_a_font(&path) {
                if let Ok(file) = path.canonicalize()
                    && self.seen.insert(file.clone())
                {
                    self.files.push(file);
                }
            } else if path.is_dir() {
                self.look_into(&path);
            }
        }
    }
}

pub fn discover(settings: &[PathBuf]) -> Discovered {
    let mut config = FontConfig::default();

    for path in settings {
        let _ = config.merge_config(path);
    }

    let mut included_dirs = Vec::new();
    let mut seen_includes = HashSet::new();

    for path in settings.iter().chain(&config.config_files) {
        collect_included_dirs(path, &mut included_dirs, &mut seen_includes);
    }

    let mut watched_paths = Vec::new();
    let mut seen_watched = HashSet::new();

    for path in settings
        .iter()
        .chain(&config.config_files)
        .chain(&included_dirs)
    {
        if seen_watched.insert(path.clone()) {
            watched_paths.push(path.clone());
        }
    }

    let mut found = Found {
        watched: watched_paths.into_iter().map(Watched::now).collect(),
        ..Found::default()
    };
    let dirs: Vec<PathBuf> = if config.dirs.is_empty() {
        vec![PathBuf::from("/usr/share/fonts")]
    } else {
        config.dirs.into_iter().map(|folder| folder.path).collect()
    };

    for folder in &dirs {
        found.look_into(folder);
    }

    Discovered {
        files: found.files,
        dirs,
        watched: found.watched,
        aliases: config.aliases,
        select_fonts: config.select_fonts,
        included_dirs,
    }
}

fn collect_included_dirs(path: &Path, out: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Ok(parts) = parse_config_parts(&text) else {
        return;
    };

    for part in parts {
        if let ConfigPart::Include(include) = part {
            let resolved = include.calculate_path(path);

            if seen.insert(resolved.clone()) {
                out.push(resolved);
            }
        }
    }
}

pub fn is_rejected(
    select_fonts: &[SelectFont],
    path: &Path,
    families: &[&str],
    style: Option<&str>,
    monospaced: Option<bool>,
) -> bool {
    if select_fonts.is_empty() {
        return false;
    }

    let accepted = select_fonts.iter().any(|rule| {
        rule.accepts
            .iter()
            .any(|matcher| matches_rule(matcher, path, families, style, monospaced))
    });

    if accepted {
        return false;
    }

    select_fonts.iter().any(|rule| {
        rule.rejects
            .iter()
            .any(|matcher| matches_rule(matcher, path, families, style, monospaced))
    })
}

fn matches_rule(
    matcher: &FontMatch,
    path: &Path,
    families: &[&str],
    style: Option<&str>,
    monospaced: Option<bool>,
) -> bool {
    match matcher {
        FontMatch::Glob(pattern) => glob_matches(pattern, &path.to_string_lossy()),

        FontMatch::Pattern(properties) => {
            !properties.is_empty()
                && properties
                    .iter()
                    .all(|property| matches_property(property, path, families, style, monospaced))
        }
    }
}

fn matches_property(
    property: &Property,
    path: &Path,
    families: &[&str],
    style: Option<&str>,
    monospaced: Option<bool>,
) -> bool {
    match property {
        Property::Family(expr) => string_value(expr)
            .is_some_and(|wanted| families.iter().any(|family| eq_fontconfig(family, wanted))),

        Property::File(expr) => string_value(expr).is_some_and(|wanted| {
            let actual = path.to_string_lossy();

            actual == wanted || glob_matches(wanted, &actual)
        }),

        Property::Style(expr) => string_value(expr)
            .is_some_and(|wanted| style.is_some_and(|actual| eq_fontconfig(actual, wanted))),

        Property::Scalable(expr) | Property::Outline(expr) => {
            bool_value(expr).is_some_and(|wanted| wanted)
        }

        Property::Spacing(expr) => int_value(expr)
            .is_some_and(|wanted| monospaced.is_some_and(|is_mono| (wanted == 100) == is_mono)),

        _ => false,
    }
}

fn string_value(expr: &Expression) -> Option<&str> {
    match expr {
        Expression::Simple(Value::String(text)) => Some(text.as_str()),
        _ => None,
    }
}

fn bool_value(expr: &Expression) -> Option<bool> {
    match expr {
        Expression::Simple(Value::Bool(flag)) => Some(*flag),
        _ => None,
    }
}

fn int_value(expr: &Expression) -> Option<u32> {
    match expr {
        Expression::Simple(Value::Int(number)) => Some(*number),
        _ => None,
    }
}

fn eq_fontconfig(left: &str, right: &str) -> bool {
    let mut left_chars = left
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .map(|ch| ch.to_ascii_lowercase());
    let mut right_chars = right
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .map(|ch| ch.to_ascii_lowercase());

    left_chars.by_ref().eq(right_chars.by_ref())
}

fn glob_matches(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();

    glob_slice(&pat, &txt)
}

fn glob_slice(pat: &[char], txt: &[char]) -> bool {
    let mut pi = 0;
    let mut ti = 0;
    let mut star_pi = None;
    let mut star_ti = 0;

    while ti < txt.len() {
        if pi < pat.len() && (pat[pi] == '?' || pat[pi] == txt[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }

    while pi < pat.len() && pat[pi] == '*' {
        pi += 1;
    }

    pi == pat.len()
}

impl Installed {
    pub fn known() -> Self {
        let settings = settings();
        let kept = kept_in();

        if let Some(kept) = &kept
            && let Some(installed) = fs::read(kept).ok().and_then(|bytes| Self::read(&bytes))
            && installed.is_true_of(&settings)
        {
            return installed;
        }

        let installed = Self::searched(settings);

        if let Some(kept) = &kept {
            let _ = replaced(kept, &installed.written());
        }

        installed
    }

    fn is_true_of(&self, settings: &[PathBuf]) -> bool {
        let first = self.watched.iter().map(|watched| &watched.path);

        first.take(settings.len()).eq(settings) && self.watched.iter().all(Watched::is_as_it_was)
    }

    pub(crate) fn searched(settings: Vec<PathBuf>) -> Self {
        let discovered = discover(&settings);
        let all_faces = faces_in(&discovered.files);

        let filtered: Vec<FaceInfo> = all_faces
            .iter()
            .filter(|face| !face_is_rejected(face, &discovered.select_fonts))
            .cloned()
            .collect();
        let faces = if filtered.iter().any(is_read) {
            filtered
        } else {
            all_faces
        };

        Self {
            plain: family_for("sans-serif", &discovered.aliases, &faces),
            fixed: family_for("monospace", &discovered.aliases, &faces),
            faces,
            watched: discovered.watched,
        }
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let mut reader = Reader::of(bytes)?;
        let family = |reader: &mut Reader| {
            let name = reader.text()?;

            Some((!name.is_empty()).then(|| name.to_owned()))
        };

        let plain = family(&mut reader)?;
        let fixed = family(&mut reader)?;
        let watched = reader.several(|reader| {
            Some(Watched {
                path: reader.path()?,
                changed: match reader.number()? {
                    0 => None,
                    _ => Some((reader.long()?, reader.long()?)),
                },
            })
        })?;
        let faces = reader.several(read_face)?;

        Some(Self {
            plain,
            fixed,
            faces,
            watched,
        })
    }

    fn written(&self) -> Vec<u8> {
        let mut writer = Writer::default();

        writer.text(self.plain.as_deref().unwrap_or_default());
        writer.text(self.fixed.as_deref().unwrap_or_default());
        writer.several(&self.watched, |writer, watched| {
            writer.path(&watched.path);
            writer.number(u32::from(watched.changed.is_some()));

            if let Some((seconds, rest)) = watched.changed {
                writer.long(seconds);
                writer.long(rest);
            }
        });
        writer.several(&self.faces, write_face);
        writer.done()
    }
}

fn read_face(reader: &mut Reader) -> Option<FaceInfo> {
    const WIDTHS: [Stretch; 9] = [
        Stretch::UltraCondensed,
        Stretch::ExtraCondensed,
        Stretch::Condensed,
        Stretch::SemiCondensed,
        Stretch::Normal,
        Stretch::SemiExpanded,
        Stretch::Expanded,
        Stretch::ExtraExpanded,
        Stretch::UltraExpanded,
    ];

    Some(FaceInfo {
        id: ID::dummy(),
        source: Source::File(reader.path()?),
        index: reader.number()?,
        families: reader
            .several(|reader| Some((reader.text()?.to_owned(), Language::English_UnitedStates)))?,
        post_script_name: reader.text()?.to_owned(),
        style: match reader.number()? {
            0 => Style::Normal,
            1 => Style::Italic,
            2 => Style::Oblique,
            _ => return None,
        },
        weight: Weight(u16::try_from(reader.number()?).ok()?),
        stretch: *WIDTHS.get((reader.number()? as usize).checked_sub(1)?)?,
        monospaced: reader.number()? != 0,
    })
}

fn write_face(writer: &mut Writer, face: &FaceInfo) {
    match &face.source {
        Source::File(path) | Source::SharedFile(path, _) => writer.path(path),
        Source::Binary(_) => writer.path(Path::new("")),
    }

    writer.number(face.index);
    writer.several(&face.families, |writer, (name, _)| writer.text(name));
    writer.text(&face.post_script_name);
    writer.number(match face.style {
        Style::Normal => 0,
        Style::Italic => 1,
        Style::Oblique => 2,
    });
    writer.number(u32::from(face.weight.0));
    writer.number(u32::from(face.stretch.to_number()));
    writer.number(u32::from(face.monospaced));
}

fn faces_in(files: &[PathBuf]) -> Vec<FaceInfo> {
    const MOST_READERS: usize = 8;

    let readers = thread::available_parallelism().map_or(1, usize::from);
    let share = files.len().div_ceil(readers.min(MOST_READERS)).max(1);

    thread::scope(|scope| {
        let readers: Vec<_> = files
            .chunks(share)
            .map(|files| {
                scope.spawn(move || {
                    let mut read = Database::new();

                    for file in files {
                        let _ = read.load_font_file(file);
                    }

                    read.faces().cloned().collect::<Vec<FaceInfo>>()
                })
            })
            .collect();

        readers
            .into_iter()
            .filter_map(|reader| reader.join().ok())
            .flatten()
            .collect()
    })
}

fn family_for(kind: &str, aliases: &[Alias], faces: &[FaceInfo]) -> Option<String> {
    let is_installed = |family: &&String| {
        faces
            .iter()
            .any(|face| face.families.iter().any(|(name, _)| name == *family) && is_read(face))
    };

    aliases
        .iter()
        .filter(|alias| alias.alias.eq_ignore_ascii_case(kind))
        .flat_map(|alias| {
            alias
                .prefer
                .iter()
                .chain(&alias.accept)
                .chain(&alias.default)
        })
        .find(is_installed)
        .cloned()
}

fn is_read(face: &FaceInfo) -> bool {
    const ANY_TEXT_HAS: &str = "agMR0";

    covers(face, ANY_TEXT_HAS)
}

fn face_is_rejected(face: &FaceInfo, select_fonts: &[SelectFont]) -> bool {
    let path = match &face.source {
        Source::File(path) | Source::SharedFile(path, _) => path.as_path(),
        Source::Binary(_) => Path::new(""),
    };
    let families: Vec<&str> = face
        .families
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();

    is_rejected(select_fonts, path, &families, None, Some(face.monospaced))
}

fn is_a_font(path: &Path) -> bool {
    path.extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(|kind| {
            ["ttf", "otf", "ttc", "otc"]
                .iter()
                .any(|known| kind.eq_ignore_ascii_case(known))
        })
}

pub fn settings() -> Vec<PathBuf> {
    const OF_THE_MACHINE: &str = "/etc/fonts";

    if let Some(asked) = env::var_os("FONTCONFIG_FILE") {
        return vec![PathBuf::from(asked)];
    }

    let own = folder_of("XDG_CONFIG_HOME", ".config").map(|folder| folder.join("fontconfig"));

    own.iter()
        .map(PathBuf::as_path)
        .chain([Path::new(OF_THE_MACHINE)])
        .flat_map(|folder| [folder.join("fonts.conf"), folder.join("conf.d")])
        .collect()
}

fn kept_in() -> Option<PathBuf> {
    folder_of("XDG_CACHE_HOME", ".cache").map(|folder| folder.join("vde/fonts"))
}

fn folder_of(variable: &str, under_home: &str) -> Option<PathBuf> {
    let absolute = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };

    absolute(variable).or_else(|| Some(absolute("HOME")?.join(under_home)))
}

fn replaced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let beside = path.with_added_extension(format!("{}.new", process::id()));

    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }

    let done = fs::write(&beside, bytes).and_then(|()| fs::rename(&beside, path));

    if done.is_err() {
        let _ = fs::remove_file(&beside);
    }

    done
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process,
    };

    use super::Installed;

    struct Folder(PathBuf);

    impl Folder {
        fn named(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-text-{name}-{}", process::id()));

            fs::create_dir_all(folder.join("fonts")).unwrap();
            fs::write(
                folder.join("fonts.conf"),
                format!(
                    "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir></fontconfig>",
                    folder.join("fonts").display()
                ),
            )
            .unwrap();
            Self(folder)
        }

        fn settings(&self) -> Vec<PathBuf> {
            vec![self.0.join("fonts.conf")]
        }

        fn install(&self, font: &Path) {
            fs::copy(font, self.0.join("fonts").join(font.file_name().unwrap())).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn a_font() -> PathBuf {
        Installed::searched(super::settings())
            .faces
            .iter()
            .find_map(|face| match &face.source {
                super::Source::File(path) => Some(path.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn what_is_written_down_is_read_as_it_was() {
        let folder = Folder::named("written");

        folder.install(&a_font());

        let found = Installed::searched(folder.settings());
        let read = Installed::read(&found.written()).unwrap();

        assert!(!found.faces.is_empty());
        assert_eq!(read.written(), found.written());
        assert!(read.is_true_of(&folder.settings()));
    }

    #[test]
    fn a_font_that_comes_is_noticed_and_so_are_other_settings() {
        let folder = Folder::named("noticed");
        let found = Installed::searched(folder.settings());

        assert!(found.faces.is_empty());
        assert!(found.is_true_of(&folder.settings()));
        assert!(!found.is_true_of(&[PathBuf::from("/elsewhere")]));

        folder.install(&a_font());

        assert!(!found.is_true_of(&folder.settings()));
    }

    #[test]
    fn a_font_of_signs_alone_is_never_the_usual_one() {
        let installed = Installed::searched(super::settings());

        for usual in [&installed.plain, &installed.fixed].into_iter().flatten() {
            assert!(installed.faces.iter().any(|face| {
                face.families.iter().any(|(name, _)| name == usual) && super::is_read(face)
            }));
        }
    }

    #[test]
    fn what_is_broken_is_never_read() {
        let whole = Installed::searched(super::settings()).written();

        for length in [0, 5, whole.len() / 2, whole.len() - 1] {
            assert!(Installed::read(&whole[..length]).is_none());
        }

        assert!(Installed::read(&[u8::MAX; 64]).is_none());
    }

    #[test]
    fn rejected_fonts_are_hidden_unless_accepted() {
        let folder = Folder::named("rejected");
        let all_system = Installed::searched(super::settings());
        let mut chosen_files: Vec<(PathBuf, String)> = Vec::new();

        for face in &all_system.faces {
            if let super::Source::File(path) = &face.source
                && let Some((family, _)) = face.families.first()
                && super::is_read(face)
                && !chosen_files.iter().any(|(_, existing)| existing == family)
            {
                chosen_files.push((path.clone(), family.clone()));

                if chosen_files.len() == 2 {
                    break;
                }
            }
        }

        assert_eq!(chosen_files.len(), 2);

        for (path, _) in &chosen_files {
            folder.install(path);
        }

        let rejected_family = &chosen_files[0].1;
        let kept_family = &chosen_files[1].1;
        let conf_d = folder.0.join("conf.d");

        fs::create_dir_all(&conf_d).unwrap();
        fs::write(
            folder.0.join("fonts.conf"),
            format!(
                "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir><include ignore_missing=\"yes\">{}</include></fontconfig>",
                folder.0.join("fonts").display(),
                conf_d.display()
            ),
        )
        .unwrap();
        fs::write(
            conf_d.join("90-reject.conf"),
            format!(
                "<?xml version=\"1.0\"?><fontconfig><selectfont><rejectfont><pattern><patelt name=\"family\"><string>{rejected_family}</string></patelt></pattern></rejectfont></selectfont></fontconfig>"
            ),
        )
        .unwrap();

        let after_reject = Installed::searched(folder.settings());

        assert!(!after_reject.faces.iter().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name == rejected_family)
        }));
        assert!(
            after_reject
                .faces
                .iter()
                .any(|face| face.families.iter().any(|(name, _)| name == kept_family))
        );

        fs::write(
            conf_d.join("95-accept.conf"),
            format!(
                "<?xml version=\"1.0\"?><fontconfig><selectfont><acceptfont><pattern><patelt name=\"family\"><string>{rejected_family}</string></patelt></pattern></acceptfont></selectfont></fontconfig>"
            ),
        )
        .unwrap();

        let after_accept = Installed::searched(folder.settings());

        assert!(after_accept.faces.iter().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name == rejected_family)
        }));
    }

    #[test]
    fn turning_off_the_interface_font_never_leaves_vde_without_letters() {
        let folder = Folder::named("fallback-letters");
        let font = a_font();

        folder.install(&font);

        let before = Installed::searched(folder.settings());
        let family = before.faces[0].families[0].0.clone();

        fs::write(
            folder.0.join("fonts.conf"),
            format!(
                "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir><selectfont><rejectfont><pattern><patelt name=\"family\"><string>{family}</string></patelt></pattern></rejectfont></selectfont></fontconfig>",
                folder.0.join("fonts").display()
            ),
        )
        .unwrap();

        let after = Installed::searched(folder.settings());
        let mut fonts = crate::Fonts::from_installed(after, "en".to_owned());

        let line = fonts.line(
            "Boats leave at dawn",
            &crate::Voice::of(crate::Family::Interface, 14.0),
        );

        assert!(line.width > 0.0);
        assert!(line.glyphs_from(0.0, 14.0).next().is_some());
    }
}

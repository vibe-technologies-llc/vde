use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use fontconfig_parser::SelectFont;
use serde::{Deserialize, Serialize};
use vde_text::installed::{self, Discovered};

use crate::{
    cache::{Cache, CachedFile, FileStamp, WarmSnapshot, WatchedEntry},
    disable::{Off, classify_off, other_select_fonts, read_our_select_fonts},
    error::{Error, Result},
    features::Feature,
    kind::Kind,
    licence::About,
    read::{Axis, MAX_FAMILY_NAMES, NamedStyle, Slant, read_font_file},
    scripts::{Codepoints, Script, detect_scripts},
};

const MAX_READERS: usize = 6;
const DEFAULT_BATCH_SIZE: usize = 32;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum Origin {
    User,
    System,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct StyleEntry {
    pub path: PathBuf,
    pub index: u32,
    pub file_size: u64,
    pub modified_sec: i64,
    pub subfamily: String,
    pub full_name: String,
    pub postscript_name: String,
    pub weight: u16,
    pub width: u16,
    pub slant: Slant,
    pub is_variable: bool,
    pub axes: Vec<Axis>,
    pub named_styles: Vec<NamedStyle>,
    pub features: Vec<Feature>,
    pub about: About,
    pub origin: Origin,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Family {
    pub name: String,
    pub all_names: Vec<String>,
    pub kind: Kind,
    pub is_variable: bool,
    pub off: Off,
    pub origin: Origin,
    pub styles: Vec<StyleEntry>,
    pub axes: Vec<Axis>,
    pub named_styles: Vec<NamedStyle>,
    pub features: Vec<Feature>,
    pub scripts: Vec<Script>,
    pub codepoints: Codepoints,
    pub about: About,
}

impl Family {
    pub fn plainest_style(&self) -> Option<&StyleEntry> {
        const USUAL_WEIGHT: u16 = 400;
        const USUAL_WIDTH: u16 = 5;

        self.styles.iter().min_by_key(|style| {
            (
                style.slant != Slant::Normal,
                style.width.abs_diff(USUAL_WIDTH),
                style.weight.abs_diff(USUAL_WEIGHT),
            )
        })
    }

    pub fn covers_text(&self, text: &str) -> bool {
        self.codepoints.covers_text(text)
    }

    pub fn style_count(&self) -> usize {
        self.styles.len()
    }

    pub const fn is_disabled(&self) -> bool {
        self.off.is_off()
    }
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub fontconfig_settings: Vec<PathBuf>,
    pub user_fonts_dir: PathBuf,
    pub fontconfig_conf_d: PathBuf,
    pub cache_file: Option<PathBuf>,
    pub trash_dir: PathBuf,
}

impl Paths {
    pub fn from_environment() -> Self {
        let data_home = xdg_folder("XDG_DATA_HOME", ".local/share");
        let config_home = xdg_folder("XDG_CONFIG_HOME", ".config");
        let cache_home = xdg_folder("XDG_CACHE_HOME", ".cache");

        Self {
            fontconfig_settings: installed::settings(),
            user_fonts_dir: data_home.join("fonts"),
            fontconfig_conf_d: config_home.join("fontconfig/conf.d"),
            cache_file: Some(cache_home.join("vde/faces.cache")),
            trash_dir: data_home.join("Trash"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub families: Vec<Family>,
    pub disabled_count: usize,
    pub failed_files: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateCopy {
    pub files: Vec<PathBuf>,
    pub folder: PathBuf,
    pub version: Option<String>,
    pub origin: Origin,
    pub modified_sec: i64,
    pub in_use: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Duplicate {
    pub family: String,
    pub postscript_names: Vec<String>,
    pub same_version: bool,
    pub copies: Vec<DuplicateCopy>,
}

impl Library {
    pub fn matching_text<'a>(&'a self, text: &str) -> (Vec<&'a Family>, Vec<&'a Family>) {
        let mut matching = Vec::new();
        let mut missing = Vec::new();

        for family in &self.families {
            if family.covers_text(text) {
                matching.push(family);
            } else {
                missing.push(family);
            }
        }

        (matching, missing)
    }

    pub fn duplicates(&self) -> Vec<Duplicate> {
        let mut by_ps: BTreeMap<&str, Vec<(&Family, &StyleEntry)>> = BTreeMap::new();

        for family in &self.families {
            for style in &family.styles {
                if style.postscript_name.is_empty() {
                    continue;
                }

                let entries = by_ps.entry(style.postscript_name.as_str()).or_default();

                if !entries.iter().any(|(_, seen)| seen.path == style.path) {
                    entries.push((family, style));
                }
            }
        }

        struct CopyBucket {
            files: Vec<PathBuf>,
            folder: PathBuf,
            version: Option<String>,
            origin: Origin,
            modified_sec: i64,
            in_use: bool,
            postscript_names: BTreeSet<String>,
        }

        struct FamilyBucket {
            name: String,
            postscript_names: BTreeSet<String>,
            copies: Vec<CopyBucket>,
        }

        let mut by_family: BTreeMap<String, FamilyBucket> = BTreeMap::new();

        for (ps_name, entries) in by_ps {
            if entries.len() < 2 {
                continue;
            }

            let primary_family = entries[0].0.name.clone();
            let key = primary_family.to_lowercase();

            let bucket = by_family.entry(key).or_insert_with(|| FamilyBucket {
                name: primary_family,
                postscript_names: BTreeSet::new(),
                copies: Vec::new(),
            });

            bucket.postscript_names.insert(ps_name.to_owned());

            for (position, (_, style)) in entries.into_iter().enumerate() {
                let is_first = position == 0;
                let folder = style
                    .path
                    .parent()
                    .map_or_else(PathBuf::new, Path::to_path_buf);

                let existing = bucket.copies.iter_mut().find(|copy| {
                    copy.folder == folder
                        && copy.origin == style.origin
                        && !copy.postscript_names.contains(ps_name)
                });

                if let Some(copy) = existing {
                    if !copy.files.contains(&style.path) {
                        copy.files.push(style.path.clone());
                    }

                    if copy.version.is_none() {
                        copy.version.clone_from(&style.about.version);
                    }

                    copy.modified_sec = copy.modified_sec.max(style.modified_sec);
                    copy.in_use |= is_first;
                    copy.postscript_names.insert(ps_name.to_owned());
                } else {
                    let mut names = BTreeSet::new();

                    names.insert(ps_name.to_owned());
                    bucket.copies.push(CopyBucket {
                        files: vec![style.path.clone()],
                        folder,
                        version: style.about.version.clone(),
                        origin: style.origin,
                        modified_sec: style.modified_sec,
                        in_use: is_first,
                        postscript_names: names,
                    });
                }
            }
        }

        let mut duplicates: Vec<Duplicate> = by_family
            .into_values()
            .filter(|bucket| bucket.copies.len() >= 2)
            .map(|mut bucket| {
                bucket.copies.sort_by_key(|copy| !copy.in_use);

                let first_version = bucket
                    .copies
                    .first()
                    .and_then(|copy| copy.version.as_deref())
                    .map(str::trim)
                    .unwrap_or_default();
                let same_version = bucket.copies.iter().all(|copy| {
                    copy.version.as_deref().map(str::trim).unwrap_or_default() == first_version
                });

                let copies = bucket
                    .copies
                    .into_iter()
                    .map(|mut copy| {
                        copy.files.sort();
                        copy.files.dedup();
                        DuplicateCopy {
                            files: copy.files,
                            folder: copy.folder,
                            version: copy.version,
                            origin: copy.origin,
                            modified_sec: copy.modified_sec,
                            in_use: copy.in_use,
                        }
                    })
                    .collect();

                Duplicate {
                    family: bucket.name,
                    postscript_names: bucket.postscript_names.into_iter().collect(),
                    same_version,
                    copies,
                }
            })
            .collect();

        duplicates.sort_by_key(|duplicate| duplicate.family.to_lowercase());
        duplicates
    }
}

pub fn load_library(
    paths: &Paths,
    language: &str,
    stop: &AtomicBool,
    mut on_batch: impl FnMut(Vec<Family>),
) -> Result<Library> {
    if stop.load(Ordering::Relaxed) {
        return Err(Error::Stopped);
    }

    let raw_cache = paths.cache_file.as_deref().and_then(Cache::load_bytes);

    if let Some(bytes) = &raw_cache
        && let Some(snapshot) = Cache::decode_snapshot(bytes)
        && snapshot.is_valid_for(language, &paths.fontconfig_settings, &paths.user_fonts_dir)
    {
        let disabled_count = snapshot
            .families
            .iter()
            .filter(|family| family.is_disabled())
            .count();

        for chunk in snapshot.families.chunks(DEFAULT_BATCH_SIZE) {
            if stop.load(Ordering::Relaxed) {
                return Err(Error::Stopped);
            }

            on_batch(chunk.to_vec());
        }

        return Ok(Library {
            families: snapshot.families,
            disabled_count,
            failed_files: snapshot.failed_files,
        });
    }

    let discovered = installed::discover(&paths.fontconfig_settings);

    load_discovered(
        paths,
        &discovered,
        raw_cache.as_deref(),
        language,
        stop,
        &mut on_batch,
    )
}

pub(crate) fn load_discovered(
    paths: &Paths,
    discovered: &Discovered,
    raw_cache: Option<&[u8]>,
    language: &str,
    stop: &AtomicBool,
    on_batch: &mut dyn FnMut(Vec<Family>),
) -> Result<Library> {
    let cached_map: HashMap<PathBuf, CachedFile> = raw_cache
        .and_then(Cache::decode)
        .filter(|cache| cache.language == language)
        .map(Cache::into_map)
        .unwrap_or_default();

    let mut hits: Vec<CachedFile> = Vec::new();
    let mut to_read: Vec<(PathBuf, FileStamp)> = Vec::new();

    for path in &discovered.files {
        if stop.load(Ordering::Relaxed) {
            return Err(Error::Stopped);
        }

        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        let stamp = FileStamp {
            size: meta.len(),
            mtime_sec: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
        };

        if let Some(cached) = cached_map.get(path)
            && cached.stamp == stamp
        {
            hits.push(cached.clone());
        } else {
            to_read.push((path.clone(), stamp));
        }
    }

    let mut failed_files = Vec::new();
    let mut freshly_read = Vec::new();

    if !to_read.is_empty() {
        let workers = thread::available_parallelism()
            .map_or(1, usize::from)
            .min(MAX_READERS)
            .min(to_read.len());
        let chunk_size = to_read.len().div_ceil(workers).max(1);

        let results: Vec<(Vec<CachedFile>, Vec<PathBuf>)> = thread::scope(|scope| {
            let handles: Vec<_> = to_read
                .chunks(chunk_size)
                .map(|chunk| {
                    scope.spawn(move || {
                        let mut ok_list = Vec::new();
                        let mut err_list = Vec::new();

                        for (path, stamp) in chunk {
                            if stop.load(Ordering::Relaxed) {
                                break;
                            }

                            match read_font_file(path, language) {
                                Ok(faces) => ok_list.push(CachedFile {
                                    path: path.clone(),
                                    stamp: stamp.clone(),
                                    faces,
                                }),
                                Err(_) => err_list.push(path.clone()),
                            }
                        }

                        (ok_list, err_list)
                    })
                })
                .collect();

            handles
                .into_iter()
                .filter_map(|handle| handle.join().ok())
                .collect()
        });

        if stop.load(Ordering::Relaxed) {
            return Err(Error::Stopped);
        }

        for (ok_list, err_list) in results {
            freshly_read.extend(ok_list);
            failed_files.extend(err_list);
        }
    }

    let mut by_path: HashMap<PathBuf, CachedFile> = hits
        .into_iter()
        .chain(freshly_read)
        .map(|entry| (entry.path.clone(), entry))
        .collect();

    let all_files: Vec<CachedFile> = discovered
        .files
        .iter()
        .filter_map(|path| by_path.remove(path))
        .collect();

    let user_root = paths
        .user_fonts_dir
        .canonicalize()
        .unwrap_or_else(|_| paths.user_fonts_dir.clone());
    let our_rules = read_our_select_fonts(&paths.fontconfig_conf_d);
    let other_rules = other_select_fonts(&discovered.select_fonts, &our_rules);

    let families = group_families(
        all_files.clone(),
        &user_root,
        &discovered.select_fonts,
        &other_rules,
    );
    let disabled_count = families
        .iter()
        .filter(|family| family.is_disabled())
        .count();

    if let Some(cache_path) = &paths.cache_file {
        let snapshot = WarmSnapshot {
            language: language.to_owned(),
            settings: paths.fontconfig_settings.clone(),
            user_fonts_dir: paths.user_fonts_dir.clone(),
            watched: discovered.watched.iter().map(WatchedEntry::from).collect(),
            families: families.clone(),
            failed_files: failed_files.clone(),
        };
        let cache = Cache {
            language: language.to_owned(),
            snapshot: Some(snapshot),
            files: all_files,
        };
        let _ = cache.save(cache_path);
    }

    for chunk in families.chunks(DEFAULT_BATCH_SIZE) {
        if stop.load(Ordering::Relaxed) {
            return Err(Error::Stopped);
        }

        on_batch(chunk.to_vec());
    }

    Ok(Library {
        families,
        disabled_count,
        failed_files,
    })
}

fn group_families(
    files: Vec<CachedFile>,
    user_root: &Path,
    select_fonts: &[SelectFont],
    other_rules: &[SelectFont],
) -> Vec<Family> {
    struct Builder {
        name: String,
        all_names: Vec<String>,
        kind: Kind,
        styles: Vec<StyleEntry>,
        axes: Vec<Axis>,
        named_styles: Vec<NamedStyle>,
        features: BTreeSet<Feature>,
        codepoints: Codepoints,
        about: About,
        all_user: bool,
        off: Option<Off>,
    }

    let mut grouped: BTreeMap<String, Builder> = BTreeMap::new();

    for file in files {
        let canonical_file = file
            .path
            .canonicalize()
            .unwrap_or_else(|_| file.path.clone());
        let origin = if canonical_file.starts_with(user_root) {
            Origin::User
        } else {
            Origin::System
        };

        for face in file.faces {
            let key = face.family.to_lowercase();
            let name_refs: Vec<&str> = face.all_family_names.iter().map(String::as_str).collect();
            let face_off = classify_off(
                select_fonts,
                other_rules,
                &file.path,
                &name_refs,
                Some(face.subfamily.as_str()),
                Some(face.kind == Kind::Monospace),
            );
            let style = StyleEntry {
                path: file.path.clone(),
                index: face.index,
                file_size: file.stamp.size,
                modified_sec: file.stamp.mtime_sec,
                subfamily: face.subfamily,
                full_name: face.full_name,
                postscript_name: face.postscript_name,
                weight: face.weight,
                width: face.width,
                slant: face.slant,
                is_variable: face.is_variable,
                axes: face.axes.clone(),
                named_styles: face.named_styles.clone(),
                features: face.features.clone(),
                about: face.about.clone(),
                origin,
            };

            let builder = grouped.entry(key).or_insert_with(|| Builder {
                name: face.family.clone(),
                all_names: Vec::new(),
                kind: face.kind,
                styles: Vec::new(),
                axes: Vec::new(),
                named_styles: Vec::new(),
                features: BTreeSet::new(),
                codepoints: Codepoints::default(),
                about: face.about.clone(),
                all_user: true,
                off: None,
            });

            for alias in face.all_family_names {
                if builder.all_names.len() < MAX_FAMILY_NAMES
                    && !builder.all_names.iter().any(|existing| existing == &alias)
                {
                    builder.all_names.push(alias);
                }
            }

            if builder.kind == Kind::Other && face.kind != Kind::Other {
                builder.kind = face.kind;
            }

            if builder.axes.is_empty() && !face.axes.is_empty() {
                builder.axes = face.axes;
                builder.named_styles = face.named_styles;
            }

            for feature in face.features {
                builder.features.insert(feature);
            }

            builder.codepoints.union_with(&face.codepoints);
            builder.all_user &= origin == Origin::User;
            builder.off = Some(match builder.off {
                None => face_off,
                Some(Off::On) => Off::On,
                Some(_) if face_off == Off::On => Off::On,
                Some(Off::ByOtherRule) => Off::ByOtherRule,
                Some(Off::ByUs) => face_off,
            });

            if builder.about.designer.is_none() && face.about.designer.is_some() {
                builder.about = face.about;
            }

            builder.styles.push(style);
        }
    }

    let mut families: Vec<Family> = grouped
        .into_values()
        .map(|mut builder| {
            builder.styles.sort_by(|a, b| {
                a.weight
                    .cmp(&b.weight)
                    .then(a.slant.cmp(&b.slant))
                    .then(a.width.cmp(&b.width))
                    .then(a.subfamily.cmp(&b.subfamily))
            });

            let is_variable = builder.styles.iter().any(|style| style.is_variable);
            let scripts = detect_scripts(&builder.codepoints);
            let origin = if builder.all_user {
                Origin::User
            } else {
                Origin::System
            };

            Family {
                name: builder.name,
                all_names: builder.all_names,
                kind: builder.kind,
                is_variable,
                off: builder.off.unwrap_or(Off::On),
                origin,
                styles: builder.styles,
                axes: builder.axes,
                named_styles: builder.named_styles,
                features: builder.features.into_iter().collect(),
                scripts,
                codepoints: builder.codepoints,
                about: builder.about,
            }
        })
        .collect();

    families.sort_by_key(|a| a.name.to_lowercase());
    families
}

fn xdg_folder(variable: &str, under_home: &str) -> PathBuf {
    let absolute = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };

    absolute(variable)
        .or_else(|| absolute("HOME").map(|home| home.join(under_home)))
        .unwrap_or_else(|| PathBuf::from(under_home))
}

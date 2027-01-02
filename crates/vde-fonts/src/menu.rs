use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use vde_faces::{Family, Off, Origin};
use vde_toolkit::widgets::{Entry, Icon};
use vde_work::FontToRemove;

use crate::{app::Message, words};

pub fn of_a_font(
    family: &Family,
    is_pinned: bool,
    protected: &[String],
    system_fonts_dir: &Path,
) -> Vec<Vec<Entry<Message>>> {
    let entry = |icon, text: &str, chord: Option<&str>, means| Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: chord.map(str::to_owned).into_iter().collect(),
        marked: None,
    };
    let pin = if is_pinned {
        entry(Icon::Pin, words::unpin(), Some("ctrl+p"), Message::Unpin)
    } else {
        entry(
            Icon::Pin,
            words::pin_to_top(),
            Some("ctrl+p"),
            Message::Pin(family.name.clone()),
        )
    };

    let mut groups = vec![vec![
        pin,
        entry(
            Icon::Copy,
            words::copy_name(),
            Some("ctrl+c"),
            Message::CopyFamilyName(family.name.clone()),
        ),
        entry(
            Icon::FolderOpen,
            words::show_in_files(),
            None,
            Message::ShowInFolder(family.name.clone()),
        ),
    ]];

    if family.off != Off::ByOtherRule && !is_protected(family, protected) {
        let (icon, text) = if family.is_disabled() {
            (Icon::Eye, words::turn_on_font())
        } else {
            (Icon::EyeShut, words::turn_off_font())
        };

        groups.push(vec![entry(
            icon,
            text,
            None,
            Message::ToggleAvailable(family.name.clone()),
        )]);
    }

    if can_be_removed(family, protected, system_fonts_dir) {
        groups.push(vec![entry(
            Icon::Trash,
            removes(family),
            Some("delete"),
            Message::AskRemove(family.name.clone()),
        )]);
    }

    groups
}

pub fn removes(family: &Family) -> &'static str {
    match family.origin {
        Origin::User => words::move_to_trash(),
        Origin::System => words::remove_font(),
    }
}

pub fn is_protected(family: &Family, protected: &[String]) -> bool {
    protected.iter().any(|protected| {
        family.name.eq_ignore_ascii_case(protected)
            || family
                .all_names
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(protected))
    })
}

pub fn can_be_removed(family: &Family, protected: &[String], system_fonts_dir: &Path) -> bool {
    !is_protected(family, protected)
        && (family.origin == Origin::User
            || system_font_to_remove(family, system_fonts_dir).is_some())
}

pub fn system_font_to_remove(
    family: &Family,
    system_fonts_dir: &Path,
) -> Option<Vec<FontToRemove>> {
    if family.origin != Origin::System {
        return None;
    }

    let paths: Vec<PathBuf> = family
        .styles
        .iter()
        .map(|style| style.path.clone())
        .collect();

    system_files_to_remove(&paths, system_fonts_dir)
}

pub fn system_files_to_remove(
    paths: &[PathBuf],
    system_fonts_dir: &Path,
) -> Option<Vec<FontToRemove>> {
    if paths.is_empty() {
        return None;
    }

    let root = system_fonts_dir
        .canonicalize()
        .unwrap_or_else(|_| system_fonts_dir.to_path_buf());

    let mut seen = HashSet::new();
    let mut targets = Vec::new();

    for path in paths {
        let path = path.canonicalize().unwrap_or_else(|_| path.clone());
        let mut parts = path.strip_prefix(&root).ok()?.components();

        let family = parts.next()?.as_os_str().to_str()?.to_owned();
        let file_name = parts.next()?.as_os_str().to_str()?.to_owned();

        if parts.next().is_some() {
            return None;
        }

        if seen.insert((family.clone(), file_name.clone())) {
            targets.push(FontToRemove { family, file_name });
        }
    }

    Some(targets)
}

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use fontconfig_parser::{
    ConfigPart, Expression, FontMatch, Property, SelectFont, Value, parse_config_parts,
};
use serde::{Deserialize, Serialize};
use vde_text::installed::{self, is_rejected};

use crate::{
    cache::write_atomically,
    error::{Error, Result},
};

pub const DISABLED_CONF_NAME: &str = "90-vde-disabled.conf";

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum Off {
    #[default]
    On,
    ByUs,
    ByOtherRule,
}

impl Off {
    pub const fn is_off(self) -> bool {
        !matches!(self, Self::On)
    }
}

pub fn disabled_conf_path(conf_d: &Path) -> PathBuf {
    conf_d.join(DISABLED_CONF_NAME)
}

pub fn is_conf_d_read(settings: &[PathBuf], conf_d: &Path) -> bool {
    let discovered = installed::discover(settings);
    let target = normalized_path(conf_d);

    if settings.iter().any(|path| normalized_path(path) == target) {
        return true;
    }

    discovered
        .included_dirs
        .iter()
        .any(|included| normalized_path(included) == target)
}

pub fn read_disabled_families(conf_d: &Path) -> BTreeSet<String> {
    let mut families = BTreeSet::new();

    for select in read_our_select_fonts(conf_d) {
        for reject in select.rejects {
            if let FontMatch::Pattern(properties) = reject {
                for property in properties {
                    if let Property::Family(Expression::Simple(Value::String(name))) = property {
                        families.insert(name);
                    }
                }
            }
        }
    }

    families
}

pub(crate) fn read_our_select_fonts(conf_d: &Path) -> Vec<SelectFont> {
    let path = disabled_conf_path(conf_d);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(parts) = parse_config_parts(&text) else {
        return Vec::new();
    };

    parts
        .into_iter()
        .filter_map(|part| match part {
            ConfigPart::SelectFont(select) => Some(select),
            _ => None,
        })
        .collect()
}

pub(crate) fn other_select_fonts(all: &[SelectFont], ours: &[SelectFont]) -> Vec<SelectFont> {
    let mut remaining_ours: Vec<&SelectFont> = ours.iter().collect();
    let mut others = Vec::with_capacity(all.len());

    for rule in all {
        if let Some(pos) = remaining_ours.iter().position(|our| *our == rule) {
            remaining_ours.swap_remove(pos);
        } else {
            others.push(rule.clone());
        }
    }

    others
}

pub(crate) fn classify_off(
    all_select_fonts: &[SelectFont],
    other_rules: &[SelectFont],
    path: &Path,
    family_names: &[&str],
    style: Option<&str>,
    monospaced: Option<bool>,
) -> Off {
    if !is_rejected(all_select_fonts, path, family_names, style, monospaced) {
        return Off::On;
    }

    if is_rejected(other_rules, path, family_names, style, monospaced) {
        Off::ByOtherRule
    } else {
        Off::ByUs
    }
}

pub fn set_family_disabled(
    settings: &[PathBuf],
    conf_d: &Path,
    family: &str,
    disabled: bool,
) -> Result<BTreeSet<String>> {
    set_family_names_disabled(settings, conf_d, family, &[family], disabled)
}

pub fn set_family_names_disabled(
    settings: &[PathBuf],
    conf_d: &Path,
    primary_name: &str,
    all_names: &[&str],
    disabled: bool,
) -> Result<BTreeSet<String>> {
    if !is_conf_d_read(settings, conf_d) {
        return Err(Error::ConfigFolderNotRead {
            folder: conf_d.to_path_buf(),
        });
    }

    let mut families = read_disabled_families(conf_d);

    if disabled {
        families.insert(primary_name.to_owned());
    } else {
        families.retain(|stored| {
            !eq_fontconfig(stored, primary_name)
                && !all_names.iter().any(|alias| eq_fontconfig(stored, alias))
        });
    }

    write_disabled_file(conf_d, &families)?;
    Ok(families)
}

pub fn write_disabled_file(conf_d: &Path, families: &BTreeSet<String>) -> Result<()> {
    let path = disabled_conf_path(conf_d);

    if families.is_empty() {
        if path.exists() {
            fs::remove_file(&path).map_err(|source| Error::Write { path, source })?;
        }

        return Ok(());
    }

    let xml = render_disabled_xml(families);

    write_atomically(&path, xml.as_bytes()).map_err(|source| Error::Write { path, source })
}

pub fn render_disabled_xml(families: &BTreeSet<String>) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"urn:fontconfig:fonts.dtd\">\n<fontconfig>\n  <selectfont>\n    <rejectfont>\n",
    );

    for family in families {
        out.push_str("      <pattern>\n        <patelt name=\"family\"><string>");
        push_xml_escaped(&mut out, family);
        out.push_str("</string></patelt>\n      </pattern>\n");
    }

    out.push_str("    </rejectfont>\n  </selectfont>\n</fontconfig>\n");
    out
}

fn push_xml_escaped(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
}

fn eq_fontconfig(left: &str, right: &str) -> bool {
    let left_chars = left
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .map(|ch| ch.to_ascii_lowercase());
    let right_chars = right
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .map(|ch| ch.to_ascii_lowercase());

    left_chars.eq(right_chars)
}

fn normalized_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| {
        let mut normalized = PathBuf::new();

        for component in path.components() {
            normalized.push(component);
        }

        normalized
    })
}

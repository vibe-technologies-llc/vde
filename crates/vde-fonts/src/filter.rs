use std::collections::BTreeSet;

use vde_faces::{Family, Feature, Kind, Origin, Script};

pub const MAX_DISPLAY_CHARS: usize = 120;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidePage {
    #[default]
    All,
    InstalledByYou,
    TurnedOff,
    Duplicates,
    Kind(Kind),
}

impl SidePage {
    pub fn key(self) -> String {
        match self {
            Self::All => "all".to_owned(),
            Self::InstalledByYou => "user".to_owned(),
            Self::TurnedOff => "off".to_owned(),
            Self::Duplicates => "duplicates".to_owned(),
            Self::Kind(kind) => format!("kind:{kind:?}"),
        }
    }

    pub const fn kind(self) -> Option<Kind> {
        match self {
            Self::Kind(kind) => Some(kind),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filters {
    pub page: SidePage,
    pub script: Option<Script>,
    pub variable_only: bool,
    pub feature: Option<[u8; 4]>,
    pub query: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filtered {
    pub matching: Vec<usize>,
    pub missing: Vec<usize>,
}

impl Filters {
    pub fn has_show_only(&self) -> bool {
        self.script.is_some() || self.variable_only || self.feature.is_some()
    }

    pub fn apply(&self, families: &[Family], sample: &str) -> Filtered {
        let needle = self.query.trim().to_lowercase();
        let has_sample = !sample.trim().is_empty();
        let mut matching = Vec::new();
        let mut missing = Vec::new();

        for (index, family) in families.iter().enumerate() {
            if !self.matches_metadata(family, &needle) {
                continue;
            }

            if !has_sample || family.covers_text(sample) {
                matching.push(index);
            } else {
                missing.push(index);
            }
        }

        Filtered { matching, missing }
    }

    fn matches_metadata(&self, family: &Family, needle: &str) -> bool {
        match self.page {
            SidePage::All | SidePage::Duplicates => {}

            SidePage::InstalledByYou => {
                if family.origin != Origin::User {
                    return false;
                }
            }

            SidePage::TurnedOff => {
                if !family.is_disabled() {
                    return false;
                }
            }

            SidePage::Kind(kind) => {
                if family.kind != kind {
                    return false;
                }
            }
        }

        if let Some(script) = self.script
            && !family.scripts.contains(&script)
        {
            return false;
        }

        if self.variable_only && !family.is_variable {
            return false;
        }

        if let Some(tag) = self.feature
            && !family.features.iter().any(|feature| feature.tag == tag)
        {
            return false;
        }

        if !needle.is_empty() {
            let name_hit = family.name.to_lowercase().contains(needle);
            let alias_hit = family
                .all_names
                .iter()
                .any(|alias| alias.to_lowercase().contains(needle));

            if !name_hit && !alias_hit {
                return false;
            }
        }

        true
    }
}

pub fn available_scripts(families: &[Family]) -> Vec<Script> {
    let mut set = BTreeSet::new();

    for family in families {
        for script in &family.scripts {
            set.insert(*script);
        }
    }

    set.into_iter().collect()
}

pub fn available_features(families: &[Family]) -> Vec<Feature> {
    let mut seen: BTreeSet<[u8; 4]> = BTreeSet::new();
    let mut out = Vec::new();

    for family in families {
        for feature in &family.features {
            if seen.insert(feature.tag) {
                out.push(feature.clone());
            }
        }
    }

    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn missing_letters_in(families: &[Family], indices: &[usize], sample: &str) -> Vec<char> {
    let mut found = Vec::new();

    for ch in sample.chars() {
        if ch.is_whitespace() || found.contains(&ch) {
            continue;
        }

        if indices
            .iter()
            .filter_map(|index| families.get(*index))
            .any(|family| !family.codepoints.contains(ch))
        {
            found.push(ch);
        }
    }

    found
}

pub fn sanitize_text(raw: &str, max_chars: usize) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(max_chars));
    let mut count = 0_usize;
    let mut truncated = false;

    for ch in raw.chars() {
        if is_hostile_control(ch) {
            continue;
        }

        let mapped = if ch == '\n' || ch == '\r' || ch == '\t' {
            ' '
        } else {
            ch
        };

        if count >= max_chars {
            truncated = true;
            break;
        }

        cleaned.push(mapped);
        count += 1;
    }

    let trimmed = cleaned.trim().to_owned();

    if truncated {
        format!("{trimmed}…")
    } else {
        trimmed
    }
}

pub fn safe_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();

    if trimmed.is_empty() || trimmed.chars().any(is_hostile_control) {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();

    if lower.starts_with("https://") || lower.starts_with("http://") {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn is_hostile_control(ch: char) -> bool {
    if ch.is_control() && !matches!(ch, '\n' | '\r' | '\t') {
        return true;
    }

    matches!(
        ch,
        '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{061c}'
            | '\u{feff}'
    )
}

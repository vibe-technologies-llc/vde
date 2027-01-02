use read_fonts::{FontRef, TableProvider, types::Tag};
use serde::{Deserialize, Serialize};

use crate::{scripts::Codepoints, words};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum Kind {
    SansSerif,
    Serif,
    Monospace,
    Display,
    Handwriting,
    Symbols,
    Other,
}

impl Kind {
    pub const ALL: [Self; 7] = [
        Self::SansSerif,
        Self::Serif,
        Self::Monospace,
        Self::Display,
        Self::Handwriting,
        Self::Symbols,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SansSerif => words::kind_sans_serif(),
            Self::Serif => words::kind_serif(),
            Self::Monospace => words::kind_monospace(),
            Self::Display => words::kind_display(),
            Self::Handwriting => words::kind_handwriting(),
            Self::Symbols => words::kind_symbols(),
            Self::Other => words::kind_other(),
        }
    }
}

const KNOWN_FAMILIES: &[(&str, Kind)] = &[
    ("adwaita mono", Kind::Monospace),
    ("adwaita sans", Kind::SansSerif),
    ("cantarell", Kind::SansSerif),
    ("comic neue", Kind::Handwriting),
    ("comic sans ms", Kind::Handwriting),
    ("courier", Kind::Monospace),
    ("dejavu sans", Kind::SansSerif),
    ("dejavu sans mono", Kind::Monospace),
    ("dejavu serif", Kind::Serif),
    ("droid sans", Kind::SansSerif),
    ("droid sans mono", Kind::Monospace),
    ("droid serif", Kind::Serif),
    ("eb garamond", Kind::Serif),
    ("fira code", Kind::Monospace),
    ("fira mono", Kind::Monospace),
    ("fira sans", Kind::SansSerif),
    ("geist", Kind::SansSerif),
    ("geist mono", Kind::Monospace),
    ("georgia", Kind::Serif),
    ("hack", Kind::Monospace),
    ("helvetica", Kind::SansSerif),
    ("ibm plex mono", Kind::Monospace),
    ("ibm plex sans", Kind::SansSerif),
    ("ibm plex serif", Kind::Serif),
    ("inconsolata", Kind::Monospace),
    ("inter", Kind::SansSerif),
    ("iosevka", Kind::Monospace),
    ("jetbrains mono", Kind::Monospace),
    ("lato", Kind::SansSerif),
    ("liberation mono", Kind::Monospace),
    ("liberation sans", Kind::SansSerif),
    ("liberation serif", Kind::Serif),
    ("merriweather", Kind::Serif),
    ("montserrat", Kind::SansSerif),
    ("noto color emoji", Kind::Symbols),
    ("noto emoji", Kind::Symbols),
    ("noto kufi arabic", Kind::SansSerif),
    ("noto naskh arabic", Kind::Serif),
    ("noto sans", Kind::SansSerif),
    ("noto sans mono", Kind::Monospace),
    ("noto serif", Kind::Serif),
    ("open sans", Kind::SansSerif),
    ("roboto", Kind::SansSerif),
    ("roboto flex", Kind::SansSerif),
    ("roboto mono", Kind::Monospace),
    ("roboto slab", Kind::Serif),
    ("source code pro", Kind::Monospace),
    ("source sans 3", Kind::SansSerif),
    ("source sans pro", Kind::SansSerif),
    ("source serif 4", Kind::Serif),
    ("source serif pro", Kind::Serif),
    ("times new roman", Kind::Serif),
    ("ubuntu", Kind::SansSerif),
    ("ubuntu mono", Kind::Monospace),
    ("ubuntu sans", Kind::SansSerif),
    ("ubuntu sans mono", Kind::Monospace),
];

pub(crate) fn classify(font: &FontRef<'_>, family: &str, codepoints: &Codepoints) -> Kind {
    if is_color_emoji_or_symbols(font, codepoints) {
        return Kind::Symbols;
    }

    let is_fixed_pitch = font
        .post()
        .ok()
        .is_some_and(|post| post.is_fixed_pitch() != 0);

    if is_fixed_pitch {
        return Kind::Monospace;
    }

    if let Ok(os2) = font.os2() {
        if let Some(kind) = from_panose(os2.panose_10()) {
            return kind;
        }

        if let Some(kind) = from_family_class(os2.s_family_class()) {
            return kind;
        }
    }

    from_known_table(family).unwrap_or(Kind::Other)
}

fn is_color_emoji_or_symbols(font: &FontRef<'_>, codepoints: &Codepoints) -> bool {
    let has_emoji_table = [b"CBDT", b"sbix"]
        .into_iter()
        .any(|tag| font.table_data(Tag::new(tag)).is_some());

    if has_emoji_table && !has_basic_latin_letters(codepoints) {
        return true;
    }

    let total = codepoints.len();

    if total == 0 {
        return false;
    }

    let mut letters = 0_usize;
    let mut symbols_or_pua = 0_usize;

    for ch in codepoints.iter().take(2048) {
        if ch.is_alphabetic() {
            letters += 1;
        } else if is_symbol_or_pua(ch) {
            symbols_or_pua += 1;
        }
    }

    let sampled = total.min(2048);

    letters == 0 && symbols_or_pua * 2 >= sampled
}

fn has_basic_latin_letters(codepoints: &Codepoints) -> bool {
    ('a'..='z').filter(|ch| codepoints.contains(*ch)).count() >= 20
}

fn is_symbol_or_pua(ch: char) -> bool {
    let cp = ch as u32;

    matches!(
        cp,
        0x2000..=0x2BFF
            | 0xE000..=0xF8FF
            | 0x1D000..=0x1D7FF
            | 0x1F000..=0x1FBFF
            | 0xF0000..=0x10FFFD
    )
}

fn from_panose(panose: &[u8]) -> Option<Kind> {
    if panose.len() < 10 {
        return None;
    }

    let family_type = panose[0];
    let serif_style = panose[1];
    let proportion = panose[3];

    match family_type {
        5 => Some(Kind::Symbols),
        4 => Some(Kind::Display),
        3 => Some(Kind::Handwriting),

        2 => {
            if proportion == 9 {
                return Some(Kind::Monospace);
            }

            match serif_style {
                11..=15 => Some(Kind::SansSerif),
                2..=10 => Some(Kind::Serif),
                _ => None,
            }
        }

        _ => None,
    }
}

fn from_family_class(raw: i16) -> Option<Kind> {
    let class_id = ((raw as u16) >> 8) as u8;

    match class_id {
        1..=5 | 7 => Some(Kind::Serif),
        8 => Some(Kind::SansSerif),
        9 => Some(Kind::Display),
        10 => Some(Kind::Handwriting),
        12 => Some(Kind::Symbols),
        _ => None,
    }
}

fn from_known_table(family: &str) -> Option<Kind> {
    let lowered = family.trim().to_ascii_lowercase();

    KNOWN_FAMILIES
        .iter()
        .find(|(known, _)| *known == lowered)
        .map(|(_, kind)| *kind)
}

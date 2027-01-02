use std::{fs, path::Path};

use read_fonts::{FileRef, FontRef, TableProvider, types::NameId};
use serde::{Deserialize, Serialize};
use skrifa::MetadataProvider;

use crate::{
    error::{Error, Result, UnsupportedFormat},
    features::{Feature, extract_features},
    kind::{Kind, classify},
    licence::{About, Embedding, recognize_licence},
    scripts::{Codepoints, Script, detect_scripts},
};

pub const MAX_FONT_BYTES: u64 = 64 << 20;
pub const MAX_INSTALLED_FONT_BYTES: u64 = 512 << 20;
pub const MAX_COLLECTION_FACES: u32 = 256;
pub const MAX_FAMILY_NAMES: usize = 32;
const MAX_TABLES_PER_FACE: usize = 512;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum Slant {
    Normal,
    Italic,
    Oblique,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Axis {
    pub tag: [u8; 4],
    pub name: String,
    pub min: f32,
    pub default: f32,
    pub max: f32,
    pub is_hidden: bool,
}

impl Axis {
    pub fn tag_str(&self) -> &str {
        std::str::from_utf8(&self.tag).unwrap_or("????")
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct NamedStyle {
    pub name: String,
    pub coordinates: Vec<([u8; 4], f32)>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Face {
    pub index: u32,
    pub family: String,
    pub all_family_names: Vec<String>,
    pub subfamily: String,
    pub full_name: String,
    pub postscript_name: String,
    pub kind: Kind,
    pub weight: u16,
    pub width: u16,
    pub slant: Slant,
    pub is_variable: bool,
    pub axes: Vec<Axis>,
    pub named_styles: Vec<NamedStyle>,
    pub features: Vec<Feature>,
    pub scripts: Vec<Script>,
    pub codepoints: Codepoints,
    pub about: About,
}

pub fn read_font_file(path: &Path, language: &str) -> Result<Vec<Face>> {
    let meta = fs::metadata(path).map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })?;

    if meta.len() > MAX_INSTALLED_FONT_BYTES {
        return Err(Error::FileTooLarge {
            path: path.to_path_buf(),
            size: meta.len(),
            max: MAX_INSTALLED_FONT_BYTES,
        });
    }

    let bytes = fs::read(path).map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })?;

    understood(&bytes, path, language)
}

pub fn read_font_bytes(bytes: &[u8], path: &Path, language: &str) -> Result<Vec<Face>> {
    if bytes.len() as u64 > MAX_FONT_BYTES {
        return Err(Error::FileTooLarge {
            path: path.to_path_buf(),
            size: bytes.len() as u64,
            max: MAX_FONT_BYTES,
        });
    }

    understood(bytes, path, language)
}

fn understood(bytes: &[u8], path: &Path, language: &str) -> Result<Vec<Face>> {
    if let Some(format) = detect_unsupported_format(bytes) {
        return Err(Error::UnsupportedFormat {
            path: path.to_path_buf(),
            format,
        });
    }

    validate_sfnt_structure(bytes, path)?;

    let file_ref = FileRef::new(bytes).map_err(|_| Error::NotAFont {
        path: path.to_path_buf(),
    })?;
    let mut faces = Vec::new();

    match file_ref {
        FileRef::Font(font) => {
            faces.push(parse_face(&font, 0, path, language)?);
        }

        FileRef::Collection(collection) => {
            let count = collection.len();

            if count == 0 {
                return Err(Error::NotAFont {
                    path: path.to_path_buf(),
                });
            }

            if count > MAX_COLLECTION_FACES {
                return Err(Error::TooManyFaces {
                    path: path.to_path_buf(),
                    count,
                    max: MAX_COLLECTION_FACES,
                });
            }

            for index in 0..count {
                let font = collection.get(index).map_err(|_| Error::NotAFont {
                    path: path.to_path_buf(),
                })?;

                faces.push(parse_face(&font, index, path, language)?);
            }
        }
    }

    Ok(faces)
}

pub fn detect_unsupported_format(bytes: &[u8]) -> Option<UnsupportedFormat> {
    if bytes.len() < 4 {
        return None;
    }

    match &bytes[..4] {
        b"wOF2" => Some(UnsupportedFormat::Woff2),
        b"wOFF" => Some(UnsupportedFormat::Woff),
        b"%!PS" => Some(UnsupportedFormat::Type1),
        [0x80, 0x01, ..] => Some(UnsupportedFormat::Type1),
        b"STAR" if bytes.starts_with(b"STARTFONT ") => Some(UnsupportedFormat::Bitmap),
        b"\x01fcp" => Some(UnsupportedFormat::Bitmap),
        _ => None,
    }
}

fn validate_sfnt_structure(bytes: &[u8], path: &Path) -> Result<()> {
    let not_a_font = || Error::NotAFont {
        path: path.to_path_buf(),
    };

    if bytes.len() < 12 {
        return Err(not_a_font());
    }

    let tag = &bytes[..4];

    if tag == b"ttcf" {
        let count = read_be_u32(bytes, 8).ok_or_else(not_a_font)?;

        if count == 0 {
            return Err(not_a_font());
        }

        if count > MAX_COLLECTION_FACES {
            return Err(Error::TooManyFaces {
                path: path.to_path_buf(),
                count,
                max: MAX_COLLECTION_FACES,
            });
        }

        for i in 0..count as usize {
            let offset_pos = 12_usize
                .checked_add(i.checked_mul(4).ok_or_else(not_a_font)?)
                .ok_or_else(not_a_font)?;
            let face_offset = read_be_u32(bytes, offset_pos).ok_or_else(not_a_font)? as usize;

            validate_table_directory(bytes, face_offset, path)?;
        }

        return Ok(());
    }

    let is_sfnt = matches!(tag, [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"true" | b"typ1");

    if !is_sfnt {
        return Err(not_a_font());
    }

    validate_table_directory(bytes, 0, path)
}

fn validate_table_directory(bytes: &[u8], dir_offset: usize, path: &Path) -> Result<()> {
    let not_a_font = || Error::NotAFont {
        path: path.to_path_buf(),
    };
    let num_tables = read_be_u16(bytes, dir_offset.checked_add(4).ok_or_else(not_a_font)?)
        .ok_or_else(not_a_font)? as usize;

    if num_tables == 0 || num_tables > MAX_TABLES_PER_FACE {
        return Err(not_a_font());
    }

    let records_start = dir_offset.checked_add(12).ok_or_else(not_a_font)?;
    let records_end = records_start
        .checked_add(num_tables.checked_mul(16).ok_or_else(not_a_font)?)
        .ok_or_else(not_a_font)?;

    if records_end > bytes.len() {
        return Err(not_a_font());
    }

    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(num_tables);

    for i in 0..num_tables {
        let rec = records_start + i * 16;
        let offset = read_be_u32(bytes, rec + 8).ok_or_else(not_a_font)? as usize;
        let length = read_be_u32(bytes, rec + 12).ok_or_else(not_a_font)? as usize;

        let end = offset.checked_add(length).ok_or_else(not_a_font)?;

        if end > bytes.len() {
            return Err(not_a_font());
        }

        if length > 0 {
            spans.push((offset, end));
        }
    }

    spans.sort_unstable();

    for window in spans.windows(2) {
        if window[1].0 < window[0].1 {
            return Err(Error::OverlappingTables {
                path: path.to_path_buf(),
            });
        }
    }

    Ok(())
}

fn read_be_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset.checked_add(2)?)?;

    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;

    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn parse_face(font: &FontRef<'_>, index: u32, path: &Path, language: &str) -> Result<Face> {
    let family = localized_name(font, NameId::TYPOGRAPHIC_FAMILY_NAME, language)
        .or_else(|| localized_name(font, NameId::FAMILY_NAME, language))
        .ok_or_else(|| Error::NoFamilyName {
            path: path.to_path_buf(),
        })?;
    let all_family_names = collect_all_family_names(font, &family);
    let subfamily = localized_name(font, NameId::TYPOGRAPHIC_SUBFAMILY_NAME, language)
        .or_else(|| localized_name(font, NameId::SUBFAMILY_NAME, language))
        .unwrap_or_else(|| "Regular".to_owned());
    let full_name = localized_name(font, NameId::FULL_NAME, language)
        .unwrap_or_else(|| format!("{family} {subfamily}"));
    let postscript_name =
        localized_name(font, NameId::POSTSCRIPT_NAME, language).unwrap_or_default();

    let codepoints = extract_codepoints(font);
    let kind = classify(font, &family, &codepoints);
    let scripts = detect_scripts(&codepoints);

    let (weight, width, slant) = extract_style_metrics(font);
    let (axes, named_styles) = extract_variations(font, language);
    let is_variable = !axes.is_empty();
    let features = extract_features(font, language);
    let about = extract_about(font, language);

    Ok(Face {
        index,
        family,
        all_family_names,
        subfamily,
        full_name,
        postscript_name,
        kind,
        weight,
        width,
        slant,
        is_variable,
        axes,
        named_styles,
        features,
        scripts,
        codepoints,
        about,
    })
}

fn extract_codepoints(font: &FontRef<'_>) -> Codepoints {
    let charmap = font.charmap();
    let mapped = charmap
        .mappings()
        .filter_map(|(cp, glyph)| (glyph.to_u32() != 0).then_some(cp));

    Codepoints::from_sorted(mapped)
}

fn extract_style_metrics(font: &FontRef<'_>) -> (u16, u16, Slant) {
    let mut weight = 400_u16;
    let mut width = 5_u16;
    let mut slant = Slant::Normal;

    if let Ok(os2) = font.os2() {
        let w = os2.us_weight_class();

        if (1..=1000).contains(&w) {
            weight = w;
        }

        let wd = os2.us_width_class();

        if (1..=9).contains(&wd) {
            width = wd;
        }

        let sel = os2.fs_selection().bits();

        if sel & 0x0200 != 0 {
            slant = Slant::Oblique;
        } else if sel & 0x0001 != 0 {
            slant = Slant::Italic;
        }
    } else if let Ok(head) = font.head() {
        let mac = head.mac_style().bits();

        if mac & 0x0001 != 0 {
            weight = 700;
        }

        if mac & 0x0002 != 0 {
            slant = Slant::Italic;
        }
    }

    (weight, width, slant)
}

fn extract_variations(font: &FontRef<'_>, language: &str) -> (Vec<Axis>, Vec<NamedStyle>) {
    let axes_collection = font.axes();

    if axes_collection.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let axes: Vec<Axis> = axes_collection
        .iter()
        .map(|axis| {
            let tag = axis.tag().to_be_bytes();
            let name = localized_name(font, axis.name_id(), language)
                .unwrap_or_else(|| axis.tag().to_string());

            Axis {
                tag,
                name,
                min: axis.min_value(),
                default: axis.default_value(),
                max: axis.max_value(),
                is_hidden: axis.is_hidden(),
            }
        })
        .collect();

    let axis_tags: Vec<[u8; 4]> = axes.iter().map(|axis| axis.tag).collect();
    let named_styles: Vec<NamedStyle> = font
        .named_instances()
        .iter()
        .filter_map(|instance| {
            let name = localized_name(font, instance.subfamily_name_id(), language)?;
            let coordinates: Vec<([u8; 4], f32)> = axis_tags
                .iter()
                .copied()
                .zip(instance.user_coords())
                .collect();

            Some(NamedStyle { name, coordinates })
        })
        .collect();

    (axes, named_styles)
}

fn extract_about(font: &FontRef<'_>, language: &str) -> About {
    let designer = localized_name(font, NameId::DESIGNER, language);
    let designer_url = localized_name(font, NameId::DESIGNER_URL, language);
    let manufacturer = localized_name(font, NameId::MANUFACTURER, language);
    let vendor_url = localized_name(font, NameId::VENDOR_URL, language);
    let version = localized_name(font, NameId::VERSION_STRING, language);
    let copyright = localized_name(font, NameId::COPYRIGHT_NOTICE, language);
    let trademark = localized_name(font, NameId::TRADEMARK, language);
    let description = localized_name(font, NameId::DESCRIPTION, language);
    let licence_text = localized_name(font, NameId::LICENSE_DESCRIPTION, language);
    let licence_url = localized_name(font, NameId::LICENSE_URL, language);

    let known_licence = recognize_licence(licence_text.as_deref(), licence_url.as_deref());
    let embedding = font
        .os2()
        .ok()
        .map(|os2| Embedding::from_fs_type(os2.fs_type()));

    About {
        designer,
        designer_url,
        manufacturer,
        vendor_url,
        version,
        copyright,
        trademark,
        description,
        licence_text,
        licence_url,
        known_licence,
        embedding,
    }
}

fn collect_all_family_names(font: &FontRef<'_>, primary: &str) -> Vec<String> {
    let mut names = vec![primary.to_owned()];

    for name_id in [NameId::TYPOGRAPHIC_FAMILY_NAME, NameId::FAMILY_NAME] {
        for entry in font.localized_strings(name_id) {
            if names.len() >= MAX_FAMILY_NAMES {
                return names;
            }

            let text = entry.to_string();
            let trimmed = text.trim();

            if !trimmed.is_empty() && !names.iter().any(|existing| existing == trimmed) {
                names.push(trimmed.to_owned());
            }
        }
    }

    names
}

pub(crate) fn localized_name(
    font: &FontRef<'_>,
    name_id: NameId,
    language: &str,
) -> Option<String> {
    let lang = language.split(['_', '.', '@']).next().unwrap_or("en");
    let strings = font.localized_strings(name_id);

    let preferred = strings
        .clone()
        .find(|entry| {
            entry.language().is_some_and(|code| {
                code.eq_ignore_ascii_case(lang)
                    || code
                        .split('-')
                        .next()
                        .is_some_and(|primary| primary.eq_ignore_ascii_case(lang))
            })
        })
        .or_else(|| strings.clone().english_or_first())
        .map(|found| found.to_string())?;
    let trimmed = preferred.trim();

    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

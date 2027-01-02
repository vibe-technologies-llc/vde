use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use cosmic_text::{
    Attrs, Fallback, FontSystem, PlatformFallback, Stretch, Style, Weight,
    fontdb::{Database, FaceInfo, Family},
    skrifa::{FontRef, MetadataProvider, Tag},
};
use unicode_script::UnicodeScript;

use crate::voice::REGULAR;

pub(crate) const AS_TEXT: char = '\u{fe0e}';
pub(crate) const EMOJI: &str = "Emoji";

const HAN: char = '一';

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Look {
    family: Arc<str>,
    weight: Weight,
    style: Style,
    stretch: Stretch,
}

pub(crate) struct Faces {
    installed: Vec<FaceInfo>,
    language: String,
    looks: HashMap<(Arc<str>, u16, bool), Option<Look>>,
    stand_ins: HashMap<Box<str>, Option<Arc<str>>>,
}

impl Look {
    pub fn is_slanted(&self) -> bool {
        self.style != Style::Normal
    }

    pub fn dresses<'look>(&'look self, attributes: Attrs<'look>) -> Attrs<'look> {
        attributes
            .family(Family::Name(&self.family))
            .weight(self.weight)
            .style(self.style)
            .stretch(self.stretch)
    }
}

impl Faces {
    pub fn of(installed: Vec<FaceInfo>, language: String) -> Self {
        Self {
            installed,
            language,
            looks: HashMap::new(),
            stand_ins: HashMap::new(),
        }
    }

    pub fn has(&self, family: &str) -> bool {
        self.installed.iter().any(|face| is_of(face, family))
    }

    pub fn families(&self, are_fixed: bool) -> Vec<String> {
        let mut families: Vec<String> = self
            .installed
            .iter()
            .filter(|face| face.monospaced || !are_fixed)
            .filter_map(|face| Some(face.families.first()?.0.clone()))
            .collect();

        families.sort_unstable();
        families.dedup();
        families
    }

    pub fn look(
        &mut self,
        family: &Arc<str>,
        (weight, is_slanted): (u16, bool),
        system: &mut FontSystem,
    ) -> Option<Look> {
        let asked = (Arc::clone(family), weight, is_slanted);

        if let Some(known) = self.looks.get(&asked) {
            return known.clone();
        }

        let found = closest(self.installed.iter(), family, (weight, is_slanted)).map(|face| {
            let look = Look {
                family: Arc::clone(family),
                weight: if is_drawn_at(face, weight) {
                    Weight(weight)
                } else {
                    face.weight
                },
                style: face.style,
                stretch: face.stretch,
            };
            let is_known = system.db().faces().any(|known| {
                known.post_script_name == face.post_script_name
                    && known.index == face.index
                    && known.families == face.families
            });

            if !is_known {
                system.db_mut().push_face_info(face.clone());
            }

            look
        });

        self.looks.insert(asked, found.clone());
        found
    }

    pub fn stand_in(&mut self, letter: &str) -> Option<Arc<str>> {
        const MOST_KEPT: usize = 4096;

        if let Some(known) = self.stand_ins.get(letter) {
            return known.clone();
        }

        if self.stand_ins.len() >= MOST_KEPT {
            self.stand_ins.clear();
        }

        let found = is_a_wide_sign(letter)
            .then(|| self.search(&format!("{letter}{HAN}")))
            .flatten()
            .or_else(|| self.search(letter));

        self.stand_ins.insert(Box::from(letter), found.clone());
        found
    }

    fn search(&self, letter: &str) -> Option<Arc<str>> {
        let language = match self.language.split_once('-') {
            Some((language, _)) if language != "zh" => language,
            _ => &self.language,
        };
        let is_text = letter.contains(AS_TEXT);
        let written = PlatformFallback;
        let pictures = self
            .installed
            .iter()
            .filter_map(name_of)
            .filter(|name| is_a_picture(letter) && name.contains(EMOJI));

        let of_the_script = letter
            .chars()
            .flat_map(|part| written.script_fallback(part.script(), language))
            .copied();
        let wanted = pictures
            .chain(of_the_script)
            .chain(written.common_fallback().iter().copied())
            .filter(|family| !is_text || !family.contains(EMOJI))
            .find(|family| {
                closest(self.installed.iter(), family, (REGULAR, false))
                    .is_some_and(|face| covers(face, letter))
            });

        wanted
            .or_else(|| {
                let mut seen = HashSet::new();

                self.installed
                    .iter()
                    .filter(|face| face.style == Style::Normal && face.weight.0 == REGULAR)
                    .filter(|face| {
                        name_of(face).is_some_and(|name| {
                            (!is_text || !name.contains(EMOJI)) && seen.insert(name)
                        })
                    })
                    .find(|face| covers(face, letter))
                    .and_then(name_of)
            })
            .map(Arc::from)
    }
}

pub(crate) fn is_of(face: &FaceInfo, family: &str) -> bool {
    face.families.iter().any(|(name, _)| name == family)
}

fn name_of(face: &FaceInfo) -> Option<&str> {
    face.families.first().map(|(name, _)| name.as_str())
}

fn closest<'faces>(
    faces: impl Iterator<Item = &'faces FaceInfo>,
    family: &str,
    (weight, is_slanted): (u16, bool),
) -> Option<&'faces FaceInfo> {
    let is_heavy = weight > REGULAR;

    faces.filter(|face| is_of(face, family)).min_by_key(|face| {
        (
            face.stretch
                .to_number()
                .abs_diff(Stretch::Normal.to_number()),
            (face.style != Style::Normal) != is_slanted,
            face.weight.0.abs_diff(weight),
            (face.weight.0 > weight) != is_heavy,
        )
    })
}

fn read<T>(face: &FaceInfo, with: impl FnOnce(FontRef) -> Option<T>) -> Option<T> {
    let mut alone = Database::new();

    let id = alone.push_face_info(face.clone());

    alone.with_face_data(id, |bytes, index| {
        FontRef::from_index(bytes, index).ok().and_then(with)
    })?
}

fn is_drawn_at(face: &FaceInfo, weight: u16) -> bool {
    face.weight.0 == weight
        || read(face, |font| {
            let heaviness = font.axes().get_by_tag(Tag::new(b"wght"))?;

            Some((heaviness.min_value()..=heaviness.max_value()).contains(&f32::from(weight)))
        })
        .unwrap_or(false)
}

pub(crate) fn covers(face: &FaceInfo, letter: &str) -> bool {
    read(face, |font| {
        let glyphs = font.charmap();

        Some(
            letter
                .chars()
                .filter(|part| !only_joins(*part))
                .all(|part| glyphs.map(part).is_some()),
        )
    })
    .unwrap_or(false)
}

const fn only_joins(part: char) -> bool {
    matches!(
        part,
        '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0020}'..='\u{e007f}'
    )
}

fn is_a_wide_sign(letter: &str) -> bool {
    letter.chars().any(|part| {
        matches!(part, '\u{3000}'..='\u{303f}' | '\u{30fb}'..='\u{30fc}' | '\u{ff00}'..='\u{ff65}' | '\u{ffe0}'..='\u{ffe6}')
    })
}

fn is_a_picture(letter: &str) -> bool {
    !letter.contains(AS_TEXT)
        && letter
            .chars()
            .any(|part| matches!(part, '\u{fe0f}' | '\u{1f000}'..='\u{1faff}'))
}

use std::{
    collections::{HashMap, HashSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    os::unix::fs::MetadataExt,
    path::Path,
    sync::Arc,
};

use cosmic_text::{
    CacheKey, CacheKeyFlags, FontSystem, LayoutGlyph, Weight, fontdb,
    harfrust::{Feature, FontRef, ShaperData, ShaperInstance, Tag, UnicodeBuffer, Variation},
};
use swash::{
    Tag as SwashTag,
    scale::{Render, ScaleContext, Source, StrikeWith, image::Image as SwashImage},
    zeno::{Angle, Format, Transform, Vector},
};
use unicode_bidi::Level;

use crate::{faces::Faces, voice::Voice};

const MOST_AXES_SETS: usize = 256;
const MOST_LOADED_FILES: usize = 128;

type AxisCoords = Arc<[([u8; 4], f32)]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    size: u64,
    mtime_sec: i64,
    mtime_nsec: i64,
}

#[derive(Clone, Debug)]
struct LoadedFile {
    stamp: Option<FileStamp>,
    faces: Option<Vec<(u32, fontdb::ID)>>,
}

pub(crate) struct Varied {
    context: ScaleContext,
    axes: HashMap<u64, AxisCoords>,
    files: HashMap<Arc<Path>, LoadedFile>,
    file_reads: usize,
}

impl Default for Varied {
    fn default() -> Self {
        Self {
            context: ScaleContext::new(),
            axes: HashMap::new(),
            files: HashMap::new(),
            file_reads: 0,
        }
    }
}

impl Varied {
    pub fn count(&self) -> usize {
        self.axes.len()
    }

    pub fn keep_axes(&mut self, axes: &Arc<[([u8; 4], f32)]>) -> (u64, bool) {
        if axes.is_empty() {
            return (0, false);
        }

        let key = axes_hash(axes);
        let mut cleared = false;

        if self.axes.len() >= MOST_AXES_SETS && !self.axes.contains_key(&key) {
            self.axes.clear();
            cleared = true;
        }

        self.axes.entry(key).or_insert_with(|| Arc::clone(axes));
        (key, cleared)
    }

    pub fn face_for_file(
        &mut self,
        path: &Arc<Path>,
        index: u32,
        system: &mut FontSystem,
    ) -> Option<fontdb::ID> {
        let current_stamp = stamp_of(path);

        if let Some(loaded) = self.files.get(path) {
            if loaded.stamp == current_stamp {
                return pick_face(loaded.faces.as_deref()?, index);
            }

            if let Some(stale) = self.files.remove(path) {
                remove_loaded_faces(&stale, system);
            }
        }

        if self.files.len() >= MOST_LOADED_FILES {
            for (_, evicted) in self.files.drain() {
                remove_loaded_faces(&evicted, system);
            }
        }

        self.file_reads += 1;

        let before: HashSet<fontdb::ID> = system.db().faces().map(|face| face.id).collect();
        let faces = if system.db_mut().load_font_file(path.as_ref()).is_ok() {
            let added: Vec<(u32, fontdb::ID)> = system
                .db()
                .faces()
                .filter(|face| !before.contains(&face.id))
                .map(|face| (face.index, face.id))
                .collect();

            (!added.is_empty()).then_some(added)
        } else {
            None
        };

        let chosen = faces.as_deref().and_then(|list| pick_face(list, index));

        self.files.insert(
            Arc::clone(path),
            LoadedFile {
                stamp: current_stamp,
                faces,
            },
        );
        chosen
    }

    pub fn render(
        &mut self,
        system: &mut FontSystem,
        cache_key: CacheKey,
        axes_key: u64,
    ) -> Option<SwashImage> {
        let font = system.get_font(cache_key.font_id, cache_key.font_weight)?;
        let swash_font = font.as_swash();
        let axes = self.axes.get(&axes_key);

        let mut scaler = self
            .context
            .builder(swash_font)
            .size(f32::from_bits(cache_key.font_size_bits))
            .hint(!cache_key.flags.contains(CacheKeyFlags::DISABLE_HINTING));

        if let Some(axes) = axes {
            let clamped: Vec<(SwashTag, f32)> = axes
                .iter()
                .filter_map(|(tag, value)| {
                    let swash_tag = SwashTag::from_be_bytes(*tag);
                    let variation = swash_font.variations().find_by_tag(swash_tag)?;

                    Some((
                        swash_tag,
                        value.clamp(variation.min_value(), variation.max_value()),
                    ))
                })
                .collect();

            if !clamped.is_empty() {
                scaler =
                    scaler.normalized_coords(swash_font.variations().normalized_coords(clamped));
            }
        }

        let mut scaler = scaler.build();
        let offset = Vector::new(cache_key.x_bin.as_float(), cache_key.y_bin.as_float());

        Render::new(&[
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ])
        .format(Format::Alpha)
        .offset(offset)
        .transform(if cache_key.flags.contains(CacheKeyFlags::FAKE_ITALIC) {
            Some(Transform::skew(
                Angle::from_degrees(14.0),
                Angle::from_degrees(0.0),
            ))
        } else {
            None
        })
        .render(&mut scaler, cache_key.glyph_id)
    }
}

fn stamp_of(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;

    Some(FileStamp {
        size: meta.len(),
        mtime_sec: meta.mtime(),
        mtime_nsec: meta.mtime_nsec(),
    })
}

fn pick_face(faces: &[(u32, fontdb::ID)], index: u32) -> Option<fontdb::ID> {
    faces
        .iter()
        .find(|(face_index, _)| *face_index == index)
        .or_else(|| faces.first())
        .map(|(_, id)| *id)
}

fn remove_loaded_faces(loaded: &LoadedFile, system: &mut FontSystem) {
    if let Some(faces) = &loaded.faces {
        for (_, id) in faces {
            system.db_mut().remove_face(*id);
        }
    }
}

pub(crate) fn canonical_axes(axes: &[([u8; 4], f32)]) -> Arc<[([u8; 4], u32)]> {
    axes.iter()
        .map(|(tag, value)| {
            let normalized = if *value == 0.0 { 0.0 } else { *value };

            (*tag, normalized.to_bits())
        })
        .collect()
}

fn axes_hash(axes: &[([u8; 4], f32)]) -> u64 {
    let mut hasher = DefaultHasher::new();

    for (tag, value) in axes {
        let normalized = if *value == 0.0 { 0.0 } else { *value };

        tag.hash(&mut hasher);
        normalized.to_bits().hash(&mut hasher);
    }

    hasher.finish().max(1)
}

pub(crate) fn shape_varied(
    system: &mut FontSystem,
    faces: &mut Faces,
    varied: &mut Varied,
    family: &Arc<str>,
    text: &str,
    voice: &Voice,
    pixels: f32,
) -> Option<(f32, Vec<LayoutGlyph>, u64, bool)> {
    let weight = Weight(voice.weight.max(1));
    let font_id = if let Some(file) = &voice.file {
        varied.face_for_file(&file.path, file.index, system)
    } else {
        faces.look(family, (voice.weight.max(1), voice.is_slanted), system)?;
        system
            .db()
            .faces()
            .find(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name == family.as_ref())
            })
            .map(|face| face.id)
    }?;

    let face_index = system.db().face(font_id).map_or(0, |face| face.index);
    let font = system.get_font(font_id, weight)?;

    let font_ref = FontRef::from_index(font.data(), face_index).ok()?;
    let shaper_data = ShaperData::new(&font_ref);
    let variations: Vec<Variation> = voice
        .axes
        .iter()
        .map(|(tag, value)| Variation {
            tag: Tag::new(tag),
            value: *value,
        })
        .collect();

    let instance = ShaperInstance::from_variations(&font_ref, variations);
    let shaper = shaper_data
        .shaper(&font_ref)
        .instance(Some(&instance))
        .build();

    let mut buffer = UnicodeBuffer::new();

    buffer.push_str(text);
    buffer.guess_segment_properties();

    let features: Vec<Feature> = voice
        .features
        .iter()
        .map(|(tag, value)| Feature::new(Tag::new(tag), u32::from(*value), 0..usize::MAX))
        .collect();
    let glyph_buffer = shaper.shape(buffer, &features);
    let infos = glyph_buffer.glyph_infos();
    let positions = glyph_buffer.glyph_positions();
    let upem = (shaper.units_per_em() as f32).max(1.0);
    let scale = pixels.max(1.0) / upem;
    let (axes_key, cleared) = varied.keep_axes(&voice.axes);
    let mut x = 0.0_f32;
    let mut glyphs = Vec::with_capacity(infos.len());

    for (info, pos) in infos.iter().zip(positions.iter()) {
        let start = info.cluster as usize;
        let end = text[start..]
            .chars()
            .next()
            .map_or(start, |ch| start + ch.len_utf8());
        let advance = pos.x_advance as f32 * scale;
        let x_offset = pos.x_offset as f32 / upem;
        let y_offset = pos.y_offset as f32 / upem;

        glyphs.push(LayoutGlyph {
            start,
            end,
            font_size: pixels.max(1.0),
            font_weight: weight,
            line_height_opt: None,
            font_id,
            glyph_id: info.glyph_id as u16,
            x,
            y: 0.0,
            w: advance,
            level: Level::ltr(),
            x_offset,
            y_offset,
            color_opt: None,
            metadata: 0,
            cache_key_flags: CacheKeyFlags::DISABLE_HINTING,
        });

        x += advance;
    }

    Some((x, glyphs, axes_key, cleared))
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::MetadataExt, path::Path, sync::Arc};

    use cosmic_text::{FontSystem, fontdb::Database};
    use vde_core::FontFile;

    use super::{MOST_LOADED_FILES, Varied};
    use crate::{Family, Fonts, Voice};

    fn installed_font_file() -> Option<std::path::PathBuf> {
        let installed = crate::installed::Installed::known();

        installed.faces.iter().find_map(|face| match &face.source {
            cosmic_text::fontdb::Source::File(path) if path.is_file() => Some(path.clone()),
            _ => None,
        })
    }

    fn installed_collection_file() -> Option<(std::path::PathBuf, u32)> {
        let installed = crate::installed::Installed::known();

        installed.faces.iter().find_map(|face| match &face.source {
            cosmic_text::fontdb::Source::File(path) if face.index > 0 && path.is_file() => {
                Some((path.clone(), face.index))
            }

            _ => None,
        })
    }

    #[test]
    fn moving_an_axis_slider_a_thousand_steps_keeps_caches_bounded() {
        let mut fonts = Fonts::default();

        for step in 0..1000_u32 {
            let weight = 100.0 + (step as f32) * 0.8;
            let voice =
                Voice::of(Family::Interface, 36.0).with_axes(Arc::from([(*b"wght", weight)]));
            let line = fonts.line("Boats leave at dawn, 05:48", &voice);

            for glyph in line.glyphs_from(0.0, 24.0) {
                let _ = fonts.shape(glyph.id);
            }
        }

        let (kept_lines, kept_varied) = fonts.kept_counts();

        assert!(kept_lines <= 4096, "kept lines grew to {kept_lines}");
        assert!(kept_varied <= 256, "kept varied axes grew to {kept_varied}");
    }

    #[test]
    fn old_line_keeps_its_axes_after_three_hundred_other_axis_steps() {
        let mut fonts = Fonts::default();
        let old_voice =
            Voice::of(Family::Interface, 36.0).with_axes(Arc::from([(*b"wght", 800.0)]));

        let before: Vec<_> = fonts
            .line("Boats", &old_voice)
            .glyphs_from(0.0, 24.0)
            .filter_map(|glyph| fonts.shape(glyph.id))
            .collect();

        for step in 0..300_u32 {
            let voice = Voice::of(Family::Interface, 36.0)
                .with_axes(Arc::from([(*b"wght", 100.0 + step as f32 * 2.0)]));
            let line = fonts.line("Dawn", &voice);

            for glyph in line.glyphs_from(0.0, 24.0) {
                let _ = fonts.shape(glyph.id);
            }
        }

        let after: Vec<_> = fonts
            .line("Boats", &old_voice)
            .glyphs_from(0.0, 24.0)
            .filter_map(|glyph| fonts.shape(glyph.id))
            .collect();

        assert!(!before.is_empty());
        assert_eq!(before, after);
    }

    #[test]
    fn failed_file_is_cached_and_not_reread_on_every_line() {
        let mut system = FontSystem::new_with_locale_and_db("en".to_owned(), Database::new());
        let mut varied = Varied::default();
        let missing: Arc<Path> = Arc::from(Path::new("/nonexistent/vde-fonts-missing.ttf"));

        assert!(varied.face_for_file(&missing, 0, &mut system).is_none());
        assert_eq!(varied.file_reads, 1);
        assert!(varied.face_for_file(&missing, 0, &mut system).is_none());
        assert_eq!(varied.file_reads, 1);
    }

    #[test]
    fn evicting_loaded_files_removes_their_faces_from_the_database() {
        let Some(source) = installed_font_file() else {
            return;
        };
        let bytes = fs::read(&source).unwrap();
        let dir = std::env::temp_dir().join(format!("vde-text-evict-{}", std::process::id()));

        fs::create_dir_all(&dir).unwrap();

        let mut system = FontSystem::new_with_locale_and_db("en".to_owned(), Database::new());
        let mut varied = Varied::default();

        for index in 0..(MOST_LOADED_FILES + 20) {
            let copy = dir.join(format!("f{index}.ttf"));

            fs::write(&copy, &bytes).unwrap();

            let path: Arc<Path> = Arc::from(copy.as_path());

            assert!(varied.face_for_file(&path, 0, &mut system).is_some());
        }

        let db_count = system.db().faces().count();

        assert!(
            db_count <= MOST_LOADED_FILES,
            "database faces should stay bounded, got {db_count}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn collection_file_selects_the_requested_face_index() {
        let Some((path, index)) = installed_collection_file() else {
            return;
        };
        let mut system = FontSystem::new_with_locale_and_db("en".to_owned(), Database::new());
        let mut varied = Varied::default();
        let shared: Arc<Path> = Arc::from(path.as_path());

        let first = varied.face_for_file(&shared, 0, &mut system).unwrap();
        let other = varied.face_for_file(&shared, index, &mut system).unwrap();

        assert_ne!(first, other);
        assert_eq!(system.db().face(other).unwrap().index, index);
    }

    #[test]
    fn a_replaced_file_is_read_anew() {
        let Some(source) = installed_font_file() else {
            return;
        };
        let bytes = fs::read(&source).unwrap();
        let dir = std::env::temp_dir().join(format!("vde-text-reload-{}", std::process::id()));

        fs::create_dir_all(&dir).unwrap();

        let target = dir.join("replaced.ttf");

        fs::write(&target, b"not a font").unwrap();

        let mut fonts = Fonts::default();
        let voice_now = || {
            let meta = fs::metadata(&target).unwrap();

            Voice::of(Family::Named(Arc::from("Replaced")), 24.0).from_file(Some(FontFile {
                path: Arc::from(target.as_path()),
                index: 0,
                size: meta.len(),
                modified_sec: meta.mtime(),
            }))
        };

        let broken = fonts.line("Hi", &voice_now());

        fs::write(&target, &bytes).unwrap();

        let fixed = fonts.line("Hi", &voice_now());

        assert_eq!(broken.width, 0.0);
        assert!(fixed.width > 0.0);

        let _ = fs::remove_dir_all(&dir);
    }
}

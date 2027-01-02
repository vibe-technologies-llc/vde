use std::{
    borrow::Cow,
    collections::HashMap,
    env,
    ops::Range,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use cosmic_text::{
    Attrs, Buffer, CacheKey, CacheKeyFlags, FeatureTag, FontFeatures, FontSystem, LayoutGlyph,
    Metrics as Lines, Shaping, SwashCache, SwashContent, Weight, Wrap, fontdb::Database,
};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;
use vde_core::{Columns, FontFile, LetterSpan, Point, Rect, Size};

use crate::{
    faces::{AS_TEXT, EMOJI, Faces, Look, is_of},
    installed::Installed,
    variations::{Varied, canonical_axes, shape_varied},
    voice::{Family, Metrics, Voice},
};

mod columns;

const PREFERRED: [&str; 7] = [
    "Inter",
    "Adwaita Sans",
    "Noto Sans",
    "Cantarell",
    "Roboto",
    "DejaVu Sans",
    "Liberation Sans",
];

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct GlyphId {
    key: CacheKey,
    axes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub id: GlyphId,
    pub at: Point,
    pub from: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub area: Rect,
    pub is_coloured: bool,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub width: f32,
    glyphs: Vec<LayoutGlyph>,
    axes: u64,
    letters: OnceLock<Arc<[LetterSpan]>>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Spoken {
    family: Family,
    pixels: u32,
    weight: u16,
    is_slanted: bool,
    features: Arc<[([u8; 4], u16)]>,
    axes: Arc<[([u8; 4], u32)]>,
    file: Option<FontFile>,
    set_in: Option<SetIn>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct SetIn {
    width: u32,
    tab: usize,
    are_kept: bool,
    is_leftward: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Writing {
    pub font: Option<String>,
    pub fixed_font: Option<String>,
    pub share: f32,
    pub fixed_share: f32,
    pub letter_spacing: f32,
    pub line_spacing: f32,
}

#[derive(Clone, Debug)]
struct Families {
    interface: Arc<str>,
    fixed: Arc<str>,
}

pub struct Fonts {
    system: FontSystem,
    scaler: SwashCache,
    varied: Varied,
    faces: Faces,
    usual: Families,
    chosen: Families,
    writing: Writing,
    lines: HashMap<Spoken, HashMap<Box<str>, Arc<Line>>>,
    measured: HashMap<Spoken, Metrics>,
    kept: usize,
    kept_bytes: usize,
    written_anew: Arc<AtomicU64>,
}

impl Default for Writing {
    fn default() -> Self {
        Self {
            font: None,
            fixed_font: None,
            share: 1.0,
            fixed_share: 1.0,
            letter_spacing: 0.0,
            line_spacing: 0.0,
        }
    }
}

impl Writing {
    fn share_of(&self, family: &Family) -> f32 {
        match family {
            Family::Interface | Family::Named(_) => self.share,
            Family::Fixed => self.fixed_share,
        }
    }

    fn letter_spacing_of(&self, family: &Family, pixels: f32) -> f32 {
        if matches!(family, Family::Fixed) || self.letter_spacing <= 0.0 {
            0.0
        } else {
            pixels * self.letter_spacing
        }
    }

    fn line_spacing_of(&self, family: &Family) -> f32 {
        if matches!(family, Family::Fixed) {
            0.0
        } else {
            self.line_spacing.max(0.0)
        }
    }
}

impl From<&Voice> for Spoken {
    fn from(voice: &Voice) -> Self {
        Self {
            family: voice.family.clone(),
            pixels: voice.pixels.to_bits(),
            weight: voice.weight,
            is_slanted: voice.is_slanted,
            features: Arc::clone(&voice.features),
            axes: canonical_axes(&voice.axes),
            file: voice.file.clone(),
            set_in: None,
        }
    }
}

impl From<Columns> for SetIn {
    fn from(columns: Columns) -> Self {
        Self {
            width: columns.width.to_bits(),
            tab: columns.tab,
            are_kept: columns.are_kept,
            is_leftward: columns.is_leftward,
        }
    }
}

impl Line {
    pub fn letter_spans(&self, written: &str) -> Arc<[LetterSpan]> {
        Arc::clone(self.letters.get_or_init(|| spans_of(written, &self.glyphs)))
    }

    pub fn farthest_where_its_glyphs_stay_the_same(&self) -> Option<f32> {
        const STEPS_IN_A_PIXEL: f32 = 4.0;
        const AS_FAR_AS_STEPS_ARE_TOLD_APART: f32 = 4096.0;
        const TOO_NEAR: f32 = 1.0 / 4096.0;

        let step = 1.0 / STEPS_IN_A_PIXEL;
        let places = self
            .glyphs
            .iter()
            .map(|glyph| glyph.x + glyph.font_size * glyph.x_offset);

        let is_amid_its_step = |place: f32| {
            let past = (place - step / 2.0).rem_euclid(step);

            past > TOO_NEAR && past < step - TOO_NEAR
        };
        let reach = places.clone().map(f32::abs).fold(0.0, f32::max);

        places
            .clone()
            .all(is_amid_its_step)
            .then_some(AS_FAR_AS_STEPS_ARE_TOLD_APART - reach)
            .filter(|farthest| *farthest > 0.0)
    }

    pub fn glyphs_from(&self, x: f32, baseline: f32) -> impl Iterator<Item = Glyph> {
        self.glyphs.iter().map(move |glyph| {
            let placed = glyph.physical((x, baseline), 1.0);

            Glyph {
                id: GlyphId {
                    key: placed.cache_key,
                    axes: self.axes,
                },
                at: Point {
                    x: placed.x,
                    y: placed.y,
                },
                from: glyph.start,
            }
        })
    }
}

impl Default for Fonts {
    fn default() -> Self {
        let installed = Installed::known();
        let language = env::var("LANG")
            .ok()
            .and_then(|told| Some(told.split(['.', '@']).next()?.replace('_', "-")))
            .filter(|told| !matches!(told.as_str(), "" | "C" | "POSIX"))
            .unwrap_or_else(|| "en".to_owned());

        Self::from_installed(installed, language)
    }
}

impl Fonts {
    pub(crate) fn from_installed(installed: Installed, language: String) -> Self {
        let faces = Faces::of(installed.faces, language.clone());
        let interface = PREFERRED
            .into_iter()
            .find(|family| faces.has(family))
            .map(Arc::from)
            .or_else(|| installed.plain.map(Arc::from))
            .or_else(|| {
                faces
                    .families(false)
                    .first()
                    .map(|family| Arc::from(&**family))
            })
            .unwrap_or_default();
        let fixed = installed
            .fixed
            .map_or_else(|| Arc::clone(&interface), Arc::from);

        let usual = Families { interface, fixed };

        Self {
            system: FontSystem::new_with_locale_and_db(language, Database::new()),
            scaler: SwashCache::new(),
            varied: Varied::default(),
            faces,
            chosen: usual.clone(),
            usual,
            writing: Writing::default(),
            lines: HashMap::new(),
            measured: HashMap::new(),
            kept: 0,
            kept_bytes: 0,
            written_anew: Arc::default(),
        }
    }
    pub fn write_with(&mut self, writing: &Writing) -> bool {
        if *writing == self.writing {
            return false;
        }

        let known = |font: Option<&String>, usual: &Arc<str>| {
            font.filter(|font| self.faces.has(font))
                .map_or_else(|| Arc::clone(usual), |font| Arc::from(font.as_str()))
        };

        self.chosen = Families {
            interface: known(writing.font.as_ref(), &self.usual.interface),
            fixed: known(writing.fixed_font.as_ref(), &self.usual.fixed),
        };
        self.writing = writing.clone();
        self.forget_the_lines();
        self.measured.clear();
        self.written_anew.fetch_add(1, Ordering::Release);
        true
    }

    pub fn times_written_anew(&self) -> u64 {
        self.written_anew.load(Ordering::Acquire)
    }

    pub fn watched(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.written_anew)
    }

    pub fn is_installed(&self, family: &str) -> bool {
        self.faces.has(family)
    }

    pub fn usual_families(&self) -> (&str, &str) {
        (&self.usual.interface, &self.usual.fixed)
    }

    pub fn families(&self) -> Vec<String> {
        self.faces.families(false)
    }

    pub fn fixed_families(&self) -> Vec<String> {
        self.faces.families(true)
    }

    fn forget_the_lines(&mut self) {
        self.lines.clear();
        self.kept = 0;
        self.kept_bytes = 0;
    }

    pub fn line(&mut self, text: &str, voice: &Voice) -> Arc<Line> {
        self.kept_line(Spoken::from(voice), text, |fonts| fonts.set(text, voice))
    }

    fn kept_line(
        &mut self,
        spoken: Spoken,
        text: &str,
        set: impl FnOnce(&mut Self) -> Line,
    ) -> Arc<Line> {
        const MOST_KEPT: usize = 4096;
        const MOST_BYTES_KEPT: usize = 256 * 1024;

        if let Some(known) = self.lines.get(&spoken).and_then(|lines| lines.get(text)) {
            return Arc::clone(known);
        }

        if self.kept >= MOST_KEPT || self.kept_bytes >= MOST_BYTES_KEPT {
            self.forget_the_lines();
        }

        let line = Arc::new(set(self));

        self.kept += 1;
        self.kept_bytes += text.len();
        self.lines
            .entry(spoken)
            .or_default()
            .insert(Box::from(text), Arc::clone(&line));
        line
    }

    pub fn metrics(&mut self, voice: &Voice) -> Metrics {
        const MOST_KEPT: usize = 512;

        let spoken = Spoken::from(voice);

        if let Some(known) = self.measured.get(&spoken) {
            return *known;
        }

        if self.measured.len() >= MOST_KEPT {
            self.measured.clear();
        }

        let metrics = self.measure(voice);

        self.measured.insert(spoken, metrics);
        metrics
    }

    fn measure(&mut self, voice: &Voice) -> Metrics {
        const LETTER: &str = "0";
        const CAPITAL: &str = "H";
        const PART_IN_CAPITALS: f32 = 0.7;

        let letter = self.set(LETTER, voice);
        let capital = self.set(CAPITAL, voice);
        let weight = Weight(voice.weight);

        let Some(font) = letter
            .glyphs
            .first()
            .and_then(|glyph| self.system.get_font(glyph.font_id, weight))
        else {
            return Metrics::default();
        };
        let whole = font.metrics();
        let pixels = voice.pixels * self.writing.share_of(&voice.family);

        let scale = pixels / f32::from(whole.units_per_em).max(1.0);

        let leading = (whole.leading * scale / 2.0).round();
        let baseline = (whole.ascent * scale).ceil() + leading;
        let drawn = capital
            .glyphs_from(0.0, 0.0)
            .find_map(|glyph| self.shape(glyph.id))
            .map(|shape| -shape.area.origin.y as f32);

        let thin = whole
            .underline
            .map_or(whole.ascent * scale / 12.0, |line| line.thickness * scale)
            .round()
            .max(1.0);
        let natural = (baseline + (-whole.descent * scale).ceil() + leading).max(1.0);
        let times = self.writing.line_spacing_of(&voice.family);

        let height = if times > 0.0 {
            (pixels * times).ceil().max(natural)
        } else {
            natural
        };
        let baseline = baseline + ((height - natural) / 2.0).floor();
        let below = whole
            .underline
            .map_or(2.0 * thin, |line| -line.offset * scale);
        let above = whole
            .strikeout
            .map_or(whole.ascent * scale / 3.0, |line| line.offset * scale);

        Metrics {
            underline: (baseline + below.max(thin)).round().min(height - thin),
            strike: (baseline - above).round().max(0.0),
            thin,
            width: letter.width.round().max(1.0),
            height,
            baseline,
            capital: whole
                .cap_height
                .map(|height| height * scale)
                .filter(|height| *height > 0.0)
                .or(drawn)
                .unwrap_or(pixels * PART_IN_CAPITALS)
                .clamp(1.0, baseline.max(1.0)),
        }
    }

    pub fn kept_counts(&self) -> (usize, usize) {
        (self.kept, self.varied.count())
    }

    pub fn shape(&mut self, glyph: GlyphId) -> Option<Shape> {
        let drawn = if glyph.axes != 0 {
            self.varied
                .render(&mut self.system, glyph.key, glyph.axes)?
        } else {
            self.scaler
                .get_image_uncached(&mut self.system, glyph.key)?
        };
        let size = Size {
            width: drawn.placement.width.try_into().ok()?,
            height: drawn.placement.height.try_into().ok()?,
        };
        let is_coloured = drawn.content == SwashContent::Color;
        let pixels = match drawn.content {
            SwashContent::Mask => drawn.data.iter().flat_map(|part| [*part; 4]).collect(),

            SwashContent::Color | SwashContent::SubpixelMask => drawn
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|[red, green, blue, alpha]| {
                    let covered = |value: &u8| {
                        (u16::from(*value) * u16::from(*alpha) / u16::from(u8::MAX)) as u8
                    };

                    [covered(blue), covered(green), covered(red), *alpha]
                })
                .collect(),
        };

        let shape = Shape {
            area: Rect {
                origin: Point {
                    x: drawn.placement.left,
                    y: -drawn.placement.top,
                },
                size,
            },
            is_coloured,
            pixels,
        };

        (!shape.area.is_empty()).then_some(shape)
    }

    fn set(&mut self, text: &str, voice: &Voice) -> Line {
        let pixels = voice.pixels * self.writing.share_of(&voice.family);
        let extra = self.writing.letter_spacing_of(&voice.family, pixels);
        let mut features = FontFeatures::new();

        if voice.features.is_empty() {
            features.disable(FeatureTag::CONTEXTUAL_ALTERNATES);
        }

        if extra > 0.0 {
            features.disable(FeatureTag::STANDARD_LIGATURES);
            features.disable(FeatureTag::CONTEXTUAL_LIGATURES);
            features.disable(FeatureTag::DISCRETIONARY_LIGATURES);
            features.disable(FeatureTag::new(b"hlig"));
        }

        for (tag, value) in voice.features.iter() {
            features.set(FeatureTag::new(tag), u32::from(*value));
        }

        let plain = Attrs::new()
            .cache_key_flags(CacheKeyFlags::DISABLE_HINTING)
            .font_features(features);
        let leaned = |look: &Look| {
            if voice.is_slanted && !look.is_slanted() {
                plain
                    .clone()
                    .cache_key_flags(CacheKeyFlags::DISABLE_HINTING | CacheKeyFlags::FAKE_ITALIC)
            } else {
                plain.clone()
            }
        };
        let weight = voice.weight.max(1);
        let family = Arc::clone(match &voice.family {
            Family::Named(name) if self.faces.has(name) => name,
            Family::Interface | Family::Named(_) => &self.chosen.interface,
            Family::Fixed => &self.chosen.fixed,
        });
        let on_one_line = on_one_line(text);
        let pixels = voice.pixels * self.writing.share_of(&voice.family);

        if !voice.axes.is_empty() || voice.file.is_some() {
            if let Some((width, glyphs, axes, cleared)) = shape_varied(
                &mut self.system,
                &mut self.faces,
                &mut self.varied,
                &family,
                &on_one_line,
                voice,
                pixels,
            ) {
                if cleared {
                    self.forget_the_lines();
                }

                return Line {
                    width,
                    glyphs,
                    axes,
                    letters: OnceLock::new(),
                };
            }

            if voice.file.is_some() {
                return Line::default();
            }
        }

        let Some(look) = self
            .faces
            .look(&family, (weight, voice.is_slanted), &mut self.system)
        else {
            return Line::default();
        };

        let mut line = self.laid_out([(&*on_one_line, look.dresses(leaned(&look)))], pixels);

        let borrowed = self.borrowed_in(&line, &family);
        let coloured = self.coloured_though_text(&line, &on_one_line);

        let missing = missing_in(&line, &on_one_line, [borrowed, coloured].concat());

        if !missing.is_empty() {
            let mut parts: Vec<(Range<usize>, Look)> = Vec::new();
            let mut end = 0;

            for letter in missing {
                let Some(other) =
                    self.faces
                        .stand_in(&on_one_line[letter.clone()])
                        .and_then(|family| {
                            self.faces
                                .look(&family, (weight, voice.is_slanted), &mut self.system)
                        })
                else {
                    continue;
                };

                if end < letter.start {
                    parts.push((end..letter.start, look.clone()));
                }

                end = letter.end;

                match parts.last_mut() {
                    Some((before, same)) if *same == other => before.end = letter.end,
                    _ => parts.push((letter, other)),
                }
            }

            if !parts.is_empty() {
                parts.push((end..on_one_line.len(), look));
                line = self.laid_out(
                    parts.iter().map(|(part, look)| {
                        (&on_one_line[part.clone()], look.dresses(leaned(look)))
                    }),
                    pixels,
                );
            }
        }

        if extra > 0.0 {
            space_letters(&on_one_line, &mut line, extra);
        }

        line
    }

    fn borrowed_in(&self, line: &Line, family: &str) -> Vec<Range<usize>> {
        let asked = line
            .glyphs
            .iter()
            .filter(|glyph| {
                self.system
                    .db()
                    .face(glyph.font_id)
                    .is_some_and(|face| !is_of(face, family))
            })
            .map(|glyph| glyph.start..glyph.end);

        asked.collect()
    }

    fn coloured_though_text(&self, line: &Line, text: &str) -> Vec<Range<usize>> {
        if !text.contains(AS_TEXT) {
            return Vec::new();
        }

        let asked = text
            .grapheme_indices(true)
            .filter(|(_, letter)| letter.contains(AS_TEXT))
            .filter(|(start, letter)| {
                let places = *start..start + letter.len();

                line.glyphs
                    .iter()
                    .filter(|glyph| places.contains(&glyph.start))
                    .filter_map(|glyph| self.system.db().face(glyph.font_id))
                    .any(|face| face.families.iter().any(|(name, _)| name.contains(EMOJI)))
            })
            .map(|(start, letter)| start..start + letter.len());

        asked.collect()
    }

    fn laid_out<'text>(
        &mut self,
        parts: impl IntoIterator<Item = (&'text str, Attrs<'text>)>,
        pixels: f32,
    ) -> Line {
        const LOSES_NOTHING: Wrap = Wrap::Glyph;

        let pixels = pixels.max(1.0);
        let lines = Lines::new(pixels, pixels);
        let mut buffer = Buffer::new(&mut self.system, lines);

        buffer.set_wrap(LOSES_NOTHING);
        buffer.set_rich_text(parts, &Attrs::new(), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.system, false);

        buffer
            .layout_runs()
            .next()
            .map_or_else(Line::default, |run| Line {
                width: run.line_w,
                glyphs: run.glyphs.to_vec(),
                axes: 0,
                letters: OnceLock::new(),
            })
    }
}

fn space_letters(text: &str, line: &mut Line, extra: f32) {
    if line.glyphs.len() <= 1 || extra <= 0.0 {
        return;
    }

    let clusters: Vec<(usize, bool)> = text
        .grapheme_indices(true)
        .map(|(start, letter)| (start, is_joined_letter(letter)))
        .collect();

    if clusters.len() <= 1 {
        return;
    }

    let cluster_of = |start: usize| {
        clusters
            .partition_point(|(at, _)| *at <= start)
            .saturating_sub(1)
    };

    let mut order: Vec<usize> = (0..line.glyphs.len()).collect();

    order.sort_by(|&a, &b| {
        line.glyphs[a]
            .x
            .total_cmp(&line.glyphs[b].x)
            .then_with(|| line.glyphs[a].start.cmp(&line.glyphs[b].start))
    });

    let mut shift = 0.0_f32;
    let mut prev_cluster: Option<usize> = None;
    let mut prev_rightmost: Option<(usize, f32)> = None;

    for index in order {
        let cluster = cluster_of(line.glyphs[index].start);

        if let Some(prev) = prev_cluster
            && cluster != prev
            && !clusters[prev].1
            && !clusters[cluster].1
        {
            if let Some((rightmost, _)) = prev_rightmost {
                line.glyphs[rightmost].w += extra;
            }

            shift += extra;
        }

        line.glyphs[index].x += shift;

        let edge = line.glyphs[index].x + line.glyphs[index].w;

        if prev_cluster == Some(cluster) {
            if prev_rightmost.is_none_or(|(_, best)| edge > best) {
                prev_rightmost = Some((index, edge));
            }
        } else {
            prev_cluster = Some(cluster);
            prev_rightmost = Some((index, edge));
        }
    }

    line.width += shift;
}

fn is_joined_letter(letter: &str) -> bool {
    const TATWEEL: char = '\u{640}';

    letter.chars().any(|ch| {
        ch == TATWEEL
            || matches!(
                ch.script(),
                Script::Arabic
                    | Script::Syriac
                    | Script::Mandaic
                    | Script::Nko
                    | Script::Adlam
                    | Script::Hanifi_Rohingya
                    | Script::Mongolian
                    | Script::Phags_Pa
                    | Script::Manichaean
                    | Script::Psalter_Pahlavi
                    | Script::Sogdian
                    | Script::Old_Uyghur
                    | Script::Chorasmian
            )
    })
}

fn spans_of(written: &str, glyphs: &[LayoutGlyph]) -> Arc<[LetterSpan]> {
    let mut clusters: Vec<(usize, f32, f32, bool)> = glyphs
        .iter()
        .map(|glyph| {
            let right = glyph.x + glyph.w;

            (glyph.start, glyph.x, right, glyph.level.is_rtl())
        })
        .collect();

    clusters.sort_unstable_by_key(|cluster| cluster.0);
    clusters.dedup_by(|next, kept| {
        let is_the_same = next.0 == kept.0;

        if is_the_same {
            kept.1 = kept.1.min(next.1);
            kept.2 = kept.2.max(next.2);
        }

        is_the_same
    });

    let mut spans: Vec<LetterSpan> = written
        .grapheme_indices(true)
        .map(|(start, letter)| LetterSpan {
            start,
            end: start + letter.len(),
            left: f32::INFINITY,
            right: f32::NEG_INFINITY,
            is_leftward: false,
        })
        .collect();

    for (nth, &(start, left, right, is_leftward)) in clusters.iter().enumerate() {
        let end = clusters.get(nth + 1).map_or(written.len(), |next| next.0);

        let first = spans.partition_point(|span| span.end <= start);
        let covered = spans[first..].partition_point(|span| span.start < end);
        let share = (right - left) / covered.max(1) as f32;

        for (along, span) in spans[first..first + covered].iter_mut().enumerate() {
            let across = if is_leftward {
                covered - 1 - along
            } else {
                along
            };
            let from = left + share * across as f32;

            span.left = span.left.min(from);
            span.right = span.right.max(from + share);
            span.is_leftward = is_leftward;
        }
    }

    let mut before = 0.0;

    for span in &mut spans {
        if span.left > span.right {
            span.left = before;
            span.right = before;
        }

        before = if span.is_leftward {
            span.left
        } else {
            span.right
        };
    }

    spans.into()
}

fn on_one_line(text: &str) -> Cow<'_, str> {
    const AS_LONG_AS_A_LATER_CONTROL: char = '\u{a0}';

    if !text.contains(char::is_control) {
        return Cow::Borrowed(text);
    }

    text.chars()
        .map(|letter| match letter {
            letter if !letter.is_control() => letter,
            letter if letter.is_ascii() => ' ',
            _ => AS_LONG_AS_A_LATER_CONTROL,
        })
        .collect()
}

fn missing_in(line: &Line, text: &str, others: Vec<Range<usize>>) -> Vec<Range<usize>> {
    const NO_GLYPH: u16 = 0;
    const AS_A_PICTURE: char = '\u{fe0f}';

    let pictures = text
        .contains(AS_A_PICTURE)
        .then(|| text.grapheme_indices(true))
        .into_iter()
        .flatten()
        .filter(|(_, letter)| letter.contains(AS_A_PICTURE))
        .map(|(start, letter)| start..start + letter.len());
    let mut missing: Vec<Range<usize>> = line
        .glyphs
        .iter()
        .filter(|glyph| glyph.glyph_id == NO_GLYPH)
        .map(|glyph| glyph.start..glyph.end)
        .chain(others)
        .filter(|letter| {
            text.get(letter.clone())
                .is_some_and(|part| !part.is_empty())
        })
        .chain(pictures)
        .collect();

    missing.sort_unstable_by_key(|letter| letter.start);
    missing.dedup_by(|next, before| {
        let is_within = next.start < before.end || next == before;

        if is_within {
            before.end = before.end.max(next.end);
        }

        is_within
    });
    missing
}

#[cfg(test)]
mod tests {
    use vde_core::LetterSpan;

    use super::{Fonts, Writing};
    use crate::voice::{BOLD, Family, REGULAR, Voice};

    fn plain() -> Voice {
        Voice::of(Family::Interface, 13.0)
    }

    #[test]
    fn what_is_asked_for_as_a_picture_is_drawn_in_colour_though_the_font_has_a_letter_for_it() {
        let mut fonts = Fonts::default();

        if !fonts
            .families()
            .iter()
            .any(|family| family.contains("Emoji"))
        {
            return;
        }

        let line = fonts.line("a ❤\u{fe0f}\u{200d}🔥 b", &plain());
        let coloured = line
            .glyphs_from(0.0, 20.0)
            .filter_map(|glyph| fonts.shape(glyph.id))
            .filter(|shape| shape.is_coloured)
            .count();

        assert_eq!(coloured, 1);
    }

    #[test]
    fn what_is_asked_for_as_text_is_drawn_without_colours_where_a_font_has_it() {
        let mut fonts = Fonts::default();

        if !fonts
            .families()
            .iter()
            .any(|family| family.contains("Symbols") || family == "DejaVu Sans")
        {
            return;
        }

        for text in ["❤\u{fe0e}", "a ☎\u{fe0e} b"] {
            for voice in [plain(), Voice::of(Family::Fixed, 13.0)] {
                let line = fonts.line(text, &voice);
                let shapes: Vec<_> = line
                    .glyphs_from(0.0, 20.0)
                    .filter_map(|glyph| fonts.shape(glyph.id))
                    .collect();

                assert!(!shapes.is_empty(), "{text}");
                assert!(shapes.iter().all(|shape| !shape.is_coloured), "{text}");
            }
        }
    }

    #[test]
    fn a_bold_letter_of_another_font_is_bold_though_the_light_one_was_asked_for_before() {
        let text = "\u{633}\u{644}\u{627}\u{645} \u{5d0}\u{5d1}";
        let light = Voice::of(Family::Fixed, 40.0);
        let bold = light.clone().bold_if(true);

        let mut asked_before = Fonts::default();
        let mut anew = Fonts::default();

        asked_before.line(text, &light);

        let weights = |fonts: &mut Fonts| -> Vec<(String, u16)> {
            let line = fonts.line(text, &bold);

            line.glyphs
                .iter()
                .filter_map(|glyph| fonts.system.db().face(glyph.font_id))
                .map(|face| (face.post_script_name.clone(), face.weight.0))
                .collect()
        };

        assert_eq!(weights(&mut asked_before), weights(&mut anew));
    }

    #[test]
    fn a_longer_line_is_wider_and_an_empty_one_is_nothing() {
        let mut fonts = Fonts::default();

        let mut width = |text: &str, voice: &Voice| fonts.line(text, voice).width;

        let short = width("VDE", &plain());

        assert!(short > 0.0);
        assert!(width("VDE is wider", &plain()) > short);
        assert!(width("VDE", &Voice::of(Family::Interface, 20.0)) > short);
        assert_eq!(width("", &plain()), 0.0);
    }

    #[test]
    fn letters_stand_within_their_line_one_after_the_other() {
        let mut fonts = Fonts::default();

        for pixels in [12.0, 13.0, 19.5, 40.0] {
            let voice = Voice::of(Family::Interface, pixels);
            let metrics = fonts.metrics(&voice);
            let line = fonts.line("Hxg", &voice);

            let glyphs: Vec<_> = line.glyphs_from(0.0, metrics.baseline).collect();

            assert_eq!(glyphs.len(), 3);
            assert!(glyphs.is_sorted_by_key(|glyph| glyph.at.x));

            for glyph in glyphs {
                let shape = fonts.shape(glyph.id).unwrap();
                let top = glyph.at.y + shape.area.origin.y;

                assert!(top >= 0 && (top + shape.area.size.height) as f32 <= metrics.height);
                assert_eq!(
                    shape.pixels.len() as i32,
                    shape.area.size.width * shape.area.size.height * 4
                );
                assert!(shape.pixels.iter().any(|part| *part > 150));
            }
        }
    }

    #[test]
    fn a_capital_is_as_tall_as_the_metrics_say() {
        let mut fonts = Fonts::default();
        let voice = Voice::of(Family::Interface, 26.0);

        let metrics = fonts.metrics(&voice);
        let line = fonts.line("H", &voice);
        let glyph = line.glyphs_from(0.0, 0.0).next().unwrap();
        let tall = fonts.shape(glyph.id).unwrap().area.size.height as f32;

        assert!((metrics.capital - tall).abs() <= 1.0, "{metrics:?} {tall}");
        assert!(metrics.capital < metrics.baseline && metrics.baseline < metrics.height);
    }

    #[test]
    fn long_lines_are_not_all_kept_however_many_are_set() {
        let mut fonts = Fonts::default();
        let long = "word ".repeat(800);

        for nth in 0..200 {
            fonts.line(&format!("{nth} {long}"), &plain());
        }

        assert!(fonts.kept < 70, "{}", fonts.kept);
        assert!(fonts.kept_bytes < 260 * 1024, "{}", fonts.kept_bytes);
    }

    #[test]
    fn what_breaks_a_line_does_not_make_another() {
        let mut fonts = Fonts::default();

        let mut width = |text: &str| fonts.line(text, &plain()).width;

        assert_eq!(width("one\ntwo\tthree"), width("one two three"));
    }

    #[test]
    fn text_is_written_larger_and_in_another_font_once_that_is_asked_for() {
        let mut fonts = Fonts::default();
        let voice = plain();

        let (usual, height) = (
            fonts.line("VDE", &voice).width,
            fonts.metrics(&voice).height,
        );
        let larger = Writing {
            share: 2.0,
            ..Writing::default()
        };

        assert!(fonts.write_with(&larger));
        assert!(!fonts.write_with(&larger));
        assert!((fonts.line("VDE", &voice).width - 2.0 * usual).abs() < 1.0);
        assert!(fonts.metrics(&voice).height > 1.5 * height);
        assert!(fonts.write_with(&Writing {
            font: Some("No Such Font".to_owned()),
            ..Writing::default()
        }));
        assert_eq!(fonts.line("VDE", &voice).width, usual);
    }

    #[test]
    fn a_fixed_font_has_a_size_of_its_own() {
        let mut fonts = Fonts::default();
        let fixed = Voice::of(Family::Fixed, 13.0);

        let usual = (
            fonts.line("VDE", &plain()).width,
            fonts.line("VDE", &fixed).width,
        );

        assert!(fonts.write_with(&Writing {
            fixed_share: 2.0,
            ..Writing::default()
        }));
        assert_eq!(fonts.line("VDE", &plain()).width, usual.0);
        assert!((fonts.line("VDE", &fixed).width - 2.0 * usual.1).abs() < 1.0);
    }

    #[test]
    fn every_letter_as_seen_has_its_place_and_those_from_the_right_run_backwards() {
        let mut fonts = Fonts::default();

        let mut spans = |text: &str| fonts.line(text, &plain()).letter_spans(text);

        let family = "a\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}e\u{301}";
        let seen = spans(family);

        assert_eq!(
            seen.iter()
                .map(|span| &family[span.start..span.end])
                .collect::<Vec<_>>(),
            [
                "a",
                "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
                "e\u{301}"
            ]
        );
        assert!(seen.is_sorted_by(|a, b| a.right <= b.left + 0.01));
        assert!(seen.iter().all(|span| !span.is_leftward));

        for mixed in [
            "ab \u{5d0}\u{5d1}\u{5d2} cd",
            "ab \u{633}\u{644}\u{627}\u{645} cd",
        ] {
            let seen = spans(mixed);
            let (leftward, rest): (Vec<_>, Vec<_>) = seen.iter().partition(|span| span.is_leftward);

            assert!(leftward.len() >= 3, "{seen:?}");
            assert!(
                leftward.is_sorted_by(|a: &&LetterSpan, b| b.right <= a.left + 0.01),
                "{seen:?}"
            );
            assert!(
                rest.is_sorted_by(|a: &&LetterSpan, b| a.right <= b.left + 0.01),
                "{seen:?}"
            );
            assert!(
                leftward.iter().all(|span| span.right > span.left),
                "{seen:?}"
            );
        }

        let arabic_first = "\u{627}\u{628} 12 cd";
        let seen = spans(arabic_first);

        assert!(seen[0].left > seen[1].left, "{seen:?}");
        assert!(seen[3].left < seen[4].left, "{seen:?}");
        assert!(seen[0].right > seen.last().unwrap().right, "{seen:?}");
        assert!(seen.iter().all(|span| span.left >= -0.01), "{seen:?}");
    }

    #[test]
    fn a_space_has_no_shape() {
        let mut fonts = Fonts::default();

        let space = fonts.line(" ", &plain());

        assert!(
            space
                .glyphs_from(0.0, 0.0)
                .all(|glyph| fonts.shape(glyph.id).is_none())
        );
    }

    #[test]
    fn a_letter_the_font_lacks_is_taken_from_another_that_is_as_heavy_if_it_can_be() {
        let mut fonts = Fonts::default();

        let mut families = |text: &str, voice: &Voice| {
            fonts
                .line(text, voice)
                .glyphs
                .iter()
                .map(|glyph| {
                    let face = fonts.system.db().face(glyph.font_id).unwrap();

                    (face.families[0].0.clone(), glyph.glyph_id)
                })
                .collect::<Vec<_>>()
        };

        for voice in [
            plain(),
            plain().bold_if(true),
            Voice::of(Family::Fixed, 13.0),
        ] {
            let own = families("a", &voice)[0].0.clone();
            let mixed = families("a\u{1f389}b", &voice);

            assert_eq!(mixed.len(), 3);
            assert_eq!((&mixed[0].0, &mixed[2].0), (&own, &own));
            assert!(mixed[1].1 == 0 || mixed[1].0 != own);
        }
    }

    #[test]
    fn a_font_that_is_not_installed_is_read_as_the_plain_one() {
        let mut fonts = Fonts::default();
        let unknown = Voice::of(Family::Named("No Such Font".into()), 13.0);

        assert_eq!(
            fonts.line("VDE", &unknown).width,
            fonts.line("VDE", &plain()).width
        );
    }

    #[test]
    fn letters_of_a_fixed_font_are_all_as_wide_and_a_bold_line_is_heavier() {
        let mut fonts = Fonts::default();
        let fixed = Voice::of(Family::Fixed, 12.0);

        let narrow = fonts.line("iiii", &fixed).width;

        assert!((narrow - fonts.line("mmmm", &fixed).width).abs() < 0.1);

        let mut ink = |voice: &Voice| -> u32 {
            let line = fonts.line("Bold", voice);

            line.glyphs_from(0.0, 0.0)
                .filter_map(|glyph| fonts.shape(glyph.id))
                .flat_map(|shape| shape.pixels)
                .map(u32::from)
                .sum()
        };

        assert!(ink(&plain().bold_if(true)) > ink(&plain()));
    }

    #[test]
    fn a_line_from_right_to_left_that_begins_with_a_number_or_a_name_is_whole() {
        const NAME_FIRST: &str = "\u{2067}VDE م\u{2069}";

        let mut fonts = Fonts::default();

        for text in ["6:03 م", "٦:٠٣ م", "م 6:03", NAME_FIRST, "ends with two  "] {
            let line = fonts.line(text, &plain());

            for (at, letter) in text.char_indices() {
                assert!(
                    line.glyphs
                        .iter()
                        .any(|glyph| glyph.start <= at && at < glyph.end),
                    "{letter:?} of {text:?}"
                );
            }
        }
    }

    #[test]
    fn a_line_that_says_so_has_the_same_glyphs_wherever_it_begins() {
        const TEXTS: [&str; 5] = [
            "Plain words, and more of them",
            "A̋ stacked Å̊̊ letter",
            "שלום and مرحبا",
            "if a != b -> 0xff",
            "Wi-Fi 6, 5 GHz",
        ];

        let mut fonts = Fonts::default();
        let mut moved = 0;

        let all = TEXTS
            .into_iter()
            .flat_map(|text| (80..300).map(move |tenths| (text, tenths)));

        for (text, tenths) in all {
            let voice = Voice::of(Family::Interface, tenths as f32 / 10.0);
            let line = fonts.line(text, &voice);
            let Some(farthest) = line.farthest_where_its_glyphs_stay_the_same() else {
                continue;
            };
            let glyphs_from = |left: f32| -> Vec<_> {
                line.glyphs_from(left, 20.0)
                    .map(|glyph| (glyph.id, glyph.at.x - left as i32, glyph.at.y))
                    .collect()
            };
            let at_the_edge = glyphs_from(0.0);

            moved += 1;

            for left in [
                -3000.0,
                -1000.0,
                -101.0,
                -7.0,
                1.0,
                64.0,
                777.0,
                farthest.floor(),
            ] {
                assert_eq!(glyphs_from(left), at_the_edge, "{text} {tenths} {left}");
            }
        }

        assert!(moved > 500, "{moved}");
    }

    #[test]
    fn room_between_letters_widens_latin_keeps_marks_whole_and_leaves_arabic_emoji_and_fixed_as_is()
    {
        const EM: f32 = 0.12;

        let mut fonts = Fonts::default();
        let voice = Voice::of(Family::Interface, 20.0);
        let fixed = Voice::of(Family::Fixed, 20.0);
        let extra = voice.pixels * EM;

        let latin_before = fonts.line("VDE", &voice).width;
        let marked_before = fonts.line("ae\u{301}b", &voice).width;
        let arabic_before = fonts.line("\u{633}\u{644}\u{627}\u{645}", &voice).width;
        let arabic_two_before = fonts
            .line(
                "\u{633}\u{644}\u{627}\u{645} \u{639}\u{644}\u{64a}\u{643}\u{645}",
                &voice,
            )
            .width;
        let syriac_before = fonts.line("\u{72b}\u{720}\u{721}\u{710}", &voice).width;
        let emoji = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        let emoji_before = fonts.line(emoji, &voice).width;
        let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";
        let hebrew_before = fonts.line(hebrew, &voice).width;
        let fixed_before = fonts.line("VDE", &fixed).width;

        assert!(fonts.write_with(&Writing {
            letter_spacing: EM,
            ..Writing::default()
        }));

        let latin_after = fonts.line("VDE", &voice).width;
        let marked_after = fonts.line("ae\u{301}b", &voice).width;
        let arabic_after = fonts.line("\u{633}\u{644}\u{627}\u{645}", &voice).width;
        let arabic_two_after = fonts
            .line(
                "\u{633}\u{644}\u{627}\u{645} \u{639}\u{644}\u{64a}\u{643}\u{645}",
                &voice,
            )
            .width;
        let syriac_after = fonts.line("\u{72b}\u{720}\u{721}\u{710}", &voice).width;
        let emoji_after = fonts.line(emoji, &voice).width;
        let hebrew_line = fonts.line(hebrew, &voice);
        let hebrew_spans = hebrew_line.letter_spans(hebrew);
        let fixed_after = fonts.line("VDE", &fixed).width;

        assert!((latin_after - (latin_before + 2.0 * extra)).abs() < 0.05);
        assert!((marked_after - (marked_before + 2.0 * extra)).abs() < 0.05);
        assert_eq!(arabic_after, arabic_before);
        assert_eq!(arabic_two_after, arabic_two_before);
        assert_eq!(syriac_after, syriac_before);
        assert_eq!(emoji_after, emoji_before);
        assert!((hebrew_line.width - (hebrew_before + 3.0 * extra)).abs() < 0.05);
        assert!(hebrew_spans.iter().all(|span| span.is_leftward));
        assert!(
            hebrew_spans
                .windows(2)
                .all(|pair| (pair[0].left - pair[1].right).abs() < 0.05),
            "{hebrew_spans:?}"
        );
        assert_eq!(fixed_after, fixed_before);

        let ligature = fonts.line("fi", &voice);

        assert_eq!(ligature.glyphs.len(), 2);
    }

    #[test]
    fn room_between_lines_grows_interface_metrics_and_leaves_fixed_and_usual_as_is() {
        let mut fonts = Fonts::default();
        let voice = Voice::of(Family::Interface, 20.0);
        let fixed = Voice::of(Family::Fixed, 20.0);

        let usual = fonts.metrics(&voice);
        let fixed_usual = fonts.metrics(&fixed);

        assert!(fonts.write_with(&Writing {
            line_spacing: 1.5,
            ..Writing::default()
        }));

        let roomy = fonts.metrics(&voice);
        let fixed_roomy = fonts.metrics(&fixed);

        assert!(roomy.height >= (voice.pixels * 1.5).ceil());
        assert!(roomy.height > usual.height);
        assert!(roomy.baseline >= usual.baseline);
        assert_eq!(fixed_roomy, fixed_usual);

        assert!(fonts.write_with(&Writing::default()));
        assert_eq!(fonts.metrics(&voice), usual);
    }

    #[test]
    fn what_stands_in_for_a_letter_does_not_hang_on_what_was_written_before() {
        const TEXTS: [&str; 7] = [
            "日本語のテスト。",
            "「漢字」、かな。",
            "שלום, 123",
            "مرحبا",
            "வணக்கம் ሰላም",
            "→ ✓ ★ ☂",
            "Καλημέρα Привет",
        ];

        let drawn = |fonts: &mut Fonts, text: &str, weight: u16| {
            let line = fonts.line(
                text,
                &Voice {
                    weight,
                    ..Voice::of(Family::Interface, 13.0)
                },
            );
            let glyphs: Vec<(String, u16, u32)> = line
                .glyphs
                .iter()
                .map(|glyph| {
                    let face = fonts.system.db().face(glyph.font_id).unwrap();

                    (
                        face.post_script_name.clone(),
                        glyph.glyph_id,
                        glyph.x.to_bits(),
                    )
                })
                .collect();

            glyphs
        };
        let mut used = Fonts::default();

        for weight in [REGULAR, BOLD] {
            for text in TEXTS.iter().chain(TEXTS.iter().rev()) {
                for letter in text.chars() {
                    let _ = drawn(&mut used, &letter.to_string(), weight);
                }
            }
        }

        used.forget_the_lines();

        for weight in [REGULAR, BOLD] {
            for text in TEXTS {
                assert_eq!(
                    drawn(&mut used, text, weight),
                    drawn(&mut Fonts::default(), text, weight),
                    "{text}"
                );
            }
        }
    }
}

mod adm;
mod model;
mod motion;
mod sample;
mod vif;

use std::thread;

pub use crate::vmaf::model::Model;
use crate::{
    error::{Error, Result},
    picture::{Layout, Picture, PlaneView, Samples, Size},
    score::{DEFAULT_WORST_SCENES, RunningSum, Scene, Score, check_rate, lowest_seconds},
    vmaf::{adm::AdmScratch, sample::Luma, vif::VifScratch},
};

pub const SMALLEST_SIDE: usize = 33;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LumaFeatures {
    pub adm: f64,
    pub adm_scales: [f64; 4],
    pub motion: f64,
    pub motion2: f64,
    pub vif: [f64; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VmafPicture {
    pub score: f64,
    pub features: LumaFeatures,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VmafReport {
    pub frames: Vec<VmafPicture>,
    pub mean: f64,
    pub harmonic_mean: f64,
    pub lowest: f64,
    pub lowest_scenes: Vec<Scene>,
}

#[derive(Clone, Copy)]
struct Measured {
    adm: adm::Adm,
    vif: [f64; 4],
    motion: f64,
}

#[derive(Clone, Copy)]
struct Settings {
    size: Size,
    bits: u8,
    adm_gain_limit: f64,
    vif_gain_limit: f64,
}

#[derive(Default)]
struct Scratch {
    adm: AdmScratch,
    vif: VifScratch,
    motion: motion::MotionScratch,
}

impl Scratch {
    fn measure(
        &mut self,
        settings: Settings,
        before: Option<Luma<'_>>,
        original: Luma<'_>,
        coded: Luma<'_>,
    ) -> Measured {
        let size = settings.size;
        let bits = settings.bits;

        let motion = before.map_or(0.0, |before| {
            motion::score(&mut self.motion, size, bits, before, original)
        });
        let adm = adm::measure(
            &mut self.adm,
            size,
            bits,
            settings.adm_gain_limit,
            original,
            coded,
        );
        let vif = vif::measure(
            &mut self.vif,
            size,
            bits,
            settings.vif_gain_limit,
            original,
            coded,
        );

        Measured { adm, vif, motion }
    }
}

#[derive(Default)]
struct Kept {
    bytes: Vec<u8>,
    words: Vec<u16>,
}

impl Kept {
    fn store(&mut self, luma: Luma<'_>, size: Size) {
        self.bytes.clear();
        self.words.clear();

        match luma {
            Luma::Bytes(view) => keep_rows(&mut self.bytes, view, size),
            Luma::Words(view) => keep_rows(&mut self.words, view, size),
        }
    }

    fn luma(&self, size: Size) -> Luma<'_> {
        if self.words.is_empty() {
            Luma::Bytes(PlaneView::new(&self.bytes, size.width))
        } else {
            Luma::Words(PlaneView::new(&self.words, size.width))
        }
    }
}

fn keep_rows<T: Copy>(kept: &mut Vec<T>, view: PlaneView<'_, T>, size: Size) {
    for row in view.data.chunks(view.stride).take(size.height) {
        kept.extend_from_slice(&row[..size.width]);
    }
}

fn luma_of(picture: Picture<'_>) -> Luma<'_> {
    match picture.samples() {
        Samples::Bytes(planes) => Luma::Bytes(planes.y),
        Samples::Words(planes) => Luma::Words(planes.y),
    }
}

pub struct Vmaf {
    layout: Layout,
    fps: f64,
    model: Model,
    scratches: Vec<Scratch>,
    before: Kept,
    frames: Vec<VmafPicture>,
    waiting: Option<Measured>,
}

impl Vmaf {
    pub fn new(layout: Layout, fps: f64, model: Model) -> Result<Self> {
        check_rate(fps)?;

        if layout.size.width.min(layout.size.height) < SMALLEST_SIDE {
            return Err(Error::PictureTooSmall {
                size: layout.size,
                minimum: SMALLEST_SIDE,
            });
        }

        Ok(Self {
            layout,
            fps,
            model,
            scratches: Vec::new(),
            before: Kept::default(),
            frames: Vec::new(),
            waiting: None,
        })
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn fps(&self) -> f64 {
        self.fps
    }

    pub fn len(&self) -> usize {
        self.frames.len() + usize::from(self.waiting.is_some())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn push(
        &mut self,
        original: Picture<'_>,
        coded: Picture<'_>,
    ) -> Result<Option<VmafPicture>> {
        self.check(original, coded)?;

        let settings = self.settings();
        let before = (!self.is_empty()).then(|| self.before.luma(settings.size));

        if self.scratches.is_empty() {
            self.scratches.push(Scratch::default());
        }

        let measured =
            self.scratches[0].measure(settings, before, luma_of(original), luma_of(coded));

        self.before.store(luma_of(original), settings.size);

        Ok(self.record(measured))
    }

    pub fn push_batch(&mut self, pairs: &[(Picture<'_>, Picture<'_>)]) -> Result<Vec<VmafPicture>> {
        for &(original, coded) in pairs {
            self.check(original, coded)?;
        }

        let Some(&(last, _)) = pairs.last() else {
            return Ok(Vec::new());
        };

        let settings = self.settings();
        let workers = thread::available_parallelism()
            .map_or(1, usize::from)
            .min(pairs.len());
        let chunk = pairs.len().div_ceil(workers);
        let kept = (!self.is_empty()).then(|| self.before.luma(settings.size));

        if self.scratches.len() < workers {
            self.scratches.resize_with(workers, Scratch::default);
        }

        let mut measured = vec![None; pairs.len()];

        thread::scope(|scope| {
            let slots = measured.chunks_mut(chunk).zip(&mut self.scratches);

            for (index, (slots, scratch)) in slots.enumerate() {
                let base = index * chunk;

                scope.spawn(move || {
                    for (offset, slot) in slots.iter_mut().enumerate() {
                        let at = base + offset;
                        let before = match at.checked_sub(1) {
                            Some(previous) => Some(luma_of(pairs[previous].0)),
                            None => kept,
                        };
                        let (original, coded) = pairs[at];

                        *slot = Some(scratch.measure(
                            settings,
                            before,
                            luma_of(original),
                            luma_of(coded),
                        ));
                    }
                });
            }
        });

        self.before.store(luma_of(last), settings.size);

        Ok(measured
            .into_iter()
            .flatten()
            .filter_map(|measured| self.record(measured))
            .collect())
    }

    pub fn report(&self) -> Result<VmafReport> {
        self.report_with_scenes(DEFAULT_WORST_SCENES)
    }

    pub fn report_with_scenes(&self, worst_scenes: usize) -> Result<VmafReport> {
        let mut frames = self.frames.clone();

        if let Some(waiting) = self.waiting {
            frames.push(self.finish(waiting, None));
        }

        if frames.is_empty() {
            return Err(Error::NoPictures);
        }

        let count = frames.len() as f64;
        let mean = frames.iter().map(|frame| frame.score).sum::<f64>() / count;
        let inverses = frames
            .iter()
            .map(|frame| 1.0 / (frame.score + 1.0))
            .sum::<f64>();
        let lowest = frames
            .iter()
            .map(|frame| frame.score)
            .fold(f64::INFINITY, f64::min);

        let sums = RunningSum::new(frames.iter().map(|frame| frame.score));
        let lowest_scenes = lowest_seconds(frames.len(), self.fps, worst_scenes, |start, end| {
            Score::Value(sums.mean(start, end))
        });

        Ok(VmafReport {
            frames,
            mean,
            harmonic_mean: count / inverses - 1.0,
            lowest,
            lowest_scenes,
        })
    }

    fn check(&self, original: Picture<'_>, coded: Picture<'_>) -> Result<()> {
        self.layout.check_matches(original.layout())?;
        self.layout.check_matches(coded.layout())
    }

    fn settings(&self) -> Settings {
        Settings {
            size: self.layout.size,
            bits: self.layout.depth.bits(),
            adm_gain_limit: self.model.adm_gain_limit(),
            vif_gain_limit: self.model.vif_gain_limit(),
        }
    }

    fn record(&mut self, measured: Measured) -> Option<VmafPicture> {
        let finished = self
            .waiting
            .replace(measured)
            .map(|waiting| self.finish(waiting, Some(measured.motion)));

        self.frames.extend(finished);

        finished
    }

    fn finish(&self, measured: Measured, next_motion: Option<f64>) -> VmafPicture {
        let motion2 = if self.frames.is_empty() {
            0.0
        } else {
            next_motion.map_or(measured.motion, |next| measured.motion.min(next))
        };
        let features = LumaFeatures {
            adm: measured.adm.score,
            adm_scales: measured.adm.scales,
            motion: measured.motion,
            motion2,
            vif: measured.vif,
        };

        VmafPicture {
            score: self.model.score(&features),
            features,
        }
    }
}

pub fn measure(
    layout: Layout,
    fps: f64,
    model: Model,
    pairs: &[(Picture<'_>, Picture<'_>)],
) -> Result<VmafReport> {
    let mut vmaf = Vmaf::new(layout, fps, model)?;

    vmaf.push_batch(pairs)?;
    vmaf.report()
}

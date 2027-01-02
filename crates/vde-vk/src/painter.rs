use std::{mem, ops::Range, os::fd::OwnedFd, rc::Rc, slice};

use ash::{prelude::VkResult, vk};
use vde_core::{DmaBuf, Rect, Seen, Size, Turn};

use crate::{
    blurring::{Asked, Blur, Shared, Sight},
    changed::{Areas, Content, Print, joined, part_of},
    device::{Depth, Opened, extent_of},
    error::{Error, Op, Result},
    memory::{For, Image, Mapped, WHOLE},
    pipelines::{
        Colours, Correction, Curve, Cut, Laid, Look, Pipelines, Quad, Round, SEEN_BY_BOTH, Signal,
        Stored, Yuv,
    },
    text::{Held, Text, TextAt, Worn},
    texture::Texture,
};

const FIRST_QUADS: usize = 256;
#[cfg(test)]
const BYTES_OF_A_PIXEL: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Half {
    #[default]
    First,
    Second,
}

impl Half {
    pub const fn other(self) -> Self {
        match self {
            Self::First => Self::Second,
            Self::Second => Self::First,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    First,
    Second,
    Third,
}

impl From<Half> for Place {
    fn from(half: Half) -> Self {
        match half {
            Half::First => Self::First,
            Half::Second => Self::Second,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub area: [f32; 4],
    pub around: [f32; 4],
    pub shape: usize,
    pub spread: f32,
    pub grain: f32,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum Stroke<'a> {
    Quad(Quad),
    Within(Option<[i32; 4]>),
    Blurred(Pane),
    Round(Option<Round>),
    Picture {
        area: [f32; 4],
        seen: Seen,
        opacity: f32,
        stored: Stored,
        colours: Option<&'a Colours>,
        texture: &'a Rc<Texture>,
        content: Option<&'a Content>,
    },
    Yuv {
        area: [f32; 4],
        seen: Seen,
        opacity: f32,
        written: Yuv,
        colours: Option<&'a Colours>,
        texture: &'a Rc<Texture>,
        content: Option<&'a Content>,
    },
    Letter {
        area: [f32; 4],
        seen: Seen,
        colour: [f32; 4],
        behind: f32,
        sheet: &'a Rc<Texture>,
    },
    Text {
        text: &'a Rc<Text>,
        at: [i32; 2],
        worn: Worn,
        sheet: &'a Rc<Texture>,
    },
}

impl<'a> Stroke<'a> {
    pub(crate) const fn is_drawn(&self) -> bool {
        !matches!(self, Self::Within(_) | Self::Round(_))
    }

    fn count(&self) -> usize {
        match self {
            Self::Within(_) | Self::Round(_) => 0,
            Self::Text { text, .. } => text.count(),
            _ => 1,
        }
    }

    fn lay(&self, beside: &mut Beside<'_>, all: &mut Quads<'a>) {
        let blur = beside.shared.next(self);
        let laid = match self {
            Self::Quad(quad) => Laid::quad(quad),
            Self::Within(_) => return,

            Self::Blurred(pane) => {
                let blur = &beside.blurs[blur];

                Laid::pane(pane, blur.seen(pane.area), blur.ends())
            }

            Self::Round(round) => {
                beside.round = round.map_or(0, |round| beside.place_of_round(round));
                return;
            }

            Self::Picture {
                area,
                seen,
                opacity,
                stored,
                colours: theirs,
                ..
            } => {
                let place = theirs.map_or(0, |theirs| beside.place_of_colours(theirs));

                Laid::picture(*area, *seen, *opacity, *stored, place)
            }

            Self::Yuv {
                area,
                seen,
                opacity,
                written,
                colours: theirs,
                ..
            } => {
                let place = theirs.map_or(0, |theirs| beside.place_of_colours(theirs));
                let written = beside.place_of_yuv(written);

                Laid::picture_in_yuv(*area, *seen, *opacity, written, place)
            }

            Self::Letter {
                area,
                seen,
                colour,
                behind,
                ..
            } => Laid::letter(*area, *seen, *colour, *behind),

            Self::Text { text, at, worn, .. } => {
                all.put_a_text(text, *at, *worn, beside.round);
                return;
            }
        };

        all.put([laid.within(beside.round)]);
    }

    pub(crate) const fn area(&self) -> [f32; 4] {
        match self {
            Self::Within(_) | Self::Round(_) | Self::Text { .. } => [0.0; 4],
            Self::Quad(quad) => quad.area,
            Self::Blurred(pane) => pane.area,

            Self::Picture { area, .. } | Self::Yuv { area, .. } | Self::Letter { area, .. } => {
                *area
            }
        }
    }

    pub(crate) fn shown(&self) -> Option<(u64, u64)> {
        match self {
            Self::Quad(_) | Self::Within(_) | Self::Round(_) | Self::Blurred(_) => None,
            Self::Letter { sheet, .. } | Self::Text { sheet, .. } => Some((sheet.number(), 0)),

            Self::Picture {
                texture, content, ..
            }
            | Self::Yuv {
                texture, content, ..
            } => Some(content.map_or_else(
                || (texture.number(), texture.version()),
                |content| (content.source, content.version),
            )),
        }
    }

    pub(crate) fn part_since(&self, version: u64) -> Option<Rect> {
        const SIDE_OF_A_SAMPLE: u32 = 2;

        match self {
            Self::Picture {
                area,
                seen,
                texture,
                content: Some(content),
                ..
            } => part_of(
                *area,
                *seen,
                &content.spoiled_since(version)?,
                (texture.width(), texture.height()),
            ),

            Self::Yuv {
                area,
                seen,
                texture,
                content: Some(content),
                ..
            } => part_of(
                *area,
                *seen,
                &content.spoiled_since(version)?.grown_by(SIDE_OF_A_SAMPLE),
                (texture.width(), texture.height()),
            ),

            _ => None,
        }
    }

    const fn texture(&self) -> Option<&'a Rc<Texture>> {
        match self {
            Self::Quad(_) | Self::Within(_) | Self::Round(_) | Self::Blurred(_) => None,
            Self::Picture { texture, .. } | Self::Yuv { texture, .. } => Some(*texture),
            Self::Letter { sheet, .. } | Self::Text { sheet, .. } => Some(*sheet),
        }
    }

    fn has_the_planes_it_is_drawn_from(&self) -> bool {
        self.texture()
            .is_none_or(|texture| texture.is_in_yuv() == matches!(self, Self::Yuv { .. }))
    }

    fn is_laid_with(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Quad(_), Self::Quad(_)) => true,

            (
                Self::Letter { sheet, .. } | Self::Text { sheet, .. },
                Self::Letter { sheet: other, .. } | Self::Text { sheet: other, .. },
            ) => Rc::ptr_eq(sheet, other),

            _ => false,
        }
    }
}

#[derive(Default)]
struct Quads<'a> {
    count: usize,
    texts: Vec<(Held, &'a Text)>,
    others: Vec<Laid>,
    runs: Vec<(usize, usize)>,
}

impl<'a> Quads<'a> {
    fn put(&mut self, laid: impl IntoIterator<Item = Laid>) {
        let known = self.others.len();

        self.others.extend(laid);

        let count = self.others.len() - known;

        match self.runs.last_mut() {
            Some((first, run)) if *first + *run == self.count => *run += count,
            _ => self.runs.push((self.count, count)),
        }

        self.count += count;
    }

    fn put_a_text(&mut self, text: &'a Text, at: [i32; 2], worn: Worn, round: usize) {
        let held = TextAt { text, at, worn }.held(self.count, round);

        self.texts.push((held, text));
        self.count += text.count();
    }
}

struct Beside<'a> {
    first: usize,
    colours: Vec<(Colours, usize)>,
    rounds: Vec<(Round, usize)>,
    laid: Vec<Laid>,
    round: usize,
    blurs: &'a [Blur],
    shared: Shared,
}

impl Beside<'_> {
    fn place_of_colours(&mut self, colours: &Colours) -> usize {
        if let Some((_, place)) = self.colours.iter().find(|(known, _)| known == colours) {
            return *place;
        }

        let place = self.first + self.laid.len();

        self.laid.push(Laid::colours(colours));

        match colours.signal {
            Signal::Parametric(curves) => {
                self.laid.extend(curves.iter().map(Laid::parametric));
            }

            Signal::Table(tables) => {
                self.laid.extend(Laid::packed(tables.into_iter().flatten()));
            }

            Signal::Srgb | Signal::Gamma(_) | Signal::Linear | Signal::Pq | Signal::Hlg => {}
        }

        self.colours.push((*colours, place));
        place
    }

    fn place_of_yuv(&mut self, yuv: &Yuv) -> usize {
        self.laid.push(Laid::yuv(yuv));
        self.first + self.laid.len() - 1
    }

    fn place_of_round(&mut self, round: Round) -> usize {
        if let Some((_, place)) = self.rounds.iter().find(|(known, _)| *known == round) {
            return *place;
        }

        let place = self.first + self.laid.len();

        self.laid.push(Laid::round(&round));
        self.rounds.push((round, place));
        place
    }
}

pub(crate) type Use = (
    vk::ImageLayout,
    vk::PipelineStageFlags2,
    vk::AccessFlags2,
    u32,
);

pub(crate) struct Change {
    pub image: vk::Image,
    pub from: Use,
    pub to: Use,
}

impl Change {
    pub fn record(turns: &[Self], raw: &ash::Device, commands: vk::CommandBuffer) {
        let barriers: Vec<_> = turns
            .iter()
            .map(|Self { image, from, to }| {
                vk::ImageMemoryBarrier2::default()
                    .image(*image)
                    .subresource_range(WHOLE)
                    .old_layout(from.0)
                    .src_stage_mask(from.1)
                    .src_access_mask(from.2)
                    .src_queue_family_index(from.3)
                    .new_layout(to.0)
                    .dst_stage_mask(to.1)
                    .dst_access_mask(to.2)
                    .dst_queue_family_index(to.3)
            })
            .collect();
        let asked = vk::DependencyInfo::default().image_memory_barriers(&barriers);

        unsafe { raw.cmd_pipeline_barrier2(commands, &asked) };
    }
}

pub(crate) fn waits(
    raw: &ash::Device,
    commands: vk::CommandBuffer,
    (from, written): (vk::PipelineStageFlags2, vk::AccessFlags2),
    (to, read): (vk::PipelineStageFlags2, vk::AccessFlags2),
) {
    let barriers = [vk::MemoryBarrier2::default()
        .src_stage_mask(from)
        .src_access_mask(written)
        .dst_stage_mask(to)
        .dst_access_mask(read)];
    let asked = vk::DependencyInfo::default().memory_barriers(&barriers);

    unsafe { raw.cmd_pipeline_barrier2(commands, &asked) };
}

pub struct Paper {
    image: Image,
    depth: Depth,
}

impl Paper {
    pub fn over(pipelines: &Rc<Pipelines>, memory: &DmaBuf) -> Result<Rc<Self>> {
        let depth = Depth::of_code(memory.format).ok_or(Error::Format {
            format: memory.format,
        })?;

        Ok(Rc::new(Self {
            image: Image::to_draw_on(&pipelines.opened, memory)?,
            depth,
        }))
    }
}

#[derive(Clone, Copy)]
enum Target<'a> {
    Shown(Place),
    Read,
    Paper(&'a Rc<Paper>),
}

enum Sheets {
    Shown {
        images: Vec<Image>,
        behind: Vec<Behind>,
        painted: Option<Place>,
    },
    Read {
        image: Image,
        behind: Behind,
        read: Mapped,
        is_drawn: bool,
    },
    Papers,
}

impl Sheets {
    fn showing(images: Vec<Image>) -> Self {
        Self::Shown {
            behind: images.iter().map(|_| Behind::default()).collect(),
            images,
            painted: None,
        }
    }

    const fn count(&self) -> usize {
        match self {
            Self::Shown { images, .. } => images.len(),
            Self::Read { .. } => 1,
            Self::Papers => 0,
        }
    }

    fn forget(&mut self) {
        match self {
            Self::Shown { behind, .. } => behind.fill_with(Behind::default),
            Self::Read { behind, .. } => *behind = Behind::default(),
            Self::Papers => {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Onto {
    pub size: Size,
    pub depth: Depth,
    pub turn: Turn,
}

impl Onto {
    pub const fn plain(size: Size) -> Self {
        Self {
            size,
            depth: Depth::Eight,
            turn: Turn::Upright,
        }
    }
}

struct Known {
    prints: Vec<Print>,
    blurs: Vec<usize>,
    cut: Cut,
    correction: Correction,
}

#[derive(Default)]
struct Behind {
    areas: Areas,
    correction: Option<Correction>,
}

struct Drawn<'a> {
    strokes: &'a [Stroke<'a>],
    prints: &'a [Print],
    changed: &'a Areas,
    shown: &'a Areas,
    is_whole: bool,
    keeps_the_shown: bool,
    first_of_the_blurs: usize,
    first_of_the_table: usize,
    first_of_the_glass: usize,
}

pub struct Painter {
    pool: vk::CommandPool,
    commands: vk::CommandBuffer,
    sets: vk::DescriptorPool,
    set: vk::DescriptorSet,
    finished: vk::Fence,
    done: vk::Semaphore,
    quads: Mapped,
    held_texts: Vec<Held>,
    light: Image,
    sheets: Sheets,
    extent: vk::Extent2D,
    known: Option<Known>,
    changed: Areas,
    blurs: Vec<Blur>,
    is_drawing: bool,
    held: Vec<Rc<Texture>>,
    paper: Option<Rc<Paper>>,
    onto: Onto,
    pipelines: Rc<Pipelines>,
}

impl Painter {
    pub fn new(pipelines: &Rc<Pipelines>, onto: Onto, modifiers: &[u64]) -> Result<Self> {
        let opened = &pipelines.opened;
        let extent = extent_of(onto.size)?;

        let image = || Image::to_show(opened, extent, modifiers, onto.depth);

        Self::with_sheets(
            pipelines,
            onto,
            extent,
            Sheets::showing(vec![image()?, image()?]),
        )
    }

    pub fn to_read(pipelines: &Rc<Pipelines>, onto: Onto) -> Result<Self> {
        let opened = &pipelines.opened;
        let extent = extent_of(onto.size)?;
        let length = extent.width as usize * extent.height as usize * onto.depth.bytes_of_a_pixel();

        Self::with_sheets(
            pipelines,
            onto,
            extent,
            Sheets::Read {
                image: Image::to_read(opened, extent, onto.depth)?,
                behind: Behind::default(),
                read: Mapped::of(opened, length, For::ReadingBack)?,
                is_drawn: false,
            },
        )
    }

    pub fn onto_papers(pipelines: &Rc<Pipelines>, onto: Onto) -> Result<Self> {
        let extent = extent_of(onto.size)?;

        Self::with_sheets(pipelines, onto, extent, Sheets::Papers)
    }

    fn with_sheets(
        pipelines: &Rc<Pipelines>,
        onto: Onto,
        extent: vk::Extent2D,
        sheets: Sheets,
    ) -> Result<Self> {
        let opened = &pipelines.opened;
        let upright = extent_of(onto.turn.size(onto.size))?;

        let mut painter = Self {
            pool: vk::CommandPool::null(),
            commands: vk::CommandBuffer::null(),
            sets: vk::DescriptorPool::null(),
            set: vk::DescriptorSet::null(),
            finished: vk::Fence::null(),
            done: vk::Semaphore::null(),
            held_texts: Vec::new(),
            quads: Mapped::of(opened, FIRST_QUADS * size_of::<Laid>(), For::Quads)?,
            light: Image::of_light(opened, upright)?,
            sheets,
            extent,
            known: None,
            changed: Areas::default(),
            blurs: Vec::new(),
            is_drawing: false,
            held: Vec::new(),
            paper: None,
            onto,
            pipelines: Rc::clone(pipelines),
        };

        painter.prepare().map_err(Op::CreatingAPainter.failed())?;
        painter.read_from_the_set();

        Ok(painter)
    }

    pub const fn owned_images(&self) -> usize {
        self.sheets.count()
    }

    pub fn exported(&self, place: impl Into<Place>) -> Result<DmaBuf> {
        self.shown_at(place.into())?
            .exported(self.onto.size, self.onto.depth)
    }

    fn shown_at(&self, place: Place) -> Result<&Image> {
        let Sheets::Shown { images, .. } = &self.sheets else {
            return Err(Error::NoHalves);
        };

        images.get(place as usize).ok_or(Error::NoThird)
    }

    pub fn gets_a_third(&mut self) -> Result<()> {
        let modifier = self.shown_at(Place::First)?.modifier()?;
        let third = Image::to_show(self.opened(), self.extent, &[modifier], self.onto.depth)?;

        self.takes_a_third(third);
        Ok(())
    }

    fn takes_a_third(&mut self, third: Image) {
        if let Sheets::Shown { images, behind, .. } = &mut self.sheets
            && images.len() == Place::Third as usize
        {
            images.push(third);
            behind.push(Behind::default());
        }
    }

    pub fn lets_go_of_the_third(&mut self) -> Result<()> {
        self.wait()?;

        if let Sheets::Shown {
            images,
            behind,
            painted,
        } = &mut self.sheets
        {
            images.truncate(Place::Third as usize);
            behind.truncate(Place::Third as usize);
            painted.take_if(|painted| *painted == Place::Third);
        }

        Ok(())
    }

    pub fn paint(
        &mut self,
        strokes: &[Stroke<'_>],
        correction: &Correction,
        cut: &Cut,
        onto: impl Into<Place>,
    ) -> Result<Option<OwnedFd>> {
        let onto = onto.into();

        self.shown_at(onto)?;

        let done = self.paint_on(strokes, correction, cut, Target::Shown(onto))?;

        if let Sheets::Shown { painted, .. } = &mut self.sheets {
            *painted = Some(onto);
        }

        Ok(done)
    }

    pub fn paint_to_read(
        &mut self,
        strokes: &[Stroke<'_>],
        correction: &Correction,
        cut: &Cut,
    ) -> Result<Option<OwnedFd>> {
        if !matches!(self.sheets, Sheets::Read { .. }) {
            return Err(Error::NotReading);
        }

        let done = self.paint_on(strokes, correction, cut, Target::Read)?;

        if let Sheets::Read { is_drawn, .. } = &mut self.sheets {
            *is_drawn = true;
        }

        Ok(done)
    }

    pub fn paint_onto(
        &mut self,
        strokes: &[Stroke<'_>],
        correction: &Correction,
        cut: &Cut,
        paper: &Rc<Paper>,
    ) -> Result<Option<OwnedFd>> {
        if !matches!(self.sheets, Sheets::Papers) {
            return Err(Error::NotOntoPapers);
        }

        if !paper.image.is_kept_by(self.opened()) {
            return Err(Error::ForeignPicture);
        }

        if paper.image.extent != self.extent {
            return Err(Error::OtherSize);
        }

        if paper.depth != self.onto.depth {
            return Err(Error::OtherDepth);
        }

        self.paint_on(strokes, correction, cut, Target::Paper(paper))
    }

    pub fn read(&mut self) -> Result<Option<&[u8]>> {
        if !matches!(self.sheets, Sheets::Read { .. }) {
            return Err(Error::NotReading);
        }

        self.wait()?;

        match &self.sheets {
            Sheets::Read {
                read,
                is_drawn: true,
                ..
            } => Ok(Some(read.bytes())),
            Sheets::Read {
                is_drawn: false, ..
            } => Ok(None),
            Sheets::Shown { .. } | Sheets::Papers => Err(Error::NotReading),
        }
    }

    fn paint_on(
        &mut self,
        strokes: &[Stroke<'_>],
        correction: &Correction,
        cut: &Cut,
        onto: Target<'_>,
    ) -> Result<Option<OwnedFd>> {
        let pictures = strokes.iter().filter_map(Stroke::texture);

        if pictures
            .clone()
            .any(|texture| !texture.is_kept_by(self.opened()))
        {
            return Err(Error::ForeignPicture);
        }

        if !strokes.iter().all(Stroke::has_the_planes_it_is_drawn_from) {
            return Err(Error::OtherPlanes);
        }

        let mut held: Vec<_> = pictures.cloned().collect();

        held.dedup_by(|first, second| Rc::ptr_eq(first, second));

        let whole = whole_of(self.light.extent);
        let asked = Asked::all_of(strokes, whole);

        if !asked.is_empty() || !self.blurs.is_empty() {
            self.wait()?;
            Blur::fitted(&mut self.blurs, &asked, &self.pipelines)?;
        }

        let mut beside = Beside {
            first: strokes.iter().map(Stroke::count).sum(),
            colours: Vec::new(),
            rounds: Vec::new(),
            laid: Vec::new(),
            round: 0,
            blurs: &self.blurs,
            shared: Shared::default(),
        };

        let mut quads = Quads::default();

        for stroke in strokes {
            stroke.lay(&mut beside, &mut quads);
        }

        quads.put(beside.laid);

        let first_of_the_blurs = quads.count;

        quads.put(self.blurs.iter().flat_map(Blur::laid));

        let first_of_the_table = quads.count;

        if let Curve::Table(table) = &correction.curve {
            quads.put(Laid::packed(table.iter().flatten().copied()));
        }

        let first_of_the_glass = quads.count;

        if let Some(within) = correction.glass.and_then(|glass| glass.within) {
            quads.put([Laid::of_a_rim(within)]);
        }

        self.wait()?;
        self.hold(&quads)?;
        self.held = held;
        self.paper = match onto {
            Target::Shown(_) | Target::Read => None,
            Target::Paper(paper) => Some(Rc::clone(paper)),
        };

        let prints = Print::all_of(strokes, whole);
        let known = self
            .known
            .take()
            .filter(|known| known.cut == *cut && known.correction.light == correction.light);
        let is_whole = known.is_none();
        let is_corrected_anew = known
            .as_ref()
            .is_some_and(|known| known.correction != *correction);
        let mut changed = known.as_ref().map_or_else(
            || Areas::just(whole),
            |known| Areas::between(&known.prints, &prints, strokes),
        );

        self.spoil_the_blurs(known.as_ref(), &prints, strokes, &mut changed);

        match &mut self.sheets {
            Sheets::Shown { behind, .. } => {
                for behind in behind {
                    behind.areas.add_all(&changed);
                }
            }

            Sheets::Read { behind, .. } => behind.areas.add_all(&changed),
            Sheets::Papers => {}
        }

        let behind = match (&self.sheets, onto) {
            (Sheets::Shown { behind, .. }, Target::Shown(place)) => Some(&behind[place as usize]),
            (Sheets::Read { behind, .. }, Target::Read) => Some(behind),
            _ => None,
        };
        let has_kept_it = behind.is_some_and(|behind| {
            self.onto.turn == Turn::Upright
                && correction.glass.is_none()
                && behind.correction.as_ref() == Some(correction)
        });
        let shown = match behind {
            Some(behind) if has_kept_it => behind.areas.clone(),
            _ => Areas::just(whole_of(self.extent)),
        };

        let done = self
            .draw(
                &Drawn {
                    strokes,
                    prints: &prints,
                    changed: &changed,
                    shown: &shown,
                    is_whole,
                    keeps_the_shown: has_kept_it,
                    first_of_the_blurs,
                    first_of_the_table,
                    first_of_the_glass,
                },
                correction,
                cut,
                onto,
            )
            .map_err(|error| {
                let _ = self.wait();

                self.sheets.forget();
                self.blurs.clear();
                Op::Drawing.failed()(error)
            })?;

        let is_shown_elsewhere = self.onto.turn != Turn::Upright || correction.glass.is_some();

        self.changed = if is_whole || is_corrected_anew || is_shown_elsewhere {
            Areas::just(whole_of(self.extent))
        } else {
            changed
        };

        match (&mut self.sheets, onto) {
            (Sheets::Shown { behind, .. }, Target::Shown(place)) => {
                behind[place as usize] = Behind {
                    areas: Areas::default(),
                    correction: Some(correction.clone()),
                };
            }

            (Sheets::Read { behind, .. }, Target::Read) => {
                *behind = Behind {
                    areas: Areas::default(),
                    correction: Some(correction.clone()),
                };
            }

            _ => {}
        }

        for blur in &mut self.blurs {
            blur.is_made = true;
        }

        self.known = Some(Known {
            prints,
            blurs: asked.iter().map(|asked| asked.drawn_before).collect(),
            cut: *cut,
            correction: correction.clone(),
        });
        Ok(done)
    }

    pub fn stays_as_it_was(
        &mut self,
        strokes: &[Stroke<'_>],
        correction: &Correction,
        cut: &Cut,
    ) -> bool {
        let prints = Print::all_of(strokes, whole_of(self.light.extent));

        let Some(known) = self.known.as_mut().filter(|known| {
            known.cut == *cut
                && known.correction == *correction
                && Areas::between(&known.prints, &prints, strokes).is_empty()
        }) else {
            return false;
        };

        known.blurs = Asked::all_of(strokes, whole_of(self.light.extent))
            .iter()
            .map(|asked| asked.drawn_before)
            .collect();
        known.prints = prints;
        true
    }

    fn spoil_the_blurs(
        &mut self,
        known: Option<&Known>,
        prints: &[Print],
        strokes: &[Stroke<'_>],
        changed: &mut Areas,
    ) {
        let mut in_those_below = Areas::default();

        for (place, blur) in self.blurs.iter_mut().enumerate() {
            let asked = *blur.asked();
            let lies = prints[asked.drawn_before..][..asked.pieces]
                .iter()
                .map(Print::lies)
                .reduce(joined)
                .unwrap_or_default();
            let before = known
                .and_then(|known| known.prints.get(..*known.blurs.get(place)?))
                .filter(|_| blur.is_made);

            let below = before.map(|before| {
                let mut below = Areas::between(
                    before,
                    &prints[..asked.drawn_before],
                    &strokes[..asked.place],
                );

                below.add_all(&in_those_below);
                below
                    .all()
                    .iter()
                    .copied()
                    .filter(|area| area.meets(&blur.lies()))
                    .collect::<Vec<_>>()
            });

            blur.is_made = below.as_ref().is_some_and(Vec::is_empty);

            let Some(below) = below else {
                changed.add(lies);
                in_those_below.add(lies);
                continue;
            };

            for area in below {
                let spoiled = blur.spoiled_by(area);
                let shown = |spoiled: Rect| spoiled.shared_with(&lies).unwrap_or_default();

                changed.add(shown(spoiled.on_the_screen));
                in_those_below.add(shown(spoiled.in_a_blur_above));
            }
        }
    }

    pub fn changed(&self) -> &[Rect] {
        self.changed.all()
    }

    pub fn pixels(&mut self) -> Result<Option<Vec<u8>>> {
        let Sheets::Shown { painted, .. } = &self.sheets else {
            return Err(Error::NoHalves);
        };
        let Some(painted) = *painted else {
            return Ok(None);
        };

        self.wait()?;

        let extent = self.extent;
        let length =
            extent.width as usize * extent.height as usize * self.onto.depth.bytes_of_a_pixel();
        let read = Mapped::of(self.opened(), length, For::ReadingBack)?;

        self.copy(painted, &read)
            .map_err(Op::ReadingBack.failed())?;
        self.wait()?;

        Ok(Some(read.bytes().to_vec()))
    }

    fn opened(&self) -> &Rc<Opened> {
        &self.pipelines.opened
    }

    fn prepare(&mut self) -> VkResult<()> {
        let pipelines = Rc::clone(&self.pipelines);
        let raw = &pipelines.opened.raw;

        let pool = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::TRANSIENT)
            .queue_family_index(pipelines.opened.family);

        self.pool = unsafe { raw.create_command_pool(&pool, None) }?;

        let commands = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.pool)
            .command_buffer_count(1);

        self.commands = unsafe { raw.allocate_command_buffers(&commands) }?[0];

        let kinds = [
            vk::DescriptorType::STORAGE_BUFFER,
            vk::DescriptorType::SAMPLED_IMAGE,
        ]
        .map(|ty| vk::DescriptorPoolSize {
            ty,
            descriptor_count: 1,
        });
        let sets = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(&kinds);

        self.sets = unsafe { raw.create_descriptor_pool(&sets, None) }?;

        let layouts = [pipelines.set_layout];
        let set = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(self.sets)
            .set_layouts(&layouts);

        self.set = unsafe { raw.allocate_descriptor_sets(&set) }?[0];

        self.finished = unsafe { raw.create_fence(&vk::FenceCreateInfo::default(), None) }?;
        Ok(())
    }

    fn read_from_the_set(&self) {
        let quads = [vk::DescriptorBufferInfo {
            buffer: self.quads.raw,
            offset: 0,
            range: vk::WHOLE_SIZE,
        }];
        let light = [vk::DescriptorImageInfo {
            sampler: vk::Sampler::null(),
            image_view: self.light.view,
            image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        }];

        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&quads),
            vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .image_info(&light),
        ];

        unsafe { self.opened().raw.update_descriptor_sets(&writes, &[]) };
    }

    fn wait(&mut self) -> Result<()> {
        if self.is_drawing {
            let waited = unsafe {
                self.opened()
                    .raw
                    .wait_for_fences(&[self.finished], true, u64::MAX)
            };

            if waited.is_ok() || waited == Err(vk::Result::ERROR_DEVICE_LOST) {
                self.is_drawing = false;
            }

            waited.map_err(Op::WaitingForTheGpu.failed())?;
        }

        Ok(())
    }

    fn hold(&mut self, quads: &Quads<'_>) -> Result<()> {
        let mut held_before = mem::take(&mut self.held_texts);

        if quads.count * size_of::<Laid>() > self.quads.length {
            let length = quads.count.next_power_of_two() * size_of::<Laid>();

            self.quads = Mapped::of(self.opened(), length, For::Quads)?;
            self.read_from_the_set();
            held_before.clear();
        }

        let mut letters = Vec::new();

        for (place, (held, text)) in quads.texts.iter().enumerate() {
            if held_before.get(place) != Some(held) {
                held.lay(text, &mut letters);
                self.quads.write_at(held.first(), &letters);
            }
        }

        let mut others = &quads.others[..];

        for (first, count) in &quads.runs {
            let run;

            (run, others) = others.split_at(*count);
            self.quads.write_at(*first, run);
        }

        self.held_texts = quads.texts.iter().map(|(held, _)| *held).collect();
        Ok(())
    }

    fn draw(
        &mut self,
        drawn_now: &Drawn<'_>,
        correction: &Correction,
        cut: &Cut,
        onto: Target<'_>,
    ) -> VkResult<Option<OwnedFd>> {
        let strokes = drawn_now.strokes;
        let family = self.opened().family;
        let nothing = (
            vk::ImageLayout::UNDEFINED,
            vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags2::NONE,
            family,
        );
        let drawn = (
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags2::COLOR_ATTACHMENT_WRITE | vk::AccessFlags2::COLOR_ATTACHMENT_READ,
            family,
        );
        let read = (
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::PipelineStageFlags2::FRAGMENT_SHADER,
            vk::AccessFlags2::SHADER_SAMPLED_READ,
            family,
        );
        let handed_over = (
            vk::ImageLayout::GENERAL,
            vk::PipelineStageFlags2::NONE,
            vk::AccessFlags2::NONE,
            self.opened().family_of_the_others(),
        );
        let lent = (
            vk::ImageLayout::GENERAL,
            self.opened().stages_that_read_pictures(),
            vk::AccessFlags2::NONE,
            self.opened().family_of_the_others(),
        );
        let sent = (
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags2::COPY,
            vk::AccessFlags2::TRANSFER_READ,
            family,
        );
        let (shown, seen, read_into, is_external) = match (&self.sheets, onto) {
            (Sheets::Shown { images, .. }, Target::Shown(place)) => {
                let image = &images[place as usize];

                (image.raw, image.view, None, true)
            }

            (Sheets::Read { image, read, .. }, Target::Read) => {
                (image.raw, image.view, Some(read.raw), false)
            }

            (Sheets::Papers, Target::Paper(paper)) => {
                (paper.image.raw, paper.image.view, None, true)
            }

            _ => unreachable!(),
        };
        let light = self.light.raw;

        let mut borrowed: Vec<_> = strokes
            .iter()
            .filter_map(Stroke::texture)
            .flat_map(|texture| texture.of_a_program())
            .collect();

        borrowed.sort_unstable();
        borrowed.dedup();

        let mut begins = vec![Change {
            image: light,
            from: if drawn_now.is_whole { nothing } else { read },
            to: drawn,
        }];
        let mut ends = Vec::new();

        if is_external {
            ends.push(Change {
                image: shown,
                from: drawn,
                to: handed_over,
            });
        }

        begins.extend(borrowed.iter().map(|image| Change {
            image: *image,
            from: lent,
            to: read,
        }));
        ends.extend(borrowed.iter().map(|image| Change {
            image: *image,
            from: read,
            to: lent,
        }));

        self.begin()?;
        self.constants(
            correction,
            cut,
            (drawn_now.first_of_the_table, drawn_now.first_of_the_glass),
        );
        self.turn(&begins);
        self.make_the_blurs(drawn_now, (nothing, drawn, read), cut);
        self.look_at(self.light.extent);

        for area in drawn_now.changed.all() {
            self.pass(
                (self.light.view, *area),
                vk::AttachmentLoadOp::CLEAR,
                if cut.is_see_through { 0.0 } else { 1.0 },
                || self.stroke(strokes, drawn_now.prints, *area, Sight::PLAIN),
            );
        }

        let before_shown = if !drawn_now.keeps_the_shown {
            nothing
        } else if is_external {
            handed_over
        } else {
            (
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                vk::PipelineStageFlags2::COPY,
                vk::AccessFlags2::NONE,
                family,
            )
        };

        self.turn(&[
            Change {
                image: light,
                from: drawn,
                to: read,
            },
            Change {
                image: shown,
                from: before_shown,
                to: drawn,
            },
        ]);
        self.look_at(self.extent);

        for area in drawn_now.shown.all() {
            self.pass((seen, *area), vk::AttachmentLoadOp::DONT_CARE, 1.0, || {
                self.keep_within(*area);
                self.fill(
                    match self.onto.depth {
                        Depth::Eight => self.pipelines.screen,
                        Depth::Ten => self.pipelines.deep_screen,
                        Depth::Half => self.pipelines.half_screen,
                    },
                    3,
                    0..1,
                );
            });
        }

        if let Some(into) = read_into {
            self.turn(&[Change {
                image: shown,
                from: drawn,
                to: sent,
            }]);
            self.send_back(shown, into);
        }

        if !ends.is_empty() {
            self.turn(&ends);
        }

        self.submit_and_export()
    }

    fn make_the_blurs(&self, drawn: &Drawn<'_>, (nothing, onto, read): (Use, Use, Use), cut: &Cut) {
        for (place, blur) in self.blurs.iter().enumerate() {
            if blur.is_made {
                continue;
            }

            let [first, second] = &blur.halves;
            let sight = blur.sight();
            let asked = blur.asked();
            let lies = blur.lies();
            let turned = |half: &Texture, from, to| Change {
                image: half.image().raw,
                from,
                to,
            };
            let first_instance = (drawn.first_of_the_blurs + 2 * place) as u32;

            self.see(sight.viewport(self.light.extent));
            self.turn(&[turned(first, nothing, onto)]);
            self.pass(
                (first.image().view, sight.of(lies)),
                vk::AttachmentLoadOp::CLEAR,
                if cut.is_see_through { 0.0 } else { 1.0 },
                || {
                    self.stroke(
                        &drawn.strokes[..asked.place],
                        &drawn.prints[..asked.drawn_before],
                        lies,
                        sight,
                    );
                },
            );

            for (from, into, before, instance) in [
                (first, second, nothing, first_instance),
                (second, first, read, first_instance + 1),
            ] {
                self.turn(&[turned(from, onto, read), turned(into, before, onto)]);
                self.pass(
                    (into.image().view, sight.of(lies)),
                    vk::AttachmentLoadOp::DONT_CARE,
                    1.0,
                    || {
                        self.keep_within(sight.of(lies));
                        self.show(from.set);
                        self.fill(self.pipelines.blurs, 6, instance..instance + 1);
                    },
                );
            }

            self.turn(&[turned(first, onto, read)]);
        }
    }

    fn begin(&self) -> VkResult<()> {
        let raw = &self.opened().raw;
        let once = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

        unsafe {
            raw.reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())?;
            raw.begin_command_buffer(self.commands, &once)
        }
    }

    fn look_at(&self, extent: vk::Extent2D) {
        self.see(Sight::PLAIN.viewport(extent));
        self.keep_within(whole_of(extent));
    }

    fn see(&self, viewport: vk::Viewport) {
        unsafe {
            self.opened()
                .raw
                .cmd_set_viewport(self.commands, 0, &[viewport]);
        }
    }

    fn show(&self, picture: vk::DescriptorSet) {
        unsafe {
            self.opened().raw.cmd_bind_descriptor_sets(
                self.commands,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipelines.layout,
                1,
                &[picture],
                &[],
            );
        }
    }

    fn constants(&self, correction: &Correction, cut: &Cut, (table_at, glass_at): (usize, usize)) {
        let raw = &self.opened().raw;

        unsafe {
            raw.cmd_bind_descriptor_sets(
                self.commands,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipelines.layout,
                0,
                &[self.set],
                &[],
            );
            raw.cmd_push_constants(
                self.commands,
                self.pipelines.layout,
                SEEN_BY_BOTH,
                0,
                Look::new(
                    self.light.extent,
                    correction,
                    cut,
                    self.onto.turn,
                    (table_at, glass_at),
                )
                .bytes(),
            );
        }
    }

    fn turn(&self, turns: &[Change]) {
        Change::record(turns, &self.opened().raw, self.commands);
    }

    fn pass(
        &self,
        (onto, area): (vk::ImageView, Rect),
        begins: vk::AttachmentLoadOp,
        alpha: f32,
        draws: impl FnOnce(),
    ) {
        let black = vk::ClearValue {
            color: vk::ClearColorValue {
                float32: [0.0, 0.0, 0.0, alpha],
            },
        };

        let raw = &self.opened().raw;
        let attached = [vk::RenderingAttachmentInfo::default()
            .image_view(onto)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(begins)
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(black)];
        let asked = vk::RenderingInfo::default()
            .render_area(scissor_of(area))
            .layer_count(1)
            .color_attachments(&attached);

        unsafe { raw.cmd_begin_rendering(self.commands, &asked) };
        draws();
        unsafe { raw.cmd_end_rendering(self.commands) };
    }

    fn stroke(&self, strokes: &[Stroke<'_>], prints: &[Print], area: Rect, sight: Sight) {
        let mut at = 0;
        let mut next = 0;
        let mut shared = Shared::default();

        self.keep_within(sight.of(area));

        for alike in strokes.chunk_by(Stroke::is_laid_with) {
            if let Stroke::Within(within) = alike[0] {
                let within = within.map_or(Some(area), |[x, y, width, height]| {
                    Rect::new(x, y, width, height).shared_with(&area)
                });

                self.keep_within(within.map_or_else(Rect::default, |within| sight.of(within)));
            }

            if !alike[0].is_drawn() {
                continue;
            }

            let first = at;
            let blur = shared.next(&alike[0]);
            let blurred =
                matches!(alike[0], Stroke::Blurred(_)).then(|| self.blurs[blur].halves[0].set);

            at += alike.len();

            let is_seen = |print: &Print| print.lies().meets(&area);
            let mut runs = prints[first..at]
                .chunk_by(|one, other| is_seen(one) == is_seen(other))
                .scan(&mut next, |next, run| {
                    let from = **next;

                    **next += run.iter().map(Print::count).sum::<usize>();
                    Some((from..**next, is_seen(&run[0])))
                })
                .filter_map(|(run, is_seen)| is_seen.then_some(run))
                .peekable();

            if runs.peek().is_none() {
                continue;
            }

            if let Some(picture) = blurred.or_else(|| Some(alike[0].texture()?.set)) {
                self.show(picture);
            }

            let pipeline = match alike[0] {
                Stroke::Quad(_) | Stroke::Within(_) | Stroke::Round(_) => self.pipelines.quads,
                Stroke::Picture {
                    colours: Some(_), ..
                } => self.pipelines.told_picture,
                Stroke::Blurred(_) => self.pipelines.panes,
                Stroke::Picture { .. } => self.pipelines.picture,
                Stroke::Yuv { .. } => self.pipelines.yuv,
                Stroke::Letter { .. } | Stroke::Text { .. } => self.pipelines.letters,
            };

            for run in runs {
                self.fill(pipeline, 6, run.start as u32..run.end as u32);
            }
        }
    }

    fn keep_within(&self, area: Rect) {
        unsafe {
            self.opened()
                .raw
                .cmd_set_scissor(self.commands, 0, &[scissor_of(area)]);
        }
    }

    fn fill(&self, pipeline: vk::Pipeline, vertices: u32, instances: Range<u32>) {
        let raw = &self.opened().raw;

        unsafe {
            raw.cmd_bind_pipeline(self.commands, vk::PipelineBindPoint::GRAPHICS, pipeline);
            raw.cmd_draw(
                self.commands,
                vertices,
                instances.end - instances.start,
                0,
                instances.start,
            );
        }
    }

    fn submit_and_export(&mut self) -> VkResult<Option<OwnedFd>> {
        let pipelines = Rc::clone(&self.pipelines);
        let opened = &pipelines.opened;
        let Some(done) = opened.made_to_tell()? else {
            self.submit(&[])?;
            return Ok(None);
        };
        let last = std::mem::replace(&mut self.done, done);

        unsafe { opened.raw.destroy_semaphore(last, None) };

        let signalled = [vk::SemaphoreSubmitInfo::default()
            .semaphore(done)
            .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];

        self.submit(&signalled)?;
        opened.told_by(done)
    }

    fn submit(&mut self, signalled: &[vk::SemaphoreSubmitInfo<'_>]) -> VkResult<()> {
        let raw = &self.opened().raw;
        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(self.commands)];
        let asked = [vk::SubmitInfo2::default()
            .command_buffer_infos(&commands)
            .signal_semaphore_infos(signalled)];

        unsafe {
            raw.end_command_buffer(self.commands)?;
            raw.reset_fences(slice::from_ref(&self.finished))?;
            raw.queue_submit2(self.opened().queue, &asked, self.finished)?;
        }

        self.is_drawing = true;
        Ok(())
    }

    fn send_back(&self, image: vk::Image, into: vk::Buffer) {
        let whole = vk::BufferImageCopy::default()
            .image_extent(self.extent.into())
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            });

        unsafe {
            self.opened().raw.cmd_copy_image_to_buffer(
                self.commands,
                image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                into,
                &[whole],
            );
        }

        waits(
            &self.opened().raw,
            self.commands,
            (
                vk::PipelineStageFlags2::COPY,
                vk::AccessFlags2::TRANSFER_WRITE,
            ),
            (vk::PipelineStageFlags2::HOST, vk::AccessFlags2::HOST_READ),
        );
    }

    fn copy(&mut self, place: Place, into: &Mapped) -> VkResult<()> {
        let Sheets::Shown { images, .. } = &self.sheets else {
            unreachable!();
        };
        let opened = self.opened();
        let image = images[place as usize].raw;
        let shown = (
            vk::ImageLayout::GENERAL,
            vk::PipelineStageFlags2::NONE,
            vk::AccessFlags2::NONE,
            opened.family_of_the_others(),
        );
        let read = (
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags2::COPY,
            vk::AccessFlags2::TRANSFER_READ,
            opened.family,
        );

        self.begin()?;
        self.turn(&[Change {
            image,
            from: shown,
            to: read,
        }]);

        self.send_back(image, into.raw);
        self.turn(&[Change {
            image,
            from: read,
            to: shown,
        }]);
        self.submit(&[])
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        let _ = self.wait();

        let raw = &self.pipelines.opened.raw;

        unsafe {
            raw.destroy_semaphore(self.done, None);
            raw.destroy_fence(self.finished, None);
            raw.destroy_descriptor_pool(self.sets, None);
            raw.destroy_command_pool(self.pool, None);
        }
    }
}

fn whole_of(extent: vk::Extent2D) -> Rect {
    let side = |length| i32::try_from(length).unwrap_or(i32::MAX);

    Rect::new(0, 0, side(extent.width), side(extent.height))
}

fn scissor_of(area: Rect) -> vk::Rect2D {
    vk::Rect2D {
        offset: vk::Offset2D {
            x: area.origin.x.max(0),
            y: area.origin.y.max(0),
        },
        extent: vk::Extent2D {
            width: area.size.width.max(0).unsigned_abs(),
            height: area.size.height.max(0).unsigned_abs(),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use vde_core::{DmaBuf, Size};

    use super::{BYTES_OF_A_PIXEL, Half, Onto, Painter, Paper, Sheets, Stroke};
    use crate::{
        Correction, Curve, Cut, Depth, Device, Error, Instance, Kind, LightKept, Pipelines,
        Priority, Quad, Texture, device::extent_of, memory::Image,
    };

    const SIZE: Size = Size {
        width: 64,
        height: 32,
    };
    const AS_IT_IS: Correction = Correction {
        light: LightKept::InTheWorkingSpace,
        rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        curve: Curve::Gamma(1.0),
        glass: None,
    };

    const WHOLE: Cut = Cut {
        window: [0.0; 4],
        corner: 0.0,
        is_see_through: false,
    };

    const fn woken_last(kind: Kind) -> u8 {
        match kind {
            Kind::Integrated => 0,
            Kind::Virtual => 1,
            Kind::Other => 2,
            Kind::Discrete => 3,
            Kind::Software => 4,
        }
    }

    fn device() -> Device {
        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();
        let able = adapters
            .iter()
            .filter(|adapter| adapter.can_draw_the_desktop())
            .min_by_key(|adapter| woken_last(adapter.kind))
            .unwrap();

        instance.device(able, Priority::Ordinary).unwrap()
    }

    fn device_to_draw() -> Device {
        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();
        let able = adapters
            .iter()
            .filter(|adapter| adapter.can_draw())
            .min_by_key(|adapter| (woken_last(adapter.kind), !adapter.can_draw_the_desktop()))
            .unwrap();

        instance.device_to_draw(able).unwrap()
    }

    fn painter(device: &Device) -> Painter {
        painter_with(device, &Pipelines::new(device).unwrap())
    }

    fn painter_with(device: &Device, pipelines: &Rc<Pipelines>) -> Painter {
        let modifiers = device.modifiers(SIZE, Depth::Eight).unwrap();

        Painter::new(pipelines, Onto::plain(SIZE), &modifiers).unwrap()
    }

    fn reader(device: &Device) -> Painter {
        reader_with(&Pipelines::new(device).unwrap())
    }

    fn reader_with(pipelines: &Rc<Pipelines>) -> Painter {
        Painter::to_read(pipelines, Onto::plain(SIZE)).unwrap()
    }

    fn shown_plainly(pipelines: &Rc<Pipelines>, images: usize) -> Painter {
        let onto = Onto::plain(SIZE);
        let extent = extent_of(SIZE).unwrap();

        let image = |_| Image::to_read(&pipelines.opened, extent, onto.depth).unwrap();

        let sheets = Sheets::showing((0..images.min(2)).map(image).collect());
        let mut painter = Painter::with_sheets(pipelines, onto, extent, sheets).unwrap();

        if images > 2 {
            painter.takes_a_third(image(2));
        }

        painter
    }

    fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 3] {
        let at = (y * SIZE.width as usize + x) * 4;

        [pixels[at + 2], pixels[at + 1], pixels[at]]
    }

    fn quad(area: [f32; 4], colour: [f32; 4], corner: f32) -> Stroke<'static> {
        Stroke::Quad(Quad {
            area,
            colour,
            corner,
            ..Quad::default()
        })
    }

    fn texture(pipelines: &Rc<Pipelines>, has_alpha: bool, pixel: [u8; 4]) -> Rc<Texture> {
        const SIDE: Size = Size {
            width: 4,
            height: 4,
        };
        const STRIDE: u32 = 20;

        let texture = Texture::new(pipelines, SIDE, has_alpha).unwrap();

        texture
            .fill(STRIDE, |bytes| {
                for row in bytes.as_chunks_mut::<{ STRIDE as usize }>().0 {
                    row.fill(0x77);
                    row[..16].copy_from_slice(&pixel.repeat(4));
                }

                Ok(())
            })
            .unwrap();
        Rc::new(texture)
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn an_image_is_exported_in_a_layout_that_was_asked_for() {
        let device = device();
        let modifiers = device.modifiers(SIZE, Depth::Eight).unwrap();
        let painter = painter(&device);

        let exported = painter.exported(Half::First).unwrap();

        assert!(modifiers.contains(&exported.modifier));
        assert_eq!(exported.format, DmaBuf::XRGB8888);
        assert_eq!(exported.size, SIZE);
        assert!(exported.planes[0].stride >= 64 * 4);
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_painter_without_a_layout_or_a_size_is_refused() {
        let device = device();
        let pipelines = Pipelines::new(&device).unwrap();
        let flat = Size { height: 0, ..SIZE };

        assert!(matches!(
            Painter::new(&pipelines, Onto::plain(SIZE), &[]),
            Err(Error::NoCommonLayout)
        ));
        assert!(matches!(
            Painter::new(&pipelines, Onto::plain(flat), &[DmaBuf::LINEAR]),
            Err(Error::NoSuchSize { height: 0, .. })
        ));
        assert!(matches!(
            device.modifiers(flat, Depth::Eight),
            Err(Error::NoSuchSize { .. })
        ));
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_painter_for_papers_and_one_that_reads_draw_the_same_pixels_as_a_screen() {
        let device = device();
        let pipelines = Pipelines::new(&device).unwrap();

        let mut screen = painter_with(&device, &pipelines);
        let mut reading = reader_with(&pipelines);
        let mut on_papers = Painter::onto_papers(&pipelines, Onto::plain(SIZE)).unwrap();

        assert_eq!(screen.owned_images(), 2);
        assert_eq!(reading.owned_images(), 1);
        assert_eq!(on_papers.owned_images(), 0);

        let mut holder = painter_with(&device, &pipelines);

        holder.paint(&[], &AS_IT_IS, &WHOLE, Half::First).unwrap();
        holder.pixels().unwrap();

        let memory = holder.exported(Half::First).unwrap();
        let paper = Paper::over(&pipelines, &memory).unwrap();

        assert!(matches!(
            screen.paint_to_read(&[], &AS_IT_IS, &WHOLE),
            Err(Error::NotReading)
        ));
        assert!(matches!(
            screen.paint_onto(&[], &AS_IT_IS, &WHOLE, &paper),
            Err(Error::NotOntoPapers)
        ));
        assert!(matches!(screen.read(), Err(Error::NotReading)));
        assert!(matches!(
            reading.paint_onto(&[], &AS_IT_IS, &WHOLE, &paper),
            Err(Error::NotOntoPapers)
        ));

        let strokes = [
            quad([0.0, 0.0, 32.0, 32.0], [1.0, 0.25, 0.0, 1.0], 0.0),
            quad([8.0, 4.0, 40.0, 24.0], [0.0, 0.5, 1.0, 0.5], 6.0),
        ];

        screen
            .paint(&strokes, &AS_IT_IS, &WHOLE, Half::First)
            .unwrap();
        on_papers
            .paint_onto(&strokes, &AS_IT_IS, &WHOLE, &paper)
            .unwrap();
        reading.paint_to_read(&strokes, &AS_IT_IS, &WHOLE).unwrap();

        drop(on_papers);

        let shown = screen.pixels().unwrap().unwrap();
        let read = reading.read().unwrap().unwrap().to_vec();
        let onto_paper = holder.pixels().unwrap().unwrap();

        assert_eq!(read, shown);
        assert_eq!(onto_paper, shown);
    }

    mod drawn {
        use std::{io, os::fd::OwnedFd, rc::Rc};

        use rustix::fs::{MemfdFlags, memfd_create};
        use vde_core::{DmaBuf, PlaneLayout, Point, Rect, Seen, Size, Turn, Turned};

        use super::{
            AS_IT_IS, BYTES_OF_A_PIXEL, SIZE, WHOLE, device_to_draw, pixel, quad, reader,
            reader_with, shown_plainly, texture,
        };
        use crate::{
            Adapter, Content, Correction, Cut, Depth, Error, Glass, Half, Instance, Letter, Onto,
            Paint, Painter, Pane, Paper, Pipelines, Place, Priority, Quad, Round, Spoiled, Stored,
            Stroke, Text, Texture, Worn, Yuv,
        };

        fn made(area: [f32; 4], corner: f32, paint: Paint) -> Stroke<'static> {
            Stroke::Quad(Quad {
                area,
                colour: [1.0; 4],
                corner,
                paint,
            })
        }

        fn dummy_dmabuf() -> DmaBuf {
            let memory: OwnedFd = memfd_create("dummy", MemfdFlags::CLOEXEC).unwrap();

            DmaBuf {
                memory,
                memory_of_colour: None,
                size: SIZE,
                format: DmaBuf::XRGB8888,
                modifier: DmaBuf::LINEAR,
                planes: vec![PlaneLayout {
                    offset: 0,
                    stride: SIZE.width as u32 * 4,
                }],
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_painter_for_papers_owns_no_half_and_one_that_reads_owns_one() {
            let instance = Instance::open().unwrap();
            let adapters = instance.adapters().unwrap();

            for adapter in &adapters {
                if !adapter.can_draw_the_desktop() && adapter.can_draw() {
                    assert!(matches!(
                        instance.device(adapter, Priority::Ordinary),
                        Err(Error::CannotShare { name }) if name == adapter.name
                    ));
                }
            }

            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();
            let flat = Size { height: 0, ..SIZE };
            let dmabuf = dummy_dmabuf();

            assert!(matches!(
                device.modifiers(SIZE, Depth::Eight),
                Err(Error::NotOpenedToShare)
            ));
            assert!(matches!(
                device.lent(SIZE, Depth::Eight, &[DmaBuf::LINEAR]),
                Err(Error::NotOpenedToShare)
            ));
            assert!(device.layouts().is_empty());
            assert!(device.layouts_to_draw_on().is_empty());
            assert!(matches!(
                Painter::new(&pipelines, Onto::plain(SIZE), &[DmaBuf::LINEAR]),
                Err(Error::NotOpenedToShare)
            ));
            assert!(matches!(
                Texture::over(&pipelines, &dmabuf),
                Err(Error::NotOpenedToShare)
            ));
            assert!(matches!(
                Paper::over(&pipelines, &dmabuf),
                Err(Error::NotOpenedToShare)
            ));

            assert!(matches!(
                Painter::to_read(&pipelines, Onto::plain(flat)),
                Err(Error::NoSuchSize { height: 0, .. })
            ));
            assert!(matches!(
                Painter::onto_papers(&pipelines, Onto::plain(flat)),
                Err(Error::NoSuchSize { height: 0, .. })
            ));

            let mut on_papers = Painter::onto_papers(&pipelines, Onto::plain(SIZE)).unwrap();
            let mut reading = Painter::to_read(&pipelines, Onto::plain(SIZE)).unwrap();

            assert_eq!(on_papers.owned_images(), 0);
            assert_eq!(reading.owned_images(), 1);

            assert!(matches!(
                on_papers.exported(Half::First),
                Err(Error::NoHalves)
            ));
            assert!(matches!(
                on_papers.paint(&[], &AS_IT_IS, &WHOLE, Half::First),
                Err(Error::NoHalves)
            ));
            assert!(matches!(
                on_papers.paint_to_read(&[], &AS_IT_IS, &WHOLE),
                Err(Error::NotReading)
            ));
            assert!(matches!(on_papers.read(), Err(Error::NotReading)));
            assert!(matches!(on_papers.pixels(), Err(Error::NoHalves)));

            assert!(matches!(
                reading.exported(Half::First),
                Err(Error::NoHalves)
            ));
            assert!(matches!(
                reading.paint(&[], &AS_IT_IS, &WHOLE, Half::First),
                Err(Error::NoHalves)
            ));
            assert!(matches!(reading.pixels(), Err(Error::NoHalves)));
            assert_eq!(reading.read().unwrap(), None);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_picture_in_yuv_is_drawn_from_its_two_planes_and_no_other_way() {
            let pipelines = Pipelines::new(&device_to_draw()).unwrap();
            let mut painter = reader_with(&pipelines);

            let plain = texture(&pipelines, false, [30, 120, 220, 255]);
            let in_yuv = Texture::in_yuv(
                &pipelines,
                Size {
                    width: 2,
                    height: 2,
                },
                DmaBuf::NV12,
                [&[128; 4], &[128; 2]],
            );
            let in_yuv = Rc::new(in_yuv.unwrap());

            let area = [0.0, 0.0, 16.0, 16.0];
            let as_rgb = |texture| Stroke::Picture {
                area,
                seen: Seen::WHOLE,
                opacity: 1.0,
                stored: Stored::AS_USUAL,
                colours: None,
                texture,
                content: None,
            };
            let as_yuv = |texture| Stroke::Yuv {
                area,
                seen: Seen::WHOLE,
                opacity: 1.0,
                written: Yuv {
                    rows: [[1.0, 0.0, 0.0]; 3],
                    lifted: [0.0; 3],
                    colour_moved: [0.0; 2],
                },
                colours: None,
                texture,
                content: None,
            };

            for wrong in [as_rgb(&in_yuv), as_yuv(&plain)] {
                assert!(matches!(
                    painter.paint_to_read(&[wrong], &AS_IT_IS, &WHOLE),
                    Err(Error::OtherPlanes)
                ));
            }

            for right in [as_rgb(&plain), as_yuv(&in_yuv)] {
                painter.paint_to_read(&[right], &AS_IT_IS, &WHOLE).unwrap();
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn planes_that_cannot_be_those_of_yuv_are_refused_before_they_are_taken_in() {
            let pipelines = Pipelines::new(&device_to_draw()).unwrap();
            let plane = PlaneLayout {
                offset: 0,
                stride: 64,
            };
            let taken_in = |size, planes| {
                Texture::over(
                    &pipelines,
                    &DmaBuf {
                        size,
                        format: DmaBuf::NV12,
                        planes,
                        ..dummy_dmabuf()
                    },
                )
            };
            let odd = Size { width: 63, ..SIZE };

            for count in [0, 1, 3] {
                assert!(matches!(
                    taken_in(SIZE, vec![plane; count]),
                    Err(Error::Planes { found }) if found == count
                ));
            }

            assert!(matches!(
                taken_in(odd, vec![plane; 2]),
                Err(Error::OddSize { width: 63, .. })
            ));
            assert!(matches!(
                taken_in(SIZE, vec![plane; 2]),
                Err(Error::NotOpenedToShare)
            ));
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn dropping_a_painter_while_another_draws_leaves_both_pictures_right() {
            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();
            let shared = texture(&pipelines, false, [30, 120, 220, 255]);
            let picture = |x| Stroke::Picture {
                area: [x, 4.0, 16.0, 16.0],
                seen: Seen::WHOLE,
                opacity: 1.0,
                stored: Stored::AS_USUAL,
                colours: None,
                texture: &shared,
                content: None,
            };
            let heavy = [
                quad([0.0, 0.0, 64.0, 32.0], [1.0, 0.0, 0.0, 1.0], 0.0),
                picture(8.0),
                Stroke::Blurred(Pane {
                    area: [0.0, 0.0, 64.0, 32.0],
                    around: [0.0, 0.0, 64.0, 32.0],
                    shape: 0,
                    spread: 8.0,
                    grain: 0.0,
                    opacity: 1.0,
                }),
            ];
            let first_strokes = [
                quad([0.0, 0.0, 64.0, 32.0], [0.0, 1.0, 0.0, 1.0], 0.0),
                picture(4.0),
            ];
            let second_strokes = [
                quad([0.0, 0.0, 64.0, 32.0], [0.0, 0.0, 1.0, 1.0], 0.0),
                picture(24.0),
            ];

            let mut reference = reader_with(&pipelines);

            reference
                .paint_to_read(&first_strokes, &AS_IT_IS, &WHOLE)
                .unwrap();

            let wanted_first = reference.read().unwrap().unwrap().to_vec();

            reference
                .paint_to_read(&second_strokes, &AS_IT_IS, &WHOLE)
                .unwrap();

            let wanted_second = reference.read().unwrap().unwrap().to_vec();

            drop(reference);

            let mut grown = Vec::with_capacity(515);

            grown.push(quad([0.0, 0.0, 64.0, 32.0], [1.0, 0.0, 0.0, 1.0], 0.0));
            grown.push(picture(8.0));
            grown.push(Stroke::Blurred(Pane {
                area: [0.0, 0.0, 64.0, 32.0],
                around: [0.0, 0.0, 64.0, 32.0],
                shape: 0,
                spread: 8.0,
                grain: 0.0,
                opacity: 1.0,
            }));
            grown.extend((0..512).map(|at| {
                quad(
                    [(at % 64) as f32, ((at / 64) % 32) as f32, 1.0, 1.0],
                    [0.5, 0.25, 0.75, 0.25],
                    0.0,
                )
            }));

            for _ in 0..8 {
                let mut first = reader_with(&pipelines);
                let mut dropped = reader_with(&pipelines);
                let mut second = reader_with(&pipelines);
                let unused = reader_with(&pipelines);

                dropped.paint_to_read(&heavy, &AS_IT_IS, &WHOLE).unwrap();
                first
                    .paint_to_read(&first_strokes, &AS_IT_IS, &WHOLE)
                    .unwrap();

                let done = dropped.paint_to_read(&grown, &AS_IT_IS, &WHOLE).unwrap();

                second
                    .paint_to_read(&second_strokes, &AS_IT_IS, &WHOLE)
                    .unwrap();

                drop(dropped);
                drop(done);
                drop(unused);

                assert_eq!(first.read().unwrap().unwrap(), wanted_first.as_slice());
                assert_eq!(second.read().unwrap().unwrap(), wanted_second.as_slice());
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn quads_are_laid_over_each_other_in_light_with_their_corners_cut() {
            let mut painter = reader(&device_to_draw());

            assert_eq!(painter.read().unwrap(), None);

            painter
                .paint_to_read(
                    &[
                        quad([0.0, 0.0, 32.0, 32.0], [1.0, 0.0, 0.0, 1.0], 0.0),
                        quad([0.0, 0.0, 32.0, 32.0], [0.0, 0.0, 1.0, 0.5], 8.0),
                    ],
                    &AS_IT_IS,
                    &WHOLE,
                )
                .unwrap();

            let pixels = painter.read().unwrap().unwrap();

            assert_eq!(pixel(pixels, 0, 0), [255, 0, 0]);
            assert_eq!(pixel(pixels, 63, 31), [0, 0, 0]);

            let [red, green, blue] = pixel(pixels, 16, 16);

            assert!(red.abs_diff(128) <= 1 && green == 0 && blue.abs_diff(128) <= 1);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_colour_between_two_levels_is_made_of_both_and_a_whole_level_stays_as_it_is() {
            let mut painter = reader(&device_to_draw());

            let mut shown = |level: f32| -> Vec<u8> {
                let light = level / 255.0;
                let flat = quad([0.0, 0.0, 64.0, 32.0], [light, light, light, 1.0], 0.0);

                painter.paint_to_read(&[flat], &AS_IT_IS, &WHOLE).unwrap();

                let pixels = painter.read().unwrap().unwrap();

                (0..32)
                    .flat_map(|y| (0..64).map(move |x| (x, y)))
                    .map(|(x, y)| pixel(pixels, x, y)[0])
                    .collect()
            };

            for level in [0_u8, 1, 10, 100, 254, 255] {
                assert!(shown(f32::from(level)).iter().all(|seen| *seen == level));
            }

            for (level, share) in [(10.5, 0.5), (20.35, 0.29), (20.65, 0.71)] {
                let seen = shown(level);
                let higher = seen.iter().filter(|seen| f32::from(**seen) > level);

                let of_all = higher.count() as f32 / seen.len() as f32;

                assert!(
                    seen.iter()
                        .all(|seen| (f32::from(*seen) - level).abs() < 1.0)
                );
                assert!((of_all - share).abs() < 0.05, "{level}: {of_all}");
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn what_lies_behind_is_blurred_within_its_area_and_made_anew_only_when_it_changed() {
            let mut painter = reader(&device_to_draw());
            let white = |width| quad([0.0, 0.0, width, 32.0], [1.0; 4], 0.0);
            let blurred = Stroke::Blurred(Pane {
                area: [0.0, 8.0, 64.0, 16.0],
                around: [0.0, 8.0, 64.0, 16.0],
                shape: 0,
                spread: 4.0,
                grain: 0.0,
                opacity: 1.0,
            });
            let above = |x| quad([x, 14.0, 2.0, 2.0], [0.0, 0.0, 1.0, 1.0], 0.0);
            let mut paint = |strokes: &[Stroke<'_>]| {
                painter.paint_to_read(strokes, &AS_IT_IS, &WHOLE).unwrap();

                (
                    painter.changed().to_vec(),
                    painter.read().unwrap().unwrap().to_vec(),
                )
            };

            let (_, pixels) = paint(&[white(32.0), blurred, above(4.0)]);
            let across: Vec<u8> = (0..64).map(|x| pixel(&pixels, x, 20)[0]).collect();

            assert_eq!(pixel(&pixels, 31, 4), [255; 3]);
            assert_eq!(pixel(&pixels, 32, 4), [0; 3]);
            assert_eq!(pixel(&pixels, 4, 14), [0, 0, 255]);
            assert!(
                across.is_sorted_by(|one, other| one.saturating_add(1) >= *other),
                "{across:?}"
            );
            assert!(across[0] > 250 && across[63] < 5, "{across:?}");
            assert!((110..146).contains(&across[32]), "{across:?}");
            assert!(across[26] < 245 && across[38] > 10, "{across:?}");

            let (changed, again) = paint(&[white(32.0), blurred, above(40.0)]);

            assert_eq!(changed, [Rect::new(4, 14, 2, 2), Rect::new(40, 14, 2, 2)]);
            assert_eq!(pixel(&again, 4, 14), pixel(&pixels, 4, 20));
            assert_eq!(pixel(&again, 40, 14), [0, 0, 255]);

            let (changed, moved) = paint(&[white(48.0), blurred, above(40.0)]);
            let middle = pixel(&moved, 48, 20)[0];

            assert!((110..146).contains(&middle), "{middle}");
            assert_eq!(changed.len(), 1);
            assert_eq!(pixel(&moved, 60, 28), [0; 3]);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_blur_is_made_anew_for_a_change_it_does_not_show_yet() {
            let device = device_to_draw();
            let strokes = |colour, shown_tall| {
                [
                    quad([0.0, 28.0, 64.0, 4.0], colour, 0.0),
                    Stroke::Within(Some([0, 8, 64, shown_tall])),
                    Stroke::Blurred(Pane {
                        area: [0.0, 8.0, 64.0, 16.0],
                        around: [0.0, 8.0, 64.0, 16.0],
                        shape: 0,
                        spread: 4.0,
                        grain: 0.0,
                        opacity: 1.0,
                    }),
                ]
            };
            let paint = |painter: &mut Painter, strokes: &[Stroke<'_>]| {
                painter.paint_to_read(strokes, &AS_IT_IS, &WHOLE).unwrap();
                painter.read().unwrap().unwrap().to_vec()
            };
            let mut kept = reader(&device);
            let mut anew = reader(&device);

            paint(&mut kept, &strokes([1.0; 4], 1));
            paint(&mut kept, &strokes([0.0, 0.0, 0.0, 1.0], 1));

            let shown_later = strokes([0.0, 0.0, 0.0, 1.0], 16);

            assert_eq!(
                paint(&mut kept, &shown_later),
                paint(&mut anew, &shown_later)
            );
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn more_quads_than_there_was_room_for_are_all_drawn() {
            let mut painter = reader(&device_to_draw());
            let columns: Vec<Stroke<'_>> = (0..SIZE.width * SIZE.height)
                .map(|at| {
                    let (x, y) = (at % SIZE.width, at / SIZE.width);

                    quad([x as f32, y as f32, 1.0, 1.0], [1.0; 4], 0.0)
                })
                .collect();

            painter
                .paint_to_read(&columns[..1], &AS_IT_IS, &WHOLE)
                .unwrap();
            painter.paint_to_read(&columns, &AS_IT_IS, &WHOLE).unwrap();

            let pixels = painter.read().unwrap().unwrap();

            assert!(pixels.iter().all(|value| *value == u8::MAX));
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn an_adapter_that_is_gone_is_an_error_naming_it() {
            let instance = Instance::open().unwrap();
            let gone = Adapter {
                uuid: [0xff; 16],
                ..instance.adapters().unwrap().swap_remove(0)
            };

            assert!(matches!(
                instance.device(&gone, Priority::Ordinary),
                Err(Error::DeviceGone { name }) if name == gone.name
            ));
            assert!(matches!(
                instance.device_to_draw(&gone),
                Err(Error::DeviceGone { name }) if name == gone.name
            ));
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_picture_covers_what_is_below_it_as_far_as_its_alpha_goes() {
            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();

            let mut painter = reader_with(&pipelines);
            let solid = texture(&pipelines, false, [255, 255, 255, 0]);
            let clear = texture(&pipelines, true, [0, 0, 0, 0]);
            let half = texture(&pipelines, true, [128, 128, 128, 128]);
            let picture = |x, texture| Stroke::Picture {
                area: [x, 8.0, 4.0, 4.0],
                seen: Seen::WHOLE,
                opacity: 1.0,
                stored: Stored::AS_USUAL,
                colours: None,
                texture,
                content: None,
            };

            painter
                .paint_to_read(
                    &[
                        quad([0.0, 0.0, 64.0, 32.0], [0.0, 0.0, 0.0, 1.0], 0.0),
                        picture(8.0, &solid),
                        picture(16.0, &clear),
                        picture(24.0, &half),
                        quad([32.0, 8.0, 4.0, 4.0], [1.0; 4], 0.0),
                    ],
                    &AS_IT_IS,
                    &WHOLE,
                )
                .unwrap();

            let pixels = painter.read().unwrap().unwrap();

            assert_eq!(pixel(pixels, 7, 8), [0; 3]);
            assert_eq!(pixel(pixels, 8, 8), [255; 3]);
            assert_eq!(pixel(pixels, 11, 11), [255; 3]);
            assert_eq!(pixel(pixels, 12, 11), [0; 3]);
            assert_eq!(pixel(pixels, 17, 9), [0; 3]);
            assert!(pixel(pixels, 25, 9)[0].abs_diff(128) <= 1);
            assert_eq!(pixel(pixels, 33, 9), [255; 3]);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_picture_shrunk_far_shows_all_it_covers_and_not_only_some_of_its_dots() {
            const SIDE: Size = Size {
                width: 64,
                height: 64,
            };
            const ONE_IN: usize = 8;

            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();

            let mut painter = reader_with(&pipelines);
            let columns: Vec<u8> = (0..64)
                .flat_map(|at| [if at % ONE_IN == 0 { 255 } else { 0 }; 4])
                .collect();
            let shrunk = [false, true].map(|has_alpha| {
                let texture = Texture::new(&pipelines, SIDE, has_alpha).unwrap();

                texture
                    .fill(SIDE.width as u32 * 4, |bytes| {
                        bytes.copy_from_slice(&columns.repeat(SIDE.height as usize));
                        Ok(())
                    })
                    .unwrap();
                Rc::new(texture)
            });
            let picture = |x, texture| Stroke::Picture {
                area: [x, 0.0, 8.0, 8.0],
                seen: Seen::WHOLE,
                opacity: 1.0,
                stored: Stored::AS_USUAL,
                colours: None,
                texture,
                content: None,
            };

            painter
                .paint_to_read(
                    &[picture(0.0, &shrunk[0]), picture(16.0, &shrunk[1])],
                    &AS_IT_IS,
                    &WHOLE,
                )
                .unwrap();

            let pixels = painter.read().unwrap().unwrap();
            let shares: Vec<u8> = (0..8).map(|x| pixel(pixels, x, 4)[0]).collect();

            assert!(
                shares.iter().all(|share| share.abs_diff(32) <= 1),
                "{shares:?}"
            );
            assert!((16..24).all(|x| pixel(pixels, x, 4)[0] > 0));
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_part_of_a_picture_is_shown_turned_without_what_is_beside_it() {
            const SIDE: Size = Size {
                width: 4,
                height: 2,
            };
            const RED: [u8; 3] = [160, 18, 4];
            const GREEN: [u8; 3] = [84, 234, 22];
            const BLUE: [u8; 3] = [11, 3, 228];
            const WHITE: [u8; 3] = [255; 3];

            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();

            let mut painter = reader_with(&pipelines);
            let texture = Rc::new(Texture::new(&pipelines, SIDE, false).unwrap());
            let [red, green, blue, white] = [[0, 0, 255], [0, 255, 0], [255, 0, 0], [255; 3]]
                .map(|[blue, green, red]: [u8; 3]| [blue, green, red, 255]);

            texture
                .fill(16, |bytes| {
                    bytes.copy_from_slice(
                        &[red, red, green, green, blue, blue, white, white].concat(),
                    );
                    Ok(())
                })
                .unwrap();

            let seen = |turn, part| {
                Seen::part(
                    Turned {
                        is_mirrored: false,
                        turn,
                    },
                    part,
                )
            };
            let picture = |x, seen| Stroke::Picture {
                area: [x, 0.0, 16.0, 16.0],
                seen,
                opacity: 1.0,
                stored: Stored::AS_USUAL,
                colours: None,
                texture: &texture,
                content: None,
            };

            painter
                .paint_to_read(
                    &[
                        picture(0.0, seen(Turn::Upright, [0.5, 0.0, 0.5, 0.5])),
                        picture(16.0, seen(Turn::Quarter, [0.0, 0.0, 1.0, 1.0])),
                    ],
                    &AS_IT_IS,
                    &WHOLE,
                )
                .unwrap();

            let pixels = painter.read().unwrap().unwrap();
            let is = |x, y, wanted: [u8; 3]| {
                let found = pixel(pixels, x, y);

                assert!(
                    found
                        .iter()
                        .zip(wanted)
                        .all(|(found, wanted)| found.abs_diff(wanted) <= 1),
                    "{x} {y}: {found:?} is not {wanted:?}"
                );
            };

            for (x, y) in [(0, 0), (15, 0), (0, 15), (15, 15)] {
                is(x, y, GREEN);
            }

            is(17, 1, BLUE);
            is(30, 1, RED);
            is(17, 14, WHITE);
            is(30, 14, GREEN);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_picture_that_cannot_be_kept_read_or_drawn_is_refused() {
            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();
            let vast = Size {
                width: i32::MAX,
                height: 1,
            };
            let texture = Texture::new(&pipelines, SIZE, true).unwrap();
            let elsewhere =
                self::texture(&Pipelines::new(&device_to_draw()).unwrap(), true, [0; 4]);

            assert!(matches!(
                Texture::new(&pipelines, vast, true),
                Err(Error::TooLarge { .. })
            ));

            for stride in [SIZE.width as u32 * 4 - 4, SIZE.width as u32 * 4 + 1] {
                assert!(matches!(
                    texture.fill(stride, |_| Ok(())),
                    Err(Error::Stride { .. })
                ));
            }

            assert!(matches!(
                texture.fill(SIZE.width as u32 * 4, |_| Err(
                    io::ErrorKind::UnexpectedEof.into()
                )),
                Err(Error::Unreadable { .. })
            ));
            assert!(matches!(
                reader_with(&pipelines).paint_to_read(
                    &[Stroke::Picture {
                        area: [0.0; 4],
                        seen: Seen::WHOLE,
                        opacity: 1.0,
                        stored: Stored::AS_USUAL,
                        colours: None,
                        texture: &elsewhere,
                        content: None,
                    }],
                    &AS_IT_IS,
                    &WHOLE,
                ),
                Err(Error::ForeignPicture)
            ));
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn an_outline_is_hollow_and_a_light_is_brightest_in_its_middle() {
            let mut painter = reader(&device_to_draw());

            painter
                .paint_to_read(
                    &[
                        made([2.0, 2.0, 20.0, 20.0], 0.0, Paint::Edge { width: 2.0 }),
                        made(
                            [32.0, 0.0, 32.0, 8.0],
                            0.0,
                            Paint::Light {
                                middle: 16.0,
                                reach: 8.0,
                                shown: 0.0,
                                step: 0.0,
                            },
                        ),
                    ],
                    &AS_IT_IS,
                    &WHOLE,
                )
                .unwrap();

            let pixels = painter.read().unwrap().unwrap();
            let at = |x, y| pixel(pixels, x, y)[0];

            assert_eq!((at(3, 10), at(12, 3), at(12, 12)), (255, 255, 0));
            assert!(at(48, 4) > 250 && at(40, 4) < 120 && at(33, 4) < 20);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn what_is_kept_within_a_place_is_not_seen_past_it() {
            let mut painter = reader(&device_to_draw());
            let everywhere = || quad([0.0, 0.0, 64.0, 32.0], [1.0, 0.0, 0.0, 1.0], 0.0);

            painter
                .paint_to_read(
                    &[
                        Stroke::Within(Some([-4, 8, 14, 100])),
                        everywhere(),
                        Stroke::Within(None),
                        quad([40.0, 0.0, 4.0, 4.0], [0.0, 1.0, 0.0, 1.0], 0.0),
                    ],
                    &AS_IT_IS,
                    &WHOLE,
                )
                .unwrap();

            let pixels = painter.read().unwrap().unwrap();

            assert_eq!(pixel(pixels, 9, 31), [255, 0, 0]);
            assert_eq!(pixel(pixels, 10, 31), [0, 0, 0]);
            assert_eq!(pixel(pixels, 9, 7), [0, 0, 0]);
            assert_eq!(pixel(pixels, 41, 1), [0, 255, 0]);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_window_is_cut_round_with_its_shadow_around_it_and_nothing_past_that() {
            let mut painter = reader(&device_to_draw());
            let window = [16.0, 8.0, 32.0, 16.0];

            painter
                .paint_to_read(
                    &[
                        Stroke::Quad(Quad {
                            area: [8.0, 0.0, 48.0, 32.0],
                            colour: [0.0, 0.0, 0.0, 0.5],
                            corner: 0.0,
                            paint: Paint::Shade {
                                reach: 8.0,
                                corner: 6.0,
                                is_of_the_window: true,
                            },
                        }),
                        quad([0.0, 0.0, 64.0, 32.0], [1.0, 1.0, 1.0, 0.5], 0.0),
                    ],
                    &AS_IT_IS,
                    &Cut {
                        window,
                        corner: 6.0,
                        is_see_through: true,
                    },
                )
                .unwrap();

            let pixels = painter.read().unwrap().unwrap();
            let at = |x: usize, y: usize| {
                let at = (y * SIZE.width as usize + x) * 4;

                (pixels[at], pixels[at + 3])
            };
            let (light, alpha) = at(32, 16);
            let (in_shadow, shadow) = at(32, 6);

            assert!(light.abs_diff(128) <= 1 && alpha.abs_diff(128) <= 1);
            assert!(in_shadow == 0 && (20..128).contains(&shadow));
            assert_eq!(at(1, 1), (0, 0));
            assert!(at(16, 8).0 < 8);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn every_window_is_cut_round_by_itself_and_fades_with_all_that_is_in_it() {
            let mut painter = reader(&device_to_draw());
            let round = |x: f32, opacity: f32| {
                Stroke::Round(Some(Round {
                    window: [x, 8.0, 16.0, 16.0],
                    corner: 6.0,
                    opacity,
                }))
            };
            let shade = Stroke::Quad(Quad {
                area: [0.0, 0.0, 32.0, 32.0],
                colour: [1.0, 1.0, 1.0, 1.0],
                corner: 0.0,
                paint: Paint::Shade {
                    reach: 8.0,
                    corner: 6.0,
                    is_of_the_window: true,
                },
            });
            let whole = |colour| quad([0.0, 0.0, 64.0, 32.0], colour, 0.0);

            painter
                .paint_to_read(
                    &[
                        round(8.0, 1.0),
                        shade,
                        whole([1.0, 0.0, 0.0, 1.0]),
                        round(40.0, 0.0),
                        whole([0.0, 1.0, 0.0, 1.0]),
                        round(40.0, 1.0),
                        quad([0.0, 0.0, 64.0, 32.0], [0.0, 0.0, 1.0, 1.0], 0.0),
                        Stroke::Round(None),
                        quad([0.0, 0.0, 1.0, 1.0], [0.0, 1.0, 0.0, 1.0], 0.0),
                    ],
                    &AS_IT_IS,
                    &WHOLE,
                )
                .unwrap();

            let pixels = painter.read().unwrap().unwrap();
            let [red, green, blue] = pixel(pixels, 16, 6);

            assert_eq!(pixel(pixels, 16, 16), [255, 0, 0]);
            assert_eq!(pixel(pixels, 48, 16), [0, 0, 255]);
            assert_eq!(pixel(pixels, 40, 8), [0, 0, 0]);
            assert_eq!(pixel(pixels, 36, 16), [0, 0, 0]);
            assert_eq!(pixel(pixels, 0, 0), [0, 255, 0]);
            assert!(red > 20 && red == green && green == blue);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_screen_that_was_turned_is_given_its_picture_turned_back() {
            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();
            let mark = Rect::new(2, 5, 3, 1);

            for turn in [
                Turn::Upright,
                Turn::Quarter,
                Turn::Half,
                Turn::ThreeQuarters,
            ] {
                let onto = Onto {
                    turn,
                    ..Onto::plain(SIZE)
                };
                let mut painter = Painter::to_read(&pipelines, onto).unwrap();

                painter
                    .paint_to_read(
                        &[quad([2.0, 5.0, 3.0, 1.0], [1.0; 4], 0.0)],
                        &AS_IT_IS,
                        &WHOLE,
                    )
                    .unwrap();

                let pixels = painter.read().unwrap().unwrap();
                let place = turn.area(mark, turn.size(SIZE));

                for y in 0..SIZE.height {
                    for x in 0..SIZE.width {
                        let is_marked = place.holds(Point { x, y });

                        assert_eq!(
                            pixel(pixels, x as usize, y as usize)[0] == u8::MAX,
                            is_marked,
                            "{turn:?} {x} {y}"
                        );
                    }
                }
            }
        }

        struct Dice(u32);

        impl Dice {
            fn below(&mut self, most: u32) -> u32 {
                self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (self.0 >> 8) % most
            }

            fn share(&mut self) -> f32 {
                self.below(1000) as f32 / 1000.0
            }

            fn letters(&mut self, count: u32) -> Vec<Letter> {
                (0..count)
                    .map(|nth| {
                        let area = [
                            nth as f32 * 6.0 + self.below(2) as f32,
                            self.below(3) as f32,
                            self.below(8) as f32,
                            self.below(9) as f32,
                        ];
                        let colour = [self.share(), self.share(), self.share(), self.share()];

                        Letter::of(area, Seen::WHOLE, colour, self.share())
                    })
                    .collect()
            }

            fn texts(&mut self) -> Vec<Rc<Text>> {
                let letters = self.letters(9);

                (0..8)
                    .map(|_| {
                        let count = 1 + self.below(9);
                        let mut letters = letters[..count as usize].to_vec();
                        let at = self.below(count) as usize;

                        letters[at] = self.letters(1)[0];
                        Rc::new(Text::from(letters))
                    })
                    .collect()
            }

            fn text<'a>(&mut self, texts: &'a [Rc<Text>], sheet: &'a Rc<Texture>) -> Stroke<'a> {
                Stroke::Text {
                    text: &texts[self.below(texts.len() as u32) as usize],
                    at: [self.below(3) as i32 * 9 - 4, self.below(4) as i32 * 8 - 3],
                    worn: if self.below(2) == 0 {
                        Worn::AsWritten {
                            opacity: [1.0, 0.5][self.below(2) as usize],
                        }
                    } else {
                        Worn::Anew {
                            colour: [self.share(), 0.5, 0.1, 1.0],
                            behind: 0.3,
                        }
                    },
                    sheet,
                }
            }

            fn stroke<'a>(&mut self, texts: &'a [Rc<Text>], sheet: &'a Rc<Texture>) -> Stroke<'a> {
                if self.below(4) == 0 {
                    return self.text(texts, sheet);
                }

                let area = [
                    self.below(70) as f32 - 4.0 + self.share(),
                    self.below(36) as f32 - 2.0,
                    self.below(24) as f32,
                    self.below(20) as f32 + self.share(),
                ];

                match self.below(8) {
                    0 => Stroke::Within(Some([
                        self.below(40) as i32,
                        self.below(20) as i32 - 4,
                        self.below(50) as i32,
                        self.below(30) as i32,
                    ])),
                    1 => Stroke::Within(None),
                    2 => Stroke::Round(Some(Round {
                        window: area,
                        corner: 4.0,
                        opacity: self.share(),
                    })),
                    3 => Stroke::Round(None),
                    4 => made(area, 3.0, Paint::Edge { width: 1.0 }),
                    _ => quad(
                        area,
                        [self.share(), self.share(), self.share(), self.share()],
                        self.below(6) as f32,
                    ),
                }
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_glass_enlarges_what_lies_under_it_and_nothing_is_drawn_again_for_it() {
            const HALF: Correction = Correction {
                glass: Some(Glass {
                    enlarges: 4.0,
                    from: [8.0, 8.0],
                    within: None,
                    turns_light_to_dark: false,
                }),
                ..AS_IT_IS
            };

            let device = device_to_draw();
            let mut painter = reader(&device);
            let strokes = [quad([12.0, 10.0, 4.0, 4.0], [1.0, 1.0, 1.0, 1.0], 0.0)];

            painter.paint_to_read(&strokes, &AS_IT_IS, &WHOLE).unwrap();
            painter.paint_to_read(&strokes, &HALF, &WHOLE).unwrap();

            let pixels = painter.read().unwrap().unwrap();
            let lit = (0..SIZE.width as usize * SIZE.height as usize)
                .filter(|at| pixels[at * BYTES_OF_A_PIXEL] > 127)
                .count();

            assert_eq!(lit, 16 * 16);
            assert_eq!(pixel(pixels, 18, 10), [255; 3]);
            assert_eq!(pixel(pixels, 29, 21), [255; 3]);
            assert_eq!(pixel(pixels, 14, 8), [0; 3]);
            assert_eq!(pixel(pixels, 33, 8), [0; 3]);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_third_image_is_drawn_into_only_while_there_is_one_and_begins_whole() {
            let pipelines = Pipelines::new(&device_to_draw()).unwrap();
            let mut painter = shown_plainly(&pipelines, 3);
            let strokes = [quad([8.0, 8.0, 4.0, 4.0], [1.0; 4], 0.0)];

            let paint =
                |painter: &mut Painter, place| painter.paint(&strokes, &AS_IT_IS, &WHOLE, place);

            for place in [Place::First, Place::Second, Place::Third] {
                paint(&mut painter, place).unwrap();
            }

            let third = painter.pixels().unwrap().unwrap();

            assert_eq!(painter.owned_images(), 3);
            assert_eq!(pixel(&third, 9, 9), [255; 3]);

            painter.lets_go_of_the_third().unwrap();

            assert_eq!(painter.owned_images(), 2);
            assert_eq!(painter.pixels().unwrap(), None);
            assert!(matches!(
                paint(&mut painter, Place::Third),
                Err(Error::NoThird)
            ));

            paint(&mut painter, Place::Second).unwrap();

            assert!(painter.pixels().unwrap().unwrap() == third);
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn what_is_drawn_in_part_is_what_is_drawn_as_a_whole() {
            const ENLARGED: Correction = Correction {
                glass: Some(Glass {
                    enlarges: 2.5,
                    from: [7.0, 3.0],
                    within: None,
                    turns_light_to_dark: false,
                }),
                ..AS_IT_IS
            };
            const WARM: Correction = Correction {
                rows: [[1.0, 0.0, 0.0], [0.0, 0.8, 0.0], [0.0, 0.0, 0.5]],
                ..AS_IT_IS
            };
            const FRAMED: Cut = Cut {
                window: [4.0, 4.0, 50.0, 20.0],
                corner: 6.0,
                is_see_through: true,
            };
            const PLACES: [Place; 3] = [Place::First, Place::Second, Place::Third];

            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();
            let turned_to = [0, 1, 0, 1, 2, 0, 1, 2, 1, 0, 2];

            let mut kept = reader_with(&pipelines);
            let mut shown = [2, 3].map(|images| shown_plainly(&pipelines, images));
            let mut dice = Dice(7);

            let texts = dice.texts();
            let sheet = texture(&pipelines, true, [200, 120, 255, 180]);

            let mut strokes: Vec<Stroke<'_>> =
                (0..14).map(|_| dice.stroke(&texts, &sheet)).collect();
            let mut parts = 0;
            let mut before: Option<Vec<u8>> = None;

            for round in 0..160 {
                match dice.below(6) {
                    0 => {}

                    1 => strokes.insert(
                        dice.below(strokes.len() as u32 + 1) as usize,
                        dice.stroke(&texts, &sheet),
                    ),

                    2 if strokes.len() > 4 => {
                        strokes.remove(dice.below(strokes.len() as u32) as usize);
                    }

                    _ => {
                        let at = dice.below(strokes.len() as u32) as usize;

                        strokes[at] = dice.stroke(&texts, &sheet);
                    }
                }

                let correction = match round % 40 {
                    25..=30 => &ENLARGED,
                    31.. => &WARM,
                    _ => &AS_IT_IS,
                };
                let cut = if round % 50 > 40 { &FRAMED } else { &WHOLE };

                let mut anew = reader_with(&pipelines);

                kept.paint_to_read(&strokes, correction, cut).unwrap();
                anew.paint_to_read(&strokes, correction, cut).unwrap();
                parts += usize::from(
                    !kept
                        .changed()
                        .contains(&super::super::whole_of(kept.extent)),
                );

                let (found, wanted) = (
                    kept.read().unwrap().unwrap().to_vec(),
                    anew.read().unwrap().unwrap().to_vec(),
                );

                assert!(found == wanted, "round {round} is not the same");

                for (painter, images) in shown.iter_mut().zip([2, 3]) {
                    let place = PLACES[turned_to[round % turned_to.len()] % images];

                    painter.paint(&strokes, correction, cut, place).unwrap();

                    assert!(
                        painter.pixels().unwrap().unwrap() == wanted,
                        "round {round} is not the same in {place:?} of {images}"
                    );
                }

                if let Some(before) = before.replace(found.clone()) {
                    let wide = kept.extent.width as usize;
                    let differs = |at: &usize| {
                        let bytes = at * BYTES_OF_A_PIXEL..(at + 1) * BYTES_OF_A_PIXEL;

                        before[bytes.clone()] != found[bytes]
                    };
                    let is_told = |at: usize| {
                        let (x, y) = ((at % wide) as i32, (at / wide) as i32);

                        kept.changed().iter().any(|area| {
                            (area.origin.x..area.origin.x + area.size.width).contains(&x)
                                && (area.origin.y..area.origin.y + area.size.height).contains(&y)
                        })
                    };

                    assert!(
                        (0..found.len() / BYTES_OF_A_PIXEL)
                            .filter(differs)
                            .all(is_told),
                        "round {round} changed more than it told"
                    );
                }
            }

            assert!(parts > 80, "{parts}");
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn only_the_rows_of_a_picture_that_changed_are_drawn_anew() {
            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();

            let mut painter = reader_with(&pipelines);
            let (before, after) = (
                texture(&pipelines, false, [255, 255, 255, 0]),
                texture(&pipelines, false, [0, 0, 255, 0]),
            );
            let content = Content {
                source: 1,
                version: 1,
                spoiled: Vec::new(),
            };
            let later = content.followed_by(
                2,
                Spoiled {
                    rows: 2..4,
                    columns: 0..4,
                },
            );
            let mut paint = |texture, content| {
                let picture = Stroke::Picture {
                    area: [0.0, 0.0, 4.0, 4.0],
                    seen: Seen::WHOLE,
                    opacity: 1.0,
                    stored: Stored::AS_USUAL,
                    colours: None,
                    texture,
                    content: Some(content),
                };

                painter
                    .paint_to_read(&[picture], &AS_IT_IS, &WHOLE)
                    .unwrap();
                (
                    painter.changed().to_vec(),
                    painter.read().unwrap().unwrap().to_vec(),
                )
            };

            paint(&before, &content);

            let (changed, pixels) = paint(&after, &later);

            assert_eq!(changed, [Rect::new(0, 1, 4, 3)]);
            assert_eq!(pixel(&pixels, 0, 0), [255; 3]);
            assert_ne!(pixel(&pixels, 0, 3), [255; 3]);

            let (changed, _) = paint(&after, &later);

            assert_eq!(changed, []);
        }

        fn f16_to_f32(bits: u16) -> f32 {
            let sign = u32::from(bits >> 15) << 31;
            let exponent = u32::from((bits >> 10) & 0x1f);
            let fraction = u32::from(bits & 0x3ff);

            match exponent {
                0 if fraction == 0 => f32::from_bits(sign),

                0 => {
                    let magnitude = fraction as f32 * 2.0_f32.powi(-24);

                    if sign != 0 { -magnitude } else { magnitude }
                }

                31 => f32::from_bits(sign | (0xff << 23) | (fraction << 13)),
                _ => f32::from_bits(sign | ((exponent + 112) << 23) | (fraction << 13)),
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn ten_bit_colours_dither_in_steps_of_a_thousand_and_twenty_three_and_half_floats_do_not() {
            let device = device_to_draw();
            let pipelines = Pipelines::new(&device).unwrap();

            let mut deep = Painter::to_read(
                &pipelines,
                Onto {
                    depth: Depth::Ten,
                    ..Onto::plain(SIZE)
                },
            )
            .unwrap();

            let mut shown_deep = |level: f32| -> Vec<u32> {
                let light = level / 1023.0;
                let flat = quad([0.0, 0.0, 64.0, 32.0], [light, light, light, 1.0], 0.0);

                deep.paint_to_read(&[flat], &AS_IT_IS, &WHOLE).unwrap();

                deep.read()
                    .unwrap()
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|bytes| (u32::from_le_bytes(*bytes) >> 20) & 0x3ff)
                    .collect()
            };

            for level in [0_u32, 1, 100, 200, 512, 1023] {
                let seen = shown_deep(level as f32);

                assert!(
                    seen.iter().all(|seen| *seen == level),
                    "{level}: {:?}",
                    &seen[..8]
                );
            }

            let half_step = shown_deep(10.5);
            let higher = half_step.iter().filter(|seen| **seen == 11).count();

            let share = higher as f32 / half_step.len() as f32;

            assert!(half_step.iter().all(|seen| (10..=11).contains(seen)));
            assert!((share - 0.5).abs() < 0.05, "{share}");

            let linear = Correction {
                light: crate::LightKept::InTheWorkingSpace,
                rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                curve: crate::Curve::Linear,
                glass: None,
            };
            let mut halves = Painter::to_read(
                &pipelines,
                Onto {
                    depth: Depth::Half,
                    ..Onto::plain(SIZE)
                },
            )
            .unwrap();
            let bright = quad([0.0, 0.0, 64.0, 32.0], [3.5, 0.125, 19.75, 1.0], 0.0);

            halves.paint_to_read(&[bright], &linear, &WHOLE).unwrap();

            let bytes = halves.read().unwrap().unwrap();

            assert_eq!(bytes.len(), SIZE.width as usize * SIZE.height as usize * 8);

            let first = *bytes.first_chunk::<8>().unwrap();

            assert!(bytes.as_chunks::<8>().0.iter().all(|pixel| *pixel == first));

            let channels =
                [0, 2, 4, 6].map(|at| f16_to_f32(u16::from_le_bytes([first[at], first[at + 1]])));

            assert!((channels[0] - 3.5).abs() < 1e-2, "{channels:?}");
            assert!((channels[1] - 0.125).abs() < 1e-3, "{channels:?}");
            assert!((channels[2] - 19.75).abs() < 0.05, "{channels:?}");
            assert!((channels[3] - 1.0).abs() < 1e-3, "{channels:?}");
        }
    }
}

use std::{
    ffi::CStr,
    io, mem,
    os::fd::{AsRawFd, BorrowedFd},
    rc::Rc,
};

use drm::control::{
    AtomicCommitFlags, Device as ControlDevice, atomic::AtomicModeReq, connector, crtc, plane,
};
use vde_color::Conversion;
use vde_core::{DmaBuf, Point, Rect, Size};

use crate::{
    card::{Connector, Mode},
    error::{Error, Result},
    glow::Glow,
    lending::Lease,
    node::{HEIGHT, NOTHING, Node, Properties},
    picture::{LaidAs, Picture},
    pipeline::{Chain, PIPELINE, Pipeline},
    written::Written,
};

const METADATA: &str = "HDR_OUTPUT_METADATA";
const SPACE: &str = "Colorspace";
const BROADCAST_RGB: &str = "Broadcast RGB";
const LINK: &str = "link-status";
const BEHIND_A_HUB: &str = "PATH";
const TEN_BITS: u64 = 10;
const BITS_OF_A_COLOUR: &str = "max bpc";
const TABLE: &str = "GAMMA_LUT";
const CHANGED: &str = "FB_DAMAGE_CLIPS";
const TIP_OF_THE_POINTER: [&str; 2] = ["HOTSPOT_X", "HOTSPOT_Y"];
const LIT: u64 = 1;
const WHOLE_LINK: u64 = 0;
const UPRIGHT: u64 = 1;
const WHOLLY_OPAQUE: u64 = 0xffff;
const FRACTION_BITS: u32 = 16;

#[derive(PartialEq, Eq)]
pub(crate) struct Route {
    pub connector: connector::Handle,
    pub crtc: crtc::Handle,
    pub plane: plane::Handle,
}

pub(crate) struct PointerPlane {
    pub plane: plane::Handle,
    pub told: Properties,
    pub size: Size,
    pub layouts: Option<Vec<u64>>,
}

pub(crate) struct RaisedPlane {
    pub plane: plane::Handle,
    pub told: Properties,
    pub height: Option<u64>,
    pub height_beneath: Option<u64>,
    pub height_of_the_pointer: Option<u64>,
    pub takes: Vec<(u32, u64)>,
    pub takes_modifiers: bool,
    pub chains: Vec<Chain>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Screen,
    Above,
}

#[derive(Clone, Copy)]
pub struct Laid<'a> {
    pub picture: &'a Picture,
    pub pipeline: Option<&'a Rc<Pipeline>>,
    pub ready: Option<BorrowedFd<'a>>,
    pub changed: &'a [Rect],
}

#[derive(Clone, Copy, Default)]
pub enum Pointing<'a> {
    #[default]
    AsBefore,
    Nowhere,
    At {
        laid: Laid<'a>,
        origin: Point,
        tip: Point,
    },
}

#[derive(Clone, Copy, Default)]
pub enum Raised<'a> {
    #[default]
    AsBefore,
    Nowhere,
    At {
        laid: Laid<'a>,
        area: Rect,
    },
}

#[derive(Clone, Copy, Default)]
pub struct Layers<'a> {
    pub whole: Option<Laid<'a>>,
    pub raised: Raised<'a>,
    pub pointing: Pointing<'a>,
}

pub(crate) struct Read {
    pub usually: Option<Vec<u64>>,
    pub deeply: Vec<u64>,
    pub as_they_are: Vec<(u32, u64)>,
    pub at_once: bool,
    pub dithers: bool,
    pub recolours_the_pointer: bool,
    pub chains: Vec<Chain>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColourRange {
    #[default]
    Automatic,
    Full,
    Limited,
}

impl ColourRange {
    pub const fn property_name(self) -> &'static CStr {
        match self {
            Self::Automatic => c"Automatic",
            Self::Full => c"Full",
            Self::Limited => c"Limited 16:235",
        }
    }
}

struct Bright {
    glow: Glow,
    metadata: u64,
    space: u64,
}

#[derive(Default)]
struct LaidAcross {
    laid_as: LaidAs,
    pipeline: Option<Rc<Pipeline>>,
}

pub struct Output {
    pub connector: Connector,
    pub modifiers: Vec<u64>,
    pub deep_modifiers: Vec<u64>,
    pub taken_as_they_are: Vec<(u32, u64)>,
    pub taken_above: Vec<(u32, u64)>,
    pub(crate) route: Route,
    of_connector: Properties,
    of_crtc: Properties,
    of_plane: Properties,
    size: (u16, u16),
    mode: u64,
    place: usize,
    takes_modifiers: bool,
    takes_flips_at_once: bool,
    is_lit: bool,
    across: LaidAcross,
    varies: Option<bool>,
    pointer: Option<PointerPlane>,
    pub(crate) above: Option<RaisedPlane>,
    has_one_raised: bool,
    is_the_raised_recoloured: bool,
    bright: Option<Bright>,
    bits_it_takes: Option<(u64, u64)>,
    is_deep: bool,
    dithers: bool,
    recolours_the_pointer: bool,
    chains: Vec<Chain>,
    range: Option<u64>,
    table: u64,
    has_new_table: bool,
    node: Rc<Node>,
}

impl Output {
    pub(crate) fn on(
        node: &Rc<Node>,
        route: Route,
        connector: Connector,
        (place, mode): (usize, &drm::control::Mode),
        read: Read,
        pointer: Option<PointerPlane>,
        above: Option<RaisedPlane>,
    ) -> io::Result<Self> {
        let of_connector = Properties::of(node, route.connector)?;
        let bits_it_takes = of_connector.range(node, BITS_OF_A_COLOUR);

        Ok(Self {
            connector,
            takes_modifiers: read.usually.is_some(),
            takes_flips_at_once: read.at_once,
            modifiers: read.usually.unwrap_or_else(|| vec![DmaBuf::LINEAR]),
            of_connector,
            bits_it_takes,
            is_deep: false,
            dithers: read.dithers,
            recolours_the_pointer: read.recolours_the_pointer,
            chains: read.chains,
            of_crtc: Properties::of(node, route.crtc)?,
            of_plane: Properties::of(node, route.plane)?,
            deep_modifiers: read.deeply,
            taken_as_they_are: read.as_they_are,
            taken_above: above
                .as_ref()
                .map(|above| above.takes.clone())
                .unwrap_or_default(),
            size: mode.size(),
            place,
            mode: node.create_property_blob(mode)?.into(),
            is_lit: false,
            across: LaidAcross::default(),
            varies: None,
            pointer,
            above,
            has_one_raised: false,
            is_the_raised_recoloured: false,
            bright: None,
            range: None,
            table: NOTHING,
            has_new_table: false,
            route,
            node: Rc::clone(node),
        })
    }

    pub const fn crtc(&self) -> crtc::Handle {
        self.route.crtc
    }

    pub(crate) fn planes(&self) -> impl Iterator<Item = plane::Handle> {
        let pointer = self.pointer.as_ref().map(|pointer| pointer.plane);
        let above = self.above.as_ref().map(|above| above.plane);

        [Some(self.route.plane), pointer, above]
            .into_iter()
            .flatten()
    }

    pub const fn place(&self) -> usize {
        self.place
    }

    pub fn mode(&self) -> Mode {
        self.connector.modes[self.place]
    }

    pub fn size(&self) -> Size {
        Size {
            width: self.size.0.into(),
            height: self.size.1.into(),
        }
    }

    pub fn picture(&self, buffer: &DmaBuf) -> Result<Picture> {
        Picture::of(&self.node, buffer, self.takes_modifiers)
    }

    pub fn picture_of_another(&self, buffer: &DmaBuf) -> Result<Picture> {
        let format = DmaBuf::opaque(buffer.format);

        if !self.taken_as_they_are.contains(&(format, buffer.modifier)) {
            return Err(Error::Format { format });
        }

        Picture::of_format(&self.node, buffer, format, self.takes_modifiers)
    }

    pub fn picture_to_raise(&self, buffer: &DmaBuf) -> Result<Picture> {
        let above = self.above.as_ref().ok_or(Error::NoPlaneAbove)?;
        let format = DmaBuf::opaque(buffer.format);

        if !above.takes.contains(&(format, buffer.modifier)) {
            return Err(Error::Format { format });
        }

        Picture::of_format(&self.node, buffer, format, above.takes_modifiers)
    }

    pub fn changes_colours(&self, level: Level) -> bool {
        !self.chains_on(level).is_empty()
    }

    pub fn pipeline(&self, level: Level, conversion: &Conversion, within: f64) -> Result<Pipeline> {
        Pipeline::on(&self.node, self.chains_on(level), conversion, within)
    }

    fn chains_on(&self, level: Level) -> &[Chain] {
        match level {
            Level::Screen => &self.chains,
            Level::Above => self
                .above
                .as_ref()
                .map(|above| above.chains.as_slice())
                .unwrap_or_default(),
        }
    }

    pub const fn recolours_the_pointer(&self) -> bool {
        self.recolours_the_pointer
    }

    pub fn largest_pointer(&self) -> Option<Size> {
        self.pointer.as_ref().map(|pointer| pointer.size)
    }

    pub fn pointer_takes_a_tip(&self) -> bool {
        self.pointer.as_ref().is_some_and(|pointer| {
            TIP_OF_THE_POINTER
                .iter()
                .all(|name| pointer.told.knows(name))
        })
    }

    pub fn modifiers_of_a_pointer(&self) -> Vec<u64> {
        self.pointer
            .as_ref()
            .and_then(|pointer| pointer.layouts.clone())
            .unwrap_or_else(|| vec![DmaBuf::LINEAR])
    }

    pub fn picture_of_a_pointer(&self, buffer: &DmaBuf) -> Result<Picture> {
        let takes_modifiers = self
            .pointer
            .as_ref()
            .is_some_and(|pointer| pointer.layouts.is_some());

        Picture::of(&self.node, buffer, takes_modifiers)
    }

    pub fn picture_written_for_a_pointer(&self, size: Size) -> Result<Written> {
        Written::of(&self.node, size)
    }

    pub fn can_glow(&self) -> bool {
        self.of_connector.knows(METADATA)
            && self.wide_space().is_some()
            && !self.deep_modifiers.is_empty()
    }

    pub fn glows(&mut self, glow: Option<&Glow>) -> Result<()> {
        let refused = |source| Error::Glow {
            path: self.node.path.clone(),
            source,
        };

        if told_already(self.bright.as_ref(), glow) {
            return Ok(());
        }

        let bright = match glow {
            None => None,

            Some(glow) => Some(Bright {
                glow: *glow,
                space: self.wide_space().ok_or(Error::NoProperty { name: SPACE })?,
                metadata: self
                    .node
                    .create_property_blob(&glow.told())
                    .map_err(refused)?
                    .into(),
            }),
        };

        if let Some(before) = mem::replace(&mut self.bright, bright) {
            let _ = self.node.destroy_property_blob(before.metadata);
        }

        self.is_lit = false;
        Ok(())
    }

    fn wide_space(&self) -> Option<u64> {
        self.of_connector.choice(&self.node, SPACE, c"BT2020_RGB")
    }

    pub fn takes_ten_bits(&self) -> bool {
        let shares_its_cable = self.of_connector.value(BEHIND_A_HUB) != NOTHING;

        !self.deep_modifiers.is_empty() && !shares_its_cable && reaches_ten(self.bits_it_takes)
    }

    pub const fn dithers_for_the_cable(&self) -> bool {
        self.dithers
    }

    pub const fn deepens(&mut self, is_deep: bool) {
        if self.is_deep != is_deep {
            self.is_deep = is_deep;
            self.is_lit = false;
        }
    }

    pub const fn has_range(&self) -> bool {
        self.range.is_some()
    }

    pub fn ranges(&mut self, range: Option<ColourRange>) {
        let next = range.and_then(|range| {
            self.of_connector
                .choice(&self.node, BROADCAST_RGB, range.property_name())
        });

        if self.range != next {
            self.range = next;
            self.is_lit = false;
        }
    }

    pub fn table_length(&self) -> Option<usize> {
        const LENGTH: &str = "GAMMA_LUT_SIZE";

        usize::try_from(self.of_crtc.value(LENGTH))
            .ok()
            .filter(|length| *length > 1 && self.of_crtc.knows(TABLE))
    }

    pub fn tints(&mut self, table: Option<&[[u16; 3]]>) -> Result<()> {
        let blob = match table {
            None if self.table == NOTHING => return Ok(()),
            None => NOTHING,

            Some(table) => {
                let entries: Vec<[u16; 4]> = table
                    .iter()
                    .map(|[red, green, blue]| [*red, *green, *blue, 0])
                    .collect();

                self.node
                    .create_property_blob(entries.as_slice())
                    .map_err(|source| Error::Table {
                        path: self.node.path.clone(),
                        source,
                    })?
                    .into()
            }
        };

        let before = mem::replace(&mut self.table, blob);

        if before != NOTHING {
            let _ = self.node.destroy_property_blob(before);
        }

        self.has_new_table = true;
        Ok(())
    }

    pub const fn has_new_table(&self) -> bool {
        self.has_new_table
    }

    pub fn forgets_the_table(&mut self) {
        if self.table != NOTHING {
            let _ = self.node.destroy_property_blob(self.table);
        }

        self.table = NOTHING;
        self.has_new_table = false;
    }

    pub fn leaves_no_colours(&mut self) -> Result<()> {
        if !self.is_lit {
            return Ok(());
        }

        if self.across.pipeline.is_some() || self.is_the_raised_recoloured {
            self.darken()?;
        }

        if self.table == NOTHING {
            return Ok(());
        }

        let mut request = AtomicModeReq::new();

        self.of_crtc.set_if_known(&mut request, &[(TABLE, NOTHING)]);
        self.node.commit(AtomicCommitFlags::empty(), request)?;
        self.forgets_the_table();
        Ok(())
    }

    fn lets_go_of_the_pipelines(&self, request: &mut AtomicModeReq) {
        let whole = self.across.pipeline.is_some().then_some(&self.of_plane);
        let above = self
            .above
            .as_ref()
            .filter(|_| self.is_the_raised_recoloured);

        for plane in whole.into_iter().chain(above.map(|above| &above.told)) {
            plane.set_if_known(request, &[(PIPELINE, NOTHING)]);
        }
    }

    pub fn is_the_same_as(&self, other: &Self) -> bool {
        const LOST: u64 = 1;

        other.of_connector.value(LINK) != LOST
            && self.connector == other.connector
            && self.place == other.place
            && self.route == other.route
    }

    pub const fn is_lit(&self) -> bool {
        self.is_lit
    }

    pub const fn varies(&mut self, varies: bool) {
        self.varies = Some(varies);
    }

    pub fn was_taken_away(&mut self) {
        self.is_lit = false;
        self.has_one_raised = false;
        self.is_the_raised_recoloured = false;
        self.across.pipeline = None;
    }

    pub fn would_raise(&self, laid: Laid<'_>, area: Rect) -> bool {
        let mut request = AtomicModeReq::new();

        self.is_lit
            && self.raise(&mut request, laid, area).is_ok()
            && self
                .node
                .commit(AtomicCommitFlags::TEST_ONLY, request)
                .is_ok()
    }

    pub fn would_fill(&self, laid: Laid<'_>) -> bool {
        let mut request = AtomicModeReq::new();
        let above = self.above.as_ref().filter(|_| self.has_one_raised);

        self.is_lit
            && self.fill(&mut request, laid).is_ok()
            && above.is_none_or(|above| take_off(&above.told, &mut request).is_ok())
            && self
                .node
                .commit(AtomicCommitFlags::TEST_ONLY, request)
                .is_ok()
    }

    fn fill(&self, request: &mut AtomicModeReq, laid: Laid<'_>) -> Result<()> {
        let crtc = u64::from(u32::from(self.route.crtc));
        let area = Rect {
            size: self.size(),
            ..Rect::default()
        };

        lay(
            &self.of_plane,
            request,
            crtc,
            laid,
            laid.picture.laid_as.size,
            area,
        )
    }

    fn raise(&self, request: &mut AtomicModeReq, laid: Laid<'_>, area: Rect) -> Result<()> {
        const AS_USUAL: u64 = 0;

        let above = self.above.as_ref().ok_or(Error::NoPlaneAbove)?;
        let crtc = u64::from(u32::from(self.route.crtc));

        lay(
            &above.told,
            request,
            crtc,
            laid,
            laid.picture.laid_as.size,
            area,
        )?;
        above.told.set_if_known(
            request,
            &[
                ("alpha", WHOLLY_OPAQUE),
                ("rotation", UPRIGHT),
                ("SCALING_FILTER", AS_USUAL),
            ],
        );

        let of_the_pointer = self.pointer.as_ref().map(|pointer| &pointer.told);

        for (plane, height) in [
            (Some(&above.told), above.height),
            (Some(&self.of_plane), above.height_beneath),
            (of_the_pointer, above.height_of_the_pointer),
        ] {
            if let (Some(plane), Some(height)) = (plane, height) {
                plane.set(request, &[(HEIGHT, height)])?;
            }
        }

        Ok(())
    }

    pub fn show(&mut self, layers: Layers<'_>) -> Result<()> {
        let Layers {
            whole,
            raised,
            pointing,
        } = layers;
        let mut request = AtomicModeReq::new();
        let crtc = u64::from(u32::from(self.route.crtc));

        if let Some(laid) = whole {
            self.fill(&mut request, laid)?;
        }

        let raised = match raised {
            Raised::AsBefore if !self.is_lit => Raised::Nowhere,
            raised => raised,
        };

        match (&self.above, raised) {
            (_, Raised::At { laid, area }) => self.raise(&mut request, laid, area)?,
            (Some(above), Raised::Nowhere) => take_off(&above.told, &mut request)?,
            (None, Raised::Nowhere) | (_, Raised::AsBefore) => {}
        }

        let changed = whole.map_or(NOTHING, |laid| self.told_of(laid.changed));

        if changed != NOTHING {
            self.of_plane
                .set_if_known(&mut request, &[(CHANGED, changed)]);
        }

        match (&self.pointer, pointing) {
            (Some(pointer), Pointing::Nowhere) => {
                take_off(&pointer.told, &mut request)?;
            }

            (Some(pointer), Pointing::At { laid, origin, tip }) => {
                let area = Rect {
                    origin,
                    size: pointer.size,
                };

                lay(&pointer.told, &mut request, crtc, laid, area.size, area)?;
                pointer.told.set_if_known(
                    &mut request,
                    &[("alpha", WHOLLY_OPAQUE), ("rotation", UPRIGHT)],
                );
                pointer
                    .told
                    .set_if_known(&mut request, &told_of_the_tip(tip));
            }

            (None, _) | (_, Pointing::AsBefore) => {}
        }

        if self.has_new_table && self.is_lit {
            self.of_crtc
                .set_if_known(&mut request, &[(TABLE, self.table)]);
        }

        if let Some(varies) = self.varies {
            self.of_crtc
                .set_if_known(&mut request, &[("VRR_ENABLED", varies.into())]);
        }

        let how = if self.is_lit {
            AtomicCommitFlags::NONBLOCK
        } else {
            self.light(&mut request, crtc)?;
            AtomicCommitFlags::ALLOW_MODESET
        };

        let shown = self
            .node
            .commit(how | AtomicCommitFlags::PAGE_FLIP_EVENT, request);

        if changed != NOTHING {
            let _ = self.node.destroy_property_blob(changed);
        }

        shown?;
        self.is_lit = true;

        if let Some(laid) = whole {
            self.across.was_laid(laid);
        }

        (self.has_one_raised, self.is_the_raised_recoloured) = match raised {
            Raised::AsBefore => (self.has_one_raised, self.is_the_raised_recoloured),
            Raised::Nowhere => (false, false),
            Raised::At { laid, .. } => (true, laid.pipeline.is_some()),
        };
        self.varies = None;
        self.has_new_table = false;

        Ok(())
    }

    fn told_of(&self, changed: &[Rect]) -> u64 {
        if changed.is_empty() || !self.of_plane.knows(CHANGED) {
            return NOTHING;
        }

        let sides: Vec<[i32; 4]> = changed.iter().copied().map(sides_of).collect();

        self.node
            .create_property_blob(sides.as_slice())
            .map_or(NOTHING, Into::into)
    }

    pub const fn can_show_at_once(&self) -> bool {
        self.takes_flips_at_once
    }

    pub fn is_written_otherwise(&self, next: &Picture) -> bool {
        self.across.laid_as.format != next.laid_as.format
    }

    pub fn has_only_the_picture_to_change(&self, next: Laid<'_>) -> bool {
        self.is_lit
            && self.varies.is_none()
            && !self.has_new_table
            && self.across.is_kept_by(next.picture.laid_as, next.pipeline)
    }

    pub fn show_at_once(&self, Laid { picture, ready, .. }: Laid<'_>) -> Result<()> {
        let mut request = AtomicModeReq::new();

        change(&self.of_plane, &mut request, picture, ready)?;
        self.node.commit(
            AtomicCommitFlags::NONBLOCK
                | AtomicCommitFlags::PAGE_FLIP_ASYNC
                | AtomicCommitFlags::PAGE_FLIP_EVENT,
            request,
        )
    }

    pub fn darken(&mut self) -> Result<()> {
        if !self.is_lit {
            return Ok(());
        }

        let mut request = AtomicModeReq::new();

        self.of_crtc.set(&mut request, &[("ACTIVE", NOTHING)])?;
        self.lets_go_of_the_pipelines(&mut request);

        if let Some(above) = self.above.as_ref().filter(|_| self.has_one_raised) {
            take_off(&above.told, &mut request)?;
        }

        self.node
            .commit(AtomicCommitFlags::ALLOW_MODESET, request)?;
        self.was_taken_away();
        Ok(())
    }

    fn light(&self, request: &mut AtomicModeReq, crtc: u64) -> Result<()> {
        self.of_connector.set(request, &[("CRTC_ID", crtc)])?;

        let (metadata, space) = self
            .bright
            .as_ref()
            .map_or((NOTHING, NOTHING), |bright| (bright.metadata, bright.space));

        self.of_connector
            .set_if_known(request, &[(METADATA, metadata), (SPACE, space)]);

        self.of_connector
            .set_if_known(request, &[(LINK, WHOLE_LINK)]);

        let is_deep = self.is_deep || self.bright.is_some();

        if let Some(bits) = bits_of_a_colour(self.bits_it_takes, is_deep) {
            self.of_connector
                .set_if_known(request, &[(BITS_OF_A_COLOUR, bits)]);
        }

        if let Some(range) = self.range {
            self.of_connector
                .set_if_known(request, &[(BROADCAST_RGB, range)]);
        }

        self.of_crtc
            .set(request, &[("MODE_ID", self.mode), ("ACTIVE", LIT)])?;
        self.of_crtc.set_if_known(
            request,
            &[
                ("CTM", NOTHING),
                ("DEGAMMA_LUT", NOTHING),
                (TABLE, self.table),
            ],
        );

        self.of_plane
            .set_if_known(request, &[("alpha", WHOLLY_OPAQUE), ("rotation", UPRIGHT)]);
        Ok(())
    }
}

impl LaidAcross {
    fn is_kept_by(&self, next: LaidAs, pipeline: Option<&Rc<Pipeline>>) -> bool {
        let has_the_same_colours = match (&self.pipeline, pipeline) {
            (None, None) => true,
            (Some(now), Some(next)) => Rc::ptr_eq(now, next),
            (None, Some(_)) | (Some(_), None) => false,
        };

        self.laid_as == next && has_the_same_colours
    }

    fn was_laid(&mut self, laid: Laid<'_>) {
        self.laid_as = laid.picture.laid_as;
        self.pipeline = laid.pipeline.cloned();
    }
}

fn told_of_the_tip(tip: Point) -> [(&'static str, u64); 2] {
    let [across, down] = TIP_OF_THE_POINTER;
    let signed = |length: i32| i64::from(length) as u64;

    [(across, signed(tip.x)), (down, signed(tip.y))]
}

fn told_already(bright: Option<&Bright>, glow: Option<&Glow>) -> bool {
    bright.map(|bright| &bright.glow) == glow
}

fn bits_of_a_colour(taken: Option<(u64, u64)>, is_deep: bool) -> Option<u64> {
    const USUAL: u64 = 8;

    let wanted = if is_deep { TEN_BITS } else { USUAL };

    taken.map(|(least, most)| wanted.max(least).min(most))
}

fn reaches_ten(taken: Option<(u64, u64)>) -> bool {
    taken.is_none_or(|(_, most)| most >= TEN_BITS)
}

const fn sides_of(Rect { origin, size }: Rect) -> [i32; 4] {
    [
        origin.x,
        origin.y,
        origin.x + size.width,
        origin.y + size.height,
    ]
}

pub(crate) fn take_off(plane: &Properties, request: &mut AtomicModeReq) -> Result<()> {
    plane.set(request, &[("FB_ID", NOTHING), ("CRTC_ID", NOTHING)])?;
    plane.set_if_known(request, &[(PIPELINE, NOTHING)]);
    Ok(())
}

fn lay(
    onto: &Properties,
    request: &mut AtomicModeReq,
    crtc: u64,
    Laid {
        picture,
        pipeline,
        ready,
        ..
    }: Laid<'_>,
    seen: Size,
    Rect { origin, size }: Rect,
) -> Result<()> {
    let [left, top, width, height, across, down] = [
        origin.x,
        origin.y,
        size.width,
        size.height,
        seen.width,
        seen.height,
    ]
    .map(|length| i64::from(length).cast_unsigned());

    onto.set(
        request,
        &[
            ("CRTC_ID", crtc),
            ("SRC_X", 0),
            ("SRC_Y", 0),
            ("SRC_W", across << FRACTION_BITS),
            ("SRC_H", down << FRACTION_BITS),
            ("CRTC_X", left),
            ("CRTC_Y", top),
            ("CRTC_W", width),
            ("CRTC_H", height),
        ],
    )?;

    match pipeline {
        Some(pipeline) => pipeline.laid_on(onto, request),
        None => onto.set_if_known(request, &[(PIPELINE, NOTHING)]),
    }

    change(onto, request, picture, ready)
}

fn change(
    onto: &Properties,
    request: &mut AtomicModeReq,
    picture: &Picture,
    ready: Option<BorrowedFd<'_>>,
) -> Result<()> {
    onto.set(request, &[("FB_ID", u32::from(picture.handle).into())])?;

    if let Some(ready) = ready {
        let fence = i64::from(ready.as_raw_fd()).cast_unsigned();

        onto.set(request, &[("IN_FENCE_FD", fence)])?;
    }

    Ok(())
}

impl Drop for Output {
    fn drop(&mut self) {
        self.forgets_the_table();

        let _ = self.node.destroy_property_blob(self.mode);

        if let Some(bright) = &self.bright {
            let _ = self.node.destroy_property_blob(bright.metadata);
        }
    }
}

pub(crate) fn clear_for(node: &Node, outputs: &[&Output], lent: &[Lease]) -> Result<()> {
    let mut request = AtomicModeReq::new();
    let mut kept = Vec::new();
    let mut is_empty = true;
    let failed = node.connectors_failed();
    let handles = node.resource_handles().map_err(&failed)?;

    for connector in handles.connectors() {
        let told = Properties::of(node, *connector).map_err(&failed)?;
        let lights = told.value("CRTC_ID");

        if lights == NOTHING {
            continue;
        }

        let lit_by_its_program = handles
            .crtcs()
            .iter()
            .filter(|crtc| u64::from(u32::from(**crtc)) == lights)
            .find_map(|crtc| {
                let lease = lent.iter().find(|lease| lease.lights(*connector, *crtc))?;

                Some((*crtc, lease))
            });

        if let Some((crtc, lease)) = lit_by_its_program {
            kept.extend(lease.planes().map(|plane| (crtc, plane)));
            continue;
        }

        let stays = outputs.iter().find(|output| {
            output.route.connector == *connector
                && u64::from(u32::from(output.route.crtc)) == lights
        });

        if let Some(output) = stays {
            let pointer = output.pointer.as_ref().map(|pointer| pointer.plane);
            let above = output
                .above
                .as_ref()
                .filter(|_| output.has_one_raised)
                .map(|above| above.plane);

            let planes = [Some(output.route.plane), pointer, above]
                .into_iter()
                .flatten();

            kept.extend(planes.map(|plane| (output.route.crtc, plane)));
        } else {
            told.set(&mut request, &[("CRTC_ID", NOTHING)])?;
            is_empty = false;
        }
    }

    for crtc in handles.crtcs() {
        let told = Properties::of(node, *crtc).map_err(&failed)?;
        let is_used = told.value("ACTIVE") != NOTHING || told.value("MODE_ID") != NOTHING;

        if is_used && !kept.iter().any(|(stays, _)| stays == crtc) {
            told.set(&mut request, &[("ACTIVE", NOTHING), ("MODE_ID", NOTHING)])?;
            is_empty = false;
        }
    }

    for plane in node.plane_handles().map_err(&failed)? {
        let told = Properties::of(node, plane).map_err(&failed)?;
        let lies_on = told.value("CRTC_ID");
        let stays = kept
            .iter()
            .any(|(crtc, kept)| *kept == plane && u64::from(u32::from(*crtc)) == lies_on);

        let has_something = [told.value("FB_ID"), told.value(PIPELINE)]
            .into_iter()
            .any(|value| value != NOTHING);

        if has_something && !stays {
            take_off(&told, &mut request)?;
            is_empty = false;
        }
    }

    if is_empty {
        return Ok(());
    }

    node.commit(AtomicCommitFlags::ALLOW_MODESET, request)
}

#[cfg(test)]
mod tests {
    use std::{ffi::CStr, fs::File, path::PathBuf, rc::Rc};

    use vde_core::{DmaBuf, Size};

    use super::{Bright, ColourRange, LaidAcross, bits_of_a_colour, reaches_ten, told_already};
    use crate::{
        glow::Glow,
        node::{Node, chosen_from},
        picture::LaidAs,
        pipeline::Pipeline,
    };

    #[test]
    fn a_picture_of_another_size_or_format_waits_for_the_beat_once_and_the_next_like_it_does_not() {
        let screen = LaidAs {
            size: Size {
                width: 1920,
                height: 1080,
            },
            format: DmaBuf::XRGB2101010,
        };
        let smaller = LaidAs {
            size: Size {
                width: 1280,
                height: 720,
            },
            ..screen
        };
        let shallower = LaidAs {
            format: DmaBuf::XRGB8888,
            ..screen
        };

        let all = [screen, smaller, shallower];

        for laid_as in all {
            let across = LaidAcross {
                laid_as,
                pipeline: None,
            };

            for next in all {
                assert_eq!(across.is_kept_by(next, None), next == laid_as);
            }
        }
    }

    #[test]
    fn a_picture_in_other_colours_waits_for_the_beat_once_and_the_next_like_it_does_not() {
        let node = Rc::new(Node {
            path: PathBuf::default(),
            fd: File::open("/dev/null").unwrap().into(),
        });
        let laid_as = LaidAs::default();

        let [one, other] = [1, 2].map(|first| Rc::new(Pipeline::empty(&node, first)));
        let as_written = LaidAcross::default();
        let recoloured = LaidAcross {
            laid_as,
            pipeline: Some(Rc::clone(&one)),
        };

        assert!(as_written.is_kept_by(laid_as, None));
        assert!(!as_written.is_kept_by(laid_as, Some(&one)));

        assert!(recoloured.is_kept_by(laid_as, Some(&one)));
        assert!(!recoloured.is_kept_by(laid_as, Some(&other)));
        assert!(!recoloured.is_kept_by(laid_as, None));
    }

    #[test]
    fn a_screen_is_sent_ten_bits_or_brought_back_to_eight_within_what_its_connector_takes() {
        assert_eq!(bits_of_a_colour(Some((6, 12)), false), Some(8));
        assert_eq!(bits_of_a_colour(Some((6, 16)), true), Some(10));
        assert_eq!(bits_of_a_colour(Some((6, 8)), true), Some(8));
        assert_eq!(bits_of_a_colour(Some((6, 6)), false), Some(6));
        assert_eq!(bits_of_a_colour(Some((10, 12)), false), Some(10));
        assert_eq!(bits_of_a_colour(None, false), None);
        assert_eq!(bits_of_a_colour(None, true), None);
    }

    #[test]
    fn ten_bits_are_sent_unless_the_connector_ends_below_them() {
        for taken in [None, Some((6, 10)), Some((8, 12)), Some((8, 16))] {
            assert!(reaches_ten(taken), "{taken:?}");
        }

        for taken in [(6, 6), (6, 8), (8, 8)] {
            assert!(!reaches_ten(Some(taken)), "{taken:?}");
        }
    }

    #[test]
    fn a_screen_is_not_lit_anew_to_be_told_what_it_was_told() {
        let glow = Glow {
            red_green_blue_white: [(0.68, 0.32), (0.265, 0.69), (0.15, 0.06), (0.3127, 0.329)],
            most_nits: 600.0,
            least_nits: 0.05,
            average_nits: None,
        };
        let brighter = Glow {
            most_nits: 800.0,
            ..glow
        };
        let bright = Bright {
            glow,
            metadata: 7,
            space: 1,
        };

        assert!(told_already(None, None));
        assert!(told_already(Some(&bright), Some(&glow)));
        assert!(!told_already(Some(&bright), Some(&brighter)));
        assert!(!told_already(Some(&bright), None));
        assert!(!told_already(None, Some(&glow)));
    }

    fn range_value<'a>(
        choices: Option<impl IntoIterator<Item = (&'a CStr, u64)>>,
        range: ColourRange,
    ) -> Option<u64> {
        chosen_from(choices?, range.property_name())
    }

    #[test]
    fn a_colour_range_is_chosen_by_name_and_none_where_the_connector_lacks_it() {
        let usual = [(c"Automatic", 0), (c"Full", 1), (c"Limited 16:235", 2)];

        assert_eq!(range_value(Some(usual), ColourRange::Automatic), Some(0));
        assert_eq!(range_value(Some(usual), ColourRange::Full), Some(1));
        assert_eq!(range_value(Some(usual), ColourRange::Limited), Some(2));

        let reordered = [(c"Limited 16:235", 11), (c"Full", 5), (c"Automatic", 9)];

        assert_eq!(
            range_value(Some(reordered), ColourRange::Automatic),
            Some(9)
        );
        assert_eq!(range_value(Some(reordered), ColourRange::Full), Some(5));
        assert_eq!(range_value(Some(reordered), ColourRange::Limited), Some(11));

        let incomplete = [(c"Automatic", 0), (c"Full", 1)];

        assert_eq!(range_value(Some(incomplete), ColourRange::Limited), None);

        let absent: Option<[(&CStr, u64); 0]> = None;

        assert_eq!(range_value(absent, ColourRange::Automatic), None);
        assert_eq!(range_value(absent, ColourRange::Full), None);
        assert_eq!(range_value(absent, ColourRange::Limited), None);
    }
}

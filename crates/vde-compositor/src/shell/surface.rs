use std::{
    cell::Cell,
    collections::VecDeque,
    mem,
    ops::{Deref, Range},
    sync::Arc,
    time::Duration,
};

use vde_color::{Alpha, Chroma, Described, Range as Ranged, Stored, Yuv};
use vde_core::{Point, Rect, Scale, Seen, Size, Turned};
use vde_render::Spoiled;
use vde_wm::WindowId;
use wayland_protocols::{
    ext::background_effect::v1::server::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
    wp::{
        color_management::v1::server::wp_color_management_surface_v1::WpColorManagementSurfaceV1,
        color_representation::v1::server::wp_color_representation_surface_v1::{
            self, WpColorRepresentationSurfaceV1,
        },
        content_type::v1::server::wp_content_type_v1::Type,
        fractional_scale::v1::server::wp_fractional_scale_v1::WpFractionalScaleV1,
        linux_drm_syncobj::v1::server::wp_linux_drm_syncobj_surface_v1::WpLinuxDrmSyncobjSurfaceV1,
        presentation_time::server::wp_presentation_feedback::WpPresentationFeedback,
        viewporter::server::wp_viewport::{self, WpViewport},
    },
    xdg::shell::server::xdg_surface::XdgSurface,
};
use wayland_server::{
    Resource,
    protocol::{wl_callback::WlCallback, wl_surface::WlSurface},
};

use super::{
    across::Crossing,
    blurring::{Behind, Blurring},
    buffer::{Attached, Fence},
    density::Density,
    icons::WindowIcon,
    miniatures::{Miniature, Miniatured},
    pacing::{Haste, Paced},
    presented::discard,
    representation::{Coded, Said},
    tally::{Counted, Held},
    timeline::Point as Reached,
};

const MOST_CALLBACKS_WAITING: usize = 64;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct SurfaceId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Toplevel { window: WindowId },
    Popup,
    ShellPart,
    Pointer,
    Tool(u32),
    Dragged,
    InputPopup,
    X11,
    Loose,
    Part(Part),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub of: Option<SurfaceId>,
    pub at: Point,
    pub waits_for_its_parent: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub steps: Arc<Steps>,
}

#[derive(Clone, Debug, Default)]
pub struct Steps {
    taken: Vec<(bool, Rect)>,
    counted: Option<Counted>,
}

impl PartialEq for Steps {
    fn eq(&self, other: &Self) -> bool {
        self.taken == other.taken
    }
}

impl Eq for Steps {}

impl Deref for Steps {
    type Target = [(bool, Rect)];

    fn deref(&self) -> &Self::Target {
        &self.taken
    }
}

impl From<Vec<(bool, Rect)>> for Region {
    fn from(taken: Vec<(bool, Rect)>) -> Self {
        Self {
            steps: Arc::new(Steps {
                taken,
                counted: None,
            }),
        }
    }
}

impl Region {
    pub fn counted_by(counted: Option<Counted>) -> Self {
        Self {
            steps: Arc::new(Steps {
                taken: Vec::new(),
                counted,
            }),
        }
    }

    pub fn takes(&mut self, step: (bool, Rect)) {
        let steps = Arc::make_mut(&mut self.steps);

        steps.taken.push(step);

        if let Some(counted) = &mut steps.counted {
            counted.grow(1);
        }
    }

    pub fn is_too_much(&self) -> bool {
        self.steps
            .counted
            .as_ref()
            .is_some_and(Counted::is_too_much)
    }

    pub fn holds(&self, point: Point) -> bool {
        self.steps
            .iter()
            .rev()
            .find(|(_, area)| area.holds(point))
            .is_some_and(|(is_added, _)| *is_added)
    }

    pub fn covers(&self, whole: Rect) -> bool {
        self.steps
            .iter()
            .rev()
            .find(|(_, area)| area.meets(&whole))
            .is_some_and(|(is_added, area)| *is_added && area.contains(&whole))
    }

    pub fn parts(&self) -> Vec<Rect> {
        const MOST_STEPS: usize = 32;

        if self.steps.len() > MOST_STEPS {
            return Vec::new();
        }

        let mut parts = Vec::new();

        for (is_added, area) in self.steps.iter() {
            cut_away(&mut parts, *area);

            if *is_added && !area.is_empty() {
                parts.push(*area);
            }
        }

        parts
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows(Option<Spoiled>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Damage {
    pub in_pixels: Rows,
    pub in_lengths: Rows,
}

impl Rows {
    pub const ALL: Self = Self(Some(Spoiled::ALL));

    pub fn of(area: Rect) -> Self {
        let along = |from: i32, length: i32| {
            let to = from.saturating_add(length.max(0));

            from.max(0).unsigned_abs()..to.max(0).unsigned_abs()
        };

        Self(Some(Spoiled {
            rows: along(area.origin.y, area.size.height),
            columns: along(area.origin.x, area.size.width),
        }))
    }

    pub fn join(&mut self, other: &Self) {
        self.0 = match (self.0.take(), &other.0) {
            (Some(ours), Some(theirs)) => Some(ours.joined(theirs)),
            (ours, theirs) => ours.or_else(|| theirs.clone()),
        };
    }

    #[must_use]
    pub fn and(&self, other: &Self) -> Self {
        Self(Some(self.spoiled().joined(&other.spoiled())))
    }

    pub fn spoiled(&self) -> Spoiled {
        self.0.clone().unwrap_or(Spoiled::ALL)
    }

    pub fn range(&self) -> Range<u32> {
        self.spoiled().rows
    }

    fn scaled(&self, scale: i32) -> Self {
        let scale = scale.unsigned_abs();
        let scaled =
            |range: &Range<u32>| range.start.saturating_mul(scale)..range.end.saturating_mul(scale);

        Self(self.0.as_ref().map(|Spoiled { rows, columns }| Spoiled {
            rows: scaled(rows),
            columns: scaled(columns),
        }))
    }
}

#[derive(Debug)]
pub struct Unread {
    pub attached: Attached,
    pub rows: Rows,
}

#[derive(Debug, Default)]
pub struct Change {
    pub attached: Option<Option<Attached>>,
    pub damage: Damage,
    pub scale: Option<i32>,
    pub turned: Option<Turned>,
    pub source: Option<Option<[f64; 4]>>,
    pub destination: Option<Option<Size>>,
    pub geometry: Option<Rect>,
    pub callbacks: Vec<Held<WlCallback>>,
    pub feedbacks: Vec<Held<WpPresentationFeedback>>,
    pub stack: Option<Vec<SurfaceId>>,
    pub places: Vec<(SurfaceId, Point)>,
    pub touched: Option<Option<Region>>,
    pub opaque: Option<Option<Region>>,
    pub moved: Point,
    pub acquire: Option<Reached>,
    pub release: Option<Reached>,
    pub sets_a_beat: bool,
    pub follows_a_beat: bool,
    pub not_before: Option<Duration>,
    pub content: Option<Type>,
    pub haste: Option<Haste>,
    pub opacity: Option<f32>,
    pub blurring: Option<Option<Blurring>>,
    pub colours: Option<Described>,
    pub alpha: Option<Alpha>,
    pub coded: Option<Option<Coded>>,
    pub chroma: Option<Option<Chroma>>,
    pub icon: Option<Option<WindowIcon>>,
    pub serial: Option<u64>,
    pub miniatures: Option<Vec<Miniature>>,
}

pub fn is_as_before<T: PartialEq>(said: Option<&T>, before: &T) -> bool {
    said.is_none_or(|said| said == before)
}

impl Change {
    pub fn says_nothing(&self) -> bool {
        let Self {
            attached: None,
            damage,
            scale: None,
            turned: None,
            source: None,
            destination: None,
            geometry: None,
            callbacks,
            feedbacks,
            stack: None,
            places,
            touched: None,
            opaque: None,
            moved: Point { x: 0, y: 0 },
            acquire: None,
            release: None,
            sets_a_beat: false,
            follows_a_beat: false,
            not_before: None,
            content: None,
            haste: None,
            opacity: None,
            blurring: None,
            colours: None,
            alpha: None,
            coded: None,
            chroma: None,
            icon: None,
            serial: None,
            miniatures: None,
        } = self
        else {
            return false;
        };

        *damage == Damage::default()
            && callbacks.is_empty()
            && feedbacks.is_empty()
            && places.is_empty()
    }

    pub fn said_over(&self, before: Said) -> Said {
        Said {
            alpha: self.alpha.unwrap_or(before.alpha),
            coded: self.coded.unwrap_or(before.coded),
            chroma: self.chroma.unwrap_or(before.chroma),
        }
    }

    pub fn followed_by(&mut self, mut later: Self) {
        if later.attached.is_some() {
            self.attached = later.attached;
        }

        self.damage.in_pixels.join(&later.damage.in_pixels);
        self.damage.in_lengths.join(&later.damage.in_lengths);
        self.scale = later.scale.or(self.scale);
        self.turned = later.turned.or(self.turned);
        self.source = later.source.or(self.source);
        self.destination = later.destination.or(self.destination);
        self.geometry = later.geometry.or(self.geometry);
        self.callbacks.append(&mut later.callbacks);
        discard(mem::replace(&mut self.feedbacks, later.feedbacks));
        self.stack = later.stack.or(self.stack.take());
        self.places.append(&mut later.places);
        self.touched = later.touched.or(self.touched.take());
        self.opaque = later.opaque.or(self.opaque.take());
        self.moved.x = self.moved.x.saturating_add(later.moved.x);
        self.moved.y = self.moved.y.saturating_add(later.moved.y);
        self.sets_a_beat |= later.sets_a_beat;
        self.content = later.content.or(self.content);
        self.haste = later.haste.or(self.haste);
        self.opacity = later.opacity.or(self.opacity);
        self.blurring = later.blurring.or(self.blurring.take());
        self.colours = later.colours.or(self.colours);
        self.alpha = later.alpha.or(self.alpha);
        self.coded = later.coded.or(self.coded);
        self.chroma = later.chroma.or(self.chroma);
        self.icon = later.icon.or(self.icon.take());
        self.serial = later.serial.or(self.serial);
        self.miniatures = later.miniatures.or(self.miniatures.take());
    }
}

#[derive(Debug)]
pub struct Queued {
    pub number: u64,
    pub change: Change,
    pub fences: Vec<Fence>,
    pub crossing: Crossing,
}

#[derive(Debug)]
pub struct Surface {
    pub raw: WlSurface,
    pub role: Option<Role>,
    pub shell: Option<XdgSurface>,
    pub pending: Change,
    pub miniatured: Option<Miniatured>,
    pub queued: VecDeque<Queued>,
    pub was_carried_over: bool,
    pub waiting: Change,
    pub timed: Option<WpLinuxDrmSyncobjSurfaceV1>,
    pub viewport: Option<WpViewport>,
    pub scaled: Option<WpFractionalScaleV1>,
    pub told_scale: Option<Scale>,
    pub on: Vec<String>,
    pub unread: Option<Unread>,
    pub callbacks: Vec<Held<WlCallback>>,
    pub feedbacks: Vec<Held<WpPresentationFeedback>>,
    pub stack: Vec<SurfaceId>,
    pub moved: Point,
    pub paced: Paced,
    pub awaits_a_beat: Option<Duration>,
    pub asked_of: Option<String>,
    pub content: Type,
    pub haste: Haste,
    pub opacity: f32,
    pub effect: Option<ExtBackgroundEffectSurfaceV1>,
    pub blurring: Option<Blurring>,
    pub behind: Option<Behind>,
    pub coloured: Option<WpColorManagementSurfaceV1>,
    pub colours: Described,
    pub represented: Option<WpColorRepresentationSurfaceV1>,
    pub said: Said,
    pub opaque: Option<Region>,
    pub density: Density,
    pixels: Option<Size>,
    has_alpha: bool,
    is_in_floats: bool,
    is_in_yuv: bool,
    scale: i32,
    turned: Turned,
    source: Option<[f64; 4]>,
    destination: Option<Size>,
    touched: Option<Region>,
    covered: Cell<Option<Covered>>,
    _counted: Option<Counted>,
}

#[derive(Clone, Copy, Debug)]
struct Covered {
    drawn: Size,
    density: Density,
    size: Size,
}

impl Surface {
    pub fn new(id: SurfaceId, raw: WlSurface, density: Density, counted: Option<Counted>) -> Self {
        Self {
            raw,
            _counted: counted,
            density,
            role: None,
            shell: None,
            pending: Change::default(),
            miniatured: None,
            queued: VecDeque::new(),
            was_carried_over: false,
            waiting: Change::default(),
            timed: None,
            viewport: None,
            scaled: None,
            told_scale: None,
            on: Vec::new(),
            unread: None,
            callbacks: Vec::new(),
            feedbacks: Vec::new(),
            stack: vec![id],
            moved: Point::default(),
            paced: Paced::default(),
            awaits_a_beat: None,
            asked_of: None,
            content: Type::None,
            haste: Haste::default(),
            opacity: 1.0,
            effect: None,
            blurring: None,
            behind: None,
            coloured: None,
            colours: Described::SRGB,
            represented: None,
            said: Said::default(),
            opaque: None,
            pixels: None,
            has_alpha: false,
            is_in_floats: false,
            is_in_yuv: false,
            scale: 1,
            turned: Turned::default(),
            source: None,
            destination: None,
            touched: None,
            covered: Cell::new(None),
        }
    }

    pub fn size(&self) -> Option<Size> {
        let (drawn, density) = (self.drawn()?, self.density);

        let known = self
            .covered
            .get()
            .filter(|known| (known.drawn, known.density) == (drawn, density));

        if let Some(known) = known {
            return Some(known.size);
        }

        let covering = density.covering_size(drawn);
        let size = Size {
            width: covering.width.max(1),
            height: covering.height.max(1),
        };

        self.covered.set(Some(Covered {
            drawn,
            density,
            size,
        }));
        Some(size)
    }

    pub fn drawn(&self) -> Option<Size> {
        let whole = self.whole()?;
        let part = self.source.map_or(whole, |[_, _, width, height]| Size {
            width: width as i32,
            height: height as i32,
        });

        Some(self.destination.unwrap_or(part))
    }

    pub fn seen(&self) -> Option<Seen> {
        let Size { width, height } = self.whole()?;

        let (width, height) = (f64::from(width), f64::from(height));

        let [x, y, across, down] = self.source.unwrap_or([0.0, 0.0, width, height]);

        Some(Seen::part(
            self.turned,
            [x / width, y / height, across / width, down / height],
        ))
    }

    pub fn fault(&self) -> Option<(wp_viewport::Error, &'static str)> {
        let Size { width, height } = self.whole()?;
        let [x, y, across, down] = self.source?;

        if x + across > f64::from(width) || y + down > f64::from(height) {
            Some((
                wp_viewport::Error::OutOfBuffer,
                "the part is not within the picture",
            ))
        } else if self.destination.is_none() && (across.fract() > 0.0 || down.fract() > 0.0) {
            Some((
                wp_viewport::Error::BadSize,
                "a surface is no fraction of a pixel large",
            ))
        } else {
            None
        }
    }

    pub fn damaged(&self, damage: &Damage) -> Rows {
        let is_plain =
            self.turned == Turned::default() && self.source.is_none() && self.destination.is_none();
        let mut rows = damage.in_pixels.clone();

        match &damage.in_lengths {
            Rows(None) if rows == Rows::default() => Rows::ALL,
            Rows(None) => rows,

            lengths if is_plain => {
                rows.join(&lengths.scaled(self.scale));
                rows
            }

            Rows(Some(_)) => Rows::ALL,
        }
    }

    fn whole(&self) -> Option<Size> {
        let Size { width, height } = self.pixels?;

        let (width, height) = if self.turned.lies_on_its_side() {
            (height, width)
        } else {
            (width, height)
        };

        Some(Size {
            width: (width / self.scale).max(1),
            height: (height / self.scale).max(1),
        })
    }

    pub const fn pixels(&self) -> Option<Size> {
        self.pixels
    }

    pub const fn has_alpha(&self) -> bool {
        self.has_alpha
    }

    pub const fn is_in_yuv(&self) -> bool {
        self.is_in_yuv
    }

    pub fn stored(&self) -> Stored {
        let Said {
            alpha,
            coded,
            chroma,
        } = self.said;

        if !self.is_in_yuv {
            let range = match coded {
                Some(Coded::InRgb(range)) => range,
                Some(Coded::InYuv(..)) | None => Ranged::Full,
            };

            return Stored {
                alpha,
                range,
                yuv: None,
            };
        }

        let lines = self.pixels.map_or(0, |pixels| pixels.height);
        let usual = Stored::usual_for_yuv(lines);
        let (coefficients, range) = match coded {
            Some(Coded::InYuv(coefficients, range)) => (coefficients, range),

            Some(Coded::InRgb(_)) | None => {
                (usual.yuv.unwrap_or_default().coefficients, usual.range)
            }
        };

        Stored {
            alpha,
            range,
            yuv: Some(Yuv {
                coefficients,
                chroma: chroma.unwrap_or_default(),
            }),
        }
    }

    pub const fn part(&self) -> Option<Part> {
        match self.role {
            Some(Role::Part(part)) => Some(part),
            _ => None,
        }
    }

    pub fn lies_as_before(&self, change: &Change) -> bool {
        is_as_before(change.scale.as_ref(), &self.scale)
            && is_as_before(change.turned.as_ref(), &self.turned)
            && is_as_before(change.source.as_ref(), &self.source)
            && is_as_before(change.destination.as_ref(), &self.destination)
            && is_as_before(change.touched.as_ref(), &self.touched)
    }

    pub fn answers_the_oldest_callbacks(&mut self, now: Duration) {
        let too_many = self.callbacks.len().saturating_sub(MOST_CALLBACKS_WAITING);

        for callback in self.callbacks.drain(..too_many) {
            callback.raw.done(now.as_millis() as u32);
        }
    }

    pub fn take_on(&mut self, mut change: Change) -> Vec<(SurfaceId, Point)> {
        let (was, asks_anew) = (self.size(), change.blurring.is_some());

        self.scale = change.scale.unwrap_or(self.scale);
        self.turned = change.turned.unwrap_or(self.turned);
        self.source = change.source.unwrap_or(self.source);
        self.destination = change.destination.unwrap_or(self.destination);
        self.content = change.content.unwrap_or(self.content);
        self.haste = change.haste.unwrap_or(self.haste);
        self.opacity = change.opacity.unwrap_or(self.opacity);

        if let Some(blurring) = change.blurring.take() {
            self.blurring = blurring;
        }

        self.colours = change.colours.unwrap_or(self.colours);
        self.said = change.said_over(self.said);

        if let (Some(miniatured), Some(shown)) = (&mut self.miniatured, change.miniatures) {
            miniatured.shown = shown;
        }

        if let Some(attached) = change.attached {
            let mut rows = self.damaged(&change.damage);

            if let Some(before) = &self.unread {
                rows.join(&before.rows);
            }

            self.has_alpha = attached
                .as_ref()
                .is_some_and(|attached| attached.buffer.has_alpha());
            self.is_in_floats = attached
                .as_ref()
                .is_some_and(|attached| attached.buffer.is_in_floats());
            self.is_in_yuv = attached
                .as_ref()
                .is_some_and(|attached| attached.buffer.is_in_yuv());
            self.pixels = attached.as_ref().map(|attached| attached.buffer.size());
            self.unread = attached.map(|attached| Unread { attached, rows });
        }

        self.callbacks.extend(change.callbacks);
        discard(mem::replace(&mut self.feedbacks, change.feedbacks));
        self.moved.x = self.moved.x.saturating_add(change.moved.x);
        self.moved.y = self.moved.y.saturating_add(change.moved.y);

        if let Some(stack) = change.stack {
            self.stack = stack;
        }

        if let Some(touched) = change.touched {
            self.touched = touched;
        }

        if let Some(opaque) = change.opaque {
            self.opaque = opaque;
        }

        if let Some(size) = self.size().filter(|size| asks_anew || Some(*size) != was) {
            self.behind = self.blurring.as_ref().map(|blurring| Behind {
                size,
                parts: blurring.parts(size),
            });
        }

        change.places
    }

    pub fn refuses_what_cannot_be_read(&self) {
        let wrong = match (self.said.coded, self.is_in_yuv) {
            _ if self.pixels.is_none() => None,
            (Some(Coded::InRgb(_)), true) => Some("a picture in YUV is not written as RGB"),
            (Some(Coded::InYuv(..)), false) => Some("a picture in RGB is not written as YUV"),

            (Some(Coded::InRgb(Ranged::Limited)), false) if self.is_in_floats => {
                Some("numbers with a point have no limited range")
            }

            (_, false) if self.said.chroma.is_some() => {
                Some("a picture in RGB has a colour in every pixel")
            }

            _ => None,
        };

        if let (Some(represented), Some(wrong)) = (&self.represented, wrong) {
            represented.post_error(
                wp_color_representation_surface_v1::Error::PixelFormat,
                wrong,
            );
        }
    }

    pub fn opaque_parts(&self) -> Vec<Rect> {
        let whole = self.drawn().map(|size| Rect {
            size,
            ..Rect::default()
        });

        let parts = match (self.has_alpha(), &self.opaque) {
            (false, _) => whole.into_iter().collect(),
            (true, Some(region)) => region.parts(),
            (true, None) => Vec::new(),
        };

        parts
            .into_iter()
            .map(|part| self.density.within(part))
            .filter(|part| !part.is_empty())
            .collect()
    }

    pub fn touched_within(&self) -> Option<Rect> {
        self.touched
            .as_ref()?
            .parts()
            .into_iter()
            .map(|part| self.density.within(part))
            .reduce(|one, other| one.joined_with(&other))
    }

    pub fn is_touched_at(&self, point: Point) -> bool {
        self.touched
            .as_ref()
            .is_none_or(|region| region.holds(self.density.point_in_pixels(point)))
    }

    pub fn next(&mut self) -> Change {
        mem::take(&mut self.pending)
    }

    pub fn next_stack(&mut self) -> &mut Vec<SurfaceId> {
        let before = self.waiting.stack.as_ref().unwrap_or(&self.stack);

        self.pending.stack.get_or_insert_with(|| before.clone())
    }
}

pub fn cut_away(pieces: &mut Vec<Rect>, away: Rect) {
    for piece in mem::take(pieces) {
        let Some(shared) = piece.shared_with(&away) else {
            pieces.push(piece);
            continue;
        };

        let (left, top) = (piece.origin.x, piece.origin.y);

        let around = [
            Rect::new(left, top, piece.size.width, shared.origin.y - top),
            Rect::new(
                left,
                shared.bottom(),
                piece.size.width,
                piece.bottom() - shared.bottom(),
            ),
            Rect::new(
                left,
                shared.origin.y,
                shared.origin.x - left,
                shared.size.height,
            ),
            Rect::new(
                shared.right(),
                shared.origin.y,
                piece.right() - shared.right(),
                shared.size.height,
            ),
        ];

        pieces.extend(around.into_iter().filter(|part| !part.is_empty()));
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Rect;

    use super::{Region, Rows, cut_away};

    #[test]
    fn what_is_cut_out_of_a_piece_leaves_what_is_around_it() {
        let mut pieces = vec![Rect::new(0, 0, 10, 10)];

        cut_away(&mut pieces, Rect::new(2, 3, 4, 5));

        assert_eq!(
            pieces,
            [
                Rect::new(0, 0, 10, 3),
                Rect::new(0, 8, 10, 2),
                Rect::new(0, 3, 2, 5),
                Rect::new(6, 3, 4, 5),
            ]
        );

        cut_away(&mut pieces, Rect::new(-1, -1, 12, 12));

        assert_eq!(pieces, []);
    }

    #[test]
    fn a_region_is_the_parts_that_are_left_after_every_step() {
        let region = Region::from(vec![
            (true, Rect::new(0, 0, 10, 10)),
            (false, Rect::new(0, 0, 10, 4)),
            (true, Rect::new(2, 2, 2, 2)),
        ]);

        assert_eq!(
            region.parts(),
            [Rect::new(0, 4, 10, 6), Rect::new(2, 2, 2, 2)]
        );
    }

    #[test]
    fn rows_joined_hold_both_and_none_are_everything() {
        let of = |top, height| Rows::of(Rect::new(3, top, 5, height));
        let mut rows = of(4, 6);

        rows.join(&Rows::default());

        assert_eq!(rows.range(), 4..10);

        rows.join(&of(-3, 5));

        assert_eq!(rows.range(), 0..10);
        assert_eq!(rows.spoiled().columns, 3..8);

        assert_eq!(of(5, i32::MAX).range(), 5..i32::MAX as u32);
        assert_eq!(Rows::default().range(), Rows::ALL.range());
        assert_eq!(of(5, -9).range(), 5..5);
    }
}

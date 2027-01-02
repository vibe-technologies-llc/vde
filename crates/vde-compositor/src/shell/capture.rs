use std::{cell::Cell, collections::HashSet, rc::Rc, sync::Arc, time::Duration};

use vde_color::{Described, Display, Primaries, Signal};
use vde_core::{DmaBuf, Layout, Point, Rect, Size, Turn};
use vde_protocol::server::{
    vde_film_colour_v1::{self, Curve, Primaries as Corners, VdeFilmColourV1},
    vde_film_colours_v1::{self, VdeFilmColoursV1},
    vde_regions_v1::{self, VdeRegionsV1},
};
use vde_render::Depth;
use vde_wm::WindowId;
use wayland_protocols::ext::{
    image_capture_source::v1::server::{
        ext_foreign_toplevel_image_capture_source_manager_v1::{
            self, ExtForeignToplevelImageCaptureSourceManagerV1,
        },
        ext_image_capture_source_v1::{self, ExtImageCaptureSourceV1},
        ext_output_image_capture_source_manager_v1::{self, ExtOutputImageCaptureSourceManagerV1},
    },
    image_copy_capture::v1::server::{
        ext_image_copy_capture_cursor_session_v1::{self, ExtImageCopyCaptureCursorSessionV1},
        ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1, FailureReason},
        ext_image_copy_capture_manager_v1::{self, ExtImageCopyCaptureManagerV1, Options},
        ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
    },
};
use wayland_protocols_wlr::screencopy::v1::server::{
    zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1,
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    backend::ClientId,
    protocol::{wl_buffer::WlBuffer, wl_output::Transform, wl_shm::Format},
};

use super::{
    Shell,
    buffer::Buffer,
    leaves::Leave,
    offering::Audience,
    sandbox::Guest,
    screencopy::{Framed, Older},
    seen_panels::in_pixels_of,
    surface::SurfaceId,
    tally::{Counted, Counts},
};

const MORE_THAN_A_PICTURE: u32 = 3;
const UNTIL_A_FILM_IS_OVER: Duration = Duration::from_secs(2);
const MOST_PQ_NITS: u32 = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Screen(String),
    Window(WindowId),
    Panel(SurfaceId),
    Region(ScreenRegion),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenRegion {
    pub screen: String,
    pub of: Size,
    pub part: Rect,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Subject {
    AllAsItMoves,
    AllAtRest,
    Window(WindowId),
    Panel(SurfaceId),
    Pointer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerLook {
    pub number: u64,
    pub area: Rect,
    pub tip: Point,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PointedAt {
    place: Point,
    tip: Point,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub screen: String,
    pub area: Rect,
    pub subject: Subject,
    pub is_for_others: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Version {
    pub pictures: u64,
    pub moves: u64,
    pub looks: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Handing {
    UnderWay,
    HandedOver,
    Lost,
}

#[derive(Debug)]
struct UnderWay(Rc<Cell<Handing>>);

impl Drop for UnderWay {
    fn drop(&mut self) {
        if self.0.get() == Handing::UnderWay {
            self.0.set(Handing::Lost);
        }
    }
}

#[derive(Clone, Debug)]
pub struct Sighting {
    version: Version,
    colours: Display,
    handing: Rc<Cell<Handing>>,
}

#[derive(Debug, Default)]
struct Sightings(Vec<Sighting>);

impl Sighting {
    fn is_lost(&self) -> bool {
        self.handing.get() == Handing::Lost
    }
}

impl Sightings {
    fn begin(&mut self, version: Version, colours: &Display) -> UnderWay {
        let handing = Rc::new(Cell::new(Handing::UnderWay));

        self.0.push(Sighting {
            version,
            colours: colours.clone(),
            handing: Rc::clone(&handing),
        });

        UnderWay(handing)
    }

    fn last(&self) -> Option<&Sighting> {
        self.0.iter().rfind(|sighting| !sighting.is_lost())
    }

    fn forget_the_lost(&mut self) -> u32 {
        let before = self.0.len();

        self.0.retain(|sighting| !sighting.is_lost());

        let lost = before - self.0.len();
        let handed_over = self
            .0
            .iter()
            .rposition(|sighting| sighting.handing.get() == Handing::HandedOver);

        if let Some(newest) = handed_over {
            self.0.drain(..newest);
        }

        lost as u32
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

#[derive(Debug)]
pub enum Asks {
    Session {
        frame: ExtImageCopyCaptureFrameV1,
        session: u64,
    },
    Older(Older),
}

#[derive(Debug)]
pub struct Capture {
    pub view: View,
    pub turn: Turn,
    pub colours: Display,
    pub has_the_pointer: bool,
    pub buffer: Buffer,
    source: Source,
    offers_floats: bool,
    may_wait: bool,
    version: Version,
    under_way: UnderWay,
    asks: Asks,
}

#[derive(Debug)]
struct Waiting {
    source: Source,
    is_of_the_pointer: bool,
    region: Option<Rect>,
    colours: Display,
    offers_floats: bool,
    has_the_pointer: bool,
    seen: Option<Sighting>,
    buffer: Buffer,
    asks: Asks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScreenLight {
    is_hdr: bool,
    white_nits: u32,
    least_ten_thousandths: u32,
    brightest_nits: u32,
    primaries: [(i32, i32); 4],
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Constraints {
    size: Size,
    device: Option<u64>,
    layouts: Arc<[Layout]>,
}

#[derive(Debug)]
struct Session {
    number: u64,
    raw: ExtImageCopyCaptureSessionV1,
    source: Option<Source>,
    is_of_the_pointer: bool,
    colours: Display,
    coloured: Option<VdeFilmColourV1>,
    offers_floats: bool,
    told_floats: bool,
    told_light: Option<ScreenLight>,
    awaits_leave: bool,
    has_the_pointer: bool,
    has_a_frame: bool,
    told: Option<Constraints>,
    seen: Sightings,
    pictures: u32,
    waits_for_a_change: bool,
    _counted: Option<Counted>,
}

#[derive(Debug)]
struct Pointing {
    raw: ExtImageCopyCaptureCursorSessionV1,
    source: Option<Source>,
    has_a_session: bool,
    told: Option<PointedAt>,
    _counted: Option<Counted>,
}

#[derive(Debug)]
struct Frame {
    session: u64,
    raw: ExtImageCopyCaptureFrameV1,
    buffer: Option<Buffer>,
    is_asked_for: bool,
}

#[derive(Debug)]
struct OlderFilm {
    client: ClientId,
    seen: Sightings,
    pictures: u32,
    last: Duration,
}

#[derive(Debug, Default)]
pub struct Captures {
    pub(super) version: Version,
    pub(super) films: u32,
    pub(super) has_something_new: bool,
    pub(super) paced: Option<Duration>,
    pub(super) awaited: Vec<(ZwlrScreencopyFrameV1, Framed)>,
    older: Vec<OlderFilm>,
    sessions: Vec<Session>,
    pointings: Vec<Pointing>,
    looks: Vec<(String, PointerLook)>,
    frames: Vec<Frame>,
    waiting: Vec<Waiting>,
}

impl Source {
    pub fn holds(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Screen(screen), Self::Region(region)) => *screen == region.screen,
            (Self::Region(ours), Self::Region(theirs)) => ours.holds(theirs),
            _ => self == other,
        }
    }
}

impl Subject {
    pub const fn is_shown_alone(self) -> bool {
        matches!(self, Self::Window(_) | Self::Panel(_))
    }
}

impl ScreenRegion {
    fn holds(&self, other: &Self) -> bool {
        (&self.screen, self.of) == (&other.screen, other.of) && self.part.contains(&other.part)
    }

    fn lies_on(&self, screen: Size) -> bool {
        let whole = Rect {
            size: screen,
            ..Rect::default()
        };

        self.of == screen && !self.part.is_empty() && whole.contains(&self.part)
    }
}

impl Session {
    const fn is_a_film(&self) -> bool {
        !self.is_of_the_pointer && (self.waits_for_a_change || self.pictures >= MORE_THAN_A_PICTURE)
    }
}

impl Version {
    const fn differs(self, seen: Self, has_the_pointer: bool) -> bool {
        self.pictures != seen.pictures || has_the_pointer && self.moves != seen.moves
    }
}

impl PointerLook {
    fn looks_like(&self, other: &Self) -> bool {
        (self.number, self.area.size, self.tip) == (other.number, other.area.size, other.tip)
    }

    fn within(&self, area: Rect) -> Option<PointedAt> {
        self.area.meets(&area).then(|| PointedAt {
            place: Point {
                x: self.area.origin.x + self.tip.x - area.origin.x,
                y: self.area.origin.y + self.tip.y - area.origin.y,
            },
            tip: self.tip,
        })
    }
}

impl Pointing {
    fn tell(&mut self, at: Option<PointedAt>) {
        let before = std::mem::replace(&mut self.told, at);

        let Some(PointedAt { place, tip }) = at else {
            if before.is_some() {
                self.raw.leave();
            }

            return;
        };

        if before.is_none() {
            self.raw.enter();
        }

        if before.is_none_or(|before| before.place != place) {
            self.raw.position(place.x, place.y);
        }

        if before.is_none_or(|before| before.tip != tip) {
            self.raw.hotspot(tip.x, tip.y);
        }
    }
}

impl Asks {
    fn client(&self) -> Option<Client> {
        match self {
            Self::Session { frame, .. } => frame.client(),
            Self::Older(older) => older.frame.client(),
        }
    }

    fn refuse(&self, reason: FailureReason) {
        match self {
            Self::Session { frame, .. } => frame.failed(reason),
            Self::Older(older) => older.frame.failed(),
        }
    }
}

impl OlderFilm {
    fn is_on(&self, now: Duration) -> bool {
        self.pictures >= MORE_THAN_A_PICTURE && !self.is_long_ago(now)
    }

    fn is_long_ago(&self, now: Duration) -> bool {
        now >= self.last + UNTIL_A_FILM_IS_OVER
    }
}

impl Captures {
    pub fn seen_by_the_older(&mut self, client: &ClientId) -> Option<Sighting> {
        self.forget_the_lost();
        self.older
            .iter()
            .find(|film| film.client == *client)
            .and_then(|film| film.seen.last().cloned())
    }

    fn forget_the_lost(&mut self) {
        for session in &mut self.sessions {
            let lost = session.seen.forget_the_lost();

            session.pictures = session.pictures.saturating_sub(lost);
        }

        for film in &mut self.older {
            let lost = film.seen.forget_the_lost();

            film.pictures = film.pictures.saturating_sub(lost);
        }
    }

    fn last_seen_by(&self, asks: &Asks) -> Option<Sighting> {
        let seen = match asks {
            Asks::Session { session, .. } => self
                .sessions
                .iter()
                .find(|known| known.number == *session)
                .map(|known| &known.seen),

            Asks::Older(older) => older.frame.client().and_then(|client| {
                self.older
                    .iter()
                    .find(|film| film.client == client.id())
                    .map(|film| &film.seen)
            }),
        };

        seen.and_then(Sightings::last).cloned()
    }

    pub(super) fn watches(&self, window: WindowId) -> bool {
        self.watched_windows().any(|watched| watched == window)
    }

    fn look_on(&self, screen: &str) -> Option<PointerLook> {
        self.looks
            .iter()
            .find(|(known, _)| known == screen)
            .map(|(_, look)| *look)
    }

    pub(super) fn watches_a_window(&self) -> bool {
        self.watched_windows().next().is_some()
    }

    fn watched_windows(&self) -> impl Iterator<Item = WindowId> {
        self.sessions
            .iter()
            .filter(|session| !session.awaits_leave)
            .filter_map(|session| match session.source {
                Some(Source::Window(window)) => Some(window),
                _ => None,
            })
    }

    pub fn older_films_end_at(&self) -> Option<Duration> {
        self.older
            .iter()
            .filter(|film| film.pictures >= MORE_THAN_A_PICTURE)
            .map(|film| film.last + UNTIL_A_FILM_IS_OVER)
            .min()
    }
}

impl Capture {
    pub const fn session(&self) -> Option<u64> {
        match self.asks {
            Asks::Session { session, .. } => Some(session),
            Asks::Older(_) => None,
        }
    }

    pub const fn size(&self) -> Size {
        self.turn.size(self.view.area.size)
    }

    pub const fn is_of_a_region(&self) -> bool {
        matches!(self.source, Source::Region(_))
    }

    pub const fn may_wait_for_a_change(&self) -> bool {
        self.is_of_a_region() && self.may_wait
    }

    pub fn was_taken(self, at: Duration, changed: Option<&[Rect]>) {
        let Size { width, height } = self.size();

        let whole = Rect::new(0, 0, width, height);
        let seconds = at.as_secs();
        let (high, low) = ((seconds >> 32) as u32, seconds as u32);

        let reaches_who_asked = match &self.asks {
            Asks::Session { frame, .. } => frame.is_alive(),
            Asks::Older(older) => older.frame.is_alive(),
        };

        if reaches_who_asked {
            self.under_way.0.set(Handing::HandedOver);
        }

        match self.asks {
            Asks::Session { frame, .. } => {
                frame.transform(Transform::Normal);

                for Rect { origin, size } in changed.unwrap_or(&[whole]) {
                    frame.damage(origin.x, origin.y, size.width, size.height);
                }

                frame.presentation_time(high, low, at.subsec_nanos());
                frame.ready();
            }

            Asks::Older(older) => older.was_taken((width, height), (high, low, at.subsec_nanos())),
        }
    }

    pub fn has_failed(self) {
        self.asks.refuse(FailureReason::Unknown);
    }
}

impl ScreenLight {
    fn of(described: &Described) -> Self {
        const MILLIONTHS: f64 = 1e6;
        const TEN_THOUSANDTHS: f64 = 1e4;

        let whole = |value: f64| (value * MILLIONTHS).round() as i32;
        let corners = described.target.unwrap_or(described.primaries);
        let brightest = described.brightest.unwrap_or(described.nits.most);

        Self {
            is_hdr: described.signal == Signal::Pq,
            white_nits: described.nits.white.round().max(0.0) as u32,
            least_ten_thousandths: (described.nits.least * TEN_THOUSANDTHS).round().max(0.0) as u32,
            brightest_nits: brightest.round().max(0.0) as u32,
            primaries: [corners.red, corners.green, corners.blue, corners.white]
                .map(|corner| (whole(corner.x), whole(corner.y))),
        }
    }

    fn tell(&self, raw: &VdeFilmColourV1) {
        let [(r_x, r_y), (g_x, g_y), (b_x, b_y), (w_x, w_y)] = self.primaries;

        raw.light(
            u32::from(self.is_hdr),
            self.white_nits,
            self.least_ten_thousandths,
            self.brightest_nits,
        );
        raw.primaries(r_x, r_y, g_x, g_y, b_x, b_y, w_x, w_y);
        raw.done();
    }
}

impl Session {
    fn tell(&self, constraints: &Constraints) {
        let Constraints {
            size,
            device,
            layouts,
        } = constraints;
        let shm_formats: &[Format] = if self.offers_floats {
            &[
                Format::Xrgb8888,
                Format::Argb8888,
                Format::Xrgb2101010,
                Format::Argb2101010,
                Format::Xbgr16161616f,
            ]
        } else {
            &[
                Format::Xrgb8888,
                Format::Argb8888,
                Format::Xrgb2101010,
                Format::Argb2101010,
            ]
        };
        let dmabuf_formats: &[u32] = if self.offers_floats {
            &[
                DmaBuf::XRGB8888,
                DmaBuf::ARGB8888,
                DmaBuf::XRGB2101010,
                DmaBuf::ARGB2101010,
                DmaBuf::XBGR16161616F,
            ]
        } else {
            &[
                DmaBuf::XRGB8888,
                DmaBuf::ARGB8888,
                DmaBuf::XRGB2101010,
                DmaBuf::ARGB2101010,
            ]
        };

        self.raw
            .buffer_size(size.width.unsigned_abs(), size.height.unsigned_abs());

        for &format in shm_formats {
            self.raw.shm_format(format);
        }

        if let Some(device) = device {
            self.raw.dmabuf_device(device.to_ne_bytes().to_vec());

            for &format in dmabuf_formats {
                let modifiers: Vec<u8> = layouts
                    .iter()
                    .filter(|layout| layout.format == format)
                    .flat_map(|layout| layout.modifier.to_ne_bytes())
                    .collect();

                if !modifiers.is_empty() {
                    self.raw.dmabuf_format(format, modifiers);
                }
            }
        }

        self.raw.done();
    }
}

impl Shell {
    fn constraints_of(&self, view: &View) -> Constraints {
        let card = self.cards.of(&view.screen);

        Constraints {
            size: view.area.size,
            device: card.and_then(|card| card.device),
            layouts: card.map_or_else(Arc::default, |card| Arc::clone(&card.drawn_on)),
        }
    }

    fn may_capture(&self, client: &Client, source: &Source) -> bool {
        self.may_ask_to_capture(client, source) && self.may_see(client, source)
    }

    fn may_ask_to_capture(&self, client: &Client, source: &Source) -> bool {
        let may_name = match source {
            Source::Screen(_) => self.lets::<ExtOutputImageCaptureSourceManagerV1>(client),
            Source::Window(_) => self.lets::<ExtForeignToplevelImageCaptureSourceManagerV1>(client),

            Source::Panel(_) | Source::Region(_) => {
                matches!(Guest::of(client), Some(Guest::Part | Guest::Helper))
            }
        };

        may_name && self.lets::<ExtImageCopyCaptureManagerV1>(client)
    }

    fn may_still_be_answered(&self, asks: &Asks, source: &Source) -> bool {
        match asks {
            Asks::Session { frame, .. } => frame
                .client()
                .is_some_and(|client| self.may_capture(&client, source)),

            Asks::Older(older) => {
                self.still_lets::<ZwlrScreencopyManagerV1>(&older.frame)
                    && older
                        .frame
                        .client()
                        .is_some_and(|client| self.may_see(&client, source))
            }
        }
    }

    fn is_refused(&self, session: &Session) -> bool {
        let Some(source) = &session.source else {
            return false;
        };
        let Some(client) = session.raw.client() else {
            return true;
        };

        let may_wait =
            session.awaits_leave && self.leave_of(&client, source) == Some(Leave::Awaited);

        !self.may_ask_to_capture(&client, source) || !may_wait && !self.may_see(&client, source)
    }

    pub(super) fn take_back_the_captures(&mut self) {
        let refused: Vec<u64> = self
            .captures
            .sessions
            .iter()
            .filter(|session| self.is_refused(session))
            .map(|session| session.number)
            .collect();

        for session in &mut self.captures.sessions {
            if refused.contains(&session.number) {
                session.source = None;
                session.awaits_leave = false;
                session.told = None;
                session.told_floats = false;
                session.told_light = None;
                session.pictures = 0;
                session.waits_for_a_change = false;
                session.raw.stopped();
            }
        }

        self.tell_where_it_is_pointed(|_| true);

        let waiting = std::mem::take(&mut self.captures.waiting);
        let (kept, refused): (Vec<Waiting>, Vec<Waiting>) = waiting
            .into_iter()
            .partition(|waiting| self.may_still_be_answered(&waiting.asks, &waiting.source));

        self.captures.waiting = kept;

        for waiting in refused {
            waiting.asks.refuse(FailureReason::Stopped);
        }

        self.count_the_films();
        self.look_who_is_seen();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn capture_later(
        &mut self,
        (source, is_of_the_pointer): (Source, bool),
        region: Option<Rect>,
        colours: Display,
        offers_floats: bool,
        has_the_pointer: bool,
        seen: Option<Sighting>,
        buffer: Buffer,
        asks: Asks,
    ) {
        self.captures.waiting.push(Waiting {
            source,
            is_of_the_pointer,
            region,
            colours,
            offers_floats,
            has_the_pointer,
            seen,
            buffer,
            asks,
        });
    }

    pub(super) fn captured_beside_the_screens(&self) -> HashSet<(Subject, String)> {
        if self.is_locked() {
            return HashSet::new();
        }

        let filmed = self
            .captures
            .sessions
            .iter()
            .filter(|session| !session.awaits_leave && !session.is_of_the_pointer)
            .filter_map(|session| self.view_of(session.source.as_ref()?));
        let waiting = self
            .captures
            .waiting
            .iter()
            .filter(|waiting| !waiting.is_of_the_pointer)
            .filter_map(|waiting| self.view_waited_for(waiting));

        filmed
            .chain(waiting)
            .filter(|view| view.subject != Subject::AllAsItMoves)
            .map(|view| (view.subject, view.screen))
            .collect()
    }

    pub const fn has_another_picture_to_capture(&mut self) {
        self.captures.version.pictures += 1;
    }

    fn view_waited_for(&self, waiting: &Waiting) -> Option<View> {
        let mut view = self.view_for(&waiting.source, waiting.is_of_the_pointer)?;

        if let Some(region) = waiting.region {
            view.area = region;
        }

        if view.subject == Subject::AllAsItMoves && self.has_seen_nothing_yet(&waiting.asks) {
            view.subject = Subject::AllAtRest;
        }

        Some(view)
    }

    fn waits_for_a_copy(
        &self,
        view: &View,
        has_the_pointer: bool,
        on_their_way: &HashSet<SurfaceId>,
    ) -> bool {
        if on_their_way.is_empty() || view.subject == Subject::AllAsItMoves {
            return false;
        }

        let pointer = self.draws_the_pointer().filter(|_| has_the_pointer);

        self.pictures_in(view.subject, &view.screen)
            .into_iter()
            .chain(pointer)
            .any(|surface| on_their_way.contains(&surface))
    }

    pub fn captures_due(
        &mut self,
        screen: &str,
        on_their_way: &HashSet<SurfaceId>,
    ) -> Vec<Capture> {
        if self.is_locked() {
            return Vec::new();
        }

        self.captures.forget_the_lost();

        let version = self.captures.version;
        let mut due = Vec::new();

        for mut waiting in std::mem::take(&mut self.captures.waiting) {
            let Some(view) = self.view_waited_for(&waiting) else {
                waiting.asks.refuse(FailureReason::Stopped);
                continue;
            };

            if waiting.seen.as_ref().is_some_and(Sighting::is_lost) {
                waiting.seen = self.captures.last_seen_by(&waiting.asks);
            }

            let is_early = waiting.seen.as_ref().is_some_and(|seen| {
                if waiting.is_of_the_pointer {
                    version.looks == seen.version.looks
                } else {
                    !version.differs(seen.version, waiting.has_the_pointer)
                }
            });
            let is_elsewhere =
                waiting.is_of_the_pointer && self.pointed_at_in(&waiting.source).is_none();

            if view.screen != screen || is_early || is_elsewhere {
                self.captures.waiting.push(waiting);
                continue;
            }

            let format_fits = match &waiting.buffer {
                Buffer::Written(shm) => shm.depth() != Depth::Half || waiting.offers_floats,

                Buffer::Drawn(drawn) => {
                    let is_offered = match Depth::of_code(drawn.memory.format) {
                        Some(Depth::Half) => waiting.offers_floats,
                        Some(Depth::Eight | Depth::Ten) => true,
                        None => false,
                    };
                    let card = self.cards.of(screen);

                    is_offered && card.is_some_and(|card| card.draws_on(&drawn.memory))
                }
            };

            let turn = self.turn_of_the_picture(&waiting.asks, &view.screen);

            if waiting.buffer.size() != turn.size(view.area.size) || !format_fits {
                waiting.asks.refuse(FailureReason::BufferConstraints);
                continue;
            }

            if self.waits_for_a_copy(&view, waiting.has_the_pointer, on_their_way) {
                self.captures.waiting.push(waiting);
                continue;
            }

            let is_the_first = self.has_seen_nothing_yet(&waiting.asks);

            let under_way = self.is_seen_by(&waiting.asks, version, &waiting.colours);

            due.push(Capture {
                view,
                turn,
                colours: waiting.colours,
                has_the_pointer: waiting.has_the_pointer || waiting.is_of_the_pointer,
                buffer: waiting.buffer,
                source: waiting.source,
                offers_floats: waiting.offers_floats,
                may_wait: !is_the_first && waiting.seen.is_some(),
                version,
                under_way,
                asks: waiting.asks,
            });
        }

        due
    }

    pub fn is_captured_by(&self, session: u64) -> bool {
        self.captures
            .sessions
            .iter()
            .any(|known| known.number == session && known.source.is_some())
    }

    pub fn goes_on_waiting(&mut self, capture: Capture) {
        let nothing_new = Sighting {
            version: capture.version,
            colours: capture.colours.clone(),
            handing: Rc::new(Cell::new(Handing::HandedOver)),
        };

        self.captures.waiting.push(Waiting {
            source: capture.source,
            is_of_the_pointer: false,
            region: None,
            colours: capture.colours,
            offers_floats: capture.offers_floats,
            has_the_pointer: capture.has_the_pointer,
            seen: Some(nothing_new),
            buffer: capture.buffer,
            asks: capture.asks,
        });
    }

    fn turn_of_the_picture(&self, asks: &Asks, screen: &str) -> Turn {
        match asks {
            Asks::Session { .. } => Turn::Upright,

            Asks::Older(_) => self
                .screens
                .iter()
                .find(|known| known.shown.name == screen)
                .map_or(Turn::Upright, |known| known.shown.turned),
        }
    }

    fn has_seen_nothing_yet(&self, asks: &Asks) -> bool {
        match asks {
            Asks::Session { session, .. } => self
                .captures
                .sessions
                .iter()
                .any(|known| known.number == *session && known.pictures == 0),

            Asks::Older(older) => older.frame.client().is_some_and(|client| {
                let known = &self.captures.older;
                let film = known.iter().find(|film| film.client == client.id());

                film.is_none_or(|film| film.pictures == 0 || film.is_long_ago(self.now))
            }),
        }
    }

    fn is_seen_by(&mut self, asks: &Asks, version: Version, colours: &Display) -> UnderWay {
        let last = self.now;
        let nowhere = || Sightings::default().begin(version, colours);

        match asks {
            Asks::Session { session, .. } => {
                let mut known = self.captures.sessions.iter_mut();

                let Some(session) = known.find(|known| known.number == *session) else {
                    return nowhere();
                };

                session.pictures = session.pictures.saturating_add(1);
                session.seen.begin(version, colours)
            }

            Asks::Older(older) => {
                let Some(client) = older.frame.client() else {
                    return nowhere();
                };
                let known = &mut self.captures.older;

                let film = known.iter_mut().find(|film| film.client == client.id());

                match film {
                    Some(film) => {
                        film.pictures = if film.is_long_ago(last) {
                            1
                        } else {
                            film.pictures.saturating_add(1)
                        };
                        film.last = last;
                        film.seen.begin(version, colours)
                    }

                    None => {
                        let mut seen = Sightings::default();

                        let under_way = seen.begin(version, colours);

                        known.push(OlderFilm {
                            client: client.id(),
                            seen,
                            pictures: 1,
                            last,
                        });
                        under_way
                    }
                }
            }
        }
    }

    fn light_of_screen(&self, name: &str) -> ScreenLight {
        let described = self
            .screens
            .iter()
            .find(|screen| screen.shown.name == name)
            .map_or(Described::SRGB, |screen| screen.colours.1);

        ScreenLight::of(&described)
    }

    pub(super) fn tell_the_captures(&mut self) {
        for at in 0..self.captures.sessions.len() {
            let session = &self.captures.sessions[at];
            let source = session.source.clone().filter(|_| !session.awaits_leave);
            let Some(source) = source else {
                continue;
            };

            let found = self
                .view_for(&source, session.is_of_the_pointer)
                .map(|view| {
                    (
                        self.constraints_of(&view),
                        self.light_of_screen(&view.screen),
                    )
                });
            let session = &self.captures.sessions[at];

            match found {
                Some((constraints, light)) => {
                    let light_changed = session.told_light != Some(light);
                    let constraints_changed = session.told.as_ref() != Some(&constraints);
                    let floats_changed = session.offers_floats && !session.told_floats;

                    if light_changed && let Some(coloured) = &session.coloured {
                        light.tell(coloured);
                    }

                    if constraints_changed || floats_changed {
                        session.tell(&constraints);
                    }

                    let session = &mut self.captures.sessions[at];

                    if light_changed && session.coloured.is_some() {
                        session.told_light = Some(light);
                    }

                    if constraints_changed || floats_changed {
                        session.told = Some(constraints);
                        session.told_floats = session.offers_floats;
                        session.seen.clear();
                    }
                }

                None => {
                    session.raw.stopped();

                    let session = &mut self.captures.sessions[at];

                    session.told = None;
                    session.told_floats = false;
                    session.told_light = None;
                    session.seen.clear();
                    session.source = None;
                }
            }
        }
    }

    pub(super) fn count_the_films(&mut self) {
        let now = self.now;

        self.captures.forget_the_lost();

        for film in &mut self.captures.older {
            if film.pictures >= MORE_THAN_A_PICTURE && !film.is_on(now) {
                film.pictures = 0;
            }
        }

        let sessions = self
            .captures
            .sessions
            .iter()
            .filter(|session| session.is_a_film());
        let older = self.captures.older.iter().filter(|film| film.is_on(now));

        let active: Vec<ClientId> = sessions
            .filter_map(|session| session.raw.client())
            .map(|client| client.id())
            .chain(older.map(|film| film.client.clone()))
            .collect();
        let films = active.len() as u32;

        self.list_the_films(active);

        if films != self.captures.films {
            self.captures.films = films;
            self.tell_the_watchers();
        }
    }

    pub(super) fn stop_the_films(&mut self) {
        self.stop_the_films_of(|_| true);
    }

    pub(super) fn stop_the_films_of(&mut self, is_meant: impl Fn(&ClientId) -> bool) {
        let is_of_one_meant =
            |client: Option<Client>| client.is_none_or(|client| is_meant(&client.id()));

        for pointing in &mut self.captures.pointings {
            if !is_of_one_meant(pointing.raw.client()) {
                continue;
            }

            pointing.source = None;
            pointing.tell(None);
        }

        for session in &mut self.captures.sessions {
            if !is_of_one_meant(session.raw.client()) {
                continue;
            }

            if session.source.take().is_some() {
                session.raw.stopped();
            }

            session.awaits_leave = false;
            session.told = None;
            session.told_floats = false;
            session.told_light = None;
            session.pictures = 0;
            session.waits_for_a_change = false;
        }

        let now = self.now;
        let ended: Vec<ClientId> = self
            .captures
            .older
            .iter()
            .filter(|film| film.is_on(now) && is_meant(&film.client))
            .map(|film| film.client.clone())
            .collect();

        for client in &ended {
            self.takes_the_leave_of(client);
        }

        self.captures.older.retain(|film| !is_meant(&film.client));

        let waiting = std::mem::take(&mut self.captures.waiting);
        let (ended, kept): (Vec<Waiting>, Vec<Waiting>) = waiting
            .into_iter()
            .partition(|waiting| is_of_one_meant(waiting.asks.client()));

        self.captures.waiting = kept;

        for waiting in ended {
            waiting.asks.refuse(FailureReason::Stopped);
        }

        self.count_the_films();
        self.look_who_is_seen();
    }

    pub(super) fn view_of(&self, source: &Source) -> Option<View> {
        match source {
            Source::Screen(name) => {
                let screen = self
                    .screens
                    .iter()
                    .find(|screen| screen.shown.name == *name)?;

                Some(View {
                    screen: name.clone(),
                    area: Rect {
                        size: screen.shown.size,
                        ..Rect::default()
                    },
                    subject: Subject::AllAsItMoves,
                    is_for_others: true,
                })
            }

            Source::Region(region) => {
                let screen = self
                    .screens
                    .iter()
                    .find(|screen| screen.shown.name == region.screen)?;

                region.lies_on(screen.shown.size).then(|| View {
                    screen: region.screen.clone(),
                    area: region.part,
                    subject: Subject::AllAsItMoves,
                    is_for_others: true,
                })
            }

            Source::Window(id) => {
                let toplevel = self.toplevels.get(id)?;
                let area = self.area_of_window(self.desktop.window(*id)?);

                let area = Rect {
                    size: toplevel
                        .geometry
                        .map(|geometry| geometry.size)
                        .or_else(|| self.size_of(toplevel.surface))?,
                    ..area
                };
                let middle = Point {
                    x: area.origin.x.saturating_add(area.size.width / 2),
                    y: area.origin.y.saturating_add(area.size.height / 2),
                };
                let screen = self
                    .screens
                    .iter()
                    .find(|screen| screen.area.holds(middle))
                    .or_else(|| self.screens.first())?;

                Some(View {
                    screen: screen.shown.name.clone(),
                    area: in_pixels_of(screen, area),
                    subject: Subject::Window(*id),
                    is_for_others: true,
                })
            }

            Source::Panel(panel) => {
                let area = self.area_of_a_panel_seen(*panel)?;
                let screen = self.screen_below(area)?;

                Some(View {
                    screen: screen.shown.name.clone(),
                    area: in_pixels_of(screen, area),
                    subject: Subject::Panel(*panel),
                    is_for_others: true,
                })
            }
        }
    }

    fn view_for(&self, source: &Source, is_of_the_pointer: bool) -> Option<View> {
        let view = self.view_of(source)?;

        if !is_of_the_pointer {
            return Some(view);
        }

        let area = self.captures.look_on(&view.screen).map_or_else(
            || self.area_of_a_usual_pointer(&view.screen),
            |look| look.area,
        );

        Some(View {
            area,
            subject: Subject::Pointer,
            ..view
        })
    }

    fn area_of_a_usual_pointer(&self, screen: &str) -> Rect {
        const SIDE: i32 = 24;

        self.screens
            .iter()
            .find(|known| known.shown.name == screen)
            .map_or(Rect::new(0, 0, SIDE, SIDE), |known| {
                known.shown.scale.area(Rect::new(0, 0, SIDE, SIDE))
            })
    }

    fn pointed_at_in(&self, source: &Source) -> Option<PointedAt> {
        let view = self.view_of(source).filter(|_| !self.is_locked())?;

        self.captures.look_on(&view.screen)?.within(view.area)
    }

    pub const fn watches_the_pointer(&self) -> bool {
        !self.captures.pointings.is_empty()
    }

    pub fn the_pointer_looks(&mut self, screen: &str, look: Option<PointerLook>) {
        let before = self.captures.look_on(screen);

        self.captures.looks.retain(|(known, _)| known != screen);
        self.captures
            .looks
            .extend(look.map(|look| (screen.to_owned(), look)));

        let is_as_it_was = look
            .zip(before)
            .is_some_and(|(look, before)| look.looks_like(&before));

        if look.is_some() && !is_as_it_was {
            self.captures.version.looks += 1;
            self.tell_the_captures();
        }

        self.tell_where_it_is_pointed(|known| known == screen);
    }

    fn tell_where_it_is_pointed(&mut self, is_known_on: impl Fn(&str) -> bool) {
        for at in 0..self.captures.pointings.len() {
            let Pointing { raw, source, .. } = &self.captures.pointings[at];

            let seen = source.as_ref().filter(|source| {
                raw.client()
                    .is_some_and(|client| self.may_capture(&client, source))
            });
            let is_told_now = seen
                .and_then(|source| self.view_of(source))
                .is_none_or(|view| is_known_on(&view.screen));

            if is_told_now {
                let place = seen.and_then(|source| self.pointed_at_in(source));

                self.captures.pointings[at].tell(place);
            }
        }
    }

    fn begin_a_session(
        &mut self,
        raw: ExtImageCopyCaptureSessionV1,
        (source, is_of_the_pointer): (Option<Source>, bool),
        awaits_leave: bool,
        has_the_pointer: bool,
    ) {
        let number = self.next_number();
        let constraints = source
            .as_ref()
            .and_then(|source| self.view_for(source, is_of_the_pointer))
            .map(|view| self.constraints_of(&view));

        let session = Session {
            number,
            source: source.filter(|_| constraints.is_some()),
            is_of_the_pointer,
            colours: Display::SRGB,
            coloured: None,
            offers_floats: false,
            told_floats: false,
            told_light: None,
            awaits_leave: awaits_leave && constraints.is_some(),
            has_the_pointer,
            has_a_frame: false,
            told: constraints.clone().filter(|_| !awaits_leave),
            seen: Sightings::default(),
            pictures: 0,
            waits_for_a_change: false,
            _counted: self.count(&raw, Counts::Sessions),
            raw,
        };

        match &constraints {
            Some(_) if awaits_leave => {}
            Some(constraints) => session.tell(constraints),
            None => session.raw.stopped(),
        }

        self.captures.sessions.push(session);
        self.look_who_is_seen();
    }

    fn capture_a_frame(&mut self, raw: &ExtImageCopyCaptureFrameV1) {
        use ext_image_copy_capture_frame_v1::Error;

        self.captures.forget_the_lost();

        let Some(frame) = self
            .captures
            .frames
            .iter_mut()
            .find(|frame| frame.raw == *raw)
        else {
            return;
        };

        if std::mem::replace(&mut frame.is_asked_for, true) {
            raw.post_error(Error::AlreadyCaptured, "the frame was asked for already");
            return;
        }

        let Some(buffer) = frame.buffer.clone() else {
            raw.post_error(Error::NoBuffer, "there is nothing to capture into");
            return;
        };
        let session = self
            .captures
            .sessions
            .iter_mut()
            .find(|session| session.number == frame.session);
        let asks = Asks::Session {
            frame: raw.clone(),
            session: frame.session,
        };
        let Some((session, source)) =
            session
                .filter(|session| !session.awaits_leave)
                .and_then(|session| {
                    let source = session.source.clone()?;

                    Some((session, source))
                })
        else {
            asks.refuse(FailureReason::Stopped);
            return;
        };
        let (is_of_the_pointer, colours, offers_floats, has_the_pointer, seen) = (
            session.is_of_the_pointer,
            session.colours.clone(),
            session.offers_floats,
            session.has_the_pointer,
            session
                .seen
                .last()
                .filter(|seen| seen.colours == session.colours)
                .cloned(),
        );

        session.waits_for_a_change |= session.seen.last().is_some();
        self.capture_later(
            (source, is_of_the_pointer),
            None,
            colours,
            offers_floats,
            has_the_pointer,
            seen,
            buffer,
            asks,
        );
        self.count_the_films();
    }
}

pub(super) fn buffer_of(raw: &WlBuffer) -> Option<Buffer> {
    raw.data::<Option<Buffer>>()?.clone()
}

impl Dispatch<ExtOutputImageCaptureSourceManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ExtOutputImageCaptureSourceManagerV1,
        request: ext_output_image_capture_source_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let ext_output_image_capture_source_manager_v1::Request::CreateSource {
            source,
            output,
        } = request
        {
            let named = output
                .data::<String>()
                .filter(|_| shell.lets::<ExtOutputImageCaptureSourceManagerV1>(client))
                .cloned()
                .map(Source::Screen);

            data.init(source, named);
        }
    }
}

impl Dispatch<ExtForeignToplevelImageCaptureSourceManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ExtForeignToplevelImageCaptureSourceManagerV1,
        request: ext_foreign_toplevel_image_capture_source_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let ext_foreign_toplevel_image_capture_source_manager_v1::Request::CreateSource {
            source,
            toplevel_handle,
        } = request
        {
            let named = toplevel_handle
                .data::<WindowId>()
                .filter(|_| shell.lets::<ExtForeignToplevelImageCaptureSourceManagerV1>(client))
                .copied()
                .map(Source::Window);

            data.init(source, named);
        }
    }
}

impl GlobalDispatch<VdeRegionsV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeRegionsV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeRegionsV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeRegionsV1,
        request: vde_regions_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_regions_v1::Request::CreateSource {
                source,
                screen,
                of_width,
                of_height,
                x,
                y,
                width,
                height,
            } => {
                let region = ScreenRegion {
                    screen,
                    of: Size {
                        width: of_width,
                        height: of_height,
                    },
                    part: Rect::new(x, y, width, height),
                };

                data.init(source, Some(Source::Region(region)));
            }

            vde_regions_v1::Request::CreateSourceOfAPanel { source, identifier } => {
                data.init(source, shell.panel_named(&identifier).map(Source::Panel));
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtImageCaptureSourceV1, Option<Source>> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtImageCaptureSourceV1,
        _: ext_image_capture_source_v1::Request,
        _: &Option<Source>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ExtImageCopyCaptureManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ExtImageCopyCaptureManagerV1,
        request: ext_image_copy_capture_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_image_copy_capture_manager_v1::Request::CreateSession {
                session,
                source,
                options,
            } => {
                let made = data.init(session, ());
                let WEnum::Value(options) = options else {
                    raw.post_error(
                        ext_image_copy_capture_manager_v1::Error::InvalidOption,
                        "there is no such option",
                    );
                    return;
                };
                let source = source
                    .data::<Option<Source>>()
                    .cloned()
                    .flatten()
                    .filter(|source| shell.may_ask_to_capture(client, source));
                let leave = match &source {
                    Some(source) => shell.asks_for_leave(client, source),
                    None => Leave::Refused,
                };

                shell.begin_a_session(
                    made,
                    (source.filter(|_| leave != Leave::Refused), false),
                    leave == Leave::Awaited,
                    options.contains(Options::PaintCursors),
                );
            }

            ext_image_copy_capture_manager_v1::Request::CreatePointerCursorSession {
                session,
                source,
                ..
            } => {
                let raw = data.init(session, ());
                let source = source
                    .data::<Option<Source>>()
                    .cloned()
                    .flatten()
                    .filter(|source| !matches!(source, Source::Panel(_) | Source::Region(_)))
                    .filter(|source| shell.may_ask_to_capture(client, source))
                    .filter(|source| shell.asks_for_leave(client, source) != Leave::Refused);

                let counted = shell.count(&raw, Counts::Sessions);

                shell.captures.pointings.push(Pointing {
                    raw,
                    source,
                    has_a_session: false,
                    told: None,
                    _counted: counted,
                });
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureCursorSessionV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ExtImageCopyCaptureCursorSessionV1,
        request: ext_image_copy_capture_cursor_session_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let ext_image_copy_capture_cursor_session_v1::Request::GetCaptureSession { session } =
            request
        {
            let made = data.init(session, ());
            let known = shell
                .captures
                .pointings
                .iter_mut()
                .find(|pointing| pointing.raw == *raw);

            let source = match known {
                Some(pointing) => {
                    if std::mem::replace(&mut pointing.has_a_session, true) {
                        raw.post_error(
                            ext_image_copy_capture_cursor_session_v1::Error::DuplicateSession,
                            "the pointer is captured by it already",
                        );
                        return;
                    }

                    pointing.source.clone()
                }

                None => None,
            };
            let leave = source
                .as_ref()
                .and_then(|source| shell.leave_of(client, source))
                .unwrap_or(Leave::Refused);

            shell.begin_a_session(
                made,
                (source.filter(|_| leave != Leave::Refused), true),
                leave == Leave::Awaited,
                false,
            );
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ExtImageCopyCaptureCursorSessionV1, (): &()) {
        shell
            .captures
            .pointings
            .retain(|pointing| pointing.raw != *raw);

        if shell.captures.pointings.is_empty() {
            shell.captures.looks.clear();
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ExtImageCopyCaptureSessionV1,
        request: ext_image_copy_capture_session_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let ext_image_copy_capture_session_v1::Request::CreateFrame { frame } = request else {
            return;
        };
        let made = data.init(frame, ());
        let Some(session) = shell
            .captures
            .sessions
            .iter_mut()
            .find(|session| session.raw == *raw)
        else {
            return;
        };

        if std::mem::replace(&mut session.has_a_frame, true) {
            raw.post_error(
                ext_image_copy_capture_session_v1::Error::DuplicateFrame,
                "one frame is captured after the other",
            );
            return;
        }

        shell.captures.frames.push(Frame {
            session: session.number,
            raw: made,
            buffer: None,
            is_asked_for: false,
        });
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ExtImageCopyCaptureSessionV1, (): &()) {
        shell
            .captures
            .sessions
            .retain(|session| session.raw != *raw);
        shell.films.has_changed = true;
        shell.look_who_is_seen();
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ExtImageCopyCaptureFrameV1,
        request: ext_image_copy_capture_frame_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use ext_image_copy_capture_frame_v1::{Error, Request};

        let frame = shell
            .captures
            .frames
            .iter_mut()
            .find(|frame| frame.raw == *raw);

        match request {
            Request::AttachBuffer { buffer } => {
                let Some(frame) = frame else {
                    return;
                };

                if frame.is_asked_for {
                    raw.post_error(Error::AlreadyCaptured, "the frame was asked for already");
                } else {
                    frame.buffer = buffer_of(&buffer);
                }
            }

            Request::DamageBuffer {
                x,
                y,
                width,
                height,
            } => {
                if x < 0 || y < 0 || width <= 0 || height <= 0 {
                    raw.post_error(
                        Error::InvalidBufferDamage,
                        "nothing of the buffer lies there",
                    );
                }
            }

            Request::Capture => shell.capture_a_frame(raw),
            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ExtImageCopyCaptureFrameV1, (): &()) {
        let captures = &mut shell.captures;
        let Some(at) = captures.frames.iter().position(|frame| frame.raw == *raw) else {
            return;
        };

        let gone = captures.frames.swap_remove(at);

        captures.waiting.retain(
            |waiting| !matches!(&waiting.asks, Asks::Session { frame, .. } if *frame == *raw),
        );

        if let Some(session) = captures
            .sessions
            .iter_mut()
            .find(|session| session.number == gone.session)
        {
            session.has_a_frame = false;
        }
    }
}

impl Shell {
    pub(super) fn offer_what_was_waited_for(&mut self) {
        let given: Vec<u64> = self
            .captures
            .sessions
            .iter()
            .filter(|session| {
                session.awaits_leave
                    && session
                        .raw
                        .client()
                        .zip(session.source.as_ref())
                        .is_some_and(|(client, source)| self.may_see(&client, source))
            })
            .map(|session| session.number)
            .collect();

        for session in &mut self.captures.sessions {
            session.awaits_leave &= !given.contains(&session.number);
        }

        self.tell_the_captures();
        self.offer_the_awaited_frames();
        self.look_who_is_seen();
    }

    pub(super) fn forget_the_older(&mut self, raw: &impl Resource) {
        self.captures.waiting.retain(
            |waiting| !matches!(&waiting.asks, Asks::Older(older) if older.frame.id() == raw.id()),
        );
    }
}

impl GlobalDispatch<VdeFilmColoursV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeFilmColoursV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeFilmColoursV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeFilmColoursV1,
        request: vde_film_colours_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let vde_film_colours_v1::Request::GetColours { id, session } = request else {
            return;
        };
        let found = shell
            .captures
            .sessions
            .iter_mut()
            .find(|known| known.raw == session);

        let Some(session) = found else {
            data.init(id, 0);
            return;
        };

        if session.coloured.is_some() {
            data.init(id, 0);
            raw.post_error(
                vde_film_colours_v1::Error::Exists,
                "the session already has one",
            );
            return;
        }

        let number = session.number;
        let made = data.init(id, number);

        session.coloured = Some(made);
        session.offers_floats = true;
        session.told_light = None;
        shell.tell_the_captures();
    }
}

impl Dispatch<VdeFilmColourV1, u64> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeFilmColourV1,
        request: vde_film_colour_v1::Request,
        number: &u64,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use vde_film_colour_v1::{Error, Request};

        let Request::Set {
            curve,
            primaries,
            white_nits,
            brightest_nits,
        } = request
        else {
            return;
        };
        let Ok(curve) = curve.into_result() else {
            raw.post_error(Error::Curve, "the curve is none of those listed");
            return;
        };
        let Ok(primaries) = primaries.into_result() else {
            raw.post_error(Error::Primaries, "the corners are none of those listed");
            return;
        };

        let corners = match primaries {
            Corners::Bt709 => Primaries::BT709,
            Corners::DisplayP3 => Primaries::DISPLAY_P3,
            Corners::Bt2020 => Primaries::BT2020,

            _ => {
                raw.post_error(Error::Primaries, "the corners are none of those listed");
                return;
            }
        };

        let display = match curve {
            Curve::Srgb => {
                if white_nits != 0 || brightest_nits != 0 {
                    raw.post_error(Error::Combination, "only PQ takes nits");
                    return;
                }

                Display::srgb(corners)
            }

            Curve::Linear => {
                if white_nits != 0 || brightest_nits != 0 {
                    raw.post_error(Error::Combination, "only PQ takes nits");
                    return;
                }

                Display::linear(corners)
            }

            Curve::Pq => {
                if corners != Primaries::BT2020 {
                    raw.post_error(Error::Combination, "PQ is written in BT.2020");
                    return;
                }

                if white_nits == 0
                    || white_nits > MOST_PQ_NITS
                    || brightest_nits < white_nits
                    || brightest_nits > MOST_PQ_NITS
                {
                    raw.post_error(Error::Nits, "the nits are out of bounds");
                    return;
                }

                Display::pq(corners, f64::from(white_nits), f64::from(brightest_nits))
            }

            _ => {
                raw.post_error(Error::Curve, "the curve is none of those listed");
                return;
            }
        };

        if let Some(session) = shell
            .captures
            .sessions
            .iter_mut()
            .find(|session| session.number == *number)
            && session.colours != display
        {
            session.colours = display;
            session.seen.clear();
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeFilmColourV1, number: &u64) {
        if let Some(session) = shell
            .captures
            .sessions
            .iter_mut()
            .find(|session| session.number == *number)
            && session.coloured.take_if(|known| known == raw).is_some()
        {
            session.told_light = None;
        }
    }
}

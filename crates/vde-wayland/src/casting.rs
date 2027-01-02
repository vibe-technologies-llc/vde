use std::{
    fs::File,
    io,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::fs::FileExt,
    },
    time::{Duration, Instant},
};

use rustix::{
    fs::{MemfdFlags, memfd_create},
    time::{ClockId, clock_gettime},
};
use vde_core::{DmaBuf, Pixels, Rect, Size};
use vde_protocol::client::{
    vde_film_colour_v1::{self, Curve, Primaries, VdeFilmColourV1},
    vde_film_colours_v1::VdeFilmColoursV1,
    vde_film_frames_v1::VdeFilmFramesV1,
    vde_film_v1::{self, VdeFilmV1},
    vde_films_v1::Kind,
    vde_passes_v1::VdePassesV1,
    vde_regions_v1::{self, VdeRegionsV1},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    backend::WaylandError,
    delegate_noop, event_created_child,
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::{self, WlOutput},
        wl_registry::{self, WlRegistry},
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
    },
};
use wayland_protocols::{
    ext::{
        foreign_toplevel_list::v1::client::{
            ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
            ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
        },
        image_capture_source::v1::client::{
            ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
            ext_image_capture_source_v1::ExtImageCaptureSourceV1,
            ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
        },
        image_copy_capture::v1::client::{
            ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1, FailureReason},
            ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
            ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
        },
    },
    wp::linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1::{Flags, ZwpLinuxBufferParamsV1},
        zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    },
};

use crate::{
    Error, Result,
    hearing::{Globals, Offers, Queue},
    passes::enters_with_its_pass,
};

const NAMED_SINCE: u32 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToCast {
    Screen(String),
    Window(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenRegion {
    pub screen: String,
    pub of: Size,
    pub part: Rect,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowHere {
    pub identifier: String,
    pub title: String,
    pub app_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastNews {
    Sized(Size),
    Lit(Light),
    Taken { shown: Instant },
    Failed,
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilmWish {
    Stop,
    Pause,
    Resume,
    Hear(FilmEar, bool),
    Measure(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilmEar {
    Computer,
    Microphone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    Eight,
    EightSeeThrough,
    Ten,
    Half,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gamut {
    Bt709,
    DisplayP3,
    Bt2020,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writing {
    Srgb(Gamut),
    Linear(Gamut),
    Pq {
        white_nits: u32,
        brightest_nits: u32,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Light {
    pub is_hdr: bool,
    pub white_nits: u32,
    pub brightest_nits: u32,
    pub red: (i32, i32),
    pub green: (i32, i32),
    pub blue: (i32, i32),
}

#[derive(Debug)]
pub struct Sheet {
    raw: WlBuffer,
    size: Size,
}

#[derive(Debug)]
pub struct Cast {
    queue: Queue<Heard>,
    heard: Heard,
    captures: ExtImageCopyCaptureManagerV1,
    source: ExtImageCaptureSourceV1,
    options: Options,
    session: ExtImageCopyCaptureSessionV1,
    frame: Option<ExtImageCopyCaptureFrameV1>,
    shm: WlShm,
    dmabuf: Option<ZwpLinuxDmabufV1>,
    colours: Option<VdeFilmColoursV1>,
    colour: Option<VdeFilmColourV1>,
    writing: Option<Writing>,
    films: Option<VdeFilmFramesV1>,
    film: Option<VdeFilmV1>,
}

#[derive(Debug, Default)]
struct Heard {
    screens: Vec<(WlOutput, String)>,
    windows: Vec<(ExtForeignToplevelHandleV1, WindowHere)>,
    size: Option<Size>,
    modifiers: Vec<(Depth, Vec<u64>)>,
    in_memory: Vec<Depth>,
    device: Option<u64>,
    telling: Light,
    light: Option<Light>,
    awaits_the_light: bool,
    shown: Option<Duration>,
    damage: Vec<Rect>,
    changed: Vec<Rect>,
    news: Vec<CastNews>,
    wishes: Vec<FilmWish>,
}

impl Depth {
    const ALL: [Self; 4] = [Self::Eight, Self::EightSeeThrough, Self::Ten, Self::Half];

    const fn in_memory(self) -> Format {
        match self {
            Self::Eight => Format::Xrgb8888,
            Self::EightSeeThrough => Format::Argb8888,
            Self::Ten => Format::Xrgb2101010,
            Self::Half => Format::Xbgr16161616f,
        }
    }

    const fn bytes_of_a_pixel(self) -> i32 {
        match self {
            Self::Eight | Self::EightSeeThrough | Self::Ten => 4,
            Self::Half => 8,
        }
    }

    const fn on_the_gpu(self) -> u32 {
        match self {
            Self::Eight => DmaBuf::XRGB8888,
            Self::EightSeeThrough => DmaBuf::ARGB8888,
            Self::Ten => DmaBuf::XRGB2101010,
            Self::Half => DmaBuf::XBGR16161616F,
        }
    }
}

impl Gamut {
    const fn primaries(self) -> Primaries {
        match self {
            Self::Bt709 => Primaries::Bt709,
            Self::DisplayP3 => Primaries::DisplayP3,
            Self::Bt2020 => Primaries::Bt2020,
        }
    }
}

impl Writing {
    fn set(self, colour: &VdeFilmColourV1) {
        match self {
            Self::Srgb(gamut) => colour.set(Curve::Srgb, gamut.primaries(), 0, 0),
            Self::Linear(gamut) => colour.set(Curve::Linear, gamut.primaries(), 0, 0),

            Self::Pq {
                white_nits,
                brightest_nits,
            } => colour.set(Curve::Pq, Primaries::Bt2020, white_nits, brightest_nits),
        }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.raw.destroy();
    }
}

pub fn windows_here() -> Result<Vec<WindowHere>> {
    let (globals, mut queue) = known(&connected()?)?;
    let mut heard = Heard::default();

    hear_of_the_windows(&globals, &mut queue, &mut heard)?;
    Ok(heard
        .windows
        .into_iter()
        .map(|(_, window)| window)
        .collect())
}

pub fn picture_of(what: &ToCast) -> Result<Option<Pixels>> {
    let depth = match what {
        ToCast::Screen(_) => Depth::Eight,
        ToCast::Window(_) => Depth::EightSeeThrough,
    };

    Cast::of(what, false)?.map_or(Ok(None), |cast| picture_taken(cast, depth))
}

pub fn picture_of_a_panel(identifier: &str) -> Result<Option<Pixels>> {
    Cast::of_a_panel(identifier)?
        .map_or(Ok(None), |cast| picture_taken(cast, Depth::EightSeeThrough))
}

fn picture_taken(mut cast: Cast, depth: Depth) -> Result<Option<Pixels>> {
    let Some(size) = cast.size() else {
        return Ok(None);
    };
    let mut pixels = Pixels::clear(size);

    cast.heard.news.clear();

    let (sheet, memory) = cast.sheet_in_memory(size, depth)?;

    cast.take(&sheet)?;

    while cast.heard.news.is_empty() {
        cast.queue.hear(&mut cast.heard).map_err(not_understood)?;
    }

    if !cast
        .heard
        .news
        .iter()
        .any(|news| matches!(news, CastNews::Taken { .. }))
    {
        return Ok(None);
    }

    memory
        .read_exact_at(&mut pixels.bytes, 0)
        .map_err(|source| Error::Waiting { source })?;

    if depth == Depth::Eight {
        for [.., alpha] in pixels.bytes.as_chunks_mut::<4>().0 {
            *alpha = u8::MAX;
        }
    }

    Ok(Some(pixels))
}

impl Cast {
    pub fn of(what: &ToCast, has_the_pointer: bool) -> Result<Option<Self>> {
        Self::over(&connected()?, what, has_the_pointer)
    }

    pub fn of_a_region(region: &ScreenRegion, has_the_pointer: bool) -> Result<Option<Self>> {
        let (globals, queue) = known(&connected()?)?;

        let source = source_of_a_region(&globals, &queue.handle(), region)?;

        Self::from_a_source(source, (&globals, queue, Heard::default()), has_the_pointer)
    }

    fn of_a_panel(identifier: &str) -> Result<Option<Self>> {
        const NAMED_SINCE: u32 = vde_regions_v1::REQ_CREATE_SOURCE_OF_A_PANEL_SINCE;

        let (globals, queue) = known(&connected()?)?;
        let handle = queue.handle();

        let regions: VdeRegionsV1 = globals
            .bind(&handle, NAMED_SINCE..=NAMED_SINCE, ())
            .map_err(|_| Error::NotOffered {
                interface: VdeRegionsV1::interface().name,
            })?;
        let source = regions.create_source_of_a_panel(identifier.to_owned(), &handle, ());

        regions.destroy();
        Self::from_a_source(source, (&globals, queue, Heard::default()), false)
    }

    fn over(connection: &Connection, what: &ToCast, has_the_pointer: bool) -> Result<Option<Self>> {
        let (globals, mut queue) = known(connection)?;
        let mut heard = Heard::default();

        let source = match what {
            ToCast::Screen(name) => source_of_a_screen(&globals, &mut queue, &mut heard, name)?,
            ToCast::Window(named) => source_of_a_window(&globals, &mut queue, &mut heard, named)?,
        };

        source.map_or(Ok(None), |source| {
            Self::from_a_source(source, (&globals, queue, heard), has_the_pointer)
        })
    }

    fn from_a_source(
        source: ExtImageCaptureSourceV1,
        (globals, queue, heard): (&Globals, Queue<Heard>, Heard),
        has_the_pointer: bool,
    ) -> Result<Option<Self>> {
        let handle = queue.handle();
        let captures: ExtImageCopyCaptureManagerV1 = bound(globals, &handle)?;
        let options = if has_the_pointer {
            Options::PaintCursors
        } else {
            Options::empty()
        };

        let session = captures.create_session(&source, options, &handle, ());
        let mut cast = Self {
            captures,
            source,
            options,
            session,
            frame: None,
            shm: bound(globals, &handle)?,
            dmabuf: globals.bind(&handle, 3..=3, ()).ok(),
            colours: globals.bind(&handle, 1..=1, ()).ok(),
            colour: None,
            writing: None,
            films: globals.bind(&handle, 2..=3, ()).ok(),
            film: None,
            queue,
            heard,
        };

        while cast.heard.news.is_empty() {
            cast.queue.hear(&mut cast.heard).map_err(not_understood)?;
        }

        Ok(cast.size().is_some().then_some(cast))
    }

    pub fn is_for_a_recording(&mut self) {
        self.is_for(Kind::Recording, "");
    }

    pub fn is_for_an_app(&mut self, program: &str) {
        self.is_for(Kind::Share, program);
    }

    fn is_for(&mut self, kind: Kind, program: &str) {
        self.film = self
            .films
            .as_ref()
            .map(|films| films.get_film(kind, program.to_owned(), &self.queue.handle(), ()));

        let _ = self.queue.flush();
    }

    pub fn has_its_control_by(&self, screen: &str, Rect { origin, size }: Rect) {
        if let Some(film) = &self.film {
            film.lies_on_a_screen(
                screen.to_owned(),
                origin.x,
                origin.y,
                size.width,
                size.height,
            );
        }
    }

    pub fn has_its_control_by_the_window(&self, identifier: &str) {
        if let Some(film) = &self.film {
            film.lies_in_a_window(identifier.to_owned());
        }
    }

    pub fn has_recorded(&self, lasted: Duration, goes_on: bool) {
        let milliseconds = lasted.as_millis() as u32;

        if let Some(film) = &self.film {
            if goes_on {
                film.runs(milliseconds);
            } else {
                film.rests(milliseconds);
            }
        }

        let _ = self.queue.flush();
    }

    fn told_of_more(&self) -> Option<&VdeFilmV1> {
        const SINCE: u32 = 3;

        self.film.as_ref().filter(|film| film.version() >= SINCE)
    }

    pub fn has_grown_to(&self, bytes: u64) {
        if let Some(film) = self.told_of_more() {
            film.grows(u32::try_from(bytes / 1000).unwrap_or(u32::MAX));
        }

        let _ = self.queue.flush();
    }

    pub fn hears(&self, ear: FilmEar, is_on: bool) {
        if let Some(film) = self.told_of_more() {
            film.hears(ear.into(), is_on.into());
        }

        let _ = self.queue.flush();
    }

    pub fn is_as_loud_as(&self, loudness: f32) {
        if let Some(film) = self.told_of_more() {
            film.is_as_loud_as((loudness.clamp(0.0, 1.0) * 1000.0).round() as u32);
        }

        let _ = self.queue.flush();
    }

    pub fn wishes(&mut self) -> Vec<FilmWish> {
        std::mem::take(&mut self.heard.wishes)
    }

    pub fn begin_anew(&mut self) {
        if let Some(frame) = self.frame.take() {
            frame.destroy();
        }

        self.heard.damage.clear();

        let colour = self.colour.take();

        if let Some(colour) = &colour {
            colour.destroy();
        }

        self.session.destroy();
        self.session =
            self.captures
                .create_session(&self.source, self.options, &self.queue.handle(), ());

        if colour.is_some() {
            self.attach_the_colours();
        }

        let _ = self.queue.flush();
    }

    pub fn hears_of_the_light(&mut self) -> Result<()> {
        self.attach_the_colours();
        self.queue.catch_up(&mut self.heard).map_err(not_understood)
    }

    pub const fn light(&self) -> Option<Light> {
        self.heard.light
    }

    pub const fn awaits_the_light(&self) -> bool {
        self.heard.awaits_the_light
    }

    pub fn writes(&mut self, writing: Writing) -> Result<()> {
        self.writing = Some(writing);

        if let Some(colour) = &self.colour {
            writing.set(colour);
        }

        self.queue
            .flush()
            .map_err(|source| Error::ConnectionLost { source })
    }

    fn attach_the_colours(&mut self) {
        let Some(colours) = &self.colours else {
            return;
        };
        let colour = colours.get_colours(&self.session, &self.queue.handle(), ());

        if let Some(writing) = self.writing {
            writing.set(&colour);
        }

        self.heard.awaits_the_light = true;
        self.colour = Some(colour);
    }

    pub const fn size(&self) -> Option<Size> {
        self.heard.size
    }

    pub fn changed(&self) -> &[Rect] {
        &self.heard.changed
    }

    pub fn modifiers(&self, depth: Depth) -> &[u64] {
        self.heard
            .modifiers
            .iter()
            .find(|(of, _)| *of == depth && self.dmabuf.is_some())
            .map_or(&[], |(_, modifiers)| modifiers)
    }

    pub fn is_written_in_memory(&self, depth: Depth) -> bool {
        self.heard.in_memory.contains(&depth)
    }

    pub const fn device(&self) -> Option<u64> {
        self.heard.device
    }

    pub fn waits_on(&self) -> BorrowedFd<'_> {
        self.queue.as_fd()
    }

    pub fn look(&mut self) -> Result<Vec<CastNews>> {
        loop {
            self.queue
                .dispatch_pending(&mut self.heard)
                .map_err(not_understood)?;
            self.queue
                .flush()
                .map_err(|source| Error::ConnectionLost { source })?;

            let Some(guard) = self.queue.prepare_read() else {
                continue;
            };

            match guard.read() {
                Ok(_) => {}

                Err(WaylandError::Io(source)) if source.kind() == io::ErrorKind::WouldBlock => {
                    break;
                }

                Err(source) => return Err(Error::ConnectionLost { source }),
            }
        }

        let news = std::mem::take(&mut self.heard.news);

        if news
            .iter()
            .any(|news| matches!(news, CastNews::Taken { .. } | CastNews::Failed))
            && let Some(frame) = self.frame.take()
        {
            frame.destroy();
        }

        Ok(news)
    }

    pub fn sheet_of_the_gpu(&self, memory: &DmaBuf) -> Option<Sheet> {
        let handle = self.queue.handle();
        let params = self.dmabuf.as_ref()?.create_params(&handle, ());

        for (at, plane) in (0..).zip(&memory.planes) {
            params.add(
                memory.memory.as_fd(),
                at,
                plane.offset,
                plane.stride,
                (memory.modifier >> 32) as u32,
                memory.modifier as u32,
            );
        }

        let raw = params.create_immed(
            memory.size.width,
            memory.size.height,
            memory.format,
            Flags::empty(),
            &handle,
            (),
        );

        params.destroy();
        Some(Sheet {
            raw,
            size: memory.size,
        })
    }

    pub fn sheet_in_memory(&self, size: Size, depth: Depth) -> Result<(Sheet, File)> {
        let stride = size.width.saturating_mul(depth.bytes_of_a_pixel());
        let length = i64::from(stride) * i64::from(size.height);
        let memory = memfd_create("picture", MemfdFlags::CLOEXEC)
            .map(File::from)
            .map_err(|errno| Error::NoMemory {
                source: errno.into(),
            })?;

        memory
            .set_len(length.unsigned_abs())
            .map_err(|source| Error::NoMemory { source })?;
        Ok((self.sheet(memory.as_fd(), size, stride, depth), memory))
    }

    pub fn sheet(&self, memory: BorrowedFd<'_>, size: Size, stride: i32, depth: Depth) -> Sheet {
        let handle = self.queue.handle();
        let pool = self
            .shm
            .create_pool(memory, stride.saturating_mul(size.height), &handle, ());

        let raw = pool.create_buffer(
            0,
            size.width,
            size.height,
            stride,
            depth.in_memory(),
            &handle,
            (),
        );

        pool.destroy();
        Sheet { raw, size }
    }

    pub const fn is_taking(&self) -> bool {
        self.frame.is_some()
    }

    pub fn take(&mut self, onto: &Sheet) -> Result<()> {
        let frame = self.session.create_frame(&self.queue.handle(), ());

        frame.attach_buffer(&onto.raw);
        frame.damage_buffer(0, 0, onto.size.width, onto.size.height);
        frame.capture();
        self.frame = Some(frame);
        self.queue
            .flush()
            .map_err(|source| Error::ConnectionLost { source })
    }
}

fn at_the_clock(shown: Duration) -> Instant {
    const FARTHEST: Duration = Duration::from_secs(1);

    let instant = Instant::now();
    let now = Duration::try_from(clock_gettime(ClockId::Monotonic)).unwrap_or_default();
    let ago = now.saturating_sub(shown).min(FARTHEST);
    let ahead = shown.saturating_sub(now).min(FARTHEST);

    instant.checked_sub(ago).unwrap_or(instant) + ahead
}

fn connected() -> Result<Connection> {
    Connection::connect_to_env().map_err(|source| Error::NoCompositor { source })
}

fn known(connection: &Connection) -> Result<(Globals, Queue<Heard>)> {
    let (globals, queue) =
        Globals::offered(connection).map_err(|source| Error::NoRegistry { source })?;

    enters_with_its_pass(&globals, &queue.handle());
    Ok((globals, queue))
}

fn bound<I: Proxy + 'static>(globals: &Globals, handle: &QueueHandle<Heard>) -> Result<I>
where
    Heard: Dispatch<I, ()>,
{
    globals
        .bind(handle, 1..=1, ())
        .map_err(|_| Error::NotOffered {
            interface: I::interface().name,
        })
}

fn not_understood(source: wayland_client::DispatchError) -> Error {
    Error::NotUnderstood {
        source: Box::new(source),
    }
}

fn source_of_a_screen(
    globals: &Globals,
    queue: &mut Queue<Heard>,
    heard: &mut Heard,
    name: &str,
) -> Result<Option<ExtImageCaptureSourceV1>> {
    let handle = queue.handle();
    let sources: ExtOutputImageCaptureSourceManagerV1 = bound(globals, &handle)?;

    for global in globals.contents().clone_list() {
        if global.interface == WlOutput::interface().name && global.version >= NAMED_SINCE {
            let output = globals
                .registry()
                .bind(global.name, NAMED_SINCE, &handle, ());

            heard.screens.push((output, String::new()));
        }
    }

    queue.catch_up(heard).map_err(not_understood)?;

    let source = heard
        .screens
        .iter()
        .find(|(_, known)| known == name)
        .map(|(output, _)| sources.create_source(output, &handle, ()));

    sources.destroy();
    Ok(source)
}

fn source_of_a_window(
    globals: &Globals,
    queue: &mut Queue<Heard>,
    heard: &mut Heard,
    identifier: &str,
) -> Result<Option<ExtImageCaptureSourceV1>> {
    let handle = queue.handle();
    let sources: ExtForeignToplevelImageCaptureSourceManagerV1 = bound(globals, &handle)?;

    hear_of_the_windows(globals, queue, heard)?;

    let source = heard
        .windows
        .iter()
        .find(|(_, window)| window.identifier == identifier)
        .map(|(window, _)| sources.create_source(window, &handle, ()));

    sources.destroy();
    Ok(source)
}

fn source_of_a_region(
    globals: &Globals,
    handle: &QueueHandle<Heard>,
    ScreenRegion { screen, of, part }: &ScreenRegion,
) -> Result<ExtImageCaptureSourceV1> {
    let sources: VdeRegionsV1 = bound(globals, handle)?;
    let source = sources.create_source(
        screen.clone(),
        of.width,
        of.height,
        part.origin.x,
        part.origin.y,
        part.size.width,
        part.size.height,
        handle,
        (),
    );

    sources.destroy();
    Ok(source)
}

fn hear_of_the_windows(
    globals: &Globals,
    queue: &mut Queue<Heard>,
    heard: &mut Heard,
) -> Result<()> {
    let list: ExtForeignToplevelListV1 = bound(globals, &queue.handle())?;

    queue.catch_up(heard).map_err(not_understood)?;
    list.stop();
    Ok(())
}

impl Dispatch<WlRegistry, Offers> for Heard {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlOutput, ()> for Heard {
    fn event(
        heard: &mut Self,
        output: &WlOutput,
        event: wl_output::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            for (known, called) in &mut heard.screens {
                if known == output {
                    called.clone_from(&name);
                }
            }
        }
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = event {
            heard.windows.push((toplevel, WindowHere::default()));
        }
    }

    event_created_child!(Self, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(at) = heard.windows.iter().position(|(known, _)| known == raw) else {
            return;
        };
        let window = &mut heard.windows[at].1;

        match event {
            ext_foreign_toplevel_handle_v1::Event::Title { title } => window.title = title,
            ext_foreign_toplevel_handle_v1::Event::AppId { app_id } => window.app_id = app_id,

            ext_foreign_toplevel_handle_v1::Event::Identifier { identifier } => {
                window.identifier = identifier;
            }

            ext_foreign_toplevel_handle_v1::Event::Closed => {
                heard.windows.remove(at);
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_image_copy_capture_session_v1::Event::BufferSize { width, height } => {
                heard.modifiers.clear();
                heard.in_memory.clear();
                heard.device = None;
                heard.size = i32::try_from(width)
                    .ok()
                    .zip(i32::try_from(height).ok())
                    .map(|(width, height)| Size { width, height });
            }

            ext_image_copy_capture_session_v1::Event::DmabufDevice { device } => {
                heard.device = device.try_into().ok().map(u64::from_ne_bytes);
            }

            ext_image_copy_capture_session_v1::Event::ShmFormat {
                format: WEnum::Value(format),
            } => {
                let depth = Depth::ALL
                    .into_iter()
                    .find(|depth| depth.in_memory() == format);

                heard.in_memory.extend(depth);
            }

            ext_image_copy_capture_session_v1::Event::DmabufFormat { format, modifiers } => {
                let depth = Depth::ALL
                    .into_iter()
                    .find(|depth| depth.on_the_gpu() == format);
                let modifiers = modifiers
                    .as_chunks()
                    .0
                    .iter()
                    .map(|modifier| u64::from_ne_bytes(*modifier))
                    .collect();

                heard
                    .modifiers
                    .extend(depth.map(|depth| (depth, modifiers)));
            }

            ext_image_copy_capture_session_v1::Event::Done => {
                if !heard.awaits_the_light {
                    heard.news.extend(heard.size.map(CastNews::Sized));
                }
            }

            ext_image_copy_capture_session_v1::Event::Stopped => {
                heard.size = None;
                heard.news.push(CastNews::Over);
            }

            _ => {}
        }
    }
}

impl From<FilmEar> for vde_film_v1::Ear {
    fn from(ear: FilmEar) -> Self {
        match ear {
            FilmEar::Computer => Self::Computer,
            FilmEar::Microphone => Self::Microphone,
        }
    }
}

impl Dispatch<VdeFilmV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeFilmV1,
        event: vde_film_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.wishes.extend(match event {
            vde_film_v1::Event::Stop => Some(FilmWish::Stop),
            vde_film_v1::Event::Pause => Some(FilmWish::Pause),
            vde_film_v1::Event::Resume => Some(FilmWish::Resume),
            vde_film_v1::Event::Measure { on } => Some(FilmWish::Measure(on != 0)),

            vde_film_v1::Event::Hear {
                ear: WEnum::Value(ear),
                on,
            } => match ear {
                vde_film_v1::Ear::Computer => Some(FilmWish::Hear(FilmEar::Computer, on != 0)),
                vde_film_v1::Ear::Microphone => Some(FilmWish::Hear(FilmEar::Microphone, on != 0)),
                _ => None,
            },

            _ => None,
        });
    }
}

impl Dispatch<VdeFilmColourV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeFilmColourV1,
        event: vde_film_colour_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_film_colour_v1::Event::Light {
                is_hdr,
                white_nits,
                brightest_nits,
                ..
            } => {
                heard.telling.is_hdr = is_hdr != 0;
                heard.telling.white_nits = white_nits;
                heard.telling.brightest_nits = brightest_nits;
            }

            vde_film_colour_v1::Event::Primaries {
                r_x,
                r_y,
                g_x,
                g_y,
                b_x,
                b_y,
                ..
            } => {
                heard.telling.red = (r_x, r_y);
                heard.telling.green = (g_x, g_y);
                heard.telling.blue = (b_x, b_y);
            }

            vde_film_colour_v1::Event::Done => {
                heard.awaits_the_light = false;
                heard.light = Some(heard.telling);
                heard.news.push(CastNews::Lit(heard.telling));
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_image_copy_capture_frame_v1::Event::PresentationTime {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
            } => {
                let seconds = u64::from(tv_sec_hi) << 32 | u64::from(tv_sec_lo);

                heard.shown = Some(Duration::new(seconds, tv_nsec));
            }

            ext_image_copy_capture_frame_v1::Event::Damage {
                x,
                y,
                width,
                height,
            } => heard.damage.push(Rect::new(x, y, width, height)),

            ext_image_copy_capture_frame_v1::Event::Ready => {
                let shown = heard.shown.take().map_or_else(Instant::now, at_the_clock);

                heard.changed = std::mem::take(&mut heard.damage);

                heard.news.push(CastNews::Taken { shown });
            }

            ext_image_copy_capture_frame_v1::Event::Failed { reason } => {
                heard.damage.clear();
                heard.news.push(match reason.into_result() {
                    Ok(FailureReason::Stopped) => CastNews::Over,
                    _ => CastNews::Failed,
                });
            }

            _ => {}
        }
    }
}

delegate_noop!(Heard: ExtImageCaptureSourceV1);
delegate_noop!(Heard: VdeFilmColoursV1);
delegate_noop!(Heard: VdeFilmFramesV1);
delegate_noop!(Heard: VdePassesV1);
delegate_noop!(Heard: VdeRegionsV1);
delegate_noop!(Heard: ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(Heard: ExtForeignToplevelImageCaptureSourceManagerV1);
delegate_noop!(Heard: ExtImageCopyCaptureManagerV1);
delegate_noop!(Heard: ignore ZwpLinuxDmabufV1);
delegate_noop!(Heard: ignore ZwpLinuxBufferParamsV1);
delegate_noop!(Heard: ignore WlShm);
delegate_noop!(Heard: WlShmPool);
delegate_noop!(Heard: ignore WlBuffer);

#[cfg(test)]
mod tests;

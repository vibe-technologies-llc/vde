use std::{
    collections::HashMap,
    fs::File,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::FileExt,
    },
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::makedev,
    time::{ClockId, clock_gettime},
};
use vde_color::{Described, Display, Primaries, Signal, Stored};
use vde_core::{DeviceNumber, DmaBuf, PlaneLayout, Point, Rect, Rgba, Seen, Size, Turn};
use vde_protocol::server::{
    vde_film_colour_v1::{self, Curve, Primaries as Corners, VdeFilmColourV1},
    vde_film_colours_v1::{self, VdeFilmColoursV1},
    vde_regions_v1::{self, VdeRegionsV1},
};
use vde_render::{
    Canvas, Depth, Framed, Image, Lender, Onto, Paper, Picture, Quad, Renderer, Scene,
};
use wayland_protocols::{
    ext::{
        foreign_toplevel_list::v1::server::{
            ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1,
            ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
        },
        image_capture_source::v1::server::{
            ext_foreign_toplevel_image_capture_source_manager_v1::{
                self, ExtForeignToplevelImageCaptureSourceManagerV1,
            },
            ext_image_capture_source_v1::ExtImageCaptureSourceV1,
            ext_output_image_capture_source_manager_v1::{
                self, ExtOutputImageCaptureSourceManagerV1,
            },
        },
        image_copy_capture::v1::server::{
            ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1, FailureReason},
            ext_image_copy_capture_manager_v1::{self, ExtImageCopyCaptureManagerV1},
            ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
        },
    },
    wp::linux_dmabuf::zv1::server::{
        zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
        zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
    },
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, ListeningSocket, New, Resource,
    WEnum,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_output::WlOutput,
        wl_shm::{self, Format, WlShm},
        wl_shm_pool::{self, WlShmPool},
    },
};

pub const SCREEN: &str = "DP-1";
pub const WINDOW: &str = "vde-3-7";
pub const WHITE_NITS: u32 = 203;
pub const BRIGHTEST_NITS: u32 = 1000;
pub const SEE_THROUGH: u8 = 128;
pub const SIDE: i32 = 8;
pub const COLUMNS: i32 = 5;

pub const SIZE: Size = Size {
    width: COLUMNS * SIDE,
    height: 4 * SIDE,
};

pub const PART: Rect = Rect::new(SIDE, SIDE, 3 * SIDE, 2 * SIDE);

const WHOLE: Rect = Rect {
    origin: Point { x: 0, y: 0 },
    size: SIZE,
};

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    pub name: &'static str,
    pub corners: Primaries,
    pub light: [f64; 3],
}

impl Patch {
    pub const fn area(at: usize) -> Rect {
        let at = at as i32;

        Rect::new(at % COLUMNS * SIDE, at / COLUMNS * SIDE, SIDE, SIDE)
    }
}

pub fn patches() -> Vec<Patch> {
    const GREY: u8 = 128;

    let of = |name, corners, light| Patch {
        name,
        corners,
        light,
    };
    let grey = |name, light: f64| of(name, Primaries::BT709, [light; 3]);
    let nits = |name, nits: u32| grey(name, f64::from(nits) / f64::from(WHITE_NITS));
    let mut all = vec![
        grey("black", 0.0),
        grey("white", 1.0),
        grey(
            "mid grey",
            vde_color::Transfer::REFERENCE.decoded(f64::from(GREY) / 255.0),
        ),
    ];

    for (corners, names) in [
        (Primaries::BT709, ["709 red", "709 green", "709 blue"]),
        (Primaries::DISPLAY_P3, ["P3 red", "P3 green", "P3 blue"]),
        (Primaries::BT2020, ["2020 red", "2020 green", "2020 blue"]),
    ] {
        for (channel, name) in names.into_iter().enumerate() {
            let mut light = [0.0; 3];

            light[channel] = 1.0;
            all.push(of(name, corners, light));
        }
    }

    all.extend([
        nits("100 nits", 100),
        nits("203 nits", 203),
        nits("600 nits", 600),
        nits("1000 nits", 1000),
    ]);
    all
}

#[derive(Clone, Copy, Debug)]
pub struct Card {
    pub render: DeviceNumber,
    pub is_hdr: bool,
}

pub struct Compositor {
    socket: PathBuf,
    is_over: Arc<AtomicBool>,
    other_card: Arc<OtherCard>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct OtherCard {
    takes_over: AtomicBool,
    has_drawn: AtomicBool,
}

impl Compositor {
    pub fn started(folder: &Path, changes: bool) -> Self {
        Self::served(folder, changes, None)
    }

    pub fn lending(folder: &Path, card: Card) -> Self {
        Self::served(folder, false, Some(card))
    }

    pub fn beside_another_card(folder: &Path, card: Card) -> Self {
        Self::served(folder, true, Some(card))
    }

    pub fn leaves_it_to_the_other_card(&self) {
        self.other_card.takes_over.store(true, Ordering::Relaxed);
    }

    pub fn has_the_other_card_drawn(&self) -> bool {
        self.other_card.has_drawn.load(Ordering::Relaxed)
    }

    fn served(folder: &Path, changes: bool, card: Option<Card>) -> Self {
        let socket = folder.join("wayland-0");
        let listening = ListeningSocket::bind_absolute(socket.clone()).unwrap();
        let is_over = Arc::new(AtomicBool::new(false));
        let stops = Arc::clone(&is_over);
        let other_card = Arc::<OtherCard>::default();
        let other = Arc::clone(&other_card);

        let thread = thread::spawn(move || serve(&listening, &stops, &other, changes, card));

        Self {
            socket,
            is_over,
            other_card,
            thread: Some(thread),
        }
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);

        if let Some(Err(panic)) = self.thread.take().map(JoinHandle::join)
            && !thread::panicking()
        {
            std::panic::resume_unwind(panic);
        }
    }
}

struct Session {
    raw: ExtImageCopyCaptureSessionV1,
    has_floats: bool,
    kind: Kind,
    display: Display,
    canvas: Option<((Depth, bool), Canvas)>,
    has_pictures_taken: bool,
}

struct Frame {
    session: u32,
}

#[derive(Clone)]
struct Pool {
    memory: Arc<File>,
}

struct Shared {
    memory: Arc<File>,
    offset: u64,
    stride: usize,
    format: Format,
}

#[derive(Clone, Copy)]
enum Kind {
    Screen,
    Window,
    Region(Rect),
}

impl Kind {
    const fn size(self) -> Size {
        match self {
            Self::Region(part) => part.size,
            Self::Screen | Self::Window => SIZE,
        }
    }
}

struct Lent {
    number: u32,
}

struct Params {
    number: u32,
}

#[derive(Default)]
struct Given {
    memory: Option<OwnedFd>,
    modifier: u64,
    planes: Vec<PlaneLayout>,
}

struct Lending {
    device: u64,
    layouts: Vec<(u32, Vec<u64>)>,
    params: HashMap<u32, Given>,
    papers: HashMap<u32, (Rc<Paper>, Depth, u64)>,
    numbered: u32,
    has_gone_over: bool,
}

impl Lending {
    fn of(card: Card) -> Self {
        let lender = Lender::open(Some(card.render)).unwrap();
        let layouts = [
            (DmaBuf::XRGB8888, Depth::Eight),
            (DmaBuf::ARGB8888, Depth::Eight),
            (DmaBuf::XRGB2101010, Depth::Ten),
            (DmaBuf::XBGR16161616F, Depth::Half),
        ]
        .map(|(format, depth)| {
            let modifiers = lender.modifiers_of_one_plane_in(SIZE, depth).unwrap();

            (format, modifiers)
        })
        .to_vec();

        Self {
            device: makedev(card.render.major, card.render.minor),
            layouts,
            params: HashMap::new(),
            papers: HashMap::new(),
            numbered: 0,
            has_gone_over: false,
        }
    }

    fn goes_over_to_the_other_card(&mut self) {
        self.device += 1;
        self.has_gone_over = true;

        for (_, modifiers) in &mut self.layouts {
            modifiers.retain(|modifier| *modifier == DmaBuf::LINEAR);
        }
    }

    fn draws_on(&self, modifier: u64) -> bool {
        self.layouts
            .iter()
            .any(|(_, modifiers)| modifiers.contains(&modifier))
    }

    fn told_to(&self, session: &ExtImageCopyCaptureSessionV1, has_floats: bool) {
        session.dmabuf_device(self.device.to_ne_bytes().to_vec());

        for (format, modifiers) in &self.layouts {
            if *format != DmaBuf::XBGR16161616F || has_floats {
                let modifiers = modifiers.iter().flat_map(|one| one.to_ne_bytes()).collect();

                session.dmabuf_format(*format, modifiers);
            }
        }
    }
}

struct State {
    renderer: Renderer,
    of_a_screen: Scene,
    of_a_window: Scene,
    of_a_region: Scene,
    sessions: HashMap<u32, Session>,
    attached: HashMap<u32, WlBuffer>,
    numbered: u32,
    changes: bool,
    lending: Option<Lending>,
    other_card: Arc<OtherCard>,
    is_hdr: bool,
}

fn serve(
    listening: &ListeningSocket,
    is_over: &AtomicBool,
    other_card: &Arc<OtherCard>,
    changes: bool,
    card: Option<Card>,
) {
    let mut display = wayland_server::Display::<State>::new().unwrap();

    let handle = display.handle();
    let renderer = match card {
        Some(card) => Renderer::open(Some(card.render)),
        None => Renderer::open_to_draw(),
    }
    .unwrap();
    let (of_a_screen, of_a_window) = scenes(&renderer, WHOLE);
    let (of_a_region, _) = scenes(&renderer, PART);

    let mut state = State {
        renderer,
        of_a_screen,
        of_a_window,
        of_a_region,
        sessions: HashMap::new(),
        attached: HashMap::new(),
        numbered: 0,
        changes,
        lending: card.map(Lending::of),
        other_card: Arc::clone(other_card),
        is_hdr: card.is_none_or(|card| card.is_hdr),
    };

    if card.is_some() {
        handle.create_global::<State, ZwpLinuxDmabufV1, ()>(3, ());
    }

    handle.create_global::<State, WlShm, ()>(1, ());
    handle.create_global::<State, WlOutput, ()>(4, ());
    handle.create_global::<State, ExtOutputImageCaptureSourceManagerV1, ()>(1, ());
    handle.create_global::<State, ExtForeignToplevelListV1, ()>(1, ());
    handle.create_global::<State, ExtForeignToplevelImageCaptureSourceManagerV1, ()>(1, ());
    handle.create_global::<State, ExtImageCopyCaptureManagerV1, ()>(1, ());
    handle.create_global::<State, VdeFilmColoursV1, ()>(1, ());
    handle.create_global::<State, VdeRegionsV1, ()>(1, ());

    while !is_over.load(Ordering::Relaxed) {
        while let Some(stream) = listening.accept().unwrap() {
            display
                .handle()
                .insert_client(stream, Arc::new(()))
                .unwrap();
        }

        if other_card.takes_over.swap(false, Ordering::Relaxed) {
            state.goes_over_to_the_other_card();
        }

        display.dispatch_clients(&mut state).unwrap();
        display.flush_clients().unwrap();

        let soon = Timespec {
            tv_sec: 0,
            tv_nsec: 2_000_000,
        };
        let poll_fd = display.backend().poll_fd().try_clone_to_owned().unwrap();
        let mut polled = [PollFd::from_borrowed_fd(poll_fd.as_fd(), PollFlags::IN)];

        poll(&mut polled, Some(&soon)).unwrap();
    }
}

fn scenes(renderer: &Renderer, seen: Rect) -> (Scene, Scene) {
    let moved = |area: Rect| Rect {
        origin: Point {
            x: area.origin.x - seen.origin.x,
            y: area.origin.y - seen.origin.y,
        },
        ..area
    };
    let mut screen = Scene::default();
    let mut window = Scene::default();

    window.framed = Some(Framed::see_through(SIZE));

    screen.quad(Quad {
        area: moved(WHOLE),
        colour: Rgba::opaque(0, 0, 0),
        corner: 0,
    });

    let patches = patches();

    for (at, patch) in patches.iter().enumerate() {
        let image = Image {
            area: moved(Patch::area(at)),
            seen: Seen::WHOLE,
            picture: picture_of(renderer, patch.light),
            opacity: 1.0,
            colours: Described {
                primaries: patch.corners,
                signal: Signal::Linear,
                nits: Signal::Linear.usual_nits(),
                brightest: None,
                target: None,
            },
            stored: Stored::default(),
            is_opaque: false,
        };

        screen.image(image.clone());
        window.image(image);
    }

    window.quad(Quad {
        area: moved(Patch::area(patches.len())),
        colour: Rgba {
            alpha: SEE_THROUGH,
            ..Rgba::opaque(255, 255, 255)
        },
        corner: 0,
    });
    (screen, window)
}

fn picture_of(renderer: &Renderer, [red, green, blue]: [f64; 3]) -> Picture {
    let picture = renderer
        .picture_in(
            Size {
                width: 1,
                height: 1,
            },
            Depth::Half,
            false,
        )
        .unwrap();
    let texel: Vec<u8> = [red, green, blue, 1.0]
        .into_iter()
        .flat_map(|light| half_of(light).to_le_bytes())
        .collect();

    picture
        .fill(8, |bytes| {
            bytes.copy_from_slice(&texel);
            Ok(())
        })
        .unwrap();
    picture
}

pub fn half_of(value: f64) -> u16 {
    const SMALLEST_NORMAL: f64 = 1.0 / 16_384.0;

    let sign = if value.is_sign_negative() { 0x8000 } else { 0 };
    let value = value.abs().min(65_504.0);

    if value < SMALLEST_NORMAL {
        return sign | (value * 16_777_216.0).round() as u16;
    }

    let exponent = value.log2().floor() as i32;
    let fraction = ((value / f64::from(exponent).exp2() - 1.0) * 1024.0).round() as u16;

    sign | (((exponent + 15) as u16) << 10).wrapping_add(fraction)
}

impl State {
    fn goes_over_to_the_other_card(&mut self) {
        let Some(lending) = &mut self.lending else {
            return;
        };

        lending.goes_over_to_the_other_card();

        for session in self.sessions.values() {
            announced(
                &session.raw,
                session.kind.size(),
                session.has_floats,
                Some(lending),
            );
        }
    }

    fn take(&mut self, frame: &ExtImageCopyCaptureFrameV1, of: u32) {
        let Some(buffer) = self.attached.remove(&frame.id().protocol_id()) else {
            return;
        };
        let Some(session) = self.sessions.get_mut(&of) else {
            return;
        };

        let is_refused = buffer.data::<Lent>().is_some_and(|lent| {
            let lending = self.lending.as_ref().unwrap();

            !lending.draws_on(lending.papers[&lent.number].2)
        });

        if is_refused {
            frame.failed(FailureReason::BufferConstraints);
            return;
        }

        if session.has_pictures_taken && !self.changes {
            return;
        }

        session.has_pictures_taken = true;

        let lent = buffer.data::<Lent>().map(|lent| {
            let (paper, depth, _) = &self.lending.as_ref().unwrap().papers[&lent.number];

            (Rc::clone(paper), *depth)
        });
        let depth = match &lent {
            Some((_, depth)) => *depth,

            None => match buffer.data::<Shared>().unwrap().format {
                Format::Xrgb2101010 => Depth::Ten,
                Format::Xbgr16161616f => Depth::Half,
                _ => Depth::Eight,
            },
        };

        let kind = (depth, lent.is_some());
        let size = session.kind.size();
        let scene = match session.kind {
            Kind::Screen => &self.of_a_screen,
            Kind::Window => &self.of_a_window,
            Kind::Region(_) => &self.of_a_region,
        };

        let canvas = match &mut session.canvas {
            Some((of, canvas)) if *of == kind => canvas,

            empty => {
                let onto = Onto {
                    size,
                    depth,
                    turn: Turn::Upright,
                };
                let canvas = if lent.is_some() {
                    self.renderer.canvas_for_papers(onto, &session.display)
                } else {
                    self.renderer.canvas_to_read(onto, &session.display)
                };

                &mut empty.insert((kind, canvas.unwrap())).1
            }
        };

        if let Some((paper, _)) = lent {
            let drawn = canvas.draw_onto(scene, &paper).unwrap();

            wait_for(Some(&drawn.expect("the card tells when it has drawn")));

            if self
                .lending
                .as_ref()
                .is_some_and(|lending| lending.has_gone_over)
            {
                self.other_card.has_drawn.store(true, Ordering::Relaxed);
            }
        } else {
            let drawn = canvas.draw_to_read(scene).unwrap();

            wait_for(drawn.as_ref());
            written_into(buffer.data::<Shared>().unwrap(), (size, depth), canvas);
        }

        told_that_it_is_ready(frame, size);
    }
}

fn written_into(shared: &Shared, (size, depth): (Size, Depth), canvas: &mut Canvas) {
    let rows = canvas.read().unwrap().unwrap();
    let row = size.width as usize * depth.bytes_of_a_pixel();

    for (at, bytes) in rows.chunks_exact(row).enumerate() {
        shared
            .memory
            .write_all_at(bytes, shared.offset + (at * shared.stride) as u64)
            .unwrap();
    }
}

fn wait_for(fence: Option<&OwnedFd>) {
    let Some(fence) = fence else {
        return;
    };
    let mut polled = [PollFd::from_borrowed_fd(fence.as_fd(), PollFlags::IN)];
    let patience = Timespec {
        tv_sec: 5,
        tv_nsec: 0,
    };

    assert_eq!(
        poll(&mut polled, Some(&patience)),
        Ok(1),
        "nothing was drawn"
    );
}

fn told_that_it_is_ready(frame: &ExtImageCopyCaptureFrameV1, size: Size) {
    let now = Duration::try_from(clock_gettime(ClockId::Monotonic)).unwrap();
    let seconds = now.as_secs();

    frame.damage(0, 0, size.width, size.height);
    frame.presentation_time((seconds >> 32) as u32, seconds as u32, now.subsec_nanos());
    frame.ready();
}

fn announced(
    session: &ExtImageCopyCaptureSessionV1,
    size: Size,
    has_floats: bool,
    lending: Option<&Lending>,
) {
    session.buffer_size(size.width as u32, size.height as u32);
    session.shm_format(Format::Argb8888);
    session.shm_format(Format::Xrgb8888);
    session.shm_format(Format::Xrgb2101010);

    if has_floats {
        session.shm_format(Format::Xbgr16161616f);
    }

    if let Some(lending) = lending {
        lending.told_to(session, has_floats);
    }

    session.done();
}

macro_rules! offered {
    ($interface:ty, $bound:expr) => {
        impl GlobalDispatch<$interface, ()> for State {
            fn bind(
                _: &mut Self,
                handle: &DisplayHandle,
                client: &Client,
                new: New<$interface>,
                (): &(),
                data: &mut DataInit<'_, Self>,
            ) {
                let bound: fn(&DisplayHandle, &Client, $interface) = $bound;

                bound(handle, client, data.init(new, ()));
            }
        }
    };
}

offered!(WlShm, |_, _, shm| {
    shm.format(Format::Argb8888);
    shm.format(Format::Xrgb8888);
});
offered!(WlOutput, |_, _, output| {
    output.name(SCREEN.to_owned());
    output.done();
});
offered!(ExtOutputImageCaptureSourceManagerV1, |_, _, _| {});
offered!(ExtForeignToplevelImageCaptureSourceManagerV1, |_, _, _| {});
offered!(ExtImageCopyCaptureManagerV1, |_, _, _| {});
offered!(VdeFilmColoursV1, |_, _, _| {});
offered!(VdeRegionsV1, |_, _, _| {});
offered!(ZwpLinuxDmabufV1, |_, _, _| {});
offered!(ExtForeignToplevelListV1, |handle, client, list| {
    let window = client
        .create_resource::<ExtForeignToplevelHandleV1, (), State>(handle, list.version(), ())
        .unwrap();

    list.toplevel(&window);
    window.identifier(WINDOW.to_owned());
    window.title("Patches".to_owned());
    window.app_id("patches".to_owned());
    window.done();
});

macro_rules! heeds_nothing {
    ($($interface:ty),*) => {$(
        impl Dispatch<$interface, ()> for State {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &$interface,
                _: <$interface as Resource>::Request,
                (): &(),
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
            }
        }
    )*};
}

heeds_nothing!(WlOutput, ExtForeignToplevelHandleV1);

impl Dispatch<ExtForeignToplevelListV1, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        list: &ExtForeignToplevelListV1,
        request: ext_foreign_toplevel_list_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if matches!(request, ext_foreign_toplevel_list_v1::Request::Stop) {
            list.finished();
        }
    }
}

impl Dispatch<ExtImageCaptureSourceV1, Kind> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtImageCaptureSourceV1,
        _: <ExtImageCaptureSourceV1 as Resource>::Request,
        _: &Kind,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ExtOutputImageCaptureSourceManagerV1, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtOutputImageCaptureSourceManagerV1,
        request: ext_output_image_capture_source_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let ext_output_image_capture_source_manager_v1::Request::CreateSource {
            source, ..
        } = request
        {
            data.init(source, Kind::Screen);
        }
    }
}

impl Dispatch<ExtForeignToplevelImageCaptureSourceManagerV1, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtForeignToplevelImageCaptureSourceManagerV1,
        request: ext_foreign_toplevel_image_capture_source_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let ext_foreign_toplevel_image_capture_source_manager_v1::Request::CreateSource {
            source,
            ..
        } = request
        {
            data.init(source, Kind::Window);
        }
    }
}

impl Dispatch<VdeRegionsV1, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeRegionsV1,
        request: vde_regions_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let vde_regions_v1::Request::CreateSource {
            source,
            screen,
            of_width,
            of_height,
            x,
            y,
            width,
            height,
        } = request
        {
            let part = Rect::new(x, y, width, height);

            assert_eq!(
                (screen.as_str(), of_width, of_height),
                (SCREEN, SIZE.width, SIZE.height)
            );
            assert_eq!(part, PART);

            data.init(source, Kind::Region(part));
        }
    }
}

impl Dispatch<ExtImageCopyCaptureManagerV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureManagerV1,
        request: ext_image_copy_capture_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let ext_image_copy_capture_manager_v1::Request::CreateSession {
            session, source, ..
        } = request
        {
            state.numbered += 1;

            let number = state.numbered;
            let kind = *source.data::<Kind>().unwrap();

            let session = data.init(session, number);

            announced(&session, kind.size(), false, state.lending.as_ref());
            state.sessions.insert(
                number,
                Session {
                    raw: session,
                    has_floats: false,
                    kind,
                    display: Display::SRGB,
                    canvas: None,
                    has_pictures_taken: false,
                },
            );
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, u32> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureSessionV1,
        request: ext_image_copy_capture_session_v1::Request,
        number: &u32,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_image_copy_capture_session_v1::Request::CreateFrame { frame } => {
                data.init(frame, Frame { session: *number });
            }

            ext_image_copy_capture_session_v1::Request::Destroy => {
                state.sessions.remove(number);
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, Frame> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &ExtImageCopyCaptureFrameV1,
        request: ext_image_copy_capture_frame_v1::Request,
        of: &Frame,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_image_copy_capture_frame_v1::Request::AttachBuffer { buffer } => {
                state.attached.insert(frame.id().protocol_id(), buffer);
            }

            ext_image_copy_capture_frame_v1::Request::Capture => state.take(frame, of.session),
            _ => {}
        }
    }
}

impl Dispatch<VdeFilmColoursV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &VdeFilmColoursV1,
        request: vde_film_colours_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let vde_film_colours_v1::Request::GetColours { id, session } = request {
            let number = *session.data::<u32>().unwrap();
            let colour = data.init(id, number);
            let millionths = |side: f64| (side * 1e6).round() as i32;
            let panel = Primaries::DISPLAY_P3;

            let [red, green, blue, white] = [panel.red, panel.green, panel.blue, panel.white]
                .map(|corner| (millionths(corner.x), millionths(corner.y)));

            colour.light(u32::from(state.is_hdr), WHITE_NITS, 50, BRIGHTEST_NITS);
            colour.primaries(
                red.0, red.1, green.0, green.1, blue.0, blue.1, white.0, white.1,
            );
            colour.done();

            let size = state.sessions[&number].kind.size();

            announced(&session, size, true, state.lending.as_ref());

            if let Some(known) = state.sessions.get_mut(&number) {
                known.has_floats = true;
            }
        }
    }
}

impl Dispatch<VdeFilmColourV1, u32> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &VdeFilmColourV1,
        request: vde_film_colour_v1::Request,
        number: &u32,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let vde_film_colour_v1::Request::Set {
            curve,
            primaries,
            white_nits,
            brightest_nits,
        } = request
        else {
            return;
        };

        let (WEnum::Value(curve), WEnum::Value(primaries)) = (curve, primaries) else {
            panic!("colours none of those listed");
        };
        let corners = match primaries {
            Corners::Bt709 => Primaries::BT709,
            Corners::DisplayP3 => Primaries::DISPLAY_P3,
            Corners::Bt2020 => Primaries::BT2020,
            _ => panic!("corners none of those listed"),
        };

        let display = match curve {
            Curve::Srgb => Display::srgb(corners),
            Curve::Linear => Display::linear(corners),
            Curve::Pq => Display::pq(corners, f64::from(white_nits), f64::from(brightest_nits)),
            _ => panic!("a curve none of those listed"),
        };

        if let Some(session) = state.sessions.get_mut(number) {
            session.display = display;
            session.canvas = None;
        }
    }
}

impl Dispatch<WlShm, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlShm,
        request: wl_shm::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm::Request::CreatePool { id, fd, .. } = request {
            data.init(
                id,
                Pool {
                    memory: Arc::new(File::from(fd)),
                },
            );
        }
    }
}

impl Dispatch<WlShmPool, Pool> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlShmPool,
        request: wl_shm_pool::Request,
        pool: &Pool,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm_pool::Request::CreateBuffer {
            id,
            offset,
            stride,
            format: WEnum::Value(format),
            ..
        } = request
        {
            data.init(
                id,
                Shared {
                    memory: Arc::clone(&pool.memory),
                    offset: offset as u64,
                    stride: stride as usize,
                    format,
                },
            );
        }
    }
}

impl Dispatch<WlBuffer, Shared> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlBuffer,
        _: wl_buffer::Request,
        _: &Shared,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ZwpLinuxDmabufV1,
        request: zwp_linux_dmabuf_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_linux_dmabuf_v1::Request::CreateParams { params_id } = request {
            let lending = state.lending.as_mut().unwrap();

            lending.numbered += 1;
            data.init(
                params_id,
                Params {
                    number: lending.numbered,
                },
            );
        }
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, Params> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ZwpLinuxBufferParamsV1,
        request: zwp_linux_buffer_params_v1::Request,
        params: &Params,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let lending = state.lending.as_mut().unwrap();

        match request {
            zwp_linux_buffer_params_v1::Request::Add {
                fd,
                offset,
                stride,
                modifier_hi,
                modifier_lo,
                ..
            } => {
                let given = lending.params.entry(params.number).or_default();

                given.memory.get_or_insert(fd);
                given.modifier = u64::from(modifier_hi) << 32 | u64::from(modifier_lo);
                given.planes.push(PlaneLayout { offset, stride });
            }

            zwp_linux_buffer_params_v1::Request::CreateImmed {
                buffer_id,
                width,
                height,
                format,
                ..
            } => {
                let Given {
                    memory,
                    modifier,
                    planes,
                } = lending.params.remove(&params.number).unwrap();

                let memory = DmaBuf {
                    memory: memory.unwrap(),
                    memory_of_colour: None,
                    size: Size { width, height },
                    format,
                    modifier,
                    planes,
                };
                let depth = match format {
                    DmaBuf::XRGB2101010 => Depth::Ten,
                    DmaBuf::XBGR16161616F => Depth::Half,
                    _ => Depth::Eight,
                };
                let paper = state.renderer.paper(&memory).unwrap();

                lending
                    .papers
                    .insert(params.number, (paper, depth, modifier));
                data.init(
                    buffer_id,
                    Lent {
                        number: params.number,
                    },
                );
            }

            _ => {}
        }
    }
}

impl Dispatch<WlBuffer, Lent> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlBuffer,
        _: wl_buffer::Request,
        _: &Lent,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

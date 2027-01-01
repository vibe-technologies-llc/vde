use std::{
    collections::HashMap,
    fs::File,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::FileExt,
    },
    path::Path,
    rc::Rc,
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    time::{ClockId, clock_gettime},
};
use vde_color::Display as Colours;
use vde_core::{DmaBuf, PlaneLayout, Rect, Rgba, Size};
use vde_render::{Canvas, Onto, Paper, Quad, Renderer, Scene};
use wayland_protocols::{
    ext::{
        image_capture_source::v1::server::{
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
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New,
    Resource, WEnum,
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::{self, WlOutput},
        wl_shm::{self, Format, WlShm},
        wl_shm_pool::{self, WlShmPool},
    },
};

pub const SCREENS: [&str; 2] = ["DP-1", "DP-2"];
pub const SIZE: Size = Size {
    width: 331,
    height: 217,
};
pub const SIDE: i32 = 32;
pub const ON_THE_CARD: Rgba = Rgba::opaque(200, 30, 40);
pub const IN_MEMORY: Rgba = Rgba::opaque(30, 60, 210);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Card {
    #[default]
    TheSame,
    SharesNoLayout,
    NamesNoLayout,
    TakesNoMemory,
    TakesNothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handed {
    OnTheCard,
    InMemory,
    Refused,
}

#[derive(Default)]
struct Shared {
    cards: [Card; 2],
    has_moved: bool,
    handed: [Vec<Handed>; 2],
    is_over: bool,
}

pub struct Compositor {
    shared: Arc<Mutex<Shared>>,
    thread: Option<JoinHandle<()>>,
}

impl Compositor {
    pub fn started(folder: &Path, cards: [Card; 2]) -> Self {
        let listening = ListeningSocket::bind_absolute(folder.join("wayland-0")).unwrap();
        let shared = Arc::new(Mutex::new(Shared {
            cards,
            ..Shared::default()
        }));
        let served = Arc::clone(&shared);

        Self {
            shared,
            thread: Some(thread::spawn(move || serve(&listening, &served))),
        }
    }

    pub fn moves_to(&self, screen: usize, card: Card) {
        let mut shared = self.shared.lock();

        shared.cards[screen] = card;
        shared.has_moved = true;
    }

    pub fn handed(&self, screen: usize) -> Vec<Handed> {
        self.shared.lock().handed[screen].clone()
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        self.shared.lock().is_over = true;

        if let Some(Err(panic)) = self.thread.take().map(JoinHandle::join)
            && !thread::panicking()
        {
            std::panic::resume_unwind(panic);
        }
    }
}

pub fn colour_at(at: i32) -> Rgba {
    let part = |steps: i32| (at * steps % 200 + 25) as u8;

    Rgba::opaque(part(37), part(91), part(151))
}

pub const fn columns() -> i32 {
    SIZE.width.div_euclid(SIDE) + 1
}

const fn rows() -> i32 {
    SIZE.height.div_euclid(SIDE) + 1
}

fn scene(marked: Rgba) -> Scene {
    let mut scene = Scene::default();

    for at in 0..columns() * rows() {
        scene.quad(Quad {
            area: Rect::new(
                at % columns() * SIDE,
                at / columns() * SIDE,
                SIZE.width,
                SIZE.height,
            ),
            colour: if at == 0 { marked } else { colour_at(at) },
            corner: 0,
        });
    }

    scene
}

struct Pool(Arc<File>);

struct Written {
    memory: Arc<File>,
    offset: u64,
    stride: i32,
    size: Size,
    format: Format,
}

struct Lent(u32);

struct Params(u32);

struct Screen(usize);

#[derive(Default)]
struct Given {
    memory: Option<OwnedFd>,
    modifier: u64,
    planes: Vec<PlaneLayout>,
}

struct State {
    renderer: Renderer,
    canvas: Canvas,
    reader: Canvas,
    modifiers: Vec<u64>,
    sessions: Vec<(ExtImageCopyCaptureSessionV1, usize)>,
    attached: HashMap<u32, WlBuffer>,
    given: HashMap<u32, Given>,
    papers: HashMap<u32, Rc<Paper>>,
    numbered: u32,
    shared: Arc<Mutex<Shared>>,
}

fn serve(listening: &ListeningSocket, shared: &Arc<Mutex<Shared>>) {
    const SOON: Timespec = Timespec {
        tv_sec: 0,
        tv_nsec: 2_000_000,
    };

    let renderer = Renderer::open(None).unwrap();
    let onto = Onto::plain(SIZE);

    let mut display = Display::<State>::new().unwrap();
    let mut state = State {
        canvas: renderer.canvas_for_papers(onto, &Colours::SRGB).unwrap(),
        reader: renderer.canvas_to_read(onto, &Colours::SRGB).unwrap(),
        modifiers: renderer.modifiers(SIZE).unwrap(),
        renderer,
        sessions: Vec::new(),
        attached: HashMap::new(),
        given: HashMap::new(),
        papers: HashMap::new(),
        numbered: 0,
        shared: Arc::clone(shared),
    };

    let handle = display.handle();

    for screen in 0..SCREENS.len() {
        handle.create_global::<State, WlOutput, usize>(4, screen);
    }

    handle.create_global::<State, WlShm, ()>(1, ());
    handle.create_global::<State, ZwpLinuxDmabufV1, ()>(3, ());
    handle.create_global::<State, ExtOutputImageCaptureSourceManagerV1, ()>(1, ());
    handle.create_global::<State, ExtImageCopyCaptureManagerV1, ()>(1, ());

    while !shared.lock().is_over {
        while let Some(stream) = listening.accept().unwrap() {
            display
                .handle()
                .insert_client(stream, Arc::new(()))
                .unwrap();
        }

        if std::mem::take(&mut shared.lock().has_moved) {
            for (session, screen) in &state.sessions {
                state.tells(session, *screen);
            }
        }

        display.dispatch_clients(&mut state).unwrap();
        display.flush_clients().unwrap();

        let waits_on = display.backend().poll_fd().try_clone_to_owned().unwrap();

        poll(
            &mut [PollFd::from_borrowed_fd(waits_on.as_fd(), PollFlags::IN)],
            Some(&SOON),
        )
        .unwrap();
    }
}

impl State {
    fn tells(&self, session: &ExtImageCopyCaptureSessionV1, screen: usize) {
        const OF_NO_CARD: u64 = 0x00ff_ffff_ffff_fff0;

        let card = self.shared.lock().cards[screen];
        let named = match card {
            Card::TheSame | Card::TakesNoMemory | Card::TakesNothing => &self.modifiers[..],
            Card::SharesNoLayout => &[OF_NO_CARD],
            Card::NamesNoLayout => &[],
        };

        session.buffer_size(SIZE.width.unsigned_abs(), SIZE.height.unsigned_abs());
        session.shm_format(Format::Xrgb8888);

        if card != Card::NamesNoLayout {
            session.dmabuf_device((card as u64).to_ne_bytes().to_vec());
            session.dmabuf_format(
                DmaBuf::XRGB8888,
                named.iter().flat_map(|one| one.to_ne_bytes()).collect(),
            );
        }

        session.done();
    }

    fn takes(&mut self, frame: &ExtImageCopyCaptureFrameV1, screen: usize) {
        let buffer = self.attached.remove(&frame.id().protocol_id()).unwrap();
        let card = self.shared.lock().cards[screen];

        let handed = match (buffer.data::<Lent>(), buffer.data::<Written>()) {
            (Some(lent), _) if card == Card::TheSame => {
                self.draws_onto(lent.0);
                Handed::OnTheCard
            }

            (None, Some(written)) if card != Card::TakesNothing => {
                self.writes_into(written);
                Handed::InMemory
            }

            _ => Handed::Refused,
        };

        self.shared.lock().handed[screen].push(handed);

        if handed == Handed::Refused {
            frame.failed(match card {
                Card::TakesNoMemory | Card::TakesNothing => FailureReason::Unknown,
                _ => FailureReason::BufferConstraints,
            });
            return;
        }

        let now = Duration::try_from(clock_gettime(ClockId::Monotonic)).unwrap();
        let seconds = now.as_secs();

        frame.damage(0, 0, SIZE.width, SIZE.height);
        frame.presentation_time((seconds >> 32) as u32, seconds as u32, now.subsec_nanos());
        frame.ready();
    }

    fn draws_onto(&mut self, lent: u32) {
        let drawn = self
            .canvas
            .draw_onto(&scene(ON_THE_CARD), &self.papers[&lent])
            .unwrap();

        waits_for(drawn.as_ref());
    }

    fn writes_into(&mut self, written: &Written) {
        const MEANS_NOTHING: u8 = 3;

        assert_eq!((written.size, written.format), (SIZE, Format::Xrgb8888));

        let drawn = self.reader.draw_to_read(&scene(IN_MEMORY)).unwrap();

        waits_for(drawn.as_ref());

        let row = SIZE.width as usize * 4;
        let mut bytes = self.reader.read().unwrap().unwrap().to_vec();

        for [.., alpha] in bytes.as_chunks_mut::<4>().0 {
            *alpha = MEANS_NOTHING;
        }

        for (at, bytes) in (0..).zip(bytes.chunks_exact(row)) {
            written
                .memory
                .write_all_at(
                    bytes,
                    written.offset + at * u64::from(written.stride.unsigned_abs()),
                )
                .unwrap();
        }
    }
}

fn waits_for(drawn: Option<&OwnedFd>) {
    if let Some(drawn) = drawn {
        poll(
            &mut [PollFd::from_borrowed_fd(drawn.as_fd(), PollFlags::IN)],
            None,
        )
        .unwrap();
    }
}

macro_rules! offered {
    ($($interface:ty),*) => {$(
        impl GlobalDispatch<$interface, ()> for State {
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                new: New<$interface>,
                (): &(),
                data: &mut DataInit<'_, Self>,
            ) {
                data.init(new, ());
            }
        }
    )*};
}

offered!(
    WlShm,
    ZwpLinuxDmabufV1,
    ExtOutputImageCaptureSourceManagerV1,
    ExtImageCopyCaptureManagerV1
);

macro_rules! heeds_nothing {
    ($($interface:ty, $held:ty);*) => {$(
        impl Dispatch<$interface, $held> for State {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &$interface,
                _: <$interface as Resource>::Request,
                _: &$held,
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
            }
        }
    )*};
}

heeds_nothing!(ExtImageCaptureSourceV1, Screen; WlBuffer, Written; WlBuffer, Lent);

impl GlobalDispatch<WlOutput, usize> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlOutput>,
        screen: &usize,
        data: &mut DataInit<'_, Self>,
    ) {
        let output = data.init(new, Screen(*screen));

        output.name(SCREENS[*screen].to_owned());
        output.done();
    }
}

impl Dispatch<WlOutput, Screen> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlOutput,
        _: wl_output::Request,
        _: &Screen,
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
            source,
            output,
        } = request
        {
            data.init(source, Screen(output.data::<Screen>().unwrap().0));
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
            let screen = source.data::<Screen>().unwrap().0;
            let session = data.init(session, Screen(screen));

            state.tells(&session, screen);
            state.sessions.push((session, screen));
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, Screen> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        raw: &ExtImageCopyCaptureSessionV1,
        request: ext_image_copy_capture_session_v1::Request,
        screen: &Screen,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_image_copy_capture_session_v1::Request::CreateFrame { frame } => {
                data.init(frame, Screen(screen.0));
            }

            ext_image_copy_capture_session_v1::Request::Destroy => {
                state.sessions.retain(|(known, _)| known != raw);
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, Screen> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &ExtImageCopyCaptureFrameV1,
        request: ext_image_copy_capture_frame_v1::Request,
        screen: &Screen,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_image_copy_capture_frame_v1::Request::AttachBuffer { buffer } => {
                state.attached.insert(frame.id().protocol_id(), buffer);
            }

            ext_image_copy_capture_frame_v1::Request::Capture => state.takes(frame, screen.0),
            _ => {}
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
            data.init(id, Pool(Arc::new(File::from(fd))));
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
            width,
            height,
            stride,
            format: WEnum::Value(format),
        } = request
        {
            data.init(
                id,
                Written {
                    memory: Arc::clone(&pool.0),
                    offset: offset as u64,
                    stride,
                    size: Size { width, height },
                    format,
                },
            );
        }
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
            state.numbered += 1;
            data.init(params_id, Params(state.numbered));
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
        match request {
            zwp_linux_buffer_params_v1::Request::Add {
                fd,
                offset,
                stride,
                modifier_hi,
                modifier_lo,
                ..
            } => {
                let given = state.given.entry(params.0).or_default();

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
                } = state.given.remove(&params.0).unwrap();

                let memory = DmaBuf {
                    memory: memory.unwrap(),
                    memory_of_colour: None,
                    size: Size { width, height },
                    format,
                    modifier,
                    planes,
                };

                state
                    .papers
                    .insert(params.0, state.renderer.paper(&memory).unwrap());
                data.init(buffer_id, Lent(params.0));
            }

            _ => {}
        }
    }
}

mod across;
mod answering;
mod arranging;
mod asked_keys;
mod asking;
mod beating;
mod blurring;
mod bounds;
mod capture;
mod cards;
mod clipboard;
mod colours;
mod corners;
mod desks;
mod dragging;
mod dressing;
mod elsewhere;
mod family;
mod filling;
mod films;
mod flashing;
mod focus;
mod following;
mod frames;
mod full_desk;
mod games;
mod gamma;
mod gestures;
mod hands;
mod heads;
mod headsets;
mod idle;
mod inhibiting;
mod knobs;
mod launcher;
mod layer;
mod leaves;
mod leaving;
mod locking;
mod macros;
mod manners;
mod miniatures;
mod moving;
mod offering;
mod overview;
mod pacing;
mod panels;
mod parts;
mod passes;
mod pointers;
mod pointings;
mod powers;
mod press;
mod reader;
mod regions;
mod remote;
mod representation;
mod returning;
mod ruling;
mod screens;
mod seen_panels;
mod sessions;
mod sight;
mod snapping;
mod switcher_drawn;
mod switching;
mod tablets;
mod toplevels;
mod touching;
mod unused;
mod veiling;
mod voiced;
mod wanting;
mod watcher;
mod writing;
mod x11;
mod yuv;

use std::{
    collections::HashSet,
    fs::File,
    io::Write,
    os::{
        fd::{AsFd, OwnedFd},
        unix::{fs::FileExt, net::UnixStream},
    },
    sync::Arc,
    time::Duration,
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
};
use vde_config::{Permitted, Powers, Strangers};
use vde_core::{DeviceNumber, DmaBuf, Layout, Point, Rect, Scale, Seen, Size, Turn};
use vde_input::{Input, Keys};
use vde_kms::{Card, Timeline, Timelines, cards};
use vde_protocol::client::vde_shell_surface_v1::VdeShellSurfaceV1;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    event_created_child,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_callback::{self, WlCallback},
        wl_compositor::WlCompositor,
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::{self, WlDataOffer},
        wl_data_source::{self, WlDataSource},
        wl_keyboard::{self, KeyState, WlKeyboard},
        wl_output::{self, Transform, WlOutput},
        wl_pointer::{self, ButtonState, WlPointer},
        wl_region::WlRegion,
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface,
        wl_surface::{self, WlSurface},
    },
};
use wayland_protocols::{
    ext::{
        foreign_toplevel_list::v1::client::ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1,
        image_copy_capture::v1::client::ext_image_copy_capture_frame_v1::FailureReason,
    },
    wp::{
        drm_lease::v1::client::wp_drm_lease_connector_v1::WpDrmLeaseConnectorV1,
        fractional_scale::v1::client::{
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        linux_dmabuf::zv1::client::{
            zwp_linux_buffer_params_v1::{self, Flags, ZwpLinuxBufferParamsV1},
            zwp_linux_dmabuf_feedback_v1::{self, TrancheFlags, ZwpLinuxDmabufFeedbackV1},
            zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        },
        linux_drm_syncobj::v1::client::{
            wp_linux_drm_syncobj_manager_v1::WpLinuxDrmSyncobjManagerV1,
            wp_linux_drm_syncobj_surface_v1::WpLinuxDrmSyncobjSurfaceV1,
            wp_linux_drm_syncobj_timeline_v1::WpLinuxDrmSyncobjTimelineV1,
        },
        viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    xdg::shell::client::{
        xdg_popup::{self, XdgPopup},
        xdg_positioner::{Anchor, ConstraintAdjustment, Gravity, XdgPositioner},
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::{self, ResizeEdge, State, XdgToplevel},
        xdg_wm_base::XdgWmBase,
    },
};
use wayland_server::Display;

use super::{
    Attached, Buffer, Capture, Gpu, Guest, Haste, KnownCard, Look, Piece, Placed, Shell, Shown,
    Stale, Visitor, Written, buffer::Fence,
};

const PIXEL: [u8; 4] = [1, 2, 3, 4];
const LEFT: u16 = 0x110;
const LETTER: u16 = 30;
const SHIFT: u16 = 42;
const BUTTON: Rect = Rect::new(10, 0, 40, 20);
const MENU: Size = Size {
    width: 60,
    height: 80,
};
const TEXT: &str = "text/plain";

const PLAIN: Layout = Layout {
    format: DmaBuf::XRGB8888,
    modifier: DmaBuf::LINEAR,
    planes: 1,
};

type Breaks = fn(&Program);

#[derive(Default)]
struct Heard {
    globals: Vec<(u32, String, u32)>,
    configured: Vec<(i32, i32, Vec<State>)>,
    bounds: Vec<(i32, i32)>,
    serial: Option<u32>,
    released: usize,
    can_blur: Vec<bool>,
    done: Vec<u32>,
    screens: Vec<String>,
    keymap: Option<(OwnedFd, u32)>,
    places: Vec<Rect>,
    dismissed: usize,
    typed: Vec<Typed>,
    pointed: Vec<Pointed>,
    offered: Vec<String>,
    copied: Option<WlDataOffer>,
    is_cancelled: bool,
    headsets: Vec<headsets::Told>,
    connectors: Vec<WpDrmLeaseConnectorV1>,
    dragged: Vec<clipboard::Dragged>,
    dragged_in: Option<WlDataOffer>,
    selected: Vec<Option<clipboard::Selected>>,
    held: Vec<pointers::Held>,
    presented: Vec<Option<u64>>,
    was_copied: Vec<bool>,
    tokens: Vec<String>,
    decorated: Vec<manners::Decorated>,
    logical: Vec<(i32, i32)>,
    controlled: [Option<clipboard::Controlled>; 2],
    times_empty: usize,
    older_controlled: [Option<clipboard::OlderControlled>; 2],
    told: Vec<(u32, u64)>,
    is_direct: Vec<bool>,
    targets: Vec<u64>,
    constraints: Vec<capture::Constraint>,
    refusals: Vec<FailureReason>,
    made: Vec<WlBuffer>,
    failed: usize,
    scales: Vec<u32>,
    whole_scales: Vec<i32>,
    crossed: Vec<Crossed>,
    crowded: Vec<bool>,
    told_sizes: Vec<(u32, u32, u32)>,
    closed: usize,
    is_orphaned: bool,
    news: usize,
    asked: usize,
    asked_about: Vec<veiling::AskedAbout>,
    over: Vec<&'static str>,
    asked_keys: Vec<asked_keys::Asked>,
    macro_recorded: Vec<macros::Recorded>,
    macro_timed: Vec<macros::TimedEvent>,
    read: Vec<reader::Read>,
    focus_wanted: Vec<bool>,
    press_asked: Vec<press::Asked>,
    from_remote: Vec<remote::Told>,
    from_hands: hands::Told,
    told_remotes: Vec<u32>,
    told_layouts: Vec<u32>,
    told_stuck: Vec<(u32, u32)>,
    told_full: Vec<bool>,
    from_elsewhere: Vec<elsewhere::Told>,
    told_elsewhere: Vec<u32>,
    leaves: Vec<leaves::Told>,
    keys_of_passes: Vec<String>,
    pointed_in: Vec<pointings::PointedIn>,
    is_given_all_keys: Option<bool>,
    asked_on: String,
    asked_over: String,
    asked_at: (i32, i32),
    caret_at: Option<vde_core::Rect>,
    window_at: Option<vde_core::Rect>,
    made_in: Vec<String>,
    turned: Vec<(vde_protocol::client::vde_knobs_v1::Knob, bool)>,
    windows: Vec<watcher::Told>,
    desks: [u32; 3],
    desks_of: std::collections::BTreeMap<String, [u32; 3]>,
    menus_of_the_desktop: Vec<(String, i32, i32)>,
    told_locked: Vec<bool>,
    groups: Vec<desks::Group>,
    pages: Vec<desks::Page>,
    pings: Vec<(XdgWmBase, u32)>,
    seen: Vec<(String, [i32; 4], bool, String)>,
    screen_in_use: Option<String>,
    seen_panels: Vec<seen_panels::SeenPanel>,
    taken: Vec<capture::Taken>,
    capture_shm: Vec<Format>,
    capture_damage: Vec<Rect>,
    capture_turns: Vec<WEnum<Transform>>,
    film_events: Vec<capture::FilmEvent>,
    film_news: Vec<films::FilmNews>,
    film_wishes: Vec<films::Wish>,
    shm_offered: Vec<Format>,
    idled: Vec<bool>,
    power: Vec<idle::PowerEvent>,
    gamma: Vec<gamma::GammaEvent>,
    locks: Vec<locking::Locked>,
    listed: Vec<ExtForeignToplevelHandleV1>,
    foreign_toplevels: Vec<toplevels::Managed>,
    foreign_finished: usize,
    coloured: colours::Coloured,
    managed: heads::Managed,
    touched: Vec<touching::Touched>,
    pen: tablets::Notes,
    gestured: Vec<gestures::Gestured>,
    glided: Vec<gestures::Glided>,
    icons_wanted: Vec<(String, u32)>,
    programs_met: Vec<String>,
    icon_sizes: Vec<i32>,
    icon_done: usize,
    written: writing::Notes,
    of_x11: x11::Notes,
    sessions: Vec<sessions::Told>,
    representable: Vec<representation::Offered>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Crossed {
    Enter,
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Typed {
    Enter,
    Leave,
    Key { code: u32, is_pressed: bool },
    Modifiers { pressed: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pointed {
    Enter { x: f64, y: f64 },
    Leave,
    Motion { x: f64, y: f64 },
    Button { code: u32, is_pressed: bool },
    Turned { by: i32 },
}

struct Desk {
    display: Display<Shell>,
    shell: Shell,
    holds_reads: bool,
}

struct Program {
    queue: EventQueue<Heard>,
    handle: QueueHandle<Heard>,
    connection: Connection,
    registry: WlRegistry,
    heard: Heard,
}

struct Pane {
    surface: WlSurface,
    shell: XdgSurface,
    toplevel: XdgToplevel,
}

struct Timed {
    surface: WpLinuxDrmSyncobjSurfaceV1,
    timeline: WpLinuxDrmSyncobjTimelineV1,
}

impl Timed {
    fn between(&self, acquire: u32, release: u32) {
        self.surface.set_acquire_point(&self.timeline, 0, acquire);
        self.surface.set_release_point(&self.timeline, 0, release);
    }
}

struct Menu {
    surface: WlSurface,
    shell: XdgSurface,
    popup: XdgPopup,
}

fn screen(name: &str, factor: f64) -> Shown {
    Shown {
        name: name.to_owned(),
        model: None,
        size: Size {
            width: 1000,
            height: 800,
        },
        millimetres: Size::default(),
        scale: Scale::nearest(factor).unwrap(),
        period: Duration::from_millis(10),
        turned: Turn::Upright,
        stands: None,
        is_main: false,
    }
}

fn only_card(device: u64, drawn_on: Vec<Layout>) -> KnownCard {
    KnownCard {
        device: Some(device),
        drawn_on: drawn_on.into(),
        screens: vec!["DP-1".to_owned()],
        draws_for_programs: true,
    }
}

pub fn every_power_allowed() -> Permitted {
    Permitted {
        powers: Powers {
            unknown: Strangers::Allowed,
            ..Powers::default()
        },
        ..Permitted::default()
    }
}

impl Desk {
    fn new() -> Self {
        Self::over(every_power_allowed())
    }

    fn over(permitted: Permitted) -> Self {
        let display = Display::new().unwrap();
        let mut shell =
            Shell::new(display.handle(), Keys::of(Some("us"), "", &[]), permitted).unwrap();

        shell.show_on(vec![screen("DP-1", 1.0)]);
        shell.asks_before_a_capture(false);
        Self {
            display,
            shell,
            holds_reads: false,
        }
    }

    fn with_a_gpu(timelines: Option<Timelines>) -> Self {
        let mut desk = Self::new();
        let device = DeviceNumber {
            major: 226,
            minor: 128,
        };

        desk.shell
            .draws_with(Gpu::new(device, vec![PLAIN]).unwrap(), timelines);
        desk
    }

    fn captures_due(&mut self, screen: &str) -> Vec<Capture> {
        self.shell.captures_due(screen, &HashSet::new())
    }

    fn enter(&mut self) -> Program {
        self.let_in(Guest::Program)
    }

    fn let_in(&mut self, guest: Guest) -> Program {
        self.let_in_as(guest.into())
    }

    fn let_in_as(&mut self, visitor: Visitor) -> Program {
        let (ours, theirs) = UnixStream::pair().unwrap();

        self.display
            .handle()
            .insert_client(ours, Arc::new(self.shell.meets(visitor)))
            .unwrap();
        self.met_over(theirs)
    }

    fn met_over(&mut self, theirs: UnixStream) -> Program {
        let connection = Connection::from_socket(theirs).unwrap();
        let queue = connection.new_event_queue();
        let handle = queue.handle();

        let registry = connection.display().get_registry(&handle, ());
        let mut program = Program {
            queue,
            handle,
            connection,
            registry,
            heard: Heard::default(),
        };

        self.talk(&mut program);
        program
    }

    fn talk(&mut self, program: &mut Program) {
        assert!(self.is_heard_by(program), "{:?}", program.fault());
    }

    fn is_heard_by(&mut self, program: &mut Program) -> bool {
        for _ in 0..3 {
            let _ = program.connection.flush();

            while self.display.dispatch_clients(&mut self.shell).unwrap() > 0 {}

            while !self.holds_reads
                && let Some(ready) = self.shell.profiles_ready()
            {
                let mut polled = [PollFd::new(&ready, PollFlags::IN)];
                let limit = Timespec {
                    tv_sec: 1,
                    tv_nsec: 0,
                };

                let _ = poll(&mut polled, Some(&limit));

                self.shell.answers_what_was_asked_of_colours();
            }

            self.shell.answers_what_was_asked_of_colours();
            self.display.flush_clients().unwrap();

            if let Some(guard) = program.queue.prepare_read() {
                let _ = guard.read();
            }

            if program.queue.dispatch_pending(&mut program.heard).is_err() {
                return false;
            }
        }

        program.fault().is_none()
    }

    fn point_at(&mut self, x: i32, y: i32) {
        let whole = self.shell.whole_desk().unwrap();

        self.hear(Input::PointedAt {
            across: f64::from(x - whole.origin.x) / f64::from(whole.size.width),
            down: f64::from(y - whole.origin.y) / f64::from(whole.size.height),
        });
    }

    fn press(&mut self, code: u16) {
        self.hear(Input::Button {
            code,
            is_pressed: true,
        });
    }

    fn release(&mut self, code: u16) {
        self.hear(Input::Button {
            code,
            is_pressed: false,
        });
    }

    fn hear(&mut self, input: Input) {
        self.shell.hear(input, Duration::from_millis(7));
    }

    fn sizes(&self) -> Vec<(i32, i32)> {
        self.areas()
            .iter()
            .map(|area| (area.size.width, area.size.height))
            .collect()
    }

    fn areas(&self) -> Vec<Rect> {
        self.shell
            .placed()
            .iter()
            .filter(|placed| placed.piece == Piece::Picture)
            .map(|Placed { area, .. }| *area)
            .collect()
    }
}

impl Program {
    fn fault(&self) -> Option<(String, u32)> {
        self.connection
            .protocol_error()
            .map(|error| (error.object_interface, error.code))
    }

    fn older<I: Proxy + 'static>(&self, version: u32) -> I
    where
        Heard: Dispatch<I, ()>,
    {
        let (name, ..) = self
            .heard
            .globals
            .iter()
            .find(|(_, interface, _)| interface == I::interface().name)
            .unwrap();

        self.registry.bind(*name, version, &self.handle, ())
    }

    fn global<I: Proxy + 'static>(&self) -> I
    where
        Heard: Dispatch<I, ()>,
    {
        self.nth_global(0)
    }

    fn nth_global<I: Proxy + 'static>(&self, place: usize) -> I
    where
        Heard: Dispatch<I, ()>,
    {
        let (name, _, version) = self
            .heard
            .globals
            .iter()
            .filter(|(_, interface, _)| interface == I::interface().name)
            .nth(place)
            .unwrap();

        self.registry.bind(*name, *version, &self.handle, ())
    }

    fn surface(&self) -> WlSurface {
        self.global::<WlCompositor>()
            .create_surface(&self.handle, ())
    }

    fn memory(length: usize) -> OwnedFd {
        let memory = File::from(memfd_create("vde", MemfdFlags::CLOEXEC).unwrap());

        memory.write_all_at(&PIXEL.repeat(length / 4), 0).unwrap();
        memory.into()
    }

    fn buffer(&self, width: i32, height: i32) -> WlBuffer {
        self.pool_and_buffer(width, height).1
    }

    fn pool_and_buffer(&self, width: i32, height: i32) -> (WlShmPool, WlBuffer) {
        let length = width * height * 4;
        let pool = self.global::<WlShm>().create_pool(
            Self::memory(length as usize).as_fd(),
            length,
            &self.handle,
            (),
        );
        let buffer = pool.create_buffer(
            0,
            width,
            height,
            width * 4,
            Format::Argb8888,
            &self.handle,
            (),
        );

        (pool, buffer)
    }

    fn pool_and_buffer_in(
        &self,
        width: i32,
        height: i32,
        stride: i32,
        format: Format,
    ) -> (WlShmPool, WlBuffer, File) {
        let length = stride * height;
        let memory = File::from(memfd_create("vde", MemfdFlags::CLOEXEC).unwrap());

        memory
            .write_all_at(&vec![0; length.max(0) as usize], 0)
            .unwrap();

        let pool = self
            .global::<WlShm>()
            .create_pool(memory.as_fd(), length, &self.handle, ());
        let buffer = pool.create_buffer(0, width, height, stride, format, &self.handle, ());

        (pool, buffer, memory)
    }

    fn seat(&self) -> (WlKeyboard, WlPointer) {
        let seat: WlSeat = self.global();

        (
            seat.get_keyboard(&self.handle, ()),
            seat.get_pointer(&self.handle, ()),
        )
    }

    fn clipboard(&self) -> (WlDataDeviceManager, WlDataDevice) {
        self.clipboard_of(self.global())
    }

    fn clipboard_of(&self, manager: WlDataDeviceManager) -> (WlDataDeviceManager, WlDataDevice) {
        let device = manager.get_data_device(&self.global(), &self.handle, ());

        (manager, device)
    }

    fn viewport(&self, surface: &WlSurface) -> WpViewport {
        self.global::<WpViewporter>()
            .get_viewport(surface, &self.handle, ())
    }

    fn scaled(&self, surface: &WlSurface) -> WpFractionalScaleV1 {
        self.global::<WpFractionalScaleManagerV1>()
            .get_fractional_scale(surface, &self.handle, ())
    }

    fn params(&self, length: usize, offset: u32, modifier: u64) -> ZwpLinuxBufferParamsV1 {
        let params = self
            .global::<ZwpLinuxDmabufV1>()
            .create_params(&self.handle, ());

        params.add(
            Self::memory(length).as_fd(),
            0,
            offset,
            64,
            (modifier >> 32) as u32,
            modifier as u32,
        );
        params
    }

    fn drawn(&self, width: i32, height: i32) -> WlBuffer {
        self.params(64 * height as usize, 0, DmaBuf::LINEAR)
            .create_immed(
                width,
                height,
                DmaBuf::XRGB8888,
                Flags::empty(),
                &self.handle,
                (),
            )
    }

    fn timed(&self, surface: &WlSurface, timeline: &Timeline) -> Timed {
        let manager: WpLinuxDrmSyncobjManagerV1 = self.global();

        Timed {
            surface: manager.get_surface(surface, &self.handle, ()),
            timeline: manager.import_timeline(timeline.shared().unwrap().as_fd(), &self.handle, ()),
        }
    }

    fn pane(&self) -> Pane {
        let surface = self.surface();
        let shell = self
            .global::<XdgWmBase>()
            .get_xdg_surface(&surface, &self.handle, ());
        let toplevel = shell.get_toplevel(&self.handle, ());

        surface.commit();
        Pane {
            surface,
            shell,
            toplevel,
        }
    }

    fn positioner(&self, beside: Rect, size: Size) -> XdgPositioner {
        let positioner = self
            .global::<XdgWmBase>()
            .create_positioner(&self.handle, ());

        positioner.set_size(size.width, size.height);
        positioner.set_anchor_rect(
            beside.origin.x,
            beside.origin.y,
            beside.size.width,
            beside.size.height,
        );
        positioner.set_anchor(Anchor::BottomLeft);
        positioner.set_gravity(Gravity::BottomRight);
        positioner.set_constraint_adjustment(ConstraintAdjustment::FlipY);
        positioner
    }

    fn menu(&self, of: &XdgSurface, positioner: &XdgPositioner, wants_the_keys: bool) -> Menu {
        self.made_menu(Some(of), positioner, |popup| {
            if wants_the_keys {
                popup.grab(&self.global(), 0);
            }
        })
    }

    fn menu_of_a_part(&self, of: &VdeShellSurfaceV1, positioner: &XdgPositioner) -> Menu {
        self.made_menu(None, positioner, |popup| {
            of.get_popup(popup);
            popup.grab(&self.global(), 0);
        })
    }

    fn made_menu(
        &self,
        of: Option<&XdgSurface>,
        positioner: &XdgPositioner,
        before_it_shows: impl FnOnce(&XdgPopup),
    ) -> Menu {
        let surface = self.surface();
        let shell = self
            .global::<XdgWmBase>()
            .get_xdg_surface(&surface, &self.handle, ());
        let popup = shell.get_popup(of, positioner, &self.handle, ());

        before_it_shows(&popup);
        surface.commit();
        Menu {
            surface,
            shell,
            popup,
        }
    }

    fn show_the_menu(&self, menu: &Menu) {
        menu.shell.ack_configure(self.heard.serial.unwrap());
        menu.surface
            .attach(Some(&self.buffer(MENU.width, MENU.height)), 0, 0);
        menu.surface.commit();
    }

    fn opened_menu(&mut self, desk: &mut Desk, of: &XdgSurface, wants_the_keys: bool) -> Menu {
        let positioner = self.positioner(BUTTON, MENU);
        let menu = self.menu(of, &positioner, wants_the_keys);

        desk.talk(self);
        self.show_the_menu(&menu);
        desk.talk(self);
        menu
    }

    fn accept(&self, pane: &Pane) {
        pane.shell.ack_configure(self.heard.serial.unwrap());
    }

    fn show(&self, pane: &Pane, width: i32, height: i32) {
        self.accept(pane);
        pane.surface.attach(Some(&self.buffer(width, height)), 0, 0);
        pane.surface.commit();
    }

    fn opened(&mut self, desk: &mut Desk, width: i32, height: i32) -> Pane {
        let pane = self.pane();

        desk.talk(self);
        self.show(&pane, width, height);
        desk.talk(self);
        pane
    }
}

impl Dispatch<WlRegistry, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => heard.globals.push((name, interface, version)),

            wl_registry::Event::GlobalRemove { name } => {
                heard.globals.retain(|(known, ..)| *known != name);
            }

            _ => {}
        }
    }
}

impl Dispatch<XdgSurface, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &XdgSurface,
        event: xdg_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            heard.serial = Some(serial);
        }
    }
}

impl Dispatch<XdgToplevel, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                let states = states
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter_map(|state| State::try_from(u32::from_ne_bytes(*state)).ok())
                    .collect();

                heard.configured.push((width, height, states));
            }

            xdg_toplevel::Event::ConfigureBounds { width, height } => {
                heard.bounds.push((width, height));
            }

            xdg_toplevel::Event::Close => heard.closed += 1,
            _ => {}
        }
    }
}

impl Dispatch<XdgPopup, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &XdgPopup,
        event: xdg_popup::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_popup::Event::Configure {
                x,
                y,
                width,
                height,
            } => heard.places.push(Rect::new(x, y, width, height)),
            xdg_popup::Event::PopupDone => heard.dismissed += 1,
            _ => {}
        }
    }
}

impl Dispatch<WlBuffer, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_buffer::Event::Release) {
            heard.released += 1;
        }
    }
}

impl Dispatch<WlCallback, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { callback_data } = event {
            heard.done.push(callback_data);
        }
    }
}

impl Dispatch<WlOutput, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_output::Event::Name { name } => heard.screens.push(name),
            wl_output::Event::Geometry { x, y, .. } => heard.of_x11.screens_at.push((x, y)),
            wl_output::Event::Scale { factor } => heard.of_x11.screen_scales.push(factor),
            wl_output::Event::Mode {
                flags: WEnum::Value(_),
                width,
                height,
                refresh,
            } => heard.screens.push(format!("{width}x{height}@{refresh}")),
            _ => {}
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.typed.push(match event {
            wl_keyboard::Event::Keymap { fd, size, .. } => {
                heard.keymap = Some((fd, size));
                return;
            }

            wl_keyboard::Event::Enter { .. } => Typed::Enter,
            wl_keyboard::Event::Leave { .. } => Typed::Leave,

            wl_keyboard::Event::Key {
                time, key, state, ..
            } => {
                let is_pressed = state == WEnum::Value(KeyState::Pressed);

                heard.macro_timed.push(macros::TimedEvent::Key {
                    time,
                    code: key,
                    is_pressed,
                });
                Typed::Key {
                    code: key,
                    is_pressed,
                }
            }

            wl_keyboard::Event::Modifiers { mods_depressed, .. } => Typed::Modifiers {
                pressed: mods_depressed,
            },
            _ => return,
        });
    }
}

impl Dispatch<WlPointer, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::AxisSource { axis_source } => {
                heard.glided.push(gestures::Glided::From(axis_source));
            }

            wl_pointer::Event::Axis { axis, value, .. } => {
                heard.glided.push(gestures::Glided::By(axis, value));
            }

            wl_pointer::Event::AxisStop { axis, .. } => {
                heard.glided.push(gestures::Glided::Stops(axis));
            }

            wl_pointer::Event::AxisRelativeDirection { axis, direction } => {
                heard
                    .glided
                    .push(gestures::Glided::Towards(axis, direction));
            }

            _ => {}
        }

        heard.pointed.push(match event {
            wl_pointer::Event::Enter {
                surface_x: x,
                surface_y: y,
                ..
            } => Pointed::Enter { x, y },
            wl_pointer::Event::Leave { .. } => Pointed::Leave,
            wl_pointer::Event::Motion {
                surface_x: x,
                surface_y: y,
                ..
            } => Pointed::Motion { x, y },

            wl_pointer::Event::Button {
                time,
                button,
                state,
                ..
            } => {
                let is_pressed = state == WEnum::Value(ButtonState::Pressed);

                heard.macro_timed.push(macros::TimedEvent::Button {
                    time,
                    code: button,
                    is_pressed,
                });
                Pointed::Button {
                    code: button,
                    is_pressed,
                }
            }

            wl_pointer::Event::AxisValue120 { axis, value120 } => {
                heard.macro_timed.push(macros::TimedEvent::Wheel {
                    axis: format!("{axis:?}"),
                    value120,
                });
                Pointed::Turned { by: value120 }
            }

            _ => return,
        });
    }
}

impl Dispatch<WlDataDevice, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { .. } => heard.offered.clear(),
            wl_data_device::Event::Selection { id } => heard.copied = id,
            event => heard.is_dragged_over(event),
        }
    }

    event_created_child!(Self, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataOffer, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_offer::Event::Offer { mime_type } => heard.offered.push(mime_type),

            wl_data_offer::Event::Action { dnd_action } => {
                heard.dragged.push(clipboard::Dragged::Action(
                    dnd_action.into_result().unwrap(),
                ));
            }

            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlDataSource,
        event: wl_data_source::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                File::from(fd).write_all(mime_type.as_bytes()).unwrap();
            }

            wl_data_source::Event::Cancelled => heard.is_cancelled = true,
            event => heard.is_dragged_away(event),
        }
    }
}

impl Dispatch<WlSurface, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlSurface,
        event: wl_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_surface::Event::Enter { .. } => heard.crossed.push(Crossed::Enter),
            wl_surface::Event::Leave { .. } => heard.crossed.push(Crossed::Leave),
            wl_surface::Event::PreferredBufferScale { factor } => heard.whole_scales.push(factor),
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            heard.scales.push(scale);
        }
    }
}

delegate_noop!(Heard: WpFractionalScaleManagerV1);
delegate_noop!(Heard: WpViewporter);
delegate_noop!(Heard: WpViewport);

impl Dispatch<ZwpLinuxBufferParamsV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpLinuxBufferParamsV1,
        event: zwp_linux_buffer_params_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_linux_buffer_params_v1::Event::Created { buffer } => heard.made.push(buffer),
            zwp_linux_buffer_params_v1::Event::Failed => heard.failed += 1,
            _ => {}
        }
    }

    event_created_child!(Self, ZwpLinuxBufferParamsV1, [
        zwp_linux_buffer_params_v1::EVT_CREATED_OPCODE => (WlBuffer, ()),
    ]);
}

impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpLinuxDmabufFeedbackV1,
        event: zwp_linux_dmabuf_feedback_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_linux_dmabuf_feedback_v1::Event::TrancheTargetDevice { device } = &event {
            heard.targets.push(capture::number_of(device));
        }

        if let zwp_linux_dmabuf_feedback_v1::Event::TrancheFlags { flags } = &event {
            heard
                .is_direct
                .push(*flags == WEnum::Value(TrancheFlags::Scanout));
        }

        if let zwp_linux_dmabuf_feedback_v1::Event::FormatTable { fd, size } = event {
            let mut table = vec![0; size as usize];

            File::from(fd).read_exact_at(&mut table, 0).unwrap();
            heard
                .told
                .extend(table.as_chunks::<16>().0.iter().map(|entry| {
                    (
                        u32::from_ne_bytes(entry[..4].try_into().unwrap()),
                        u64::from_ne_bytes(entry[8..].try_into().unwrap()),
                    )
                }));
        }
    }
}

delegate_noop!(Heard: WpLinuxDrmSyncobjManagerV1);
delegate_noop!(Heard: WpLinuxDrmSyncobjTimelineV1);
delegate_noop!(Heard: WpLinuxDrmSyncobjSurfaceV1);
delegate_noop!(Heard: ignore ZwpLinuxDmabufV1);
delegate_noop!(Heard: WlCompositor);
delegate_noop!(Heard: WlRegion);
delegate_noop!(Heard: XdgPositioner);
delegate_noop!(Heard: WlDataDeviceManager);
delegate_noop!(Heard: ignore WlSeat);
delegate_noop!(Heard: WlSubcompositor);
delegate_noop!(Heard: WlSubsurface);
delegate_noop!(Heard: WlShmPool);

impl Dispatch<WlShm, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlShm,
        event: wayland_client::protocol::wl_shm::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wayland_client::protocol::wl_shm::Event::Format {
            format: WEnum::Value(format),
        } = event
        {
            heard.shm_offered.push(format);
        }
    }
}

#[test]
fn a_window_is_told_its_state_and_then_shown_in_the_middle() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.pane();

    desk.talk(&mut program);

    assert_eq!(program.heard.configured, [(0, 0, vec![])]);
    assert_eq!(desk.areas(), []);

    program.show(&pane, 200, 100);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(400, 350, 200, 100)]);
    assert_eq!(
        program.heard.configured[1..],
        [(200, 100, vec![State::Activated])]
    );
    assert_eq!(desk.shell.was_stale(Duration::ZERO), Stale::Everywhere);
}

#[test]
fn a_buffer_is_given_back_once_however_often_it_was_attached_and_committed() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 4, 2);

    desk.shell.unread();
    desk.talk(&mut program);

    let before = program.heard.released;
    let buffer = program.buffer(4, 2);

    for _ in 0..3 {
        pane.surface.attach(Some(&buffer), 0, 0);
    }

    desk.talk(&mut program);

    assert_eq!(program.heard.released, before);

    pane.surface.commit();
    desk.talk(&mut program);

    let first = desk.shell.unread();

    pane.surface.attach(Some(&buffer), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);

    let second = desk.shell.unread();

    drop(first);
    desk.talk(&mut program);

    assert_eq!(program.heard.released, before);

    drop(second);
    desk.talk(&mut program);

    assert_eq!(program.heard.released, before + 1);

    pane.surface.attach(Some(&buffer), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);
    drop(desk.shell.unread());
    desk.talk(&mut program);

    assert_eq!(program.heard.released, before + 2);
}

#[test]
fn a_picture_is_read_once_and_its_buffer_given_back() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pane = program.opened(&mut desk, 4, 2);

    let unread = desk.shell.unread();
    let mut read = vec![0; 4 * 2 * 4];

    written(&unread[0].1.attached).read(0, &mut read).unwrap();

    assert_eq!(read, PIXEL.repeat(8));
    assert_eq!(program.heard.released, 0);

    drop(unread);
    desk.talk(&mut program);

    assert_eq!(program.heard.released, 1);
    assert!(desk.shell.unread().is_empty());
}

#[test]
fn only_what_changed_since_it_was_read_is_read_again() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 40, 40);
    let rows = |desk: &mut Desk| desk.shell.unread().remove(0).1.rows.range();
    let changed = |program: &Program, damage: &dyn Fn(&WlSurface)| {
        pane.surface.attach(Some(&program.buffer(40, 40)), 0, 0);
        damage(&pane.surface);
        pane.surface.commit();
    };

    assert_eq!(rows(&mut desk), 0..u32::MAX);

    changed(&program, &|surface| surface.damage_buffer(0, 5, 10, 3));
    changed(&program, &|surface| surface.damage(0, 20, 10, 1));
    desk.talk(&mut program);

    assert_eq!(rows(&mut desk), 5..21);

    changed(&program, &|surface| {
        surface.set_buffer_scale(2);
        surface.damage(0, 3, 10, 2);
    });
    desk.talk(&mut program);

    assert_eq!(rows(&mut desk), 6..10);

    changed(&program, &|_| {});
    desk.talk(&mut program);

    assert_eq!(rows(&mut desk), 0..u32::MAX);
}

#[test]
fn memory_taken_away_by_its_program_is_an_error_and_no_crash() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.pane();

    desk.talk(&mut program);
    program.accept(&pane);

    let memory = Program::memory(64);
    let pool = program
        .global::<WlShm>()
        .create_pool(memory.as_fd(), 64, &program.handle, ());
    let buffer = pool.create_buffer(0, 4, 4, 16, Format::Xrgb8888, &program.handle, ());

    pane.surface.attach(Some(&buffer), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);
    File::from(memory).set_len(0).unwrap();

    assert!(
        written(&desk.shell.unread()[0].1.attached)
            .read(0, &mut [0; 64])
            .is_err()
    );
}

#[test]
fn a_frame_is_answered_when_it_was_shown() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 4, 4);

    pane.surface.frame(&program.handle, ());
    desk.talk(&mut program);

    assert!(desk.shell.due_on("DP-1").is_empty());

    pane.surface.commit();
    desk.talk(&mut program);
    desk.shell.due_on("DP-1").was_shown(
        Duration::from_millis(1234),
        Duration::ZERO,
        Haste::AtTheBeat,
    );
    desk.talk(&mut program);

    assert_eq!(program.heard.done, [1234]);
}

#[test]
fn a_frame_that_is_never_shown_is_answered_with_the_time_it_is_given_up() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 4, 4);

    pane.surface.frame(&program.handle, ());
    pane.surface.commit();
    desk.talk(&mut program);
    desk.shell
        .due_on("DP-1")
        .was_never_shown(Duration::from_millis(1234));
    desk.talk(&mut program);

    assert_eq!(program.heard.done, [1234]);
}

#[test]
fn a_window_without_a_picture_or_a_program_is_gone() {
    let mut desk = Desk::new();

    let mut stays = desk.enter();
    let mut goes = desk.enter();
    let _stays = stays.opened(&mut desk, 10, 10);
    let pane = goes.opened(&mut desk, 20, 20);

    assert_eq!(desk.sizes(), [(10, 10), (20, 20)]);

    pane.surface.attach(None, 0, 0);
    pane.surface.commit();
    desk.talk(&mut goes);

    assert_eq!(desk.sizes(), [(10, 10)]);

    pane.surface.commit();
    desk.talk(&mut goes);
    goes.show(&pane, 30, 30);
    desk.talk(&mut goes);

    assert_eq!(desk.sizes(), [(10, 10), (30, 30)]);

    desk.shell.forgotten();
    drop((goes, pane));
    desk.talk(&mut stays);

    assert_eq!(desk.sizes(), [(10, 10)]);
    assert_eq!(desk.shell.forgotten().len(), 1);
    assert_eq!(
        stays.heard.configured.last(),
        Some(&(10, 10, vec![State::Activated]))
    );
}

#[test]
fn a_window_fills_the_screen_and_goes_back_to_the_size_it_had() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);

    pane.toplevel.set_maximized();
    desk.talk(&mut program);

    assert_eq!(
        program.heard.configured.last(),
        Some(&(1000, 800, vec![State::Activated, State::Maximized]))
    );

    program.show(&pane, 1000, 800);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(0, 0, 1000, 800)]);

    pane.toplevel.unset_maximized();
    desk.talk(&mut program);

    assert_eq!(
        program.heard.configured.last(),
        Some(&(200, 100, vec![State::Activated]))
    );

    program.show(&pane, 200, 100);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(400, 350, 200, 100)]);
}

#[test]
fn a_maximized_window_that_makes_itself_smaller_is_called_back_and_let_go_when_it_insists() {
    const AS_OFTEN_AS_IT_IS_CALLED: usize = 8;

    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);

    pane.toplevel.set_maximized();
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);

    let before = program.heard.configured.len();

    for told in (before..).take(AS_OFTEN_AS_IT_IS_CALLED) {
        program.show(&pane, 240, 120);
        desk.talk(&mut program);

        assert_eq!(program.heard.configured.len(), told + 1);
        assert_eq!(
            program.heard.configured.last(),
            Some(&(1000, 800, vec![State::Activated, State::Maximized]))
        );

        program.show(&pane, 1000, 800);
        desk.talk(&mut program);
    }

    program.show(&pane, 240, 120);
    desk.talk(&mut program);

    assert!(matches!(
        program.heard.configured.last(),
        Some((_, _, states)) if *states == [State::Activated]
    ));
}

#[test]
fn a_shadow_outside_the_window_is_not_counted_to_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.pane();

    desk.talk(&mut program);
    pane.shell.set_window_geometry(10, 20, 100, 100);
    program.show(&pane, 140, 140);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(440, 330, 140, 140)]);
}

#[test]
fn a_part_moves_with_its_window_and_waits_for_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);
    let part = program.surface();

    let place = program.global::<WlSubcompositor>().get_subsurface(
        &part,
        &pane.surface,
        &program.handle,
        (),
    );

    place.set_position(-5, 10);
    part.attach(Some(&program.buffer(20, 20)), 0, 0);
    part.commit();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(200, 100)]);

    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(
        desk.areas(),
        [Rect::new(400, 350, 200, 100), Rect::new(395, 360, 20, 20)]
    );

    place.place_below(&pane.surface);
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(20, 20), (200, 100)]);

    place.set_desync();
    part.attach(Some(&program.buffer(30, 30)), 0, 0);
    part.commit();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(30, 30), (200, 100)]);

    place.destroy();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(200, 100)]);
}

#[test]
fn a_program_that_breaks_the_rules_is_cut_off_and_the_others_are_not() {
    let breaks: [(&str, Breaks); 14] = [
        ("xdg_surface", |program| {
            let pane = program.pane();

            pane.surface.attach(Some(&program.buffer(4, 4)), 0, 0);
            pane.surface.commit();
        }),
        ("xdg_surface", |program| {
            program.pane().shell.ack_configure(4321);
        }),
        ("wl_shm_pool", |program| {
            let pool = program.global::<WlShm>().create_pool(
                Program::memory(64).as_fd(),
                64,
                &program.handle,
                (),
            );

            pool.create_buffer(4, 4, 4, 16, Format::Argb8888, &program.handle, ());
        }),
        ("wl_shm_pool", |program| {
            let pool = program.global::<WlShm>().create_pool(
                Program::memory(64).as_fd(),
                i32::MAX,
                &program.handle,
                (),
            );

            pool.create_buffer(
                0,
                i32::MAX,
                i32::MAX,
                i32::MAX,
                Format::Argb8888,
                &program.handle,
                (),
            );
        }),
        ("wl_subcompositor", |program| {
            let surface = program.surface();

            program.global::<WlSubcompositor>().get_subsurface(
                &surface,
                &surface,
                &program.handle,
                (),
            );
        }),
        ("wl_surface", |program| {
            program.surface().set_buffer_scale(0);
        }),
        ("xdg_wm_base", |program| {
            let nothing = program
                .global::<XdgWmBase>()
                .create_positioner(&program.handle, ());

            program.menu(&program.pane().shell, &nothing, false);
        }),
        ("xdg_wm_base", |program| {
            let surface = program.surface();
            let shell =
                program
                    .global::<XdgWmBase>()
                    .get_xdg_surface(&surface, &program.handle, ());

            program.menu(&shell, &program.positioner(BUTTON, MENU), false);
        }),
        ("wp_viewport", |program| {
            program
                .viewport(&program.surface())
                .set_source(0.0, 0.0, 0.0, 1.0);
        }),
        ("wp_viewport", |program| {
            program.viewport(&program.surface()).set_destination(-1, 5);
        }),
        ("wp_viewport", |program| {
            let surface = program.surface();

            program.viewport(&surface).set_source(2.0, 0.0, 3.0, 1.0);
            surface.attach(Some(&program.buffer(4, 4)), 0, 0);
            surface.commit();
        }),
        ("wp_viewport", |program| {
            let surface = program.surface();

            program.viewport(&surface).set_source(0.0, 0.0, 1.5, 1.0);
            surface.attach(Some(&program.buffer(4, 4)), 0, 0);
            surface.commit();
        }),
        ("wp_viewporter", |program| {
            let surface = program.surface();

            program.viewport(&surface);
            program.viewport(&surface);
        }),
        ("xdg_positioner", |program| {
            program
                .positioner(BUTTON, MENU)
                .set_anchor_rect(0, 0, -1, 1);
        }),
    ];

    let mut desk = Desk::new();

    let mut stays = desk.enter();

    let _pane = stays.opened(&mut desk, 10, 10);

    for (object, breaks) in breaks {
        let mut program = desk.enter();

        breaks(&program);

        assert!(!desk.is_heard_by(&mut program), "{object}");
        assert_eq!(
            program.fault().map(|(object, _)| object),
            Some(object.to_owned())
        );

        desk.talk(&mut stays);

        assert_eq!(desk.sizes(), [(10, 10)]);
    }
}

#[test]
fn a_screen_is_told_and_its_loss_too() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _output: WlOutput = program.global();

    desk.talk(&mut program);

    assert_eq!(program.heard.screens, ["1000x800@100000", "DP-1"]);

    desk.shell.show_on(Vec::new());
    desk.talk(&mut program);

    assert!(
        !program
            .heard
            .globals
            .iter()
            .any(|(_, interface, _)| interface == WlOutput::interface().name)
    );
}

#[test]
fn keys_go_to_the_highest_window_and_follow_it() {
    let mut desk = Desk::new();

    let mut first = desk.enter();
    let mut second = desk.enter();

    let _keys = (first.seat(), second.seat());
    let _first = first.opened(&mut desk, 100, 100);

    assert_eq!(
        first.heard.typed,
        [Typed::Enter, Typed::Modifiers { pressed: 0 }]
    );

    for code in [SHIFT, LETTER] {
        desk.hear(Input::Key {
            code,
            is_pressed: true,
        });
    }

    desk.talk(&mut first);

    assert_eq!(
        first.heard.typed[2..],
        [
            Typed::Key {
                code: SHIFT.into(),
                is_pressed: true
            },
            Typed::Modifiers { pressed: 1 },
            Typed::Key {
                code: LETTER.into(),
                is_pressed: true
            },
        ]
    );
    assert_eq!(second.heard.typed, []);

    let over = second.opened(&mut desk, 50, 50);

    desk.talk(&mut first);

    assert_eq!(first.heard.typed.last(), Some(&Typed::Leave));
    assert_eq!(
        second.heard.typed,
        [Typed::Enter, Typed::Modifiers { pressed: 1 }]
    );

    over.toplevel.destroy();
    desk.talk(&mut second);
    desk.talk(&mut first);

    assert_eq!(first.heard.typed[6], Typed::Enter);
}

#[test]
fn the_keymap_is_one_a_program_reads_and_cannot_change() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _keys = program.seat();

    desk.talk(&mut program);

    let (keymap, size) = program.heard.keymap.take().unwrap();
    let keymap = File::from(keymap);
    let mut text = vec![0; size as usize];

    keymap.read_exact_at(&mut text, 0).unwrap();

    assert!(text.starts_with(b"xkb_keymap"));
    assert_eq!(text.last(), Some(&0));
    assert!(keymap.write_all_at(&[0], 0).is_err());
    assert!(keymap.set_len(0).is_err());
}

#[test]
fn no_key_stays_held_while_the_session_sleeps() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _keys = program.seat();
    let _pane = program.opened(&mut desk, 100, 100);

    desk.hear(Input::Key {
        code: LETTER,
        is_pressed: true,
    });
    desk.shell.sleep();
    desk.talk(&mut program);

    assert_eq!(
        program.heard.typed[3..],
        [
            Typed::Key {
                code: LETTER.into(),
                is_pressed: false
            },
            Typed::Leave
        ]
    );

    desk.shell.wake();
    desk.talk(&mut program);

    assert_eq!(program.heard.typed[5], Typed::Enter);
}

#[test]
fn the_pointer_is_told_where_it_is_in_the_window_below_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointer = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);

    assert_eq!(desk.shell.pointer(), None);

    desk.point_at(410, 360);
    desk.point_at(420, 370);
    desk.hear(Input::Scrolled {
        right: 0,
        down: 30,
        is_inverted: false,
    });
    desk.point_at(10, 10);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.pointed,
        [
            Pointed::Enter { x: 10.0, y: 10.0 },
            Pointed::Motion { x: 10.0, y: 10.0 },
            Pointed::Motion { x: 20.0, y: 20.0 },
            Pointed::Turned { by: 30 },
            Pointed::Leave,
        ]
    );
    assert_eq!(desk.shell.pointer().unwrap().at, Point { x: 10, y: 10 });

    desk.hear(Input::moved(-5000.0, 5000.0));

    assert_eq!(desk.shell.pointer().unwrap().at, Point { x: 0, y: 799 });
}

#[test]
fn a_held_button_keeps_the_pointer_with_its_window() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointer = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);

    desk.point_at(410, 360);
    desk.press(LEFT);
    desk.point_at(300, 360);
    desk.release(LEFT);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.pointed[2..],
        [
            Pointed::Button {
                code: LEFT.into(),
                is_pressed: true
            },
            Pointed::Motion { x: -100.0, y: 10.0 },
            Pointed::Button {
                code: LEFT.into(),
                is_pressed: false
            },
            Pointed::Leave,
        ]
    );
}

#[test]
fn a_program_that_asks_for_a_pointer_takes_it_from_nobody() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointer = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);

    desk.point_at(410, 360);
    desk.press(LEFT);
    desk.talk(&mut program);
    program.heard.pointed.clear();

    let mut other = desk.enter();

    let _others_pointer = other.seat();

    desk.talk(&mut other);

    assert_eq!(other.heard.pointed, []);

    let _second_pointer = program.seat();

    desk.talk(&mut program);
    desk.release(LEFT);
    desk.talk(&mut program);

    let released = Pointed::Button {
        code: LEFT.into(),
        is_pressed: false,
    };

    assert_eq!(
        program.heard.pointed,
        [Pointed::Enter { x: 10.0, y: 10.0 }, released, released]
    );
}

#[test]
fn a_click_raises_the_window_below_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _lower = program.opened(&mut desk, 300, 300);
    let _upper = program.opened(&mut desk, 100, 100);

    assert_eq!(desk.sizes(), [(300, 300), (100, 100)]);

    let lower = desk.areas()[0].origin;

    desk.point_at(lower.x + 2, lower.y + 2);
    desk.press(LEFT);

    assert_eq!(desk.sizes(), [(100, 100), (300, 300)]);
}

#[test]
fn a_window_is_not_touched_where_it_says_so() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointer = program.seat();
    let pane = program.opened(&mut desk, 200, 100);
    let region = program
        .global::<WlCompositor>()
        .create_region(&program.handle, ());

    region.add(0, 0, 200, 100);
    region.subtract(0, 0, 50, 50);
    pane.surface.set_input_region(Some(&region));
    region.destroy();
    pane.surface.commit();
    desk.talk(&mut program);

    desk.point_at(410, 360);
    desk.talk(&mut program);

    assert_eq!(program.heard.pointed, []);

    desk.point_at(460, 360);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.pointed[0],
        Pointed::Enter { x: 60.0, y: 10.0 }
    );
}

#[test]
fn a_window_is_moved_by_the_pointer_until_the_button_is_released() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointer = program.seat();
    let pane = program.opened(&mut desk, 200, 100);
    let seat: WlSeat = program.global();

    pane.toplevel._move(&seat, 0);
    desk.talk(&mut program);
    desk.point_at(410, 360);

    assert_eq!(desk.areas(), [Rect::new(400, 350, 200, 100)]);

    desk.press(LEFT);
    pane.toplevel._move(&seat, 0);
    desk.talk(&mut program);
    desk.point_at(310, 380);

    assert_eq!(desk.areas(), [Rect::new(300, 370, 200, 100)]);

    desk.release(LEFT);
    desk.point_at(10, 10);

    assert_eq!(desk.areas(), [Rect::new(300, 370, 200, 100)]);
}

#[test]
fn a_window_resized_at_its_left_keeps_its_right_side_in_place() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointer = program.seat();
    let pane = program.opened(&mut desk, 200, 100);

    pane.toplevel.set_min_size(150, 0);
    desk.point_at(401, 351);
    desk.press(LEFT);
    pane.toplevel
        .resize(&program.global(), 0, ResizeEdge::TopLeft);
    desk.talk(&mut program);
    desk.point_at(351, 341);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.configured.last(),
        Some(&(250, 110, vec![State::Activated, State::Resizing]))
    );

    program.show(&pane, 240, 110);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(360, 340, 240, 110)]);

    desk.point_at(700, 351);
    desk.release(LEFT);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.configured.last(),
        Some(&(150, 100, vec![State::Activated]))
    );

    program.show(&pane, 150, 100);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(450, 350, 150, 100)]);

    program.show(&pane, 170, 100);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(440, 350, 170, 100)]);
}

#[test]
fn the_pointer_looks_as_the_program_below_it_wants() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let (_, pointer) = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);
    let look = program.surface();

    pointer.set_cursor(0, Some(&look), 3, 4);
    desk.talk(&mut program);
    desk.point_at(410, 360);

    assert_eq!(desk.shell.pointer().unwrap().look, Look::ARROW);

    pointer.set_cursor(0, Some(&look), 3, 4);
    desk.talk(&mut program);

    assert!(matches!(
        desk.shell.pointer().unwrap().look,
        Look::Surface {
            tip: Point { x: 3, y: 4 },
            ..
        }
    ));

    pointer.set_cursor(0, None, 0, 0);
    desk.talk(&mut program);

    assert_eq!(desk.shell.pointer().unwrap().look, Look::Nothing);

    drop((program, pointer, look, _pane));
    desk.display.dispatch_clients(&mut desk.shell).unwrap();

    assert_eq!(desk.shell.pointer().unwrap().look, Look::ARROW);
}

#[test]
fn a_menu_opens_beside_its_button_and_above_its_window_alone() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.pane();

    desk.talk(&mut program);
    pane.shell.set_window_geometry(5, 5, 200, 100);
    program.show(&pane, 210, 110);
    desk.talk(&mut program);

    let _menu = program.opened_menu(&mut desk, &pane.shell, false);

    assert_eq!(program.heard.places, [Rect::new(10, 20, 60, 80)]);
    assert_eq!(
        desk.areas(),
        [Rect::new(395, 345, 210, 110), Rect::new(410, 370, 60, 80)]
    );

    let _over = program.opened(&mut desk, 30, 30);

    assert_eq!(desk.sizes(), [(210, 110), (60, 80), (30, 30)]);
    assert_eq!(program.heard.dismissed, 0);
}

#[test]
fn a_menu_without_room_below_its_button_opens_above_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 700);

    let mut low = BUTTON;

    low.origin.y = 680;

    let positioner = program.positioner(low, MENU);

    positioner.set_reactive();

    let menu = program.menu(&pane.shell, &positioner, false);

    desk.talk(&mut program);

    assert_eq!(program.heard.places, [Rect::new(10, 600, 60, 80)]);

    menu.popup
        .reposition(&program.positioner(BUTTON, MENU), 1234);
    desk.talk(&mut program);

    assert_eq!(program.heard.places[1..], [Rect::new(10, 20, 60, 80)]);
}

#[test]
fn a_menu_has_the_keys_until_it_is_gone() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _keys = program.seat();
    let pane = program.opened(&mut desk, 200, 100);
    let menu = program.opened_menu(&mut desk, &pane.shell, true);

    assert_eq!(
        program.heard.typed,
        [
            Typed::Enter,
            Typed::Modifiers { pressed: 0 },
            Typed::Leave,
            Typed::Enter,
            Typed::Modifiers { pressed: 0 },
        ]
    );

    menu.popup.destroy();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(200, 100)]);
    assert_eq!(program.heard.typed[5..7], [Typed::Leave, Typed::Enter]);
}

#[test]
fn a_click_outside_closes_every_menu_and_goes_no_further() {
    let mut desk = Desk::new();

    let mut other = desk.enter();
    let mut program = desk.enter();

    let _pointers = (other.seat(), program.seat());
    let _other = other.opened(&mut desk, 600, 600);
    let pane = program.opened(&mut desk, 200, 100);
    let menu = program.opened_menu(&mut desk, &pane.shell, true);
    let _nested = program.opened_menu(&mut desk, &menu.shell, true);
    let window = desk.areas()[1].origin;

    assert_eq!(desk.areas().len(), 4);

    desk.point_at(window.x + 100, window.y + 5);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.talk(&mut program);

    assert_eq!(program.heard.dismissed, 0);

    desk.point_at(210, 110);
    desk.talk(&mut other);

    assert_eq!(other.heard.pointed, []);

    desk.press(LEFT);
    desk.talk(&mut program);
    desk.talk(&mut other);

    assert_eq!(program.heard.dismissed, 2);
    assert_eq!(desk.sizes(), [(600, 600), (200, 100)]);

    let was_clicked = |program: &Program| {
        program
            .heard
            .pointed
            .iter()
            .any(|pointed| matches!(pointed, Pointed::Button { .. }))
    };

    desk.release(LEFT);
    desk.talk(&mut other);

    assert!(!was_clicked(&other));

    desk.press(LEFT);
    desk.release(LEFT);
    desk.talk(&mut other);

    assert!(was_clicked(&other));
    assert_eq!(desk.sizes(), [(200, 100), (600, 600)]);
}

#[test]
fn a_menu_does_not_outlive_its_window_nor_take_the_keys_from_another() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut other = desk.enter();
    let lower = program.opened(&mut desk, 200, 100);

    let _tip = program.opened_menu(&mut desk, &lower.shell, false);
    let _upper = other.opened(&mut desk, 50, 50);

    let _denied = program.menu(&lower.shell, &program.positioner(BUTTON, MENU), true);

    desk.talk(&mut program);

    assert_eq!(program.heard.dismissed, 1);

    lower.toplevel.destroy();
    desk.talk(&mut program);

    assert_eq!(program.heard.dismissed, 2);
    assert_eq!(desk.sizes(), [(50, 50)]);
}

#[test]
fn a_menu_follows_its_window_and_is_told_when_it_no_longer_fits() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);
    let positioner = program.positioner(BUTTON, MENU);

    positioner.set_reactive();

    let menu = program.menu(&pane.shell, &positioner, false);

    desk.talk(&mut program);
    menu.shell.ack_configure(program.heard.serial.unwrap());
    menu.surface.attach(Some(&program.buffer(60, 80)), 0, 0);
    menu.surface.commit();
    desk.talk(&mut program);
    desk.point_at(590, 440);
    desk.press(LEFT);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);
    desk.point_at(590, 790);

    assert_eq!(
        desk.areas(),
        [Rect::new(400, 700, 200, 100), Rect::new(410, 720, 60, 80)]
    );

    desk.point_at(590, 799);
    desk.release(LEFT);
    desk.talk(&mut program);

    assert_eq!(program.heard.places[1..], [Rect::new(10, -80, 60, 80)]);

    menu.shell.ack_configure(program.heard.serial.unwrap());
    menu.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.areas()[1], Rect::new(410, 629, 60, 80));
}

#[test]
fn a_picture_drawn_by_a_gpu_is_lent_until_it_is_let_go() {
    let mut desk = Desk::with_a_gpu(None);

    let mut program = desk.enter();

    let pane = program.pane();

    desk.talk(&mut program);

    let drawn = program.drawn(8, 4);

    program.accept(&pane);
    pane.surface.attach(Some(&drawn), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(8, 4)]);

    let unread = desk.shell.unread();
    let Buffer::Drawn(known) = &unread[0].1.attached.buffer else {
        panic!("the picture is taken for one in shared memory");
    };
    let number = known.number;

    assert_eq!(known.memory.planes[0].stride, 64);
    assert_eq!(program.heard.released, 0);

    drop(unread);
    drawn.destroy();
    desk.talk(&mut program);

    assert_eq!(desk.shell.discarded(), [number]);

    pane.surface.attach(None, 0, 0);
    pane.surface.commit();
    desk.shell.forgotten();
    desk.talk(&mut program);

    assert_eq!(desk.shell.forgotten().len(), 1);
}

#[test]
fn a_program_is_told_which_layouts_a_gpu_takes_and_refused_others() {
    let mut desk = Desk::with_a_gpu(None);

    let mut program = desk.enter();

    let gpu: ZwpLinuxDmabufV1 = program.global();
    let _feedback = gpu.get_default_feedback(&program.handle, ());

    for modifier in [DmaBuf::LINEAR, 1234] {
        program
            .params(256, 0, modifier)
            .create(8, 4, DmaBuf::XRGB8888, Flags::empty());
    }

    program
        .params(256, 0, DmaBuf::LINEAR)
        .create(8, 4, DmaBuf::XRGB8888, Flags::YInvert);
    desk.talk(&mut program);

    assert_eq!(program.heard.told, [(PLAIN.format, PLAIN.modifier)]);
    assert_eq!(program.heard.made.len(), 1);
    assert_eq!(program.heard.failed, 2);
}

#[test]
fn a_program_hears_of_another_gpu_once_the_first_one_is_gone_and_goes_on_with_both() {
    const TILED: Layout = Layout {
        modifier: 1234,
        ..PLAIN
    };

    let mut desk = Desk::with_a_gpu(None);

    let mut program = desk.enter();

    let surface = program.surface();
    let gpu: ZwpLinuxDmabufV1 = program.global();

    let _feedback = gpu.get_surface_feedback(&surface, &program.handle, ());

    desk.talk(&mut program);
    program.heard.told.clear();

    let other = DeviceNumber {
        major: 226,
        minor: 129,
    };

    desk.shell
        .draws_with(Gpu::new(other, vec![TILED]).unwrap(), None);
    desk.talk(&mut program);

    assert_eq!(program.heard.told, [(TILED.format, TILED.modifier)]);

    let _other: ZwpLinuxDmabufV1 = program.global();

    program
        .params(256, 0, DmaBuf::LINEAR)
        .create(8, 4, DmaBuf::XRGB8888, Flags::empty());
    desk.talk(&mut program);

    assert!(program.fault().is_none());
}

#[test]
fn programs_are_told_of_their_gpu_again_once_it_was_reset() {
    let mut desk = Desk::with_a_gpu(None);

    let mut program = desk.enter();

    let surface = program.surface();
    let gpu: ZwpLinuxDmabufV1 = program.global();
    let _of_all = gpu.get_default_feedback(&program.handle, ());

    let _of_one = gpu.get_surface_feedback(&surface, &program.handle, ());

    desk.talk(&mut program);
    program.heard.told.clear();

    desk.shell.advise_all_anew();
    desk.talk(&mut program);

    assert_eq!(program.heard.told, [(PLAIN.format, PLAIN.modifier); 2]);
}

#[test]
fn a_picture_of_a_gpu_that_is_none_cuts_its_program_off() {
    let breaks: [(u32, Breaks); 7] = [
        (0, |program| {
            let params = program.params(256, 0, DmaBuf::LINEAR);

            for _ in 0..2 {
                params.create(8, 4, DmaBuf::XRGB8888, Flags::empty());
            }
        }),
        (1, |program| {
            program
                .params(256, 0, DmaBuf::LINEAR)
                .add(Program::memory(4).as_fd(), 4, 0, 64, 0, 0);
        }),
        (2, |program| {
            program
                .params(256, 0, DmaBuf::LINEAR)
                .add(Program::memory(4).as_fd(), 0, 0, 64, 0, 0);
        }),
        (3, |program| {
            program
                .global::<ZwpLinuxDmabufV1>()
                .create_params(&program.handle, ())
                .create(8, 4, DmaBuf::XRGB8888, Flags::empty());
        }),
        (4, |program| {
            program.params(256, 0, 1234).create_immed(
                8,
                4,
                DmaBuf::XRGB8888,
                Flags::empty(),
                &program.handle,
                (),
            );
        }),
        (5, |program| {
            program
                .params(256, 0, DmaBuf::LINEAR)
                .create(0, 4, DmaBuf::XRGB8888, Flags::empty());
        }),
        (6, |program| {
            program
                .params(256, 4, DmaBuf::LINEAR)
                .create(8, 4, DmaBuf::XRGB8888, Flags::empty());
        }),
    ];
    let mut desk = Desk::with_a_gpu(None);

    for (code, breaks) in breaks {
        let mut program = desk.enter();

        breaks(&program);

        assert!(!desk.is_heard_by(&mut program), "{code}");
        assert_eq!(program.fault().map(|(_, code)| code), Some(code));
    }
}

fn written(attached: &Attached) -> &Written {
    match &attached.buffer {
        Buffer::Written(buffer) => buffer,
        Buffer::Drawn(drawn) => panic!("{drawn:?} is not in shared memory"),
    }
}

fn timelines() -> Timelines {
    cards()
        .unwrap()
        .iter()
        .find_map(|path| Card::open(path).unwrap().timelines().unwrap())
        .unwrap()
}

#[test]
#[ignore = "needs a GPU"]
fn a_picture_is_shown_once_it_is_drawn_and_never_before_an_earlier_one() {
    let timelines = timelines();
    let mut desk = Desk::with_a_gpu(Some(timelines.clone()));

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 10, 10);
    let [slow, quick] = [(); 2].map(|()| timelines.started().unwrap());
    let is_free = |timeline: &Timeline| Fence(timeline.when_reached(2).unwrap()).is_reached();

    quick.reach(1).unwrap();

    let points = program.timed(&pane.surface, &slow);
    let other = WpLinuxDrmSyncobjManagerV1::import_timeline(
        &program.global(),
        quick.shared().unwrap().as_fd(),
        &program.handle,
        (),
    );

    points.between(1, 2);
    pane.surface.attach(Some(&program.drawn(12, 12)), 0, 0);
    pane.surface.commit();
    points.surface.set_acquire_point(&other, 0, 1);
    points.surface.set_release_point(&other, 0, 2);
    pane.surface.attach(Some(&program.drawn(14, 14)), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(10, 10)]);
    assert_eq!(desk.shell.fences().count(), 1);

    slow.reach(1).unwrap();
    desk.shell.let_through_what_is_drawn();

    assert_eq!(desk.sizes(), [(14, 14)]);
    assert_eq!(desk.shell.fences().count(), 0);
    assert!(is_free(&slow));
    assert!(!is_free(&quick));

    drop(desk.shell.unread());

    assert!(is_free(&quick));
}

#[test]
#[ignore = "needs a GPU"]
fn a_window_waits_for_its_part_that_is_still_drawn() {
    let timelines = timelines();
    let mut desk = Desk::with_a_gpu(Some(timelines.clone()));

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 10, 10);
    let part = program.surface();

    let _place = program.global::<WlSubcompositor>().get_subsurface(
        &part,
        &pane.surface,
        &program.handle,
        (),
    );
    let timeline = timelines.started().unwrap();
    let points = program.timed(&part, &timeline);

    points.between(1, 2);
    part.attach(Some(&program.drawn(5, 5)), 0, 0);
    part.commit();
    program.show(&pane, 20, 20);
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(10, 10)]);

    timeline.reach(1).unwrap();
    desk.shell.let_through_what_is_drawn();

    assert_eq!(desk.sizes(), [(20, 20), (5, 5)]);
}

#[test]
#[ignore = "needs a GPU"]
fn a_picture_without_sound_points_cuts_its_program_off() {
    type Commits = fn(&Program, &Timed, &WlSurface);

    let breaks: [(u32, Commits); 5] = [
        (2, |program, points, surface| {
            points.between(1, 2);
            surface.attach(Some(&program.buffer(4, 4)), 0, 0);
        }),
        (3, |_, points, _| points.between(1, 2)),
        (4, |program, _, surface| {
            surface.attach(Some(&program.drawn(4, 4)), 0, 0);
        }),
        (5, |program, points, surface| {
            points.surface.set_acquire_point(&points.timeline, 0, 1);
            surface.attach(Some(&program.drawn(4, 4)), 0, 0);
        }),
        (6, |program, points, surface| {
            points.between(2, 2);
            surface.attach(Some(&program.drawn(4, 4)), 0, 0);
        }),
    ];
    let timelines = timelines();
    let mut desk = Desk::with_a_gpu(Some(timelines.clone()));

    for (code, commits) in breaks {
        let mut program = desk.enter();

        let surface = program.surface();
        let points = program.timed(&surface, &timelines.started().unwrap());

        commits(&program, &points, &surface);
        surface.commit();

        assert!(!desk.is_heard_by(&mut program), "{code}");
        assert_eq!(program.fault().map(|(_, code)| code), Some(code));
    }
}

#[test]
fn a_surface_is_as_large_as_its_viewport_says() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 8, 4);
    let viewport = program.viewport(&pane.surface);

    viewport.set_source(2.0, 1.0, 4.0, 2.0);
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(4, 2)]);
    assert_eq!(
        desk.shell.placed()[0].seen,
        Seen {
            origin: [0.25, 0.25],
            across: [0.5, 0.0],
            down: [0.0, 0.5],
        }
    );

    viewport.set_destination(100, 50);
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(100, 50)]);

    viewport.set_source(-1.0, -1.0, -1.0, -1.0);
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.shell.placed()[0].seen, Seen::WHOLE);

    viewport.destroy();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(100, 50)]);

    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(8, 4)]);
}

#[test]
fn a_picture_on_its_side_is_a_surface_upright() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 8, 4);

    pane.surface.set_buffer_transform(Transform::_90);
    pane.surface.set_buffer_scale(2);
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(2, 4)]);
    assert_eq!(desk.shell.placed()[0].seen.origin, [0.0, 1.0]);
}

#[test]
fn a_window_is_told_the_scale_of_the_screen_it_is_on() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.25), screen("DP-2", 2.0)]);

    let mut program = desk.enter();

    let _outputs: [WlOutput; 2] = [program.global(), program.global()];
    let surface = program.surface();
    let _early = program.scaled(&surface);
    let pane = program.opened(&mut desk, 200, 100);
    let _scaled = program.scaled(&pane.surface);

    desk.shell.was_stale(Duration::ZERO);
    desk.talk(&mut program);

    assert_eq!(program.heard.scales, [150, 150]);
    assert_eq!(program.heard.whole_scales, [2, 2]);
    assert_eq!(desk.areas(), [Rect::new(300, 270, 200, 100)]);

    desk.point_at(310, 280);
    desk.press(LEFT);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);
    desk.hear(Input::moved(600.0, 0.0));
    desk.shell.was_stale(Duration::ZERO);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(900, 270, 200, 100)]);
    assert_eq!(program.heard.scales, [150, 150, 240]);
}

#[test]
fn a_window_enters_and_leaves_the_screens_it_is_moved_over() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);

    desk.shell.was_stale(Duration::ZERO);

    let _output: WlOutput = program.global();

    desk.talk(&mut program);

    assert_eq!(program.heard.crossed, [Crossed::Enter]);

    pane.surface.attach(None, 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);
    desk.talk(&mut program);

    assert_eq!(program.heard.crossed, [Crossed::Enter, Crossed::Leave]);
}

#[test]
fn another_layout_is_told_to_keyboards_that_are_in_use() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _keys = program.seat();

    desk.talk(&mut program);

    let (_, before) = program.heard.keymap.take().unwrap();

    desk.shell.type_with(Keys::of(Some("it"), "", &[])).unwrap();
    desk.talk(&mut program);

    let (keymap, size) = program.heard.keymap.take().unwrap();
    let mut text = vec![0; size as usize];

    File::from(keymap).read_exact_at(&mut text, 0).unwrap();

    assert_ne!(size, before);
    assert!(String::from_utf8(text).unwrap().contains("Italian"));
}

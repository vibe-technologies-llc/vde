mod colours;
mod places;

use std::{
    collections::HashMap,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    io::{read, write},
    pipe::{PipeFlags, pipe_with},
};
use vde_core::{Edge, Rect, Size};
use vde_protocol::{
    server::{
        vde_shell_surface_v1::{self, VdeShellSurfaceV1},
        vde_shell_v1::{self, VdeShellV1},
    },
    session_management::server::xdg_session_manager_v1::{Reason, XdgSessionManagerV1},
};
use wayland_protocols::{
    wp::{
        color_management::v1::server::wp_color_manager_v1::WpColorManagerV1,
        cursor_shape::v1::server::{
            wp_cursor_shape_device_v1::{self, Shape, WpCursorShapeDeviceV1},
            wp_cursor_shape_manager_v1::{self, WpCursorShapeManagerV1},
        },
        fractional_scale::v1::server::{
            wp_fractional_scale_manager_v1::{self, WpFractionalScaleManagerV1},
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        linux_dmabuf::zv1::server::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        pointer_gestures::zv1::server::{
            zwp_pointer_gesture_hold_v1::{self, ZwpPointerGestureHoldV1},
            zwp_pointer_gestures_v1::{self, ZwpPointerGesturesV1},
        },
        primary_selection::zv1::server::{
            zwp_primary_selection_device_manager_v1::{self, ZwpPrimarySelectionDeviceManagerV1},
            zwp_primary_selection_device_v1::{self, ZwpPrimarySelectionDeviceV1},
            zwp_primary_selection_source_v1::{self, ZwpPrimarySelectionSourceV1},
        },
        text_input::zv3::server::{
            zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
            zwp_text_input_v3::{self, ContentPurpose, ZwpTextInputV3},
        },
        viewporter::server::{
            wp_viewport::{self, WpViewport},
            wp_viewporter::{self, WpViewporter},
        },
    },
    xdg::{
        foreign::zv2::server::{
            zxdg_exported_v2::{self, ZxdgExportedV2},
            zxdg_exporter_v2::{self, ZxdgExporterV2},
        },
        shell::server::{
            xdg_popup::{self, XdgPopup},
            xdg_positioner::{self, XdgPositioner},
            xdg_surface::{self, XdgSurface},
            xdg_toplevel::{self, XdgToplevel},
            xdg_wm_base::{self, XdgWmBase},
        },
    },
};
use wayland_protocols_wlr::layer_shell::v1::server::{
    zwlr_layer_shell_v1::{self, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, ZwlrLayerSurfaceV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    backend::{ClientData, ClientId, DisconnectReason, ObjectId},
    protocol::{
        wl_compositor::{self, WlCompositor},
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{self, WlDataDeviceManager},
        wl_data_source::{self, WlDataSource},
        wl_keyboard::{self, KeyState, WlKeyboard},
        wl_pointer::{self, ButtonState, WlPointer},
        wl_region::{self, WlRegion},
        wl_seat::{self, Capability, WlSeat},
        wl_surface::{self, WlSurface},
        wl_touch::{self, WlTouch},
    },
};

use super::{Opening, PointerShape, Window, Wire};
use crate::{Along, Bearing, Clipboard, Event, Files, Pointed, Sides, Spot, Station, Writes};

const LEFT: u32 = 0x110;
const KEY_C: u32 = 46;

struct Guest;

impl ClientData for Guest {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Positioned {
    beside: Rect,
    size: Size,
}

#[derive(Default)]
struct Server {
    next_serial: u32,
    surfaces: Vec<WlSurface>,
    toplevels: HashMap<ObjectId, (XdgSurface, XdgToplevel, bool)>,
    popups: HashMap<ObjectId, (XdgSurface, XdgPopup, Positioned, bool)>,
    parts: HashMap<ObjectId, (VdeShellSurfaceV1, bool)>,
    positioners: HashMap<ObjectId, Positioned>,
    pointers: Vec<WlPointer>,
    holds: Vec<ZwpPointerGestureHoldV1>,
    keyboards: Vec<WlKeyboard>,
    touches: Vec<WlTouch>,
    inputs: Vec<ZwpTextInputV3>,
    pending_cursor_rect: Option<(i32, i32, i32, i32)>,
    grabs: Vec<u32>,
    selections: Vec<(bool, u32)>,
    primary_selections: Vec<(bool, u32)>,
    withdrawn: usize,
    moves: Vec<u32>,
    resizes: Vec<u32>,
    window_menus: Vec<u32>,
    drags: Vec<(usize, u32)>,
    repositioned: Vec<Positioned>,
    covers: HashMap<ObjectId, (ZwlrLayerSurfaceV1, bool)>,
    covering_popups: usize,
    shapes: Vec<(u32, Shape)>,
    cursor_rects: Vec<(i32, i32, i32, i32)>,
    enables: usize,
    purposes: Vec<ContentPurpose>,
    painting: colours::Painting,
    sessions: Vec<(Reason, Option<String>)>,
}

impl Server {
    fn serial(&mut self) -> u32 {
        self.next_serial += 1;
        self.next_serial
    }

    fn surface_index(&self, surface: &WlSurface) -> usize {
        self.surfaces
            .iter()
            .position(|known| known == surface)
            .unwrap()
    }

    fn surface(&self, index: usize) -> WlSurface {
        self.surfaces[index].clone()
    }

    fn pointer_enter(&self, surface: usize, serial: u32, x: f64, y: f64) {
        let surface = self.surface(surface);

        for pointer in &self.pointers {
            pointer.enter(serial, &surface, x, y);
            pointer.frame();
        }
    }

    fn fingers_rest_on(&self, surface: usize, serial: u32) {
        let surface = self.surface(surface);

        for hold in &self.holds {
            hold.begin(serial, 0, &surface, 2);
        }
    }

    fn pointer_button(&self, serial: u32, button: u32, state: ButtonState) {
        for pointer in &self.pointers {
            pointer.button(serial, 0, button, state);
            pointer.frame();
        }
    }

    fn keyboard_enter(&self, surface: usize, serial: u32) {
        let surface = self.surface(surface);

        for keyboard in &self.keyboards {
            keyboard.enter(serial, &surface, Vec::new());
        }
    }

    fn keyboard_key(&self, serial: u32, key: u32, state: KeyState) {
        for keyboard in &self.keyboards {
            keyboard.key(serial, 0, key, state);
        }
    }

    fn keyboard_modifiers(&self, serial: u32, depressed: u32) {
        for keyboard in &self.keyboards {
            keyboard.modifiers(serial, depressed, 0, 0, 0);
        }
    }

    fn touch_down(&self, surface: usize, serial: u32, id: i32, x: f64, y: f64) {
        let surface = self.surface(surface);

        for touch in &self.touches {
            touch.down(serial, 0, &surface, id, x, y);
            touch.frame();
        }
    }

    fn touch_up(&self, serial: u32, id: i32) {
        for touch in &self.touches {
            touch.up(serial, 0, id);
            touch.frame();
        }
    }

    fn text_input_enter(&self, surface: usize) {
        let surface = self.surface(surface);

        for input in &self.inputs {
            input.enter(&surface);
            input.done(0);
        }
    }
}

type Command = Box<dyn FnOnce(&mut Server) + Send>;

struct Desk {
    commands: Sender<Command>,
    wake: OwnedFd,
    worker: Option<JoinHandle<()>>,
}

impl Desk {
    fn with_xdg_version(xdg_version: u32) -> (Self, Wire) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (wake_read, wake) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK).unwrap();
        let (commands, incoming) = channel::<Command>();

        let worker = thread::spawn(move || {
            run_server(ours, wake_read, incoming, xdg_version);
        });
        let wire = Wire::over(theirs, |work| {
            thread::spawn(work);
        })
        .unwrap();

        (
            Self {
                commands,
                wake,
                worker: Some(worker),
            },
            wire,
        )
    }

    fn new() -> (Self, Wire) {
        Self::with_xdg_version(6)
    }

    fn on<R: Send + 'static>(&self, work: impl FnOnce(&mut Server) -> R + Send + 'static) -> R {
        let (done, reply) = channel();

        self.commands
            .send(Box::new(move |server| {
                let _ = done.send(work(server));
            }))
            .unwrap();

        let _ = write(&self.wake, &[1]);
        reply.recv().unwrap()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let (dummy, _) = channel();
        let old = std::mem::replace(&mut self.commands, dummy);

        drop(old);

        let _ = write(&self.wake, &[1]);

        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run_server(stream: UnixStream, wake: OwnedFd, incoming: Receiver<Command>, xdg_version: u32) {
    let mut display = Display::<Server>::new().unwrap();

    let mut handle = display.handle();

    handle.create_global::<Server, WlCompositor, _>(6, ());
    handle.create_global::<Server, WlSeat, _>(9, ());
    handle.create_global::<Server, XdgWmBase, _>(xdg_version, ());
    handle.create_global::<Server, WlDataDeviceManager, _>(3, ());
    handle.create_global::<Server, ZwpPrimarySelectionDeviceManagerV1, _>(1, ());
    handle.create_global::<Server, WpCursorShapeManagerV1, _>(1, ());
    handle.create_global::<Server, ZwpPointerGesturesV1, _>(3, ());
    handle.create_global::<Server, WpViewporter, _>(1, ());
    handle.create_global::<Server, WpFractionalScaleManagerV1, _>(1, ());
    handle.create_global::<Server, ZwpTextInputManagerV3, _>(1, ());
    handle.create_global::<Server, VdeShellV1, _>(1, ());
    handle.create_global::<Server, ZwlrLayerShellV1, _>(4, ());
    handle.create_global::<Server, ZxdgExporterV2, _>(1, ());
    handle.create_global::<Server, WpColorManagerV1, _>(3, ());
    handle.create_global::<Server, ZwpLinuxDmabufV1, _>(4, ());
    handle.create_global::<Server, XdgSessionManagerV1, _>(1, ());
    handle.insert_client(stream, Arc::new(Guest)).unwrap();

    let mut server = Server::default();

    loop {
        let _ = display.dispatch_clients(&mut server);

        server.painting.answers();

        let _ = display.flush_clients();

        let mut drained = false;

        loop {
            match incoming.try_recv() {
                Ok(command) => {
                    let _ = display.dispatch_clients(&mut server);

                    server.painting.answers();
                    command(&mut server);

                    let _ = display.flush_clients();

                    drained = true;
                }

                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }

        if drained {
            continue;
        }

        let mut watched = [
            PollFd::from_borrowed_fd(display.backend().poll_fd(), PollFlags::IN),
            PollFd::from_borrowed_fd(wake.as_fd(), PollFlags::IN),
        ];

        if poll(&mut watched, None).is_err() {
            return;
        }

        if !watched[1].revents().is_empty() {
            let mut bytes = [0_u8; 64];

            while read(&wake, &mut bytes).is_ok_and(|count| count > 0) {}
        }
    }
}

fn spot(x: i32, y: i32, takes_the_keys: bool) -> Spot {
    Spot {
        beside: Rect::new(x, y, 40, 20),
        toward: Some(Edge::Bottom),
        along: Along::Middle,
        size: Size {
            width: 120,
            height: 80,
        },
        takes_the_keys,
    }
}

fn sync(window: &mut Window) {
    window.queue.catch_up(&mut window.state).unwrap();

    let _ = window.wait(Some(std::time::Instant::now()));
}

fn sync_pair(window: &mut Window, popup: &mut Window) {
    window.queue.catch_up(&mut window.state).unwrap();
    popup.queue.catch_up(&mut popup.state).unwrap();

    let _ = window.wait_with(popup, Some(std::time::Instant::now()), &[]);
}

impl GlobalDispatch<ZxdgExporterV2, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZxdgExporterV2>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<ZxdgExporterV2, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &ZxdgExporterV2,
        request: zxdg_exporter_v2::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zxdg_exporter_v2::Request::ExportToplevel { id, surface } = request {
            data.init(id, ())
                .handle(format!("window {}", server.surface_index(&surface)));
        }
    }
}

impl Dispatch<ZxdgExportedV2, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZxdgExportedV2,
        _: zxdg_exported_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<WlCompositor, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlCompositor>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<WlCompositor, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WlCompositor,
        request: wl_compositor::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_compositor::Request::CreateSurface { id } => {
                let surface = data.init(id, ());

                server.surfaces.push(surface);
            }

            wl_compositor::Request::CreateRegion { id } => {
                data.init(id, ());
            }

            _ => {}
        }
    }
}

impl Dispatch<WlSurface, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        surface: &WlSurface,
        request: wl_surface::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        server.painting.hears(&request);

        if !matches!(request, wl_surface::Request::Commit) {
            return;
        }

        let id = surface.id();

        if let Some((shell, toplevel, configured)) = server.toplevels.get_mut(&id)
            && !*configured
        {
            *configured = true;

            let serial = server.next_serial + 1;

            server.next_serial = serial;
            toplevel.configure(800, 560, Vec::new());
            shell.configure(serial);
            return;
        }

        if let Some((shell, popup, positioned, configured)) = server.popups.get_mut(&id)
            && !*configured
        {
            *configured = true;

            let positioned = *positioned;
            let serial = server.next_serial + 1;

            server.next_serial = serial;
            popup.configure(
                positioned.beside.origin.x,
                positioned.beside.origin.y + positioned.beside.size.height,
                positioned.size.width,
                positioned.size.height,
            );
            shell.configure(serial);
            return;
        }

        if let Some((part, configured)) = server.parts.get_mut(&id)
            && !*configured
        {
            *configured = true;

            let serial = server.next_serial + 1;

            server.next_serial = serial;
            part.configure(serial, 800, 42);
            return;
        }

        if let Some((cover, configured)) = server.covers.get_mut(&id)
            && !*configured
        {
            *configured = true;

            let serial = server.next_serial + 1;

            server.next_serial = serial;
            cover.configure(serial, 800, 560);
        }
    }
}

impl Dispatch<WlRegion, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlRegion,
        _: wl_region::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<WlSeat, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlSeat>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        let seat = data.init(new, ());

        seat.capabilities(Capability::Pointer | Capability::Keyboard | Capability::Touch);
    }
}

impl Dispatch<WlSeat, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WlSeat,
        request: wl_seat::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_seat::Request::GetPointer { id } => server.pointers.push(data.init(id, ())),
            wl_seat::Request::GetKeyboard { id } => server.keyboards.push(data.init(id, ())),
            wl_seat::Request::GetTouch { id } => server.touches.push(data.init(id, ())),
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlPointer,
        _: wl_pointer::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<ZwpPointerGesturesV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwpPointerGesturesV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<ZwpPointerGesturesV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &ZwpPointerGesturesV1,
        request: zwp_pointer_gestures_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_pointer_gestures_v1::Request::GetHoldGesture { id, .. } = request {
            server.holds.push(data.init(id, ()));
        }
    }
}

impl Dispatch<ZwpPointerGestureHoldV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpPointerGestureHoldV1,
        _: zwp_pointer_gesture_hold_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<WlKeyboard, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlKeyboard,
        _: wl_keyboard::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<WlTouch, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlTouch,
        _: wl_touch::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<XdgWmBase, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<XdgWmBase>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<XdgWmBase, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &XdgWmBase,
        request: xdg_wm_base::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_wm_base::Request::GetXdgSurface { id, surface } => {
                data.init(id, surface.id());
            }

            xdg_wm_base::Request::CreatePositioner { id } => {
                let positioner = data.init(id, ());

                server
                    .positioners
                    .insert(positioner.id(), Positioned::default());
            }

            _ => {}
        }
    }
}

impl Dispatch<XdgPositioner, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        positioner: &XdgPositioner,
        request: xdg_positioner::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let positioned = server.positioners.entry(positioner.id()).or_default();

        match request {
            xdg_positioner::Request::SetSize { width, height } => {
                positioned.size = Size { width, height };
            }

            xdg_positioner::Request::SetAnchorRect {
                x,
                y,
                width,
                height,
            } => {
                positioned.beside = Rect::new(x, y, width, height);
            }

            _ => {}
        }
    }
}

impl Dispatch<XdgSurface, ObjectId> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        shell: &XdgSurface,
        request: xdg_surface::Request,
        surface: &ObjectId,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_surface::Request::GetToplevel { id } => {
                let toplevel = data.init(id, surface.clone());

                server
                    .toplevels
                    .insert(surface.clone(), (shell.clone(), toplevel, false));
            }

            xdg_surface::Request::GetPopup { id, positioner, .. } => {
                let positioned = server
                    .positioners
                    .get(&positioner.id())
                    .copied()
                    .unwrap_or_default();
                let popup = data.init(id, surface.clone());

                server
                    .popups
                    .insert(surface.clone(), (shell.clone(), popup, positioned, false));
            }

            _ => {}
        }
    }
}

impl Dispatch<XdgToplevel, ObjectId> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &XdgToplevel,
        request: xdg_toplevel::Request,
        _: &ObjectId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_toplevel::Request::Move { serial, .. } => server.moves.push(serial),
            xdg_toplevel::Request::Resize { serial, .. } => server.resizes.push(serial),

            xdg_toplevel::Request::ShowWindowMenu { serial, .. } => {
                server.window_menus.push(serial);
            }

            _ => {}
        }
    }
}

impl Dispatch<XdgPopup, ObjectId> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        popup: &XdgPopup,
        request: xdg_popup::Request,
        surface: &ObjectId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_popup::Request::Grab { serial, .. } => server.grabs.push(serial),

            xdg_popup::Request::Reposition { positioner, token } => {
                let positioned = server
                    .positioners
                    .get(&positioner.id())
                    .copied()
                    .unwrap_or_default();

                server.repositioned.push(positioned);

                let serial = server.serial();

                if let Some((shell, _, stored, _)) = server.popups.get_mut(surface) {
                    *stored = positioned;
                    popup.repositioned(token);
                    popup.configure(
                        positioned.beside.origin.x,
                        positioned.beside.origin.y + positioned.beside.size.height,
                        positioned.size.width,
                        positioned.size.height,
                    );
                    shell.configure(serial);
                }
            }

            _ => {}
        }
    }
}

impl GlobalDispatch<WlDataDeviceManager, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlDataDeviceManager>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<WlDataDeviceManager, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlDataDeviceManager,
        request: wl_data_device_manager::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_data_device_manager::Request::CreateDataSource { id } => {
                data.init(id, ());
            }

            wl_data_device_manager::Request::GetDataDevice { id, .. } => {
                data.init(id, ());
            }

            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WlDataDevice,
        request: wl_data_device::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_data_device::Request::SetSelection { source, serial } => {
                server.selections.push((source.is_some(), serial));
            }

            wl_data_device::Request::StartDrag { origin, serial, .. } => {
                let index = server.surface_index(&origin);

                server.drags.push((index, serial));
            }

            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlDataSource,
        _: wl_data_source::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(server: &mut Self, _: ClientId, _: &WlDataSource, (): &()) {
        server.withdrawn += 1;
    }
}

impl GlobalDispatch<ZwpPrimarySelectionDeviceManagerV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwpPrimarySelectionDeviceManagerV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceManagerV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpPrimarySelectionDeviceManagerV1,
        request: zwp_primary_selection_device_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwp_primary_selection_device_manager_v1::Request::CreateSource { id } => {
                data.init(id, ());
            }

            zwp_primary_selection_device_manager_v1::Request::GetDevice { id, .. } => {
                data.init(id, ());
            }

            _ => {}
        }
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &ZwpPrimarySelectionDeviceV1,
        request: zwp_primary_selection_device_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwp_primary_selection_device_v1::Request::SetSelection { source, serial } = request {
            server.primary_selections.push((source.is_some(), serial));
        }
    }
}

impl Dispatch<ZwpPrimarySelectionSourceV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpPrimarySelectionSourceV1,
        _: zwp_primary_selection_source_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<WpCursorShapeManagerV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WpCursorShapeManagerV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<WpCursorShapeManagerV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpCursorShapeManagerV1,
        request: wp_cursor_shape_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wp_cursor_shape_manager_v1::Request::GetPointer {
            cursor_shape_device,
            ..
        } = request
        {
            data.init(cursor_shape_device, ());
        }
    }
}

impl Dispatch<WpCursorShapeDeviceV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WpCursorShapeDeviceV1,
        request: wp_cursor_shape_device_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let wp_cursor_shape_device_v1::Request::SetShape {
            serial,
            shape: wayland_server::WEnum::Value(shape),
        } = request
        {
            server.shapes.push((serial, shape));
        }
    }
}

impl GlobalDispatch<WpViewporter, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WpViewporter>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<WpViewporter, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpViewporter,
        request: wp_viewporter::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wp_viewporter::Request::GetViewport { id, .. } = request {
            data.init(id, ());
        }
    }
}

impl Dispatch<WpViewport, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpViewport,
        _: wp_viewport::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<WpFractionalScaleManagerV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WpFractionalScaleManagerV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpFractionalScaleManagerV1,
        request: wp_fractional_scale_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wp_fractional_scale_manager_v1::Request::GetFractionalScale { id, .. } = request {
            data.init(id, ());
        }
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpFractionalScaleV1,
        _: wp_fractional_scale_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<ZwpTextInputManagerV3, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwpTextInputManagerV3>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<ZwpTextInputManagerV3, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &ZwpTextInputManagerV3,
        request: zwp_text_input_manager_v3::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_text_input_manager_v3::Request::GetTextInput { id, .. } = request {
            server.inputs.push(data.init(id, ()));
        }
    }
}

impl Dispatch<ZwpTextInputV3, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &ZwpTextInputV3,
        request: zwp_text_input_v3::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwp_text_input_v3::Request::Enable => server.enables += 1,

            zwp_text_input_v3::Request::SetContentType {
                purpose: WEnum::Value(purpose),
                ..
            } => server.purposes.push(purpose),

            zwp_text_input_v3::Request::SetCursorRectangle {
                x,
                y,
                width,
                height,
            } => server.pending_cursor_rect = Some((x, y, width, height)),

            zwp_text_input_v3::Request::Commit => {
                if let Some(rect) = server.pending_cursor_rect.take() {
                    server.cursor_rects.push(rect);
                }
            }

            _ => {}
        }
    }
}

impl GlobalDispatch<VdeShellV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeShellV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<VdeShellV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &VdeShellV1,
        request: vde_shell_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let vde_shell_v1::Request::GetPanel { id, surface, .. } = request {
            let part = data.init(id, surface.id());

            server.parts.insert(surface.id(), (part, false));
        }
    }
}

impl Dispatch<VdeShellSurfaceV1, ObjectId> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeShellSurfaceV1,
        _: vde_shell_surface_v1::Request,
        _: &ObjectId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<ZwlrLayerShellV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwlrLayerShellV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<ZwlrLayerShellV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &ZwlrLayerShellV1,
        request: zwlr_layer_shell_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_layer_shell_v1::Request::GetLayerSurface { id, surface, .. } = request {
            let cover = data.init(id, ());

            server.covers.insert(surface.id(), (cover, false));
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &ZwlrLayerSurfaceV1,
        request: zwlr_layer_surface_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_layer_surface_v1::Request::GetPopup { .. } = request {
            server.covering_popups += 1;
        }
    }
}

#[test]
fn a_popup_of_a_surface_that_covers_the_screen_is_handed_to_it() {
    let (desk, wire) = Desk::new();
    let mut cover = Window::station(&wire, Opening::default(), Station::Cover, None).unwrap();

    sync(&mut cover);

    assert_eq!(desk.on(|server| server.covering_popups), 0);

    let list = cover.popup(spot(10, 20, true)).unwrap();

    sync(&mut cover);
    drop(list);

    assert_eq!(desk.on(|server| server.covering_popups), 1);
}

#[test]
fn a_menu_grab_names_the_button_key_or_finger_press_even_after_release_focus_and_modifiers() {
    let (desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);

    desk.on(|server| {
        server.pointer_enter(0, 100, 10.0, 10.0);
        server.pointer_button(101, LEFT, ButtonState::Pressed);
        server.pointer_button(102, LEFT, ButtonState::Released);
        server.keyboard_enter(0, 103);
        server.keyboard_modifiers(104, 1);
    });
    sync(&mut window);

    let first = window.popup(spot(10, 20, true)).unwrap();

    drop(first);

    desk.on(|server| {
        server.keyboard_key(201, KEY_C, KeyState::Pressed);
        server.keyboard_modifiers(202, 0);
        server.keyboard_key(203, KEY_C, KeyState::Released);
        server.keyboard_enter(0, 204);
    });
    sync(&mut window);

    let second = window.popup(spot(10, 20, true)).unwrap();

    drop(second);

    desk.on(|server| {
        server.touch_down(0, 301, 1, 15.0, 15.0);
        server.touch_up(302, 1);
        server.pointer_enter(0, 303, 15.0, 15.0);
    });
    sync(&mut window);

    let third = window.popup(spot(10, 20, true)).unwrap();

    drop(third);
    sync(&mut window);

    assert_eq!(desk.on(|server| server.grabs.clone()), [101, 201, 301]);
}

#[test]
fn copying_by_key_or_menu_entry_names_the_press_on_the_popup_not_release_or_focus() {
    let (desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);

    desk.on(|server| {
        server.pointer_enter(0, 10, 10.0, 10.0);
        server.pointer_button(11, LEFT, ButtonState::Pressed);
        server.pointer_button(12, LEFT, ButtonState::Released);
    });
    sync(&mut window);

    let mut popup = window.popup(spot(10, 20, true)).unwrap();

    sync_pair(&mut window, &mut popup);

    desk.on(|server| {
        server.keyboard_enter(1, 20);
        server.keyboard_key(21, KEY_C, KeyState::Pressed);
        server.keyboard_modifiers(22, 0);
        server.keyboard_key(23, KEY_C, KeyState::Released);
    });
    sync_pair(&mut window, &mut popup);

    window.copy(Clipboard::Clipboard, "by key");
    window.copy(Clipboard::Primary, "by key");

    desk.on(|server| {
        server.pointer_enter(1, 30, 40.0, 40.0);
        server.pointer_button(31, LEFT, ButtonState::Pressed);
        server.pointer_button(32, LEFT, ButtonState::Released);
    });
    sync_pair(&mut window, &mut popup);

    window.copy(Clipboard::Clipboard, "from menu");
    window.copy_files(&Files {
        paths: vec![PathBuf::from("/a")],
        are_cut: true,
    });
    window.forget_the_cut();
    sync_pair(&mut window, &mut popup);

    assert_eq!(desk.on(|server| server.withdrawn), 1);

    desk.on(|server| {
        server.touch_down(1, 41, 2, 40.0, 40.0);
        server.touch_up(42, 2);
    });
    sync_pair(&mut window, &mut popup);

    window.copy(Clipboard::Clipboard, "by finger");
    window.copy_a_picture([0x89, b'P', b'N', b'G'].as_slice().into());
    sync_pair(&mut window, &mut popup);

    assert_eq!(
        desk.on(|server| server.selections.clone()),
        [
            (true, 21),
            (true, 31),
            (true, 31),
            (false, 31),
            (true, 41),
            (true, 41)
        ]
    );
    assert_eq!(
        desk.on(|server| server.primary_selections.clone()),
        [(true, 21)]
    );
}

#[test]
fn a_menu_opened_from_a_menu_names_the_press_on_the_first_menu() {
    let (desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);

    desk.on(|server| {
        server.pointer_enter(0, 10, 10.0, 10.0);
        server.pointer_button(11, LEFT, ButtonState::Pressed);
        server.pointer_button(12, LEFT, ButtonState::Released);
    });
    sync(&mut window);

    let mut first = window.popup(spot(10, 20, true)).unwrap();

    sync_pair(&mut window, &mut first);

    desk.on(|server| {
        server.pointer_enter(1, 20, 40.0, 40.0);
        server.pointer_button(21, LEFT, ButtonState::Pressed);
        server.pointer_button(22, LEFT, ButtonState::Released);
    });
    sync_pair(&mut window, &mut first);

    drop(first);

    let second = window.popup(spot(10, 20, true)).unwrap();

    drop(second);
    sync(&mut window);

    assert_eq!(desk.on(|server| server.grabs.clone()), [11, 21]);
}

#[test]
fn a_popup_opened_with_no_press_asks_for_no_grab_on_a_window_and_still_grabs_on_a_panel() {
    let (desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);

    window.point_with(PointerShape::Text);

    desk.on(|server| {
        server.keyboard_enter(0, 5);
        server.keyboard_modifiers(6, 1);
        server.pointer_enter(0, 7, 10.0, 10.0);
    });
    sync(&mut window);

    window.copy(Clipboard::Clipboard, "no press");

    let leaf = window.popup(spot(10, 20, true)).unwrap();

    drop(leaf);
    sync(&mut window);

    assert_eq!(desk.on(|server| server.grabs.clone()), []);
    assert_eq!(desk.on(|server| server.selections.clone()), []);
    assert_eq!(desk.on(|server| server.shapes.clone()), []);

    let mut panel = Window::station(
        &wire,
        Opening::default(),
        Station::Panel {
            edge: Edge::Bottom,
            thickness: 42,
            bearing: Bearing::default(),
        },
        None,
    )
    .unwrap();

    sync(&mut panel);

    let menu = panel.popup(spot(10, 0, true)).unwrap();

    drop(menu);
    sync(&mut panel);

    assert_eq!(desk.on(|server| server.grabs.clone()), [0]);
}

#[test]
fn move_resize_window_menu_and_drags_keep_their_press_and_pointer_shape_keeps_entered() {
    let (desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);

    desk.on(|server| {
        server.pointer_enter(0, 70, 10.0, 10.0);
        server.pointer_button(71, LEFT, ButtonState::Pressed);
        server.keyboard_enter(0, 72);
        server.keyboard_key(73, KEY_C, KeyState::Pressed);
        server.pointer_button(74, LEFT, ButtonState::Released);
    });
    sync(&mut window);

    window.point_with(PointerShape::Text);
    window.start_moving();
    window.start_resizing(Sides {
        right: true,
        ..Sides::default()
    });
    window.show_menu(10, 10);
    window.carry_files(
        &Files {
            paths: vec![PathBuf::from("/a")],
            are_cut: false,
        },
        None,
    );

    let mut popup = window.popup(spot(10, 20, true)).unwrap();

    sync_pair(&mut window, &mut popup);

    desk.on(|server| {
        server.touch_down(1, 81, 1, 40.0, 40.0);
        server.touch_up(82, 1);
    });
    sync_pair(&mut window, &mut popup);

    popup.carry_files(
        &Files {
            paths: vec![PathBuf::from("/b")],
            are_cut: false,
        },
        None,
    );
    sync_pair(&mut window, &mut popup);

    assert_eq!(desk.on(|server| server.shapes.clone()), [(70, Shape::Text)]);
    assert_eq!(desk.on(|server| server.moves.clone()), [71]);
    assert_eq!(desk.on(|server| server.resizes.clone()), [71]);
    assert_eq!(desk.on(|server| server.window_menus.clone()), [73]);
    assert_eq!(desk.on(|server| server.drags.clone()), [(0, 71), (1, 81)]);
}

#[test]
fn repositioning_a_popup_updates_put_at_and_is_skipped_below_version_three() {
    let (desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);

    let mut popup = window.popup(spot(10, 20, false)).unwrap();

    sync_pair(&mut window, &mut popup);

    assert_eq!(popup.put_at(), Rect::new(10, 40, 120, 80));

    popup.put_anew(spot(60, 50, false));
    sync_pair(&mut window, &mut popup);

    assert_eq!(popup.put_at(), Rect::new(60, 70, 120, 80));
    assert_eq!(desk.on(|server| server.repositioned.len()), 1);

    let (old_desk, old_wire) = Desk::with_xdg_version(2);
    let mut old_window = Window::open(&old_wire, Opening::default()).unwrap();

    sync(&mut old_window);

    let mut old_popup = old_window.popup(spot(10, 20, false)).unwrap();

    sync_pair(&mut old_window, &mut old_popup);

    old_popup.put_anew(spot(60, 50, false));
    sync_pair(&mut old_window, &mut old_popup);

    assert_eq!(old_popup.put_at(), Rect::new(10, 40, 120, 80));
    assert_eq!(old_desk.on(|server| server.repositioned.len()), 0);
}

#[test]
fn the_input_method_caret_rectangle_goes_to_whichever_surface_has_composing_focus() {
    let (desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);

    let mut popup = window.popup(spot(10, 20, false)).unwrap();

    sync_pair(&mut window, &mut popup);

    desk.on(|server| server.text_input_enter(1));
    sync_pair(&mut window, &mut popup);

    window.compose_at(1, 2, 3, 4);
    popup.compose_at(46, 52, 2, 18);
    sync_pair(&mut window, &mut popup);

    assert_eq!(
        desk.on(|server| server.cursor_rects.clone()),
        [(46, 52, 2, 18)]
    );

    let events = popup.wait(Some(std::time::Instant::now())).unwrap();

    assert!(
        events
            .iter()
            .all(|event| !matches!(event, Event::CloseAsked))
    );
}

#[test]
fn an_input_method_is_asked_for_only_where_a_caret_was_told_even_before_the_keys_came() {
    let (desk, wire) = Desk::new();
    let wire = wire.writing(Writes::Secrets);
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);
    desk.on(|server| server.text_input_enter(0));
    sync(&mut window);

    assert_eq!(desk.on(|server| server.enables), 0);

    window.compose_at(1, 2, 3, 4);
    window.compose_at(5, 6, 3, 4);
    sync(&mut window);
    desk.on(|server| server.text_input_enter(0));
    sync(&mut window);

    window.compose_nowhere();
    window.compose_nowhere();
    window.compose_at(5, 6, 3, 4);
    sync(&mut window);

    assert_eq!(desk.on(|server| server.enables), 3);
    assert_eq!(
        desk.on(|server| server.purposes.clone()),
        [ContentPurpose::Password; 3]
    );
    assert_eq!(
        desk.on(|server| server.cursor_rects.clone()),
        [(1, 2, 3, 4), (5, 6, 3, 4), (5, 6, 3, 4), (5, 6, 3, 4)]
    );
}

#[test]
fn a_field_for_a_password_beside_one_for_words_says_that_it_is_one() {
    let (desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);
    desk.on(|server| server.text_input_enter(0));
    sync(&mut window);
    window.compose_at(1, 2, 3, 4);
    window.compose_a_secret_at(1, 2, 3, 4);
    window.compose_a_secret_at(2, 2, 3, 4);
    window.compose_at(1, 2, 3, 4);
    sync(&mut window);

    assert_eq!(
        desk.on(|server| server.purposes.clone()),
        [
            ContentPurpose::Normal,
            ContentPurpose::Password,
            ContentPurpose::Normal
        ]
    );
}

#[test]
fn a_window_knows_the_name_by_which_another_program_can_belong_to_it() {
    let (_desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();

    let mut popup = window.popup(spot(10, 20, false)).unwrap();

    sync_pair(&mut window, &mut popup);

    assert_eq!(window.nameplate().name().as_deref(), Some("window 0"));
    assert_eq!(popup.nameplate().name(), None);
}

#[test]
fn fingers_that_rest_on_the_touchpad_scroll_by_nothing_in_the_window_below_them_alone() {
    let (desk, wire) = Desk::new();
    let mut window = Window::open(&wire, Opening::default()).unwrap();
    let mut other = Window::open(&wire, Opening::default()).unwrap();

    sync(&mut window);
    sync(&mut other);

    desk.on(|server| {
        server.pointer_enter(0, 70, 10.0, 10.0);
        server.fingers_rest_on(0, 71);
    });

    let rests = Event::Pointer(Pointed::Scrolled {
        across: 0.0,
        down: 0.0,
        is_smooth: true,
    });
    let heard = |window: &mut Window| {
        window.queue.catch_up(&mut window.state).unwrap();
        window.wait(Some(std::time::Instant::now())).unwrap()
    };

    assert!(heard(&mut window).contains(&rests));
    assert!(!heard(&mut other).contains(&rests));
}

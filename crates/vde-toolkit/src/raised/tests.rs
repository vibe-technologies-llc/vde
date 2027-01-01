use std::{
    collections::HashMap,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    io::{read, write},
    pipe::{PipeFlags, pipe_with},
};
use vde_config::Settings;
use vde_core::{Key, KeyEvent, Modifiers, Rect, Size};
use vde_wayland::{
    Arrived, Clipboard, Event, Opening, Pointed, PointerButton, SCALE_ONE, Source, Touched,
    Window as WireWindow, Wire,
};
use vde_widgets::{Entry, Icon, Measure, Rect as WidgetRect};
use wayland_protocols::{
    wp::{
        cursor_shape::v1::server::{
            wp_cursor_shape_device_v1::{self, Shape, WpCursorShapeDeviceV1},
            wp_cursor_shape_manager_v1::{self, WpCursorShapeManagerV1},
        },
        fractional_scale::v1::server::{
            wp_fractional_scale_manager_v1::{self, WpFractionalScaleManagerV1},
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        text_input::zv3::server::{
            zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
            zwp_text_input_v3::{self, ZwpTextInputV3},
        },
        viewporter::server::{
            wp_viewport::{self, WpViewport},
            wp_viewporter::{self, WpViewporter},
        },
    },
    xdg::shell::server::{
        xdg_popup::{self, XdgPopup},
        xdg_positioner::{self, XdgPositioner},
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::{self, XdgToplevel},
        xdg_wm_base::{self, XdgWmBase},
    },
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource,
    backend::{ClientData, ClientId, DisconnectReason, ObjectId},
    protocol::{
        wl_compositor::{self, WlCompositor},
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{self, DndAction, WlDataDeviceManager},
        wl_data_offer::{self, WlDataOffer},
        wl_data_source::{self, WlDataSource},
        wl_keyboard::{self, WlKeyboard},
        wl_pointer::{self, WlPointer},
        wl_region::{self, WlRegion},
        wl_seat::{self, Capability, WlSeat},
        wl_surface::{self, WlSurface},
        wl_touch::{self, WlTouch},
    },
};

use super::{AROUND, Follows, Raised};
use crate::{
    app::App,
    desk::{Desk as AppDesk, Wish},
    element::{Element, Item, Leaf, Tone},
    face::Face,
    mirror::Mirror,
    page::Deed,
    touch::{Surface, Touch},
};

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
    positioners: HashMap<ObjectId, Positioned>,
    pointers: Vec<WlPointer>,
    inputs: Vec<ZwpTextInputV3>,
    pending_cursor_rect: Option<(i32, i32, i32, i32)>,
    repositioned: Vec<Positioned>,
    shapes: Vec<(u32, Shape)>,
    cursor_rects: Vec<(i32, i32, i32, i32)>,
    handle: Option<DisplayHandle>,
    devices: Vec<WlDataDevice>,
    preferred: Vec<DndAction>,
}

impl Server {
    fn pointer_enter(&self, surface: usize, serial: u32, x: f64, y: f64) {
        let surface = self.surfaces[surface].clone();

        for pointer in &self.pointers {
            pointer.enter(serial, &surface, x, y);
            pointer.frame();
        }
    }

    fn pointer_leave(&self, surface: usize, serial: u32) {
        let surface = self.surfaces[surface].clone();

        for pointer in &self.pointers {
            pointer.leave(serial, &surface);
            pointer.frame();
        }
    }

    fn brings(&self, surface: usize, (x, y): (f64, f64), kinds: &[String]) {
        let surface = self.surfaces[surface].clone();
        let handle = self.handle.as_ref().unwrap();

        for device in &self.devices {
            let offer: WlDataOffer = device
                .client()
                .unwrap()
                .create_resource::<WlDataOffer, (), Self>(handle, device.version(), ())
                .unwrap();

            device.data_offer(&offer);

            for kind in kinds {
                offer.offer(kind.clone());
            }

            device.enter(1, &surface, x, y, Some(&offer));
        }
    }

    fn takes_away(&self) {
        for device in &self.devices {
            device.leave();
        }
    }

    fn text_input_enter(&self, surface: usize) {
        let surface = self.surfaces[surface].clone();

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
    handle.create_global::<Server, WpCursorShapeManagerV1, _>(1, ());
    handle.create_global::<Server, WpViewporter, _>(1, ());
    handle.create_global::<Server, WpFractionalScaleManagerV1, _>(1, ());
    handle.create_global::<Server, ZwpTextInputManagerV3, _>(1, ());
    handle.insert_client(stream, Arc::new(Guest)).unwrap();

    let mut server = Server {
        handle: Some(handle),
        ..Server::default()
    };

    loop {
        let _ = display.dispatch_clients(&mut server);
        let _ = display.flush_clients();

        let mut drained = false;

        loop {
            match incoming.try_recv() {
                Ok(command) => {
                    let _ = display.dispatch_clients(&mut server);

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
                server.surfaces.push(data.init(id, ()));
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
        if !matches!(request, wl_surface::Request::Commit) {
            return;
        }

        let id = surface.id();

        if let Some((shell, toplevel, configured)) = server.toplevels.get_mut(&id)
            && !*configured
        {
            *configured = true;
            server.next_serial += 1;
            toplevel.configure(800, 560, Vec::new());
            shell.configure(server.next_serial);
            return;
        }

        if let Some((shell, popup, positioned, configured)) = server.popups.get_mut(&id)
            && !*configured
        {
            *configured = true;
            server.next_serial += 1;

            let positioned = *positioned;

            popup.configure(
                positioned.beside.origin.x,
                positioned.beside.origin.y + positioned.beside.size.height,
                positioned.size.width,
                positioned.size.height,
            );
            shell.configure(server.next_serial);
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

            wl_seat::Request::GetKeyboard { id } => {
                data.init(id, ());
            }

            wl_seat::Request::GetTouch { id } => {
                data.init(id, ());
            }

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
        _: &mut Self,
        _: &Client,
        _: &XdgToplevel,
        _: xdg_toplevel::Request,
        _: &ObjectId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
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
        if let xdg_popup::Request::Reposition { positioner, token } = request {
            let positioned = server
                .positioners
                .get(&positioner.id())
                .copied()
                .unwrap_or_default();

            server.repositioned.push(positioned);
            server.next_serial += 1;

            if let Some((shell, _, stored, _)) = server.popups.get_mut(surface) {
                *stored = positioned;
                popup.repositioned(token);
                popup.configure(
                    positioned.beside.origin.x,
                    positioned.beside.origin.y + positioned.beside.size.height,
                    positioned.size.width,
                    positioned.size.height,
                );
                shell.configure(server.next_serial);
            }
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
        server: &mut Self,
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
                server.devices.push(data.init(id, ()));
            }

            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlDataDevice,
        _: wl_data_device::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<WlDataOffer, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WlDataOffer,
        request: wl_data_offer::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let wl_data_offer::Request::SetActions {
            preferred_action, ..
        } = request
        {
            server.preferred.extend(preferred_action.into_result().ok());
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

#[derive(Clone, Debug, PartialEq)]
enum Note {
    Written(String),
    Tapped(u8),
    Dropped(Vec<PathBuf>),
    Shifted(usize),
    Menu(usize),
    LeadsOn,
    Beneath,
}

#[derive(Default)]
struct Bench {
    leading: usize,
    written: String,
    tapped: Vec<u8>,
    dropped: Vec<Vec<PathBuf>>,
    menu_entries: usize,
}

impl App for Bench {
    type Message = Note;

    fn title(&self) -> String {
        "Bench".to_owned()
    }

    fn view(&self) -> Element<Note> {
        let mut items: Vec<Element<Note>> = (0..self.leading)
            .map(|at| Element::text(format!("Top {at}")))
            .collect();

        items.push(Element::typing("main", &self.written, Note::Written));
        items.push(Element::button("Open leaf", Note::Tapped(0)).raises("leaf"));
        items.push(Element::Item(Item {
            icon: None,
            picture: None,
            text: "Open menu".to_owned(),
            tone: Tone::Plain,
            about: String::new(),
            is_chosen: false,
            means: None,
            menu: Some(Rc::new({
                let count = self.menu_entries.max(3);

                move || {
                    vec![
                        (0..count)
                            .map(|at| Entry {
                                means: Note::Tapped(10 + at as u8),
                                icon: Icon::Open,
                                text: format!("Entry {at}"),
                                about: String::new(),
                                chords: Vec::new(),
                                marked: None,
                            })
                            .collect(),
                    ]
                }
            })),
        }));

        Element::column(items)
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Note>> {
        (name == "leaf").then(|| {
            let mut field = match Element::typing("note", &self.written, Note::Written) {
                Element::Typing(typing) => typing,
                _ => unreachable!(),
            };

            field.takes_the_keys = true;

            let mut rows = vec![
                Element::Typing(field),
                Element::button("Tap me", Note::Tapped(1)).takes(Note::Dropped),
                Element::Item(Item {
                    icon: None,
                    picture: None,
                    text: "Hold me".to_owned(),
                    tone: Tone::Plain,
                    about: String::new(),
                    is_chosen: false,
                    means: Some(Note::Tapped(2)),
                    menu: Some(Rc::new(|| {
                        vec![vec![Entry {
                            means: Note::Tapped(99),
                            icon: Icon::Open,
                            text: "Held menu".to_owned(),
                            about: String::new(),
                            chords: Vec::new(),
                            marked: None,
                        }]]
                    })),
                }),
            ];

            for at in 0..20 {
                rows.push(Element::text(format!("Line {at}")));
            }

            Leaf {
                view: Element::column(rows),
                wide: 220.0,
                tallest: 180.0,
            }
        })
    }

    fn update(&mut self, message: Note, desk: &mut AppDesk<Note>) {
        match message {
            Note::Written(text) => self.written = text,
            Note::Tapped(who) => self.tapped.push(who),
            Note::Dropped(paths) => self.dropped.push(paths),
            Note::Shifted(leading) => self.leading = leading,

            Note::LeadsOn => desk.offer_at(
                vec![vec![Entry {
                    means: Note::Beneath,
                    icon: Icon::Open,
                    text: "More".to_owned(),
                    about: String::new(),
                    chords: vec![Entry::<Note>::LEADS_ON.to_owned()],
                    marked: None,
                }]],
                (60, 60),
            ),

            Note::Beneath => desk.offer(vec![vec![Entry {
                means: Note::Tapped(30),
                icon: Icon::Open,
                text: "Beneath".to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            }]]),

            Note::Menu(count) => {
                let entries = (0..count)
                    .map(|at| Entry {
                        means: Note::Tapped(10 + at as u8),
                        icon: Icon::Open,
                        text: format!("Entry {at}"),
                        about: String::new(),
                        chords: Vec::new(),
                        marked: None,
                    })
                    .collect();

                desk.offer_at(vec![entries], (60, 60));
            }
        }
    }
}

fn measure_at(factor: f32) -> Measure {
    Measure::like(factor, 8.0 * factor, 17.0 * factor)
}

fn bench() -> (Face<Bench>, Instant) {
    let now = Instant::now();
    let mut face = Face::new(
        Bench::default(),
        &Settings::default(),
        AppDesk::default(),
        measure_at(1.0),
    );

    face.raises_menus = true;
    face.settle(now);
    (face, now)
}

fn click_target(face: &mut Face<Bench>, rect: WidgetRect, now: Instant) {
    let margins = face.extent.margins();
    let x = f64::from(rect.x + rect.width / 2.0) + f64::from(margins.left);
    let y = f64::from(rect.y + rect.height / 2.0) + f64::from(margins.top);

    face.point(Pointed::Moved { x, y }, now);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        now,
    );
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );
    face.settle(now);
}

fn popup_point_of(raised: &Raised, face: &Face<Bench>, rect: WidgetRect) -> (f64, f64) {
    let factor = raised.factor(face.extent);
    let card = super::within(raised.at, factor);

    (
        f64::from((rect.x + rect.width / 2.0 - card.x) / factor) + f64::from(AROUND),
        f64::from((rect.y + rect.height / 2.0 - card.y) / factor) + f64::from(AROUND),
    )
}

fn raise_over(face: &mut Face<Bench>, below: &WireWindow) -> Raised {
    let rise = face.to_raise().unwrap();

    Raised::over(face, rise, below, 0, &Mirror::default()).unwrap()
}

fn pump(below: &mut WireWindow, raised: &mut Raised) -> (Vec<Event>, Vec<Event>) {
    let mut all_below = Vec::new();
    let mut all_above = Vec::new();
    let until = Instant::now() + Duration::from_millis(15);

    loop {
        let (first, second) = below.wait_with(&mut raised.wire, Some(until), &[]).unwrap();

        if first.is_empty() && second.is_empty() {
            break;
        }

        all_below.extend(first);
        all_above.extend(second);
    }

    (all_below, all_above)
}

fn follows(now: Instant) -> Follows {
    Follows {
        now,
        shows_windows: false,
        glides: false,
        has_news: false,
    }
}

#[test]
fn a_finger_taps_scrolls_long_presses_and_cancels_in_a_leaf_and_in_a_menu() {
    let (_desk, wire) = Desk::new();
    let below = WireWindow::open(&wire, Opening::default()).unwrap();
    let (mut face, now) = bench();
    let mut touch = Touch::default();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_target(&mut face, owner, now);

    let mut raised = raise_over(&mut face, &below);

    face.settle(now);

    let button = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Say(Note::Tapped(1))))
        .unwrap()
        .rect;
    let (bx, by) = popup_point_of(&raised, &face, button);

    raised.hear(
        Event::Touch(Touched::Down {
            id: 1,
            x: bx,
            y: by,
            at: 10,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    raised.hear(
        Event::Touch(Touched::Up { id: 1 }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert_eq!(face.app.tapped, [1]);

    raised.hear(
        Event::Touch(Touched::Down {
            id: 2,
            x: bx,
            y: by + 60.0,
            at: 20,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    raised.hear(
        Event::Touch(Touched::Moved {
            id: 2,
            x: bx,
            y: by + 10.0,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    raised.hear(
        Event::Touch(Touched::Cancelled),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    face.settle(now);

    assert!(face.scrolled > 0.0);
    assert_eq!(touch.on(), None);

    face.scrolled = 0.0;
    face.is_stale = true;
    face.settle(now);

    let hold_item = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Say(Note::Tapped(2))))
        .unwrap()
        .rect;
    let (hx, hy) = popup_point_of(&raised, &face, hold_item);

    raised.hear(
        Event::Touch(Touched::Down {
            id: 3,
            x: hx,
            y: hy,
            at: 30,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    let (surface, finger) = touch.rested(now + Duration::from_millis(600)).unwrap();

    assert_eq!(surface, Surface::Popup);

    let extent = face.extent;
    let factor = raised.factor(extent);

    touch.feel(
        &mut face,
        finger,
        |x, y| raised.on_window(extent, x, y),
        factor,
        now + Duration::from_millis(600),
    );
    face.settle(now + Duration::from_millis(600));

    assert!(face.to_raise().is_some());

    drop(raised);
    touch.cancel(Surface::Popup);

    face.say(Note::Menu(20), now);
    face.settle(now);

    let mut menu_raised = raise_over(&mut face, &below);

    face.settle(now);

    let mx = f64::from(AROUND) + 30.0;
    let my = f64::from(AROUND) + 18.0;

    menu_raised.hear(
        Event::Touch(Touched::Down {
            id: 4,
            x: mx,
            y: my + 80.0,
            at: 40,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    menu_raised.hear(
        Event::Touch(Touched::Moved {
            id: 4,
            x: mx,
            y: my + 20.0,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    menu_raised.hear(
        Event::Touch(Touched::Up { id: 4 }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert_eq!(face.app.tapped, [1]);

    menu_raised.hear(
        Event::Touch(Touched::Down {
            id: 5,
            x: mx,
            y: my,
            at: 50,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    menu_raised.hear(
        Event::Touch(Touched::Up { id: 5 }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert!(face.app.tapped.len() == 2 && face.app.tapped[1] >= 10);
}

#[test]
fn composed_and_committed_text_arrive_in_a_leaf_field_and_the_caret_is_told_in_popup_coordinates() {
    let (desk, wire) = Desk::new();
    let mut below = WireWindow::open(&wire, Opening::default()).unwrap();
    let (mut face, now) = bench();
    let mut touch = Touch::default();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_target(&mut face, owner, now);

    let mut raised = raise_over(&mut face, &below);

    face.settle(now);

    let caret = face.risen_typed_at.expect("leaf field caret");
    let expected = raised.composing_rect(caret, face.extent);

    assert!(expected.0 >= AROUND as i32 && expected.1 >= AROUND as i32);
    assert!(expected.2 > 0 && expected.3 > 0);

    desk.on(|server| server.text_input_enter(1));

    let _ = pump(&mut below, &mut raised);

    raised
        .wire
        .compose_at(expected.0, expected.1, expected.2, expected.3);

    let on_window = raised.composing_rect_on_window(caret, face.extent);

    below.compose_at(on_window.0, on_window.1, on_window.2, on_window.3);

    let _ = pump(&mut below, &mut raised);

    assert_eq!(desk.on(|server| server.cursor_rects.clone()), [expected]);

    raised.hear(
        Event::Composing {
            text: "ka".to_owned(),
        },
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert_eq!(face.composing.reveal(), "ka");

    raised.hear(
        Event::Committed {
            text: "か".to_owned(),
        },
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert!(face.composing.is_empty());
    assert_eq!(face.app.written, "か");

    raised.hear(
        Event::Arrived(Arrived {
            from: Source::Pasted(Clipboard::Clipboard),
            text: "!".to_owned(),
            files: Vec::new(),
            are_cut: false,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert_eq!(face.app.written, "か!");

    raised.hear(
        Event::Held(Modifiers::CONTROL),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
}

#[test]
fn something_dropped_on_a_leaf_arrives_over_the_popup_surface() {
    let (_desk, wire) = Desk::new();
    let below = WireWindow::open(&wire, Opening::default()).unwrap();
    let (mut face, now) = bench();
    let mut touch = Touch::default();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_target(&mut face, owner, now);

    let mut raised = raise_over(&mut face, &below);

    face.settle(now);

    let target = face
        .page
        .targets
        .iter()
        .find(|target| target.takes.is_some())
        .unwrap()
        .rect;
    let (px, py) = popup_point_of(&raised, &face, target);

    raised.hear(
        Event::Offered { at: Some((px, py)) },
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    raised.hear(
        Event::Arrived(Arrived {
            from: Source::Dropped {
                x: px.round() as i32,
                y: py.round() as i32,
            },
            text: "/tmp/file".to_owned(),
            files: vec![PathBuf::from("/tmp/file")],
            are_cut: false,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert_eq!(face.app.dropped, [vec![PathBuf::from("/tmp/file")]]);
}

#[test]
fn text_carried_inside_a_field_of_a_popup_is_shown_as_moved_until_other_text_comes() {
    const PRESSED_LONG_AFTER: u32 = 9000;

    let (desk, wire) = Desk::new();
    let mut below = WireWindow::open(&wire, Opening::default()).unwrap();
    let (mut face, now) = bench();
    let mut touch = Touch::default();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_target(&mut face, owner, now);

    let mut raised = raise_over(&mut face, &below);

    face.settle(now);
    face.insert("one two three four five six", now);
    face.settle(now);
    face.typed(
        &KeyEvent::pressed(Key::Letter('a'), Modifiers::CONTROL),
        now,
    );
    face.settle(now);

    let field = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Type { .. }))
        .unwrap()
        .rect;
    let (x, y) = popup_point_of(&raised, &face, field);

    for pointed in [
        Pointed::Moved { x, y },
        Pointed::Pressed {
            button: PointerButton::Left,
            at: PRESSED_LONG_AFTER,
        },
        Pointed::Moved { x: x - 40.0, y },
    ] {
        raised.hear(
            Event::Pointer(pointed),
            &mut face,
            &mut touch,
            measure_at,
            now,
        );
        face.settle(now);
    }

    assert!(
        face.wishes()
            .contains(&Wish::CarryText("one two three four five six".to_owned()))
    );

    let mut preferred_for = |kinds: &[String]| {
        let kinds = kinds.to_vec();

        desk.on(move |server| {
            server.takes_away();
            server.brings(1, (x, y), &kinds);
        });

        for _ in 0..2 {
            let (_, above) = pump(&mut below, &mut raised);

            for event in above {
                raised.hear(event, &mut face, &mut touch, measure_at, now);
            }
        }

        desk.on(|server| server.preferred.last().copied())
    };
    let text = "text/plain;charset=utf-8".to_owned();
    let ours = format!("application/x-vde-copy-{}", std::process::id());

    assert_eq!(
        preferred_for(&[ours.clone(), text.clone()]),
        Some(DndAction::Move)
    );
    assert_eq!(
        preferred_for(std::slice::from_ref(&text)),
        Some(DndAction::Copy)
    );
    assert_eq!(preferred_for(&[ours, text]), Some(DndAction::Copy));
}

#[test]
fn a_popup_on_a_screen_of_another_scale_draws_sharply_keeps_logical_size_and_is_hit_where_seen() {
    let (_desk, wire) = Desk::new();
    let below = WireWindow::open(&wire, Opening::default()).unwrap();
    let (mut face, now) = bench();
    let mut touch = Touch::default();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_target(&mut face, owner, now);

    let mut raised = raise_over(&mut face, &below);

    let logical_before = (raised.at.size.width, raised.at.size.height);

    raised.hear(
        Event::Scaled(2 * SCALE_ONE),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    face.settle(now);

    let extent = raised.picture_extent(face.extent);

    assert_eq!(extent.scale, 2 * SCALE_ONE);
    assert_eq!(
        (extent.width, extent.height),
        (
            logical_before.0.unsigned_abs() + 2 * AROUND,
            logical_before.1.unsigned_abs() + 2 * AROUND
        )
    );
    assert_eq!(extent.pixels(extent.width), 2 * extent.width);
    assert_eq!(extent.pixels(extent.height), 2 * extent.height);

    let caret = face.risen_typed_at.expect("2x leaf caret");
    let rect = raised.composing_rect(caret, face.extent);

    assert!(rect.0 >= AROUND as i32 && rect.0 < AROUND as i32 + logical_before.0);
    assert!(rect.1 >= AROUND as i32 && rect.1 < AROUND as i32 + logical_before.1);

    let button = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Say(Note::Tapped(1))))
        .unwrap()
        .rect;
    let (px, py) = popup_point_of(&raised, &face, button);

    raised.hear(
        Event::Pointer(Pointed::Moved { x: px, y: py }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    raised.hear(
        Event::Pointer(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    raised.hear(
        Event::Pointer(Pointed::Released {
            button: PointerButton::Left,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert_eq!(face.app.tapped, [1]);

    raised.hear(
        Event::Touch(Touched::Down {
            id: 7,
            x: px,
            y: py,
            at: 1,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    raised.hear(
        Event::Touch(Touched::Up { id: 7 }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert_eq!(face.app.tapped, [1, 1]);

    drop(raised);
    face.close_what_is_raised(now);
    face.say(Note::Menu(4), now);
    face.settle(now);

    let mut menu_raised = raise_over(&mut face, &below);

    menu_raised.hear(
        Event::Scaled(2 * SCALE_ONE),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    face.settle(now);

    let mx = f64::from(AROUND) + 30.0;
    let my = f64::from(AROUND) + 18.0;

    menu_raised.hear(
        Event::Pointer(Pointed::Moved { x: mx, y: my }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    menu_raised.hear(
        Event::Pointer(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    menu_raised.hear(
        Event::Pointer(Pointed::Released {
            button: PointerButton::Left,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert_eq!(face.app.tapped, [1, 1, 10]);
}

#[test]
fn the_pointer_shape_over_a_leaf_field_over_a_menu_and_after_closing_reaches_the_compositor() {
    let (desk, wire) = Desk::new();
    let mut below = WireWindow::open(&wire, Opening::default()).unwrap();
    let (mut face, now) = bench();
    let mut touch = Touch::default();
    let margins = face.extent.margins();
    let main_field = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Type { .. }))
        .unwrap()
        .rect;
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_target(&mut face, owner, now);

    let mut raised = raise_over(&mut face, &below);

    let _ = pump(&mut below, &mut raised);

    face.settle(now);

    let leaf_field = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Type { .. }))
        .unwrap()
        .rect;
    let (fx, fy) = popup_point_of(&raised, &face, leaf_field);

    desk.on(move |server| server.pointer_enter(1, 10, fx, fy));

    let (_, above) = pump(&mut below, &mut raised);

    for event in above {
        raised.hear(event, &mut face, &mut touch, measure_at, now);
    }

    face.settle(now);
    raised.wire.point_with(face.shape());

    let _ = pump(&mut below, &mut raised);

    assert_eq!(desk.on(|server| server.shapes.clone()), [(10, Shape::Text)]);

    let mx = f64::from(main_field.x + main_field.width / 2.0) + f64::from(margins.left);
    let my = f64::from(main_field.y + main_field.height / 2.0) + f64::from(margins.top);

    desk.on(move |server| {
        server.pointer_leave(1, 11);
        server.pointer_enter(0, 12, mx, my);
    });

    let (below_events, _) = pump(&mut below, &mut raised);

    for event in below_events {
        if let Event::Pointer(pointed) = event {
            face.point(pointed, now);
        }
    }

    below.point_with(face.shape());

    let _ = pump(&mut below, &mut raised);

    assert_eq!(
        desk.on(|server| server.shapes.clone()),
        [(10, Shape::Text), (12, Shape::Default)]
    );

    face.close_what_is_raised(now);
    drop(raised);
    face.settle(now);
    below.point_with(face.shape());

    let _ = below.wait(Some(Instant::now() + Duration::from_millis(15)));

    assert_eq!(
        desk.on(|server| server.shapes.clone()),
        [(10, Shape::Text), (12, Shape::Default), (12, Shape::Text)]
    );

    face.say(Note::Menu(3), now);
    face.settle(now);

    let mut menu_raised = raise_over(&mut face, &below);

    let _ = pump(&mut below, &mut menu_raised);

    let px = f64::from(AROUND) + 20.0;
    let py = f64::from(AROUND) + 18.0;

    desk.on(move |server| server.pointer_enter(2, 14, px, py));

    let (_, above) = pump(&mut below, &mut menu_raised);

    for event in above {
        menu_raised.hear(event, &mut face, &mut touch, measure_at, now);
    }

    face.settle(now);
    menu_raised.wire.point_with(face.shape());

    let _ = pump(&mut below, &mut menu_raised);

    assert_eq!(
        desk.on(|server| server.shapes.last().copied()),
        Some((14, Shape::Default))
    );

    menu_raised.hear(
        Event::Pointer(Pointed::Left),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    face.settle(now);

    assert_eq!(face.shape(), vde_wayland::PointerShape::Arrow);
}

#[test]
fn a_popup_follows_its_owners_move_once_and_not_when_nothing_changed() {
    let (desk, wire) = Desk::new();
    let mut below = WireWindow::open(&wire, Opening::default()).unwrap();
    let (mut face, now) = bench();
    let mut touch = Touch::default();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_target(&mut face, owner, now);

    let mut raised = raise_over(&mut face, &below);

    face.settle(now);

    for _ in 0..3 {
        let rise = face.to_raise().unwrap();

        raised.follow(
            rise,
            face.extent.factor(),
            face.risen_factor(),
            &Mirror::default(),
            follows(now),
        );
    }

    let _ = pump(&mut below, &mut raised);

    assert_eq!(desk.on(|server| server.repositioned.len()), 0);

    let before = raised.at;

    face.say(Note::Shifted(4), now);
    face.settle(now);

    for _ in 0..3 {
        let rise = face.to_raise().unwrap();

        raised.follow(
            rise,
            face.extent.factor(),
            face.risen_factor(),
            &Mirror::default(),
            follows(now),
        );
    }

    let (_, above) = pump(&mut below, &mut raised);

    for event in above {
        raised.hear(event, &mut face, &mut touch, measure_at, now);
    }

    assert_eq!(desk.on(|server| server.repositioned.len()), 1);
    assert!(raised.at.origin.y > before.origin.y);

    face.settle(now);

    let button = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Say(Note::Tapped(1))))
        .unwrap()
        .rect;
    let (bx, by) = popup_point_of(&raised, &face, button);

    raised.hear(
        Event::Pointer(Pointed::Moved { x: bx, y: by }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    raised.hear(
        Event::Pointer(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );
    raised.hear(
        Event::Pointer(Pointed::Released {
            button: PointerButton::Left,
        }),
        &mut face,
        &mut touch,
        measure_at,
        now,
    );

    assert_eq!(face.app.tapped, [1]);

    let (old_desk, old_wire) = Desk::with_xdg_version(2);
    let mut old_below = WireWindow::open(&old_wire, Opening::default()).unwrap();
    let (mut old_face, now) = bench();
    let old_owner = old_face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_target(&mut old_face, old_owner, now);

    let mut old_raised = raise_over(&mut old_face, &old_below);

    old_face.say(Note::Shifted(4), now);
    old_face.settle(now);
    old_raised.follow(
        old_face.to_raise().unwrap(),
        old_face.extent.factor(),
        old_face.risen_factor(),
        &Mirror::default(),
        follows(now),
    );

    let _ = pump(&mut old_below, &mut old_raised);

    assert_eq!(old_desk.on(|server| server.repositioned.len()), 0);
}

#[test]
fn a_leaf_that_gets_lower_keeps_its_room_until_its_card_has_arrived() {
    let (desk, wire) = Desk::new();
    let mut below = WireWindow::open(&wire, Opening::default()).unwrap();
    let (mut face, now) = bench();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_target(&mut face, owner, now);

    let mut raised = raise_over(&mut face, &below);

    face.settle(now);

    let follow = |raised: &mut Raised, face: &Face<Bench>, height: f32, has_news, now| {
        let mut rise = face.to_raise().unwrap();

        rise.card.height = height;
        raised.follow(
            rise,
            face.extent.factor(),
            face.risen_factor(),
            &Mirror::default(),
            Follows {
                glides: true,
                has_news,
                ..follows(now)
            },
        );
    };
    let height = face.to_raise().unwrap().card.height;
    let asked = |below: &mut WireWindow, raised: &mut Raised| {
        let _ = pump(below, raised);

        desk.on(|server| server.repositioned.len())
    };

    follow(&mut raised, &face, height - 60.0, true, now);

    assert_eq!(asked(&mut below, &mut raised), 0);

    follow(&mut raised, &face, height - 60.0, false, now);

    assert_eq!(asked(&mut below, &mut raised), 1);

    follow(&mut raised, &face, height + 40.0, true, now);

    assert_eq!(asked(&mut below, &mut raised), 2);
    assert!(raised.awaits_its_place);

    let much_later = now + Duration::from_secs(1);

    follow(&mut raised, &face, height, true, now);

    assert_eq!(asked(&mut below, &mut raised), 2);

    follow(&mut raised, &face, height, true, much_later);

    assert_eq!(asked(&mut below, &mut raised), 3);
}

#[test]
fn a_submenu_is_a_popup_of_its_menu_beside_the_row_it_hangs_from() {
    let (desk, wire) = Desk::new();
    let mut below = WireWindow::open(&wire, Opening::default()).unwrap();
    let (mut face, now) = bench();

    face.say(Note::LeadsOn, now);
    face.settle(now);

    let mut menu = raise_over(&mut face, &below);

    let _ = pump(&mut below, &mut menu);

    for key in [Key::Down, Key::Enter] {
        face.typed(&KeyEvent::pressed(key, Modifiers::NONE), now);
    }

    face.settle(now);

    let rise = face.submenus_to_raise()[0];
    let submenu = Raised::beside_a_row(&mut face, (0, rise), &menu, 0).unwrap();

    let _ = pump(&mut below, &mut menu);

    let wide = menu.at.size.width;
    let size = submenu.spot.size;
    let asked: Vec<Positioned> = desk.on(|server| {
        server
            .popups
            .values()
            .map(|(_, _, positioned, _)| *positioned)
            .collect()
    });

    let of_the_submenu = Positioned {
        beside: Rect::new(4, 0, wide - 8, 30),
        size,
    };

    assert_eq!(submenu.spot.toward, Some(vde_core::Edge::Right));
    assert!(submenu.spot.takes_the_keys);
    assert!(asked.contains(&of_the_submenu), "{asked:?}");
}

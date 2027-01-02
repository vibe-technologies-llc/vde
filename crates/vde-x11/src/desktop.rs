use std::{
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
    time::Duration,
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use vde_protocol::x11::client::{
    vde_x11_drag_v1::{self, VdeX11DragV1},
    vde_x11_v1::{self, VdeX11V1},
    vde_x11_window_v1::{self, State, VdeX11WindowV1},
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_source::{self, WlDataSource},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use crate::{
    dragging::{News, fate_told_by},
    error::{Error, Result},
};

pub const IS_FROM_X11: &str = "application/x-vde-from-x11";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    Copied,
    Selected,
    Dragged,
}

#[derive(Debug)]
pub struct Wanted {
    pub shelf: Shelf,
    pub kind: String,
    pub to: OwnedFd,
}

#[derive(Debug, Default)]
struct Offered {
    offer: Option<ExtDataControlOfferV1>,
    kinds: Vec<String>,
    is_new: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Lies {
        at: (i32, i32),
        size: Option<(u32, u32)>,
    },
    Is(State),
    Closes,
    Pings(u32),
    Ends,
}

#[derive(Debug, Default)]
pub struct Heard {
    pub wishes: Vec<(u32, Wish)>,
    pub bar: u32,
    pub density: u32,
    pub free: Option<Free>,
    pub wanted: Vec<Wanted>,
    announced: Vec<(ExtDataControlOfferV1, Vec<String>)>,
    copied: Offered,
    selected: Offered,
    dragged: Offered,
    drag: Option<VdeX11DragV1>,
    pub drags: Vec<News>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Free {
    pub at: (i32, i32),
    pub size: (u32, u32),
}

#[derive(Debug)]
struct Copies {
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,
}

#[derive(Debug)]
pub struct Desktop {
    connection: Connection,
    queue: EventQueue<Heard>,
    manager: VdeX11V1,
    copies: Option<Copies>,
    sources: Option<WlDataDeviceManager>,
    pub heard: Heard,
}

impl Shelf {
    pub const ALL: [Self; 3] = [Self::Copied, Self::Selected, Self::Dragged];
    pub const KEPT: [Self; 2] = [Self::Copied, Self::Selected];
}

impl Heard {
    const fn on(&mut self, shelf: Shelf) -> &mut Offered {
        match shelf {
            Shelf::Copied => &mut self.copied,
            Shelf::Selected => &mut self.selected,
            Shelf::Dragged => &mut self.dragged,
        }
    }

    pub fn kinds_on(&self, shelf: Shelf) -> &[String] {
        match shelf {
            Shelf::Copied => &self.copied.kinds,
            Shelf::Selected => &self.selected.kinds,
            Shelf::Dragged => &self.dragged.kinds,
        }
    }

    pub const fn is_offered_anew(&mut self, shelf: Shelf) -> bool {
        std::mem::replace(&mut self.on(shelf).is_new, false)
    }

    fn is_put(&mut self, shelf: Shelf, offer: Option<ExtDataControlOfferV1>) {
        let kinds = offer
            .as_ref()
            .and_then(|offer| {
                let at = self
                    .announced
                    .iter()
                    .position(|(known, _)| known == offer)?;

                Some(self.announced.swap_remove(at).1)
            })
            .unwrap_or_default();
        let before = std::mem::replace(
            self.on(shelf),
            Offered {
                offer,
                kinds,
                is_new: true,
            },
        );

        if let Some(before) = before.offer {
            before.destroy();
        }
    }
}

impl Desktop {
    pub fn reached() -> Result<Self> {
        let connection =
            Connection::connect_to_env().map_err(|source| Error::NoDesktop { source })?;
        let (globals, mut queue) = registry_queue_init::<Heard>(&connection)
            .map_err(|source| Error::Globals { source })?;

        let manager = globals
            .bind::<VdeX11V1, _, _>(&queue.handle(), 1..=2, ())
            .map_err(|source| Error::NotForUs { source })?;

        let handle = queue.handle();
        let copies = globals
            .bind::<ExtDataControlManagerV1, _, _>(&handle, 1..=1, ())
            .ok()
            .zip(globals.bind::<WlSeat, _, _>(&handle, 1..=1, ()).ok())
            .map(|(manager, seat)| Copies {
                device: manager.get_data_device(&seat, &handle, ()),
                manager,
            });

        let sources = globals
            .bind::<WlDataDeviceManager, _, _>(&handle, 3..=3, ())
            .ok();
        let mut heard = Heard::default();

        queue
            .roundtrip(&mut heard)
            .map_err(|source| Error::DesktopGone {
                source: Box::new(source),
            })?;

        Ok(Self {
            connection,
            queue,
            manager,
            copies,
            sources,
            heard,
        })
    }

    pub fn let_in(&self, server: &UnixStream) {
        self.manager.let_in(server.as_fd());
    }

    pub fn window(&self, id: u32, is_loose: bool) -> VdeX11WindowV1 {
        let handle = self.queue.handle();

        if is_loose {
            self.manager.get_loose(&handle, id)
        } else {
            self.manager.get_window(&handle, id)
        }
    }

    pub fn is_left(&mut self) {
        self.heard.wishes.clear();
        self.heard.wanted.clear();
        self.heard.drags.clear();
        self.heard.drag = None;

        for shelf in Shelf::KEPT {
            if self
                .heard
                .kinds_on(shelf)
                .iter()
                .any(|kind| kind == IS_FROM_X11)
            {
                self.copies(shelf, &[]);
            }

            self.heard.on(shelf).is_new = true;
        }
    }

    pub fn begins_to_drag(&self) {
        self.manager.begins_to_drag();
    }

    pub fn carries(&self, kinds: &[String], actions: DndAction) -> Option<WlDataSource> {
        let source = self
            .sources
            .as_ref()?
            .create_data_source(&self.queue.handle(), ());

        for kind in kinds {
            source.offer(kind.clone());
        }

        source.set_actions(actions);
        self.manager.carry(&source);
        Some(source)
    }

    pub fn copies(&self, shelf: Shelf, kinds: &[String]) {
        let Some(Copies { manager, device }) = &self.copies else {
            return;
        };
        let source = (!kinds.is_empty()).then(|| {
            let source = manager.create_data_source(&self.queue.handle(), shelf);

            for kind in kinds {
                source.offer(kind.clone());
            }

            source.offer(IS_FROM_X11.to_owned());
            source
        });

        match shelf {
            Shelf::Copied => device.set_selection(source.as_ref()),
            Shelf::Selected => device.set_primary_selection(source.as_ref()),
            Shelf::Dragged => {}
        }
    }

    pub fn wants(&self, shelf: Shelf, kind: String, to: BorrowedFd<'_>) {
        let offered = match shelf {
            Shelf::Copied => &self.heard.copied,
            Shelf::Selected => &self.heard.selected,

            Shelf::Dragged => {
                if let Some(drag) = &self.heard.drag {
                    drag.receive(kind, to);
                }

                return;
            }
        };

        if let Some(offer) = &offered.offer {
            offer.receive(kind, to);
        }
    }

    pub fn flush(&self) -> Result<()> {
        match self.connection.flush() {
            Ok(()) => Ok(()),

            Err(wayland_client::backend::WaylandError::Io(error))
                if error.kind() == std::io::ErrorKind::WouldBlock =>
            {
                Ok(())
            }

            Err(source) => Err(Error::Unread {
                source: Box::new(source),
            }),
        }
    }

    pub fn wait_with<'a>(
        &mut self,
        others: impl IntoIterator<Item = (BorrowedFd<'a>, PollFlags)>,
        patience: Option<Duration>,
    ) -> Result<bool> {
        self.queue
            .dispatch_pending(&mut self.heard)
            .map_err(|source| Error::DesktopGone {
                source: Box::new(source),
            })?;
        self.flush()?;

        let Some(guard) = self.queue.prepare_read() else {
            return Ok(false);
        };
        let ours: OwnedFd = guard
            .connection_fd()
            .try_clone_to_owned()
            .map_err(|source| Error::Waits { source })?;
        let mut polled = vec![PollFd::from_borrowed_fd(ours.as_fd(), PollFlags::IN)];

        polled.extend(
            others
                .into_iter()
                .map(|(other, flags)| PollFd::from_borrowed_fd(other, flags)),
        );

        let patience = patience.and_then(|patience| Timespec::try_from(patience).ok());

        loop {
            match poll(&mut polled, patience.as_ref()) {
                Ok(_) => break,
                Err(Errno::INTR) => {}

                Err(errno) => {
                    return Err(Error::Waits {
                        source: errno.into(),
                    });
                }
            }
        }

        let mut woken = polled.iter().map(|polled| !polled.revents().is_empty());

        let is_ours = woken.next().unwrap_or_default();
        let is_other = woken.any(|is_woken| is_woken);

        if is_ours {
            match guard.read() {
                Ok(_) => {}

                Err(wayland_client::backend::WaylandError::Io(error))
                    if error.kind() == std::io::ErrorKind::WouldBlock => {}

                Err(source) => {
                    return Err(Error::Unread {
                        source: Box::new(source),
                    });
                }
            }
        }

        self.queue
            .dispatch_pending(&mut self.heard)
            .map_err(|source| Error::DesktopGone {
                source: Box::new(source),
            })?;
        Ok(is_other)
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Heard {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<VdeX11V1, ()> for Heard {
    event_created_child!(Self, VdeX11V1, [
        vde_x11_v1::EVT_DRAGGED_OPCODE => (VdeX11DragV1, ())
    ]);

    fn event(
        heard: &mut Self,
        _: &VdeX11V1,
        event: vde_x11_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_x11_v1::Event::Density { parts } => heard.density = parts,
            vde_x11_v1::Event::Bar { height } => heard.bar = height,

            vde_x11_v1::Event::Free {
                x,
                y,
                width,
                height,
            } => {
                heard.free = Some(Free {
                    at: (x, y),
                    size: (width.unsigned_abs(), height.unsigned_abs()),
                });
            }

            vde_x11_v1::Event::Outside { is_outside } => {
                heard.drags.push(News::Outside(is_outside != 0));
            }

            vde_x11_v1::Event::Dragged { id } => {
                heard.dragged.kinds.clear();
                heard.drag = Some(id.clone());
                heard.drags.push(News::Begins(id));
            }

            _ => {}
        }
    }
}

impl Dispatch<VdeX11DragV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeX11DragV1,
        event: vde_x11_drag_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let news = match event {
            vde_x11_drag_v1::Event::Kind { kind } => {
                heard.dragged.kinds.push(kind);
                return;
            }

            vde_x11_drag_v1::Event::Suggests { action } => {
                News::Suggests(DndAction::from_bits_truncate(action))
            }

            vde_x11_drag_v1::Event::Over { window } => match window.data::<u32>() {
                Some(window) => News::Over(*window),
                None => return,
            },

            vde_x11_drag_v1::Event::Moves { x, y, time } => News::Moves { at: (x, y), time },
            vde_x11_drag_v1::Event::Leaves => News::Leaves,
            vde_x11_drag_v1::Event::LetGo { time } => News::LetGo { time },
            _ => return,
        };

        heard.drags.push(news);
    }
}

impl Dispatch<WlDataSource, ()> for Heard {
    fn event(
        heard: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(fate) = fate_told_by(&event) {
            heard.drags.push(News::Of(source.clone(), fate));
        }

        if let wl_data_source::Event::Send { mime_type, fd } = event {
            heard.wanted.push(Wanted {
                shelf: Shelf::Dragged,
                kind: mime_type,
                to: fd,
            });
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Heard {
    event_created_child!(Self, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ())
    ]);

    fn event(
        heard: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { id } => {
                heard.announced.push((id, Vec::new()));
            }

            ext_data_control_device_v1::Event::Selection { id } => heard.is_put(Shelf::Copied, id),

            ext_data_control_device_v1::Event::PrimarySelection { id } => {
                heard.is_put(Shelf::Selected, id);
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtDataControlOfferV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event
            && let Some((_, kinds)) = heard.announced.iter_mut().find(|(known, _)| known == offer)
        {
            kinds.push(mime_type);
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, Shelf> for Heard {
    fn event(
        heard: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        shelf: &Shelf,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                heard.wanted.push(Wanted {
                    shelf: *shelf,
                    kind: mime_type,
                    to: fd,
                });
            }

            ext_data_control_source_v1::Event::Cancelled => source.destroy(),
            _ => {}
        }
    }
}

delegate_noop!(Heard: ExtDataControlManagerV1);
delegate_noop!(Heard: WlDataDeviceManager);
delegate_noop!(Heard: ignore WlSeat);

impl Dispatch<VdeX11WindowV1, u32> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeX11WindowV1,
        event: vde_x11_window_v1::Event,
        window: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wish = match event {
            vde_x11_window_v1::Event::Configure {
                x,
                y,
                width,
                height,
            } => Wish::Lies {
                at: (x, y),
                size: (width > 0 && height > 0)
                    .then_some((width.unsigned_abs(), height.unsigned_abs())),
            },

            vde_x11_window_v1::Event::States { states } => {
                Wish::Is(states.into_result().unwrap_or(State::empty()))
            }

            vde_x11_window_v1::Event::Close => Wish::Closes,
            vde_x11_window_v1::Event::Ping { serial } => Wish::Pings(serial),
            vde_x11_window_v1::Event::End => Wish::Ends,
            _ => return,
        };

        heard.wishes.push((*window, wish));
    }
}

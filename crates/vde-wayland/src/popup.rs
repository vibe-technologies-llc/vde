use vde_core::{Edge, Rect, Size};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::{wl_seat::WlSeat, wl_surface::WlSurface},
};
use wayland_protocols::xdg::shell::client::{
    xdg_popup::{self, XdgPopup},
    xdg_positioner::{Anchor, ConstraintAdjustment, Gravity, XdgPositioner},
    xdg_surface::XdgSurface,
    xdg_wm_base::XdgWmBase,
};

use crate::{Event, state::State, station::Frame};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Along {
    Start,
    #[default]
    Middle,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub beside: Rect,
    pub toward: Option<Edge>,
    pub along: Along,
    pub size: Size,
    pub takes_the_keys: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Raised {
    pub shell: XdgSurface,
    pub popup: XdgPopup,
    base: XdgWmBase,
}

impl Spot {
    pub(crate) fn taken(
        self,
        (of, pressed): (&Frame, Option<u32>),
        surface: &WlSurface,
        (base, seat): (&XdgWmBase, &WlSeat),
        queue: &QueueHandle<State>,
    ) -> Raised {
        let shell = base.get_xdg_surface(surface, queue, ());
        let positioner = self.positioner(base, queue);
        let parent = match of {
            Frame::Window(window) => Some(window),
            Frame::Popup(raised) => Some(&raised.shell),
            Frame::Part(_) | Frame::Cover(_) => None,
        };

        let popup = shell.get_popup(parent, &positioner, queue, ());

        match of {
            Frame::Part(part) => part.get_popup(&popup),
            Frame::Cover(cover) => cover.get_popup(&popup),
            Frame::Window(_) | Frame::Popup(_) => {}
        }

        if self.takes_the_keys {
            match (of, pressed) {
                (_, Some(serial)) => popup.grab(seat, serial),
                (Frame::Part(_), None) => popup.grab(seat, 0),
                (_, None) => {}
            }
        }

        positioner.destroy();
        Raised {
            shell,
            popup,
            base: base.clone(),
        }
    }

    pub(crate) fn taken_anew(self, raised: &Raised, queue: &QueueHandle<State>) -> bool {
        let can_be_moved = raised.popup.version() >= xdg_popup::REQ_REPOSITION_SINCE;

        if can_be_moved {
            let positioner = self.positioner(&raised.base, queue);

            raised.popup.reposition(&positioner, 0);
            positioner.destroy();
        }

        can_be_moved
    }

    fn positioner(self, base: &XdgWmBase, queue: &QueueHandle<State>) -> XdgPositioner {
        let positioner = base.create_positioner(queue, ());
        let Self {
            beside,
            toward,
            along,
            size,
            ..
        } = self;

        let (anchor, gravity) = match (toward, along) {
            (None, _) | (Some(Edge::Bottom), Along::Start) => {
                (Anchor::BottomLeft, Gravity::BottomRight)
            }

            (Some(Edge::Bottom), Along::End) => (Anchor::BottomRight, Gravity::BottomLeft),
            (Some(Edge::Top), Along::Start) => (Anchor::TopLeft, Gravity::TopRight),
            (Some(Edge::Top), Along::End) => (Anchor::TopRight, Gravity::TopLeft),
            (Some(Edge::Top), Along::Middle) => (Anchor::Top, Gravity::Top),
            (Some(Edge::Bottom), Along::Middle) => (Anchor::Bottom, Gravity::Bottom),
            (Some(Edge::Left), Along::Start) => (Anchor::TopLeft, Gravity::BottomLeft),
            (Some(Edge::Right), Along::Start) => (Anchor::TopRight, Gravity::BottomRight),
            (Some(Edge::Left), _) => (Anchor::Left, Gravity::Left),
            (Some(Edge::Right), _) => (Anchor::Right, Gravity::Right),
        };

        positioner.set_size(size.width.max(1), size.height.max(1));
        positioner.set_anchor_rect(
            beside.origin.x,
            beside.origin.y,
            beside.size.width.max(1),
            beside.size.height.max(1),
        );
        positioner.set_anchor(anchor);
        positioner.set_gravity(gravity);
        positioner.set_constraint_adjustment(match (toward, along) {
            (Some(Edge::Left | Edge::Right), Along::Start) => {
                ConstraintAdjustment::all() - ConstraintAdjustment::FlipY
            }

            _ => ConstraintAdjustment::all(),
        });
        positioner
    }
}

impl Dispatch<XdgPopup, ()> for State {
    fn event(
        state: &mut Self,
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
            } => state.is_put_at(Rect::new(x, y, width, height)),

            xdg_popup::Event::PopupDone => {
                state.is_configured = true;
                state.events.push(Event::CloseAsked);
            }

            _ => {}
        }
    }
}

delegate_noop!(State: XdgPositioner);

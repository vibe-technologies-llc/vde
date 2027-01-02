use vde_protocol::x11::server::vde_x11_drag_v1::{self, VdeX11DragV1};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::ClientId,
    protocol::{wl_data_device_manager::DndAction, wl_data_source::WlDataSource},
};

use super::{
    Shell,
    clipboard::Source,
    dragging::{Drag, Over, chosen},
    surface::SurfaceId,
};

#[derive(Debug, Default)]
pub struct X11Drags {
    are_under_way: bool,
    is_outside: bool,
}

impl X11Drags {
    pub const fn are_under_way(&self) -> bool {
        self.are_under_way
    }
}

impl Shell {
    pub(super) fn x11_begins_to_drag(&mut self) {
        self.x11.drags = X11Drags {
            are_under_way: self.seat.is_pressed() && self.is_the_x_server_pointed_at(),
            is_outside: false,
        };
        self.look_whether_x11_drags_outside();
    }

    pub(super) fn x11_lets_go(&mut self) {
        let is_carried = self.is_x11_dragging();
        let was_outside = std::mem::take(&mut self.x11.drags).is_outside;

        if is_carried {
            self.drop_what_is_dragged();
        } else if was_outside {
            self.x11.tells_whether_it_is_outside(false);
        }
    }

    pub(super) fn look_whether_x11_drags_outside(&mut self) {
        if !self.x11.drags.are_under_way {
            return;
        }

        let is_inside = self
            .seat
            .place()
            .and_then(|place| self.below(place))
            .and_then(|placed| self.surfaces.get(&placed.surface))
            .is_some_and(|surface| self.x11.is_of_the_server(&surface.raw));
        let is_outside = !is_inside;

        if self.x11.drags.is_outside == is_outside {
            return;
        }

        self.x11.drags.is_outside = is_outside;

        if is_inside && self.is_x11_dragging() {
            self.stop_dragging();
        }

        self.x11.tells_whether_it_is_outside(is_outside);
    }

    pub(super) fn is_x11_dragging(&self) -> bool {
        self.dragging
            .now
            .as_ref()
            .is_some_and(|drag| drag.is_of_x11)
    }

    pub(super) fn does_x11_hear_of_its_drag(&self) -> bool {
        self.is_x11_dragging()
            && self
                .seat
                .typed_into
                .and_then(|typed_into| self.surfaces.get(&typed_into))
                .is_some_and(|surface| self.x11.is_of_the_server(&surface.raw))
    }

    pub(super) fn drags_for_x11(&mut self, source: WlDataSource) {
        let origin = self
            .seat
            .pointed_at
            .and_then(|id| self.surfaces.get(&id))
            .map(|surface| surface.raw.clone());
        let is_meant = self.x11.drags.is_outside && self.seat.is_pressed();

        if self.is_x11_dragging() {
            self.stop_dragging();
        }

        let Some(origin) = origin.filter(|_| is_meant && !self.is_dragging()) else {
            source.cancelled();
            return;
        };

        self.dragging.now = Some(Drag::for_x11(source, origin));
        self.drag_over(0);
    }

    pub(super) fn enter_an_x11_window(
        &self,
        surface: SurfaceId,
        source: &WlDataSource,
    ) -> Option<VdeX11DragV1> {
        let window = self.x11.raw_of(surface)?;
        let given = self.clipboard.given(&Source::Data(source.clone()))?;
        let manager = self.x11.manager_of(&window)?;
        let drag = manager
            .client()?
            .create_resource::<VdeX11DragV1, _, Self>(
                &self.handle,
                manager.version(),
                source.clone(),
            )
            .ok()?;

        manager.dragged(&drag);

        for kind in &given.kinds {
            drag.kind(kind.clone());
        }

        drag.suggests(self.suggested(given.actions).bits());
        drag.over(&window);
        Some(drag)
    }

    pub(super) fn move_over_an_x11_window(&self, drag: &VdeX11DragV1, time: u32) {
        let Some(place) = self.seat.place() else {
            return;
        };
        let (x, y) = self.x11.density.exactly_in_pixels(place);

        drag.moves(x.floor() as i32, y.floor() as i32, time);
    }

    pub(super) fn suggested(&self, given: DndAction) -> DndAction {
        let given = if given.is_empty() {
            DndAction::Copy
        } else {
            given
        };

        chosen(given, DndAction::Copy, self.seat.modifiers())
    }

    fn over_an_x11_window(&mut self, drag: &VdeX11DragV1) -> Option<(&WlDataSource, &mut Over)> {
        let now = self.dragging.now.as_mut()?;
        let over = now
            .over
            .as_mut()
            .filter(|over| over.x11.as_ref() == Some(drag))?;

        Some((now.source.as_ref()?, over))
    }
}

impl Dispatch<VdeX11DragV1, WlDataSource> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        drag: &VdeX11DragV1,
        request: vde_x11_drag_v1::Request,
        source: &WlDataSource,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_x11_drag_v1::Request::Takes { action } => {
                let action = DndAction::from_bits_truncate(action);
                let kinds = shell
                    .clipboard
                    .given(&Source::Data(source.clone()))
                    .and_then(|given| given.kinds.first().cloned());

                if let Some((source, over)) = shell.over_an_x11_window(drag) {
                    let is_accepted = !action.is_empty();

                    if over.is_accepted != is_accepted {
                        source.target(kinds.filter(|_| is_accepted));
                    }

                    over.is_accepted = is_accepted;
                    over.takes = action;
                    over.prefers = action;
                    shell.agree_on_an_action();
                    shell.fade_what_is_carried();
                }
            }

            vde_x11_drag_v1::Request::Receive { kind, to } => {
                let source = Source::Data(source.clone());

                shell.receive_from_offer(&source, kind, to);
            }

            vde_x11_drag_v1::Request::Finish { action } => {
                shell.x11_is_done_with(drag, Some(DndAction::from_bits_truncate(action)));
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, drag: &VdeX11DragV1, _: &WlDataSource) {
        shell.x11_is_done_with(drag, None);
    }
}

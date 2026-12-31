use vde_core::Size;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_pointer::WlPointer, wl_surface::WlSurface},
};
use wayland_protocols::wp::{
    pointer_constraints::zv1::client::{
        zwp_locked_pointer_v1::{self, ZwpLockedPointerV1},
        zwp_pointer_constraints_v1::{Lifetime, ZwpPointerConstraintsV1},
    },
    relative_pointer::zv1::client::{
        zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
        zwp_relative_pointer_v1::{self, ZwpRelativePointerV1},
    },
};

use crate::told::{Globals, Told};

pub struct Hold {
    pub at: usize,
    pub is_active: bool,
    surface: WlSurface,
    lock: ZwpLockedPointerV1,
    movement: ZwpRelativePointerV1,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub drawn: Size,
    pub seen: Size,
}

impl Hold {
    pub fn over(
        at: usize,
        surface: &WlSurface,
        pointer: &WlPointer,
        globals: &Globals,
        queue: &QueueHandle<Told>,
    ) -> Option<Self> {
        let (holds, movements) = (globals.holds.as_ref()?, globals.movements.as_ref()?);

        Some(Self {
            at,
            is_active: false,
            surface: surface.clone(),
            lock: holds.lock_pointer(surface, pointer, None, Lifetime::Persistent, queue, ()),
            movement: movements.get_relative_pointer(pointer, queue, ()),
        })
    }

    pub fn leaves_the_pointer_at(&self, (x, y): (f64, f64)) {
        self.lock.set_cursor_position_hint(x, y);
        self.surface.commit();
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.movement.destroy();
        self.lock.destroy();
    }
}

impl Stretch {
    pub fn drawn(self, (right, down): (f64, f64)) -> (f64, f64) {
        (
            right * f64::from(self.drawn.width) / f64::from(self.seen.width),
            down * f64::from(self.drawn.height) / f64::from(self.seen.height),
        )
    }
}

delegate_noop!(Told: ZwpPointerConstraintsV1);
delegate_noop!(Told: ZwpRelativePointerManagerV1);

impl Dispatch<ZwpLockedPointerV1, ()> for Told {
    fn event(
        told: &mut Self,
        lock: &ZwpLockedPointerV1,
        event: zwp_locked_pointer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(hold) = told.hold.as_mut().filter(|hold| hold.lock == *lock) {
            hold.is_active = matches!(event, zwp_locked_pointer_v1::Event::Locked);
        }
    }
}

impl Dispatch<ZwpRelativePointerV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &ZwpRelativePointerV1,
        event: zwp_relative_pointer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_relative_pointer_v1::Event::RelativeMotion {
            dx,
            dy,
            dx_unaccel,
            dy_unaccel,
            ..
        } = event
        {
            told.moves_while_held((dx, dy), (dx_unaccel, dy_unaccel));
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Size;

    use super::Stretch;

    #[test]
    fn a_window_seen_smaller_than_it_is_drawn_moves_the_pointer_further_inside() {
        let stretch = Stretch {
            drawn: Size {
                width: 1920,
                height: 1080,
            },
            seen: Size {
                width: 1280,
                height: 720,
            },
        };

        assert_eq!(stretch.drawn((2.0, -4.0)), (3.0, -6.0));
    }
}

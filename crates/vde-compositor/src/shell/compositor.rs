use vde_core::{Point, Rect, Turn, Turned};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::ClientId,
    protocol::{
        wl_callback::{self, WlCallback},
        wl_compositor::{self, WlCompositor},
        wl_output::Transform,
        wl_region::{self, WlRegion},
        wl_subcompositor::{self, WlSubcompositor},
        wl_subsurface::{self, WlSubsurface},
        wl_surface::{self, WlSurface},
    },
};

use super::{
    Shell,
    buffer::Attached,
    surface::{Part, Region, Role, Rows, Surface, SurfaceId},
    tally::{Counts, Held},
};

const DEEPEST: usize = 32;
const OFFSET_SINCE: u32 = 5;

impl Dispatch<WlCompositor, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &WlCompositor,
        request: wl_compositor::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_compositor::Request::CreateSurface { id } => {
                let known = SurfaceId(shell.next_number());
                let raw = data.init(id, known);
                let density = shell.x11.density_for(&raw);
                let counted = shell.count(&raw, Counts::Surfaces);

                shell
                    .surfaces
                    .insert(known, Surface::new(known, raw, density, counted));
            }

            wl_compositor::Request::CreateRegion { id } => {
                data.init(id, ());
            }

            _ => {}
        }
    }
}

impl Dispatch<WlRegion, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WlRegion,
        request: wl_region::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let step = match request {
            wl_region::Request::Add {
                x,
                y,
                width,
                height,
            } => (true, Rect::new(x, y, width, height)),
            wl_region::Request::Subtract {
                x,
                y,
                width,
                height,
            } => (false, Rect::new(x, y, width, height)),
            _ => return,
        };

        if !shell.regions.contains_key(raw) {
            let counted = shell.count_as(raw, Counts::StepsOfRegions, 0);

            shell
                .regions
                .insert(raw.clone(), Region::counted_by(counted));
        }

        let Some(region) = shell.regions.get_mut(raw) else {
            return;
        };

        region.takes(step);

        if region.is_too_much() {
            shell.cut_off_for_holding_too_much(raw);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WlRegion, (): &()) {
        shell.regions.remove(raw);
    }
}

impl Dispatch<WlCallback, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlCallback,
        _: wl_callback::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

const fn turned_by(transform: Transform) -> Option<Turned> {
    let (is_mirrored, turn) = match transform {
        Transform::Normal => (false, Turn::Upright),
        Transform::_90 => (false, Turn::Quarter),
        Transform::_180 => (false, Turn::Half),
        Transform::_270 => (false, Turn::ThreeQuarters),
        Transform::Flipped => (true, Turn::Upright),
        Transform::Flipped90 => (true, Turn::Quarter),
        Transform::Flipped180 => (true, Turn::Half),
        Transform::Flipped270 => (true, Turn::ThreeQuarters),
        _ => return None,
    };

    Some(Turned { is_mirrored, turn })
}

impl Dispatch<WlSurface, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WlSurface,
        request: wl_surface::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wl_surface::Request::Frame { callback } = request {
            if !shell.surfaces.contains_key(id) {
                return;
            }

            let callback = data.init(callback, ());
            let counted = shell.count(&callback, Counts::Callbacks);

            if let Some(surface) = shell.surfaces.get_mut(id) {
                surface.pending.callbacks.push(Held::new(callback, counted));
            }

            return;
        }

        let Some(surface) = shell.surfaces.get_mut(id) else {
            return;
        };

        match request {
            wl_surface::Request::Attach { buffer, x, y } => {
                if raw.version() < OFFSET_SINCE {
                    surface.pending.moved = Point { x, y };
                } else if (x, y) != (0, 0) {
                    raw.post_error(
                        wl_surface::Error::InvalidOffset,
                        "an offset has a request of its own",
                    );
                }

                surface.pending.attached = Some(buffer.and_then(Attached::of));
            }

            wl_surface::Request::Offset { x, y } => surface.pending.moved = Point { x, y },

            wl_surface::Request::Damage {
                x,
                y,
                width,
                height,
            } => {
                let area = Rect::new(x, y, width, height);

                surface.pending.damage.in_lengths.join(&Rows::of(area));
            }

            wl_surface::Request::DamageBuffer {
                x,
                y,
                width,
                height,
            } => {
                let area = Rect::new(x, y, width, height);

                surface.pending.damage.in_pixels.join(&Rows::of(area));
            }

            wl_surface::Request::Frame { .. } => {}

            wl_surface::Request::SetBufferScale { scale } => {
                if scale > 0 {
                    surface.pending.scale = Some(scale);
                } else {
                    raw.post_error(
                        wl_surface::Error::InvalidScale,
                        "nothing is scaled to nothing",
                    );
                }
            }

            wl_surface::Request::SetBufferTransform { transform } => {
                surface.pending.turned = transform.into_result().ok().and_then(turned_by);

                if surface.pending.turned.is_none() {
                    raw.post_error(
                        wl_surface::Error::InvalidTransform,
                        "nothing is turned that way",
                    );
                }
            }

            wl_surface::Request::SetInputRegion { region } => {
                surface.pending.touched = Some(
                    region.map(|region| shell.regions.get(&region).cloned().unwrap_or_default()),
                );
            }

            wl_surface::Request::SetOpaqueRegion { region } => {
                surface.pending.opaque = Some(
                    region.map(|region| shell.regions.get(&region).cloned().unwrap_or_default()),
                );
            }

            wl_surface::Request::Commit => shell.commit(*id),
            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, _: &WlSurface, id: &SurfaceId) {
        shell.forget(*id);
    }
}

impl Dispatch<WlSubcompositor, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WlSubcompositor,
        request: wl_subcompositor::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let wl_subcompositor::Request::GetSubsurface {
            id,
            surface,
            parent,
        } = request
        else {
            return;
        };

        let (Some(&child), Some(&parent)) =
            (surface.data::<SurfaceId>(), parent.data::<SurfaceId>())
        else {
            return;
        };

        data.init(id, child);

        let above = shell.above(parent);
        let is_free = shell
            .surfaces
            .get(&child)
            .is_some_and(|surface| match surface.role {
                None => surface.shell.is_none(),
                Some(Role::Part(part)) => part.of.is_none(),
                Some(_) => false,
            });

        if !is_free {
            raw.post_error(
                wl_subcompositor::Error::BadSurface,
                "the surface is something else already",
            );
        } else if child == parent || above.contains(&child) || above.len() >= DEEPEST {
            raw.post_error(
                wl_subcompositor::Error::BadParent,
                "a surface is no part of itself, nor of too many others",
            );
        } else {
            if let Some(surface) = shell.surfaces.get_mut(&child) {
                surface.role = Some(Role::Part(Part {
                    of: Some(parent),
                    at: Point::default(),
                    waits_for_its_parent: true,
                }));
            }

            if let Some(parent) = shell.surfaces.get_mut(&parent) {
                parent.next_stack().push(child);
            }
        }
    }
}

impl Dispatch<WlSubsurface, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WlSubsurface,
        request: wl_subsurface::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Some(part) = shell.surfaces.get(id).and_then(Surface::part) else {
            return;
        };

        match request {
            wl_subsurface::Request::SetPosition { x, y } => {
                if let Some(parent) = part.of.and_then(|of| shell.surfaces.get_mut(&of)) {
                    parent.pending.places.push((*id, Point { x, y }));
                }
            }

            wl_subsurface::Request::PlaceAbove { sibling } => {
                shell.restack(raw, *id, part, &sibling, 1);
            }

            wl_subsurface::Request::PlaceBelow { sibling } => {
                shell.restack(raw, *id, part, &sibling, 0);
            }

            wl_subsurface::Request::SetSync => shell.let_wait(*id, part, true),
            wl_subsurface::Request::SetDesync => shell.let_wait(*id, part, false),
            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, _: &WlSubsurface, id: &SurfaceId) {
        shell.take_out(*id);
    }
}

impl Shell {
    fn restack(
        &mut self,
        raw: &WlSubsurface,
        id: SurfaceId,
        part: Part,
        beside: &WlSurface,
        above: usize,
    ) {
        let Some(parent) = part.of.and_then(|of| self.surfaces.get_mut(&of)) else {
            return;
        };
        let stack = parent.next_stack();
        let beside = beside.data::<SurfaceId>().filter(|beside| **beside != id);

        stack.retain(|known| *known != id);

        if let Some(at) = stack.iter().position(|known| Some(known) == beside) {
            stack.insert(at + above, id);
        } else {
            stack.push(id);
            raw.post_error(
                wl_subsurface::Error::BadSurface,
                "the other surface is no part of the same one",
            );
        }
    }

    fn let_wait(&mut self, id: SurfaceId, part: Part, waits_for_its_parent: bool) {
        if let Some(surface) = self.surfaces.get_mut(&id) {
            surface.role = Some(Role::Part(Part {
                waits_for_its_parent,
                ..part
            }));
        }

        if !self.waits(id) {
            self.apply_what_waited(id);
        }
    }
}

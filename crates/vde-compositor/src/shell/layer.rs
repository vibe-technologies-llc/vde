use vde_core::{Edge, Point, Rect, Size};
use wayland_protocols_wlr::layer_shell::v1::server::{
    zwlr_layer_shell_v1::{self, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum, backend::ClientId,
};

use super::{
    Shell,
    parts::{Layer, Station},
    surface::SurfaceId,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wants {
    #[default]
    NoKeys,
    AllKeys,
    KeysOnceClicked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layered {
    pub layer: Layer,
    pub wants: Wants,
    size: Size,
    anchor: Anchor,
    zone: i32,
    margins: Margins,
    exclusive_edge: Option<Edge>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Margins {
    top: i32,
    right: i32,
    bottom: i32,
    left: i32,
}

impl Layered {
    const fn on(layer: Layer) -> Self {
        Self {
            layer,
            wants: Wants::NoKeys,
            size: Size {
                width: 0,
                height: 0,
            },
            anchor: Anchor::empty(),
            zone: 0,
            margins: Margins {
                top: 0,
                right: 0,
                bottom: 0,
                left: 0,
            },
            exclusive_edge: None,
        }
    }

    pub const fn keeps_a_place_free(&self) -> bool {
        self.zone > 0
    }

    pub fn is_a_prompt_over_all(&self) -> bool {
        self.layer == Layer::Above && self.wants == Wants::AllKeys && self.anchor.is_all()
    }

    pub const fn room(&self, screen: Rect, free: Rect) -> Rect {
        if self.zone < 0 { screen } else { free }
    }

    pub fn fault(&self) -> Option<(zwlr_layer_surface_v1::Error, &'static str)> {
        use zwlr_layer_surface_v1::Error;

        let is_wide = self.anchor.contains(Anchor::Left) && self.anchor.contains(Anchor::Right);
        let is_tall = self.anchor.contains(Anchor::Top) && self.anchor.contains(Anchor::Bottom);

        if self.size.width == 0 && !is_wide {
            Some((
                Error::InvalidSize,
                "a surface without a width reaches from left to right",
            ))
        } else if self.size.height == 0 && !is_tall {
            Some((
                Error::InvalidSize,
                "a surface without a height reaches from top to bottom",
            ))
        } else if self
            .exclusive_edge
            .is_some_and(|edge| !self.anchor.contains(anchor_of(edge)))
        {
            Some((
                Error::InvalidExclusiveEdge,
                "the surface does not lie at the edge it keeps free",
            ))
        } else {
            None
        }
    }

    fn edge(&self) -> Option<Edge> {
        if self.exclusive_edge.is_some() {
            return self.exclusive_edge;
        }

        let [top, bottom, left, right] = [Anchor::Top, Anchor::Bottom, Anchor::Left, Anchor::Right]
            .map(|side| self.anchor.contains(side));

        match (top, bottom, left, right) {
            (true, false, left, right) if left == right => Some(Edge::Top),
            (false, true, left, right) if left == right => Some(Edge::Bottom),
            (top, bottom, true, false) if top == bottom => Some(Edge::Left),
            (top, bottom, false, true) if top == bottom => Some(Edge::Right),
            _ => None,
        }
    }

    pub fn leaves_free(&self, free: Rect) -> Rect {
        let Some(edge) = self.edge().filter(|_| self.keeps_a_place_free()) else {
            return free;
        };
        let margin = match edge {
            Edge::Top => self.margins.top,
            Edge::Bottom => self.margins.bottom,
            Edge::Left => self.margins.left,
            Edge::Right => self.margins.right,
        };

        free.without(edge, self.zone.saturating_add(margin).max(0))
    }

    pub fn area(&self, within: Rect, drawn: Option<Size>) -> Rect {
        let Margins {
            top,
            right,
            bottom,
            left,
        } = self.margins;
        let has = |side| self.anchor.contains(side);

        let (x, width) = laid(
            (within.origin.x, within.size.width),
            (has(Anchor::Left), has(Anchor::Right)),
            (left, right),
            (self.size.width, drawn.map(|drawn| drawn.width)),
        );
        let (y, height) = laid(
            (within.origin.y, within.size.height),
            (has(Anchor::Top), has(Anchor::Bottom)),
            (top, bottom),
            (self.size.height, drawn.map(|drawn| drawn.height)),
        );

        Rect {
            origin: Point { x, y },
            size: Size { width, height },
        }
    }
}

fn laid(
    (start, room): (i32, i32),
    (is_at_the_start, is_at_the_end): (bool, bool),
    (before, after): (i32, i32),
    (wanted, drawn): (i32, Option<i32>),
) -> (i32, i32) {
    let end = start.saturating_add(room);
    let asked = if wanted == 0 {
        room.saturating_sub(before).saturating_sub(after).max(1)
    } else {
        wanted
    };
    let length = drawn.unwrap_or(asked);

    let at = match (is_at_the_start, is_at_the_end) {
        (true, false) => start.saturating_add(before),
        (false, true) => end.saturating_sub(after).saturating_sub(length),

        (true, true) => {
            let room = room.saturating_sub(before).saturating_sub(after);

            start
                .saturating_add(before)
                .saturating_add(room.saturating_sub(length) / 2)
        }

        (false, false) => start.saturating_add(room.saturating_sub(length) / 2),
    };

    (at, length)
}

fn layer_of(layer: WEnum<zwlr_layer_shell_v1::Layer>) -> Option<Layer> {
    Some(match layer.into_result().ok()? {
        zwlr_layer_shell_v1::Layer::Background => Layer::Ground,
        zwlr_layer_shell_v1::Layer::Bottom => Layer::Below,
        zwlr_layer_shell_v1::Layer::Top => Layer::Edge,
        zwlr_layer_shell_v1::Layer::Overlay => Layer::Above,
        _ => return None,
    })
}

impl Dispatch<ZwlrLayerShellV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ZwlrLayerShellV1,
        request: zwlr_layer_shell_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zwlr_layer_shell_v1::Request::GetLayerSurface {
            id,
            surface,
            output,
            layer,
            ..
        } = request
        else {
            return;
        };

        let made = data.init(id, surface.data::<SurfaceId>().copied());
        let Some(layer) = layer_of(layer) else {
            raw.post_error(
                zwlr_layer_shell_v1::Error::InvalidLayer,
                "there is no such layer",
            );
            return;
        };
        let has_a_picture = surface
            .data::<SurfaceId>()
            .is_some_and(|id| shell.size_of(*id).is_some());

        if has_a_picture {
            raw.post_error(
                zwlr_layer_shell_v1::Error::AlreadyConstructed,
                "the surface has a picture already",
            );
            return;
        }

        let is_asked_about = shell
            .offering
            .would_ask(client, ZwlrLayerShellV1::interface().name)
            .is_some();

        if !is_asked_about && !shell.gives::<ZwlrLayerShellV1>(client) {
            made.closed();
            return;
        }

        let screen = output.map(|output| output.data::<String>().cloned().unwrap_or_default());
        let station = Station::Layered(Layered::on(layer));

        if !shell.take_a_part(made.clone().into(), &surface, screen, station) {
            raw.post_error(
                zwlr_layer_shell_v1::Error::Role,
                "the surface is something else already",
            );
            return;
        }

        if let Some(&id) = surface.data::<SurfaceId>().filter(|_| is_asked_about) {
            shell.holds_a_part(id);
            shell.gives_or_asks::<ZwlrLayerShellV1>(client, move |shell, may| {
                if may {
                    shell.lets_a_part_go(id);
                } else if made.is_alive() {
                    made.closed();
                    shell.leave_a_part(id);
                }
            });
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, Option<SurfaceId>> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZwlrLayerSurfaceV1,
        request: zwlr_layer_surface_v1::Request,
        id: &Option<SurfaceId>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use zwlr_layer_surface_v1::{Error, Request};

        let Some(id) = *id else {
            return;
        };

        match request {
            Request::AckConfigure { serial } => {
                shell.heed_a_part(id, serial);
                return;
            }

            Request::GetPopup { popup } => {
                shell.give_to_a_part(&popup, id);
                return;
            }

            _ => {}
        }

        let Some(next) = shell.next_of_a_layer(id) else {
            return;
        };

        let fault = match request {
            Request::SetSize { width, height } => {
                let (width, height) = (i32::try_from(width), i32::try_from(height));

                next.size = Size {
                    width: width.unwrap_or(i32::MAX),
                    height: height.unwrap_or(i32::MAX),
                };
                None
            }

            Request::SetAnchor { anchor } => match anchor {
                WEnum::Value(anchor) => {
                    next.anchor = anchor;
                    None
                }

                WEnum::Unknown(_) => Some((Error::InvalidAnchor, "there is no such side")),
            },

            Request::SetExclusiveZone { zone } => {
                next.zone = zone;
                None
            }

            Request::SetMargin {
                top,
                right,
                bottom,
                left,
            } => {
                next.margins = Margins {
                    top,
                    right,
                    bottom,
                    left,
                };
                None
            }

            Request::SetKeyboardInteractivity {
                keyboard_interactivity,
            } => match keyboard_interactivity {
                WEnum::Value(KeyboardInteractivity::None) => {
                    next.wants = Wants::NoKeys;
                    None
                }

                WEnum::Value(KeyboardInteractivity::Exclusive) => {
                    next.wants = Wants::AllKeys;
                    None
                }

                WEnum::Value(KeyboardInteractivity::OnDemand) => {
                    next.wants = Wants::KeysOnceClicked;
                    None
                }

                _ => Some((
                    Error::InvalidKeyboardInteractivity,
                    "keys are not given that way",
                )),
            },

            Request::SetLayer { layer } => layer_of(layer).map_or(
                Some((Error::InvalidSurfaceState, "there is no such layer")),
                |layer| {
                    next.layer = layer;
                    None
                },
            ),

            Request::SetExclusiveEdge { edge } => {
                let edge = edge.into_result().ok();

                next.exclusive_edge = edge.and_then(edge_of);
                (edge != Some(Anchor::empty()) && next.exclusive_edge.is_none())
                    .then_some((Error::InvalidExclusiveEdge, "there is no such edge"))
            }

            _ => None,
        };

        if let Some((error, why)) = fault {
            raw.post_error(error, why);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwlrLayerSurfaceV1, id: &Option<SurfaceId>) {
        if let Some(id) = *id {
            shell.leave_a_part_of(id, &raw.id());
        }
    }
}

const fn anchor_of(edge: Edge) -> Anchor {
    match edge {
        Edge::Top => Anchor::Top,
        Edge::Bottom => Anchor::Bottom,
        Edge::Left => Anchor::Left,
        Edge::Right => Anchor::Right,
    }
}

const fn edge_of(anchor: Anchor) -> Option<Edge> {
    match anchor {
        Anchor::Top => Some(Edge::Top),
        Anchor::Bottom => Some(Edge::Bottom),
        Anchor::Left => Some(Edge::Left),
        Anchor::Right => Some(Edge::Right),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Edge, Rect, Size};
    use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::Anchor;

    use super::{Layered, Margins};
    use crate::shell::parts::Layer;

    const SCREEN: Rect = Rect::new(0, 0, 1000, 800);

    fn layered(anchor: Anchor, width: i32, height: i32) -> Layered {
        Layered {
            anchor,
            size: Size { width, height },
            ..Layered::on(Layer::Edge)
        }
    }

    #[test]
    fn a_surface_lies_in_the_middle_until_it_is_held_somewhere() {
        let area = |anchor| layered(anchor, 100, 40).area(SCREEN, None);

        assert_eq!(area(Anchor::empty()), Rect::new(450, 380, 100, 40));
        assert_eq!(area(Anchor::Top), Rect::new(450, 0, 100, 40));
        assert_eq!(
            area(Anchor::Bottom | Anchor::Right),
            Rect::new(900, 760, 100, 40)
        );
        assert_eq!(
            area(Anchor::Left | Anchor::Right),
            Rect::new(450, 380, 100, 40)
        );
    }

    #[test]
    fn a_surface_without_a_width_fills_what_its_margins_leave() {
        let bar = Layered {
            margins: Margins {
                top: 5,
                right: 10,
                bottom: 0,
                left: 20,
            },
            zone: 30,
            ..layered(Anchor::Top | Anchor::Left | Anchor::Right, 0, 30)
        };

        assert_eq!(bar.area(SCREEN, None), Rect::new(20, 5, 970, 30));
        assert_eq!(bar.edge(), Some(Edge::Top));
        assert_eq!(bar.leaves_free(SCREEN), Rect::new(0, 35, 1000, 765));
        assert_eq!(bar.fault(), None);
        assert!(layered(Anchor::Top | Anchor::Left, 0, 30).fault().is_some());

        let keeps = |edge| Layered {
            exclusive_edge: Some(edge),
            ..bar
        };

        assert_eq!(keeps(Edge::Left).fault(), None);
        assert!(keeps(Edge::Bottom).fault().is_some());
    }

    #[test]
    fn a_surface_in_a_corner_keeps_nothing_free() {
        let corner = Layered {
            zone: 30,
            ..layered(Anchor::Top | Anchor::Left, 50, 50)
        };

        assert_eq!(corner.leaves_free(SCREEN), SCREEN);
    }
}

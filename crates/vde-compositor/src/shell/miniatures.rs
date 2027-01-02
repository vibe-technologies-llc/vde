use std::time::Duration;

use vde_core::{Point, Rect, Size};
use vde_protocol::server::vde_miniatures_v1::{self, VdeMiniaturesV1};
use vde_wm::{Window, WindowId};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::{
    Placed, Round, Shell, frames::Piece, overview::clipped, surface::SurfaceId,
    switching::as_large_as_fits, toplevels::identifier_of,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Miniature {
    pub window: WindowId,
    pub area: Rect,
}

#[derive(Debug)]
pub struct Miniatured {
    raw: VdeMiniaturesV1,
    pub shown: Vec<Miniature>,
}

#[derive(Debug, Default)]
pub struct Miniatures {
    on: Vec<SurfaceId>,
    seen: Vec<WindowId>,
    pub(super) paced: Option<Duration>,
}

impl Miniatures {
    pub(super) fn seen(&self) -> &[WindowId] {
        &self.seen
    }
}

impl Shell {
    pub(super) fn draw_windows_small_on(&mut self, raw: VdeMiniaturesV1, id: SurfaceId) -> bool {
        let Some(surface) = self.surfaces.get_mut(&id) else {
            return true;
        };

        if surface.miniatured.is_some() {
            return false;
        }

        surface.miniatured = Some(Miniatured {
            raw,
            shown: Vec::new(),
        });
        self.miniatures.on.push(id);
        true
    }

    fn draw_windows_small_no_more(&mut self, raw: &VdeMiniaturesV1, id: SurfaceId) {
        let Some(surface) = self.surfaces.get_mut(&id) else {
            return;
        };

        if surface
            .miniatured
            .take_if(|miniatured| miniatured.raw == *raw)
            .is_none()
        {
            return;
        }

        surface.pending.miniatures = None;
        surface.waiting.miniatures = None;
        self.is_stale = true;
        self.look_at_the_miniatures();
    }

    pub(super) fn has_miniatures(&self, id: SurfaceId) -> bool {
        self.surfaces
            .get(&id)
            .is_some_and(|surface| surface.miniatured.is_some())
    }

    pub(super) fn place_the_miniatures(
        &self,
        id: SurfaceId,
        origin: Point,
        placed: &mut Vec<Placed>,
    ) {
        let Some(miniatured) = self
            .surfaces
            .get(&id)
            .and_then(|surface| surface.miniatured.as_ref())
            .filter(|_| !self.is_locked())
        else {
            return;
        };

        for Miniature { window, area } in &miniatured.shown {
            let Some(window) = self.desktop.window(*window) else {
                continue;
            };
            let within = Rect {
                origin: Point {
                    x: origin.x.saturating_add(area.origin.x),
                    y: origin.y.saturating_add(area.origin.y),
                },
                size: area.size,
            };

            self.place_a_miniature(window, within, placed);
        }
    }

    fn place_a_miniature(&self, window: &Window, within: Rect, placed: &mut Vec<Placed>) {
        const CORNER: f32 = 6.0;

        let Some(lies) = self
            .where_a_window_lies(window)
            .filter(|lies| !lies.is_empty())
        else {
            return;
        };

        let room = Size {
            width: within.size.width.min(lies.size.width),
            height: within.size.height.min(lies.size.height),
        };
        let goes = as_large_as_fits(
            lies.size,
            Rect {
                origin: Point {
                    x: within.origin.x + (within.size.width - room.width) / 2,
                    y: within.origin.y + (within.size.height - room.height) / 2,
                },
                size: room,
            },
        );
        let round = Round {
            area: goes,
            corner: CORNER,
        };

        placed.extend(
            self.pictures_of(window)
                .into_iter()
                .filter(|piece| {
                    matches!(
                        piece.piece,
                        Piece::Picture | Piece::Bar | Piece::Empty | Piece::Veil
                    )
                })
                .map(|piece| piece.carried(lies, goes))
                .filter_map(|piece| match piece.piece {
                    Piece::Picture => clipped(piece, goes),
                    _ => Some(piece),
                })
                .map(|piece| Placed {
                    round: Some(round),
                    is_a_miniature: true,
                    ..piece
                }),
        );
    }

    fn is_on_show(&self, id: SurfaceId) -> bool {
        let is_a_popup = self
            .popups
            .iter()
            .any(|popup| popup.surface == id && popup.is_shown);
        let is_a_part = self
            .parts
            .iter()
            .any(|part| part.surface == id && part.is_shown && !part.bearing.is_away);
        let is_on_a_dark_screen = self.surfaces.get(&id).is_some_and(|surface| {
            !surface.on.is_empty()
                && surface
                    .on
                    .iter()
                    .all(|screen| self.is_screen_at_rest(screen))
        });

        (is_a_popup || is_a_part) && !is_on_a_dark_screen
    }

    fn shown_small(&self) -> impl Iterator<Item = (SurfaceId, WindowId)> {
        self.miniatures
            .on
            .iter()
            .filter(|id| !self.is_locked() && self.is_on_show(**id))
            .filter_map(|id| Some((*id, self.surfaces.get(id)?.miniatured.as_ref()?)))
            .flat_map(|(id, miniatured)| {
                miniatured
                    .shown
                    .iter()
                    .map(move |miniature| (id, miniature.window))
            })
    }

    pub(super) fn screens_that_show_small(&self, id: SurfaceId) -> Vec<String> {
        if self.miniatures.on.is_empty() && !self.has_a_switcher() {
            return Vec::new();
        }

        let Some(window) = self.window_of(id) else {
            return Vec::new();
        };
        let switcher = self.screen_of_the_switcher().filter(|_| {
            self.pictured_while_switching()
                .iter()
                .any(|(pictured, _)| *pictured == window)
        });

        self.shown_small()
            .filter(|(_, shown)| *shown == window)
            .filter_map(|(on, _)| self.surfaces.get(&on))
            .flat_map(|surface| surface.on.iter().cloned())
            .chain(switcher.map(str::to_owned))
            .collect()
    }

    pub(super) fn look_at_the_miniatures(&mut self) {
        self.miniatures.on.retain(|id| {
            self.surfaces
                .get(id)
                .is_some_and(|surface| surface.miniatured.is_some())
        });

        let mut seen: Vec<WindowId> = self.shown_small().map(|(_, window)| window).collect();

        seen.sort_by_key(|window| window.0);
        seen.dedup();

        if seen != self.miniatures.seen {
            self.miniatures.seen = seen;
            self.look_who_is_seen();
        }
    }
}

impl Dispatch<VdeMiniaturesV1, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeMiniaturesV1,
        request: vde_miniatures_v1::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let shown = match request {
            vde_miniatures_v1::Request::Clear => None,

            vde_miniatures_v1::Request::Show {
                window,
                x,
                y,
                width,
                height,
            } => Some((window, Rect::new(x, y, width.max(1), height.max(1)))),

            _ => return,
        };

        let window = shown.as_ref().and_then(|(named, area)| {
            let window = shell
                .toplevels
                .keys()
                .copied()
                .find(|window| identifier_of(*window) == *named)?;

            Some(Miniature {
                window,
                area: *area,
            })
        });
        let Some(surface) = shell.surfaces.get_mut(id) else {
            return;
        };

        if shown.is_none() {
            surface.pending.miniatures = Some(Vec::new());
        } else {
            surface
                .pending
                .miniatures
                .get_or_insert_default()
                .extend(window);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeMiniaturesV1, id: &SurfaceId) {
        shell.draw_windows_small_no_more(raw, *id);
    }
}

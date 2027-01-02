use vde_core::{Point, Rect};
use vde_protocol::server::vde_windows_seen_v1::{self, VdeWindowsSeenV1};
use vde_wm::Window;
use wayland_server::Resource;

use super::{
    Act, Placed, Shell,
    blurring::Blurred,
    frames::Piece,
    moving::Cast,
    parts::{Layer, ShellPart, Station, moved_by},
    sandbox::Guest,
    screens::Screen,
    surface::SurfaceId,
    toplevels::identifier_of,
};

const PANEL: &str = "panel-";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    area: Rect,
    pieces: Vec<Blurred>,
}

impl Station {
    const fn is_one_bar(self) -> bool {
        match self {
            Self::Panel { .. } => true,
            Self::Layered(layered) => layered.keeps_a_place_free(),
            _ => false,
        }
    }
}

impl Shell {
    pub(super) fn tell_what_is_seen(&self, to: &VdeWindowsSeenV1) {
        if to.version() < vde_windows_seen_v1::EVT_PANEL_SINCE || self.is_locked() {
            for window in self.desktop.lowest_first().rev() {
                self.tell_a_window_seen(window, to);
            }
        } else {
            self.tell_the_windows_and_the_panels(to);
        }

        if let Some(screen) = self.screen_in_use() {
            to.in_use(screen.shown.name.clone());
        }

        to.done();
    }

    fn tell_the_windows_and_the_panels(&self, to: &VdeWindowsSeenV1) {
        let mut cast = Cast::undressed();

        for act in self.acts().rev() {
            if !matches!(act, Act::Dragged | Act::Parts(Layer::Ground)) {
                cast.is_cleared();
                self.cast_an_act(act, &mut cast);

                for panel in cast.placed.iter().rev() {
                    if self.is_a_panel_seen(panel) {
                        self.tell_a_panel_seen(panel, to);
                    }
                }
            }

            if let Act::Window(window) = act {
                self.tell_a_window_seen(window, to);
            }
        }
    }

    fn tell_a_window_seen(&self, window: &Window, to: &VdeWindowsSeenV1) {
        let area = self.area_of_window(window);
        let Some(screen) = self.screen_below(area) else {
            return;
        };
        let focused = self.desktop.focused().map(|window| window.id);

        let on_the_screen = in_pixels_of(screen, area);

        to.window(
            screen.shown.name.clone(),
            on_the_screen.origin.x,
            on_the_screen.origin.y,
            on_the_screen.size.width,
            on_the_screen.size.height,
            (focused == Some(window.id)).into(),
            self.toplevels
                .get(&self.desktop.head_of(window.id))
                .map_or_else(String::new, |toplevel| toplevel.app_id.clone()),
            identifier_of(window.id),
        );
    }

    fn is_a_panel_seen(&self, placed: &Placed) -> bool {
        let is_a_whole_surface = placed.piece == Piece::Picture
            && !placed.is_a_miniature
            && placed.opacity > 0.0
            && self
                .surfaces
                .get(&placed.surface)
                .is_some_and(|surface| surface.part().is_none());

        is_a_whole_surface && !self.is_the_picture_of_a_window(placed.surface)
    }

    fn tell_a_panel_seen(&self, panel: &Placed, to: &VdeWindowsSeenV1) {
        let is_one = self
            .part_shown_by(panel.surface)
            .is_some_and(|part| part.station.is_one_bar());
        let window = self.window_of(panel.surface);
        let program = window
            .and_then(|window| self.toplevels.get(&self.desktop.head_of(window)))
            .map_or_else(String::new, |toplevel| toplevel.app_id.clone());

        for Seen { area, pieces } in self.seen_of_a_panel(panel, is_one) {
            let Some(screen) = self.screen_below(area) else {
                continue;
            };
            let scale = screen.shown.scale;
            let is_exact = scale.factor().fract() == 0.0;
            let on_the_screen = in_pixels_of(screen, self.area_shown_of(panel));

            to.panel(
                screen.shown.name.clone(),
                on_the_screen.origin.x,
                on_the_screen.origin.y,
                on_the_screen.size.width,
                on_the_screen.size.height,
                is_one.into(),
                is_exact.into(),
                program.clone(),
                window.map_or_else(String::new, identifier_of),
                name_of_a_panel(panel.surface),
            );

            for piece in pieces {
                let Rect { origin, size } = in_pixels_of(screen, piece.area);

                to.piece(
                    origin.x,
                    origin.y,
                    size.width,
                    size.height,
                    scale.to_physical(piece.corner),
                );
            }
        }
    }

    fn seen_of_a_panel(&self, panel: &Placed, is_one: bool) -> Vec<Seen> {
        let pieces: Vec<Blurred> = self
            .pieces_told_by(panel.surface)
            .iter()
            .map(|piece| Blurred {
                area: moved_by(piece.area, panel.area.origin),
                around: moved_by(piece.around, panel.area.origin),
                corner: piece.corner,
            })
            .collect();

        let mut all: Vec<Seen> = Vec::new();

        for piece in pieces {
            match all
                .iter_mut()
                .find(|known| is_one || known.area == piece.around)
            {
                Some(known) => {
                    known.area = known.area.joined_with(&piece.around);
                    known.pieces.push(piece);
                }

                None => all.push(Seen {
                    area: piece.around,
                    pieces: vec![piece],
                }),
            }
        }

        if all.is_empty() {
            all.push(Seen {
                area: self.area_shown_of(panel),
                pieces: Vec::new(),
            });
        }

        all
    }

    fn pieces_told_by(&self, panel: SurfaceId) -> &[Blurred] {
        let Some(surface) = self.surfaces.get(&panel) else {
            return &[];
        };
        let is_our_own = || {
            surface
                .raw
                .client()
                .and_then(|client| Guest::of(&client))
                .is_some_and(|guest| matches!(guest, Guest::Part | Guest::Helper))
        };

        surface
            .behind
            .as_ref()
            .map(|behind| behind.parts.as_slice())
            .filter(|pieces| {
                pieces.iter().all(|piece| piece.corner > 0)
                    || is_our_own() && pieces.iter().all(|piece| piece.area == piece.around)
            })
            .unwrap_or_default()
    }

    fn part_shown_by(&self, panel: SurfaceId) -> Option<&ShellPart> {
        self.parts.iter().find(|part| part.surface == panel)
    }

    fn area_shown_of(&self, panel: &Placed) -> Rect {
        const SEEN_AROUND: i32 = 2;

        self.part_shown_by(panel.surface)
            .and_then(ShellPart::card)
            .or_else(|| self.geometry_of_a_popup(panel.surface))
            .and_then(|shown| {
                moved_by(shown, panel.area.origin)
                    .inset(-SEEN_AROUND)
                    .shared_with(&panel.area)
            })
            .unwrap_or(panel.area)
    }

    pub(super) fn panel_named(&self, name: &str) -> Option<SurfaceId> {
        let panel = SurfaceId(name.strip_prefix(PANEL)?.parse().ok()?);

        self.surfaces.contains_key(&panel).then_some(panel)
    }

    pub(super) fn area_of_a_panel_seen(&self, panel: SurfaceId) -> Option<Rect> {
        self.placed_as(panel)
            .filter(|placed| self.is_a_panel_seen(placed))
            .map(|placed| self.area_shown_of(&placed))
    }

    pub(super) fn placed_of_a_panel(&self, panel: SurfaceId) -> Vec<Placed> {
        let Some(placed) = self.placed_as(panel) else {
            return Vec::new();
        };
        let mut alone = Vec::new();

        self.place(panel, placed.area.origin, &mut alone);
        alone
    }
}

fn name_of_a_panel(panel: SurfaceId) -> String {
    format!("{PANEL}{}", panel.0)
}

pub(super) fn in_pixels_of(screen: &Screen, area: Rect) -> Rect {
    screen.shown.scale.area(Rect {
        origin: Point {
            x: area.origin.x.saturating_sub(screen.area.origin.x),
            y: area.origin.y.saturating_sub(screen.area.origin.y),
        },
        ..area
    })
}

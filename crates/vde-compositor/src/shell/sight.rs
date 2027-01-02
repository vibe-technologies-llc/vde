use std::{collections::HashMap, time::Duration};

use vde_core::{Point, Rect};
use vde_wm::{Window, WindowId};

use super::{Shell, surface::cut_away};

const COVERED_FOR: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sight {
    #[default]
    Seen,
    CoveredSince(Duration),
    Unseen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Open,
    Covered,
    Gone,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cover {
    lies: Rect,
    hides: Vec<Rect>,
}

impl Sight {
    fn after(self, view: View, now: Duration) -> Self {
        match (view, self) {
            (View::Open, _) => Self::Seen,
            (View::Gone, _) | (View::Covered, Self::Unseen) => Self::Unseen,
            (View::Covered, Self::Seen) => Self::CoveredSince(now),

            (View::Covered, Self::CoveredSince(since)) if now >= since + COVERED_FOR => {
                Self::Unseen
            }

            (View::Covered, waits) => waits,
        }
    }
}

impl View {
    fn of(lies: Rect, lit: &[Rect], hidden: &[Rect]) -> Self {
        const MOST_PIECES: usize = 256;

        let mut left: Vec<Rect> = lit
            .iter()
            .filter_map(|screen| lies.shared_with(screen))
            .collect();

        if left.is_empty() {
            return Self::Gone;
        }

        for hides in hidden {
            cut_away(&mut left, *hides);

            if left.is_empty() {
                return Self::Covered;
            }

            if left.len() > MOST_PIECES {
                break;
            }
        }

        Self::Open
    }
}

impl Shell {
    pub(super) fn look_who_is_seen(&mut self) {
        for window in self.decide_who_is_seen() {
            self.tell(window);
        }
    }

    pub(super) fn decide_who_is_seen(&mut self) -> Vec<WindowId> {
        let now = self.now;
        let mut changed = Vec::new();

        for (window, view) in self.views() {
            let Some(toplevel) = self.toplevels.get_mut(&window) else {
                continue;
            };
            let before = toplevel.sight;

            toplevel.sight = before.after(view, now);

            if (before == Sight::Unseen) != (toplevel.sight == Sight::Unseen) {
                changed.push(window);
            }
        }

        changed
    }

    pub(super) fn looks_again_who_is_seen_at(&self) -> Option<Duration> {
        self.toplevels
            .iter()
            .filter(|(window, _)| self.desktop.window(**window).is_some())
            .filter_map(|(_, toplevel)| match toplevel.sight {
                Sight::CoveredSince(since) => Some(since + COVERED_FOR),
                Sight::Seen | Sight::Unseen => None,
            })
            .min()
    }

    pub(super) fn look_once_covered_long_enough(&mut self) {
        if self
            .looks_again_who_is_seen_at()
            .is_some_and(|at| at <= self.now)
        {
            self.look_who_is_seen();
        }
    }

    pub(super) fn cover_of(&self, window: WindowId) -> Cover {
        self.desktop
            .window(window)
            .map_or_else(Cover::default, |window| self.cover(window))
    }

    fn cover(&self, window: &Window) -> Cover {
        let Some((toplevel, surface)) = self
            .toplevels
            .get(&window.id)
            .and_then(|toplevel| Some((toplevel, self.surfaces.get(&toplevel.surface)?)))
        else {
            return Cover::default();
        };
        let Some(size) = surface.size() else {
            return Cover::default();
        };

        let area = self.area_of_window(window);
        let shown = toplevel.geometry.unwrap_or(Rect {
            size,
            ..Rect::default()
        });

        let lies = Rect {
            origin: area.origin,
            size: shown.size,
        };

        if surface.opacity < 1.0 || self.is_pale(window) {
            return Cover {
                lies,
                hides: Vec::new(),
            };
        }

        let origin = Point {
            x: area.origin.x.saturating_sub(shown.origin.x),
            y: area.origin.y.saturating_sub(shown.origin.y),
        };
        let whole = Rect { origin, size };

        let mut hides: Vec<Rect> = surface
            .opaque_parts()
            .into_iter()
            .filter_map(|part| {
                Rect {
                    origin: Point {
                        x: origin.x.saturating_add(part.origin.x),
                        y: origin.y.saturating_add(part.origin.y),
                    },
                    ..part
                }
                .shared_with(&whole)?
                .shared_with(&lies)
            })
            .collect();

        if toplevel.bar() > 0 {
            hides.push(Rect::new(
                lies.origin.x,
                lies.origin.y,
                lies.size.width,
                toplevel.bar(),
            ));
        }

        Cover { lies, hides }
    }

    fn views(&self) -> HashMap<WindowId, View> {
        let mut views: HashMap<WindowId, View> = self
            .toplevels
            .iter()
            .filter(|(window, toplevel)| {
                toplevel.hears_when_unseen() && self.desktop.window(**window).is_some()
            })
            .map(|(window, _)| (*window, View::Gone))
            .collect();

        if views.is_empty() {
            return views;
        }

        let lit: Vec<Rect> = self
            .screens
            .iter()
            .filter(|screen| !self.is_screen_at_rest(&screen.shown.name))
            .map(|screen| screen.area)
            .collect();

        if !self.is_locked() && !self.is_asleep() && !lit.is_empty() {
            let mut hidden = Vec::new();

            for window in self.desktop.lowest_first().rev() {
                let cover = self.cover(window);

                if let Some(view) = views.get_mut(&window.id) {
                    *view = View::of(cover.lies, &lit, &hidden);
                }

                hidden.extend(cover.hides);
            }

            for window in self.shown_in_pictures() {
                if let Some(view) = views.get_mut(&window) {
                    *view = View::Open;
                }
            }
        }

        for (window, view) in &mut views {
            if self.captures.watches(*window) {
                *view = View::Open;
            }
        }

        views
    }

    fn shown_in_pictures(&self) -> Vec<WindowId> {
        let mut shown = Vec::new();

        if self.overview.is_some() {
            let desks = self.desktop.desks();
            let on_the_desks = (0..desks)
                .filter(|_| desks > 1)
                .flat_map(|desk| self.desktop.on_the_desk(desk));

            shown.extend(
                self.desktop
                    .all_here()
                    .chain(on_the_desks)
                    .map(|window| window.id),
            );
        }

        shown.extend(
            self.pictured_while_switching()
                .into_iter()
                .map(|(window, _)| window),
        );

        shown.extend(self.miniatures.seen());

        shown
    }
}

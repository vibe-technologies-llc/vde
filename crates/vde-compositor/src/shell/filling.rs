use std::mem;

use vde_core::{Point, Rect, Seen};
use vde_wm::Placement;

use super::{
    Shell,
    surface::{Change, Damage, Role, Surface, SurfaceId, is_as_before},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Stale {
    #[default]
    Nowhere,
    On(Vec<Spoilt>),
    Everywhere,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spoilt {
    pub screen: String,
    pub only_in: Option<SurfaceId>,
}

impl Stale {
    #[cfg(test)]
    pub fn is_on(&self, screen: &str) -> bool {
        match self {
            Self::Nowhere => false,
            Self::On(screens) => screens.iter().any(|known| known.screen == screen),
            Self::Everywhere => true,
        }
    }

    pub fn is_only_in(&self, screen: &str) -> Option<Vec<SurfaceId>> {
        match self {
            Self::Nowhere => Some(Vec::new()),
            Self::Everywhere => None,

            Self::On(screens) => screens
                .iter()
                .filter(|known| known.screen == screen)
                .map(|known| known.only_in)
                .collect(),
        }
    }

    pub(super) fn join(&mut self, other: Self) {
        match (&mut *self, other) {
            (_, Self::Nowhere) | (Self::Everywhere, _) => {}
            (Self::On(ours), Self::On(theirs)) => ours.extend(theirs),
            (_, other) => *self = other,
        }
    }

    pub(super) fn taken(&mut self) -> Self {
        mem::take(self)
    }
}

impl Shell {
    pub fn what_fills(&self, screen: &str) -> Option<SurfaceId> {
        let is_filled = self
            .desktop
            .lowest_first()
            .any(|window| window.placement == Placement::Fullscreen);
        let area = self
            .area_of(screen)
            .filter(|_| is_filled && self.is_at_rest_on(screen))?;

        let highest = self.highest_placed(|placed| placed.area.meets(&area))?;
        let is_whole = highest.area == area && highest.seen == Seen::WHOLE;
        let hides_what_is_below = highest.opacity >= 1.0
            && self
                .surfaces
                .get(&highest.surface)
                .is_some_and(Surface::is_opaque);

        (is_whole && hides_what_is_below).then_some(highest.surface)
    }

    pub fn is_at_rest_on(&self, screen: &str) -> bool {
        let is_clear = self.indicator.is_none()
            && self.overview.is_none()
            && !self.has_a_switcher()
            && !self.is_a_film_frame_on(screen)
            && self.flash_on(screen).is_none()
            && !self.is_a_control_on(screen);

        self.area_of(screen)
            .filter(|_| is_clear)
            .is_some_and(|area| !self.is_something_moving_on(area))
    }

    pub fn is_an_opaque_window(&self, surface: SurfaceId) -> bool {
        self.window_of(surface).is_some()
            && self
                .surfaces
                .get(&surface)
                .is_some_and(|surface| surface.is_opaque() && surface.opacity >= 1.0)
    }

    pub fn hides_what_is_below(&self, surface: SurfaceId) -> bool {
        self.surfaces.get(&surface).is_some_and(Surface::is_opaque)
    }

    pub(super) fn stale_once_applied(&self, id: SurfaceId, change: &Change) -> Stale {
        let Some(surface) = self.surfaces.get(&id) else {
            return Stale::Nowhere;
        };
        let is_dragged = matches!(surface.role, Some(Role::Dragged));

        if surface.is_a_cursor() {
            return Stale::Nowhere;
        }

        if self.is_locked() && !self.is_a_lock(self.root_of(id)) {
            return Stale::Nowhere;
        }

        let small: Vec<Spoilt> = self
            .screens_that_show_small(id)
            .into_iter()
            .map(|screen| Spoilt {
                screen,
                only_in: None,
            })
            .collect();

        if self.is_put_away(id) {
            return if small.is_empty() {
                Stale::Nowhere
            } else {
                Stale::On(small)
            };
        }

        let is_all_else_as_before = surface.only_its_picture_changes(change)
            && !self.are_parts_moved_by(change)
            && !self.is_shown_otherwise_by(surface, change);

        if is_dragged || surface.on.is_empty() || !is_all_else_as_before {
            return Stale::Everywhere;
        }

        if surface.stays_as_it_is(change) {
            return Stale::Nowhere;
        }

        let screens = surface
            .on
            .iter()
            .filter(|screen| self.what_fills(screen).is_none_or(|filling| filling == id))
            .map(|screen| Spoilt {
                screen: screen.clone(),
                only_in: Some(id),
            })
            .chain(small)
            .collect();

        Stale::On(screens)
    }

    fn is_shown_otherwise_by(&self, surface: &Surface, change: &Change) -> bool {
        let before = match surface.role {
            Some(Role::Toplevel { window }) => {
                self.toplevels.get(&window).and_then(|known| known.shown)
            }

            _ => None,
        };

        change.geometry.is_some() && change.geometry != before
    }

    fn are_parts_moved_by(&self, change: &Change) -> bool {
        change.places.iter().any(|(part, to)| {
            self.surfaces
                .get(part)
                .and_then(Surface::part)
                .is_none_or(|part| part.at != *to)
        })
    }
}

impl Surface {
    pub(super) const fn is_a_cursor(&self) -> bool {
        matches!(self.role, Some(Role::Pointer | Role::Tool(_)))
    }

    fn only_its_picture_changes(&self, change: &Change) -> bool {
        let is_as_large = match &change.attached {
            None => true,
            Some(None) => false,
            Some(Some(attached)) => self.pixels() == Some(attached.buffer.size()),
        };
        let is_as_opaque = match &change.attached {
            Some(Some(attached)) => attached.buffer.has_alpha() == self.has_alpha(),
            _ => true,
        };
        let is_written_alike = match &change.attached {
            Some(Some(attached)) => attached.buffer.is_in_yuv() == self.is_in_yuv(),
            _ => true,
        };

        is_as_large
            && is_as_opaque
            && is_written_alike
            && self.lies_as_before(change)
            && is_as_before(change.stack.as_ref(), &self.stack)
            && is_as_before(change.opaque.as_ref(), &self.opaque)
            && is_as_before(change.opacity.as_ref(), &self.opacity)
            && is_as_before(change.colours.as_ref(), &self.colours)
            && change.said_over(self.said) == self.said
            && change.moved == Point::default()
            && change.miniatures.is_none()
    }

    fn stays_as_it_is(&self, change: &Change) -> bool {
        let asks_for_a_beat =
            change.sets_a_beat || !change.callbacks.is_empty() || !change.feedbacks.is_empty();

        change.attached.is_none()
            && change.damage == Damage::default()
            && !asks_for_a_beat
            && is_as_before(change.content.as_ref(), &self.content)
            && is_as_before(change.haste.as_ref(), &self.haste)
            && is_as_before(change.blurring.as_ref(), &self.blurring)
    }

    pub(super) fn is_opaque(&self) -> bool {
        let whole = self.size().map(|size| Rect {
            size,
            ..Rect::default()
        });

        !self.has_alpha()
            || whole.is_some_and(|whole| {
                self.opaque
                    .as_ref()
                    .is_some_and(|region| region.covers(whole))
            })
    }
}

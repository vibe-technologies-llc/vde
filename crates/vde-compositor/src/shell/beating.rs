use std::time::Duration;

use super::{
    Shell,
    filling::{Spoilt, Stale},
    presented::discard,
    screens::Screen,
    surface::{Surface, SurfaceId},
};

const BETWEEN_PICTURES_OF_WHAT_ONLY_A_FILM_SHOWS: Duration = Duration::from_nanos(16_666_667);
const BETWEEN_PICTURES_OF_WHAT_IS_DRAWN_SMALL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug)]
pub(super) enum Giver<'a> {
    AnyScreen,
    Screen(&'a Screen),
    Nobody,
}

#[derive(Debug)]
pub(super) struct Lit<'a> {
    screen: &'a Screen,
    filled_by: Option<SurfaceId>,
}

#[derive(Clone, Copy, Debug)]
enum OutOfSight {
    Filmed,
    DrawnSmall,
}

impl Giver<'_> {
    fn answers(self, screen: &str) -> bool {
        match self {
            Self::AnyScreen => true,
            Self::Screen(known) => known.shown.name == screen,
            Self::Nobody => false,
        }
    }
}

impl OutOfSight {
    const fn between_pictures(self) -> Duration {
        match self {
            Self::Filmed => BETWEEN_PICTURES_OF_WHAT_ONLY_A_FILM_SHOWS,
            Self::DrawnSmall => BETWEEN_PICTURES_OF_WHAT_IS_DRAWN_SMALL,
        }
    }
}

impl Surface {
    fn waits_for_a_beat(&self) -> bool {
        !self.callbacks.is_empty() || !self.feedbacks.is_empty() || self.awaits_a_beat.is_some()
    }
}

impl Shell {
    pub(super) fn lit_screens(&self) -> Vec<Lit<'_>> {
        self.screens
            .iter()
            .filter(|screen| !self.is_screen_at_rest(&screen.shown.name))
            .map(|screen| Lit {
                screen,
                filled_by: self
                    .what_fills(&screen.shown.name)
                    .filter(|_| !self.is_locked()),
            })
            .collect()
    }

    pub(super) fn giver_of<'a>(&self, id: SurfaceId, lit: &[Lit<'a>]) -> Giver<'a> {
        let Some(surface) = self.surfaces.get(&id) else {
            return Giver::Nobody;
        };

        if self.is_put_away(id) {
            return Giver::Nobody;
        }

        if surface.on.is_empty() {
            return Giver::AnyScreen;
        }

        surface
            .on
            .iter()
            .filter_map(|name| lit.iter().find(|lit| lit.screen.shown.name == *name))
            .filter_map(|lit| {
                let is_under_its_own = match lit.filled_by {
                    None => false,
                    Some(filling) if filling == id || surface.is_a_cursor() => false,
                    Some(filling) if self.root_of(filling) == self.root_of(id) => true,
                    Some(_) => return None,
                };

                Some(((is_under_its_own, lit.screen.shown.period), lit.screen))
            })
            .min_by_key(|(rank, _)| *rank)
            .map_or(Giver::Nobody, |(_, screen)| Giver::Screen(screen))
    }

    pub(super) fn waiting_for_other_screens_than(&self, screen: &str) -> Vec<SurfaceId> {
        let lit = self.lit_screens();

        self.surfaces
            .iter()
            .filter(|(id, surface)| {
                surface.waits_for_a_beat() && !self.giver_of(**id, &lit).answers(screen)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    pub(super) fn hand_on_what_waits(&mut self) {
        if !self.surfaces.values().any(Surface::waits_for_a_beat) {
            return;
        }

        let lit = self.lit_screens();
        let handed_on: Vec<(SurfaceId, Option<String>)> = self
            .surfaces
            .iter()
            .filter(|(id, surface)| {
                surface.waits_for_a_beat()
                    && !surface.is_a_cursor()
                    && (!self.is_locked() || self.is_a_lock(self.root_of(**id)))
            })
            .filter_map(|(id, surface)| {
                let giver = match self.giver_of(*id, &lit) {
                    Giver::Screen(screen) => Some(screen.shown.name.as_str()),
                    Giver::AnyScreen | Giver::Nobody => None,
                };

                (surface.asked_of.as_deref() != giver).then(|| (*id, giver.map(str::to_owned)))
            })
            .collect();
        let mut spoilt = Vec::new();

        for (id, giver) in handed_on {
            let Some(surface) = self.surfaces.get_mut(&id) else {
                continue;
            };

            surface.asked_of.clone_from(&giver);
            spoilt.extend(giver.map(|screen| Spoilt {
                screen,
                only_in: Some(id),
            }));
        }

        if !spoilt.is_empty() {
            self.stale.join(Stale::On(spoilt));
        }
    }

    fn lies_on_dark_screens_only(&self, surface: &Surface) -> bool {
        !surface.on.is_empty() && surface.on.iter().all(|name| self.is_screen_at_rest(name))
    }

    fn waits_out_of_sight(&self, shown: OutOfSight) -> Vec<SurfaceId> {
        let is_shown_at_all = !self.is_locked()
            && match shown {
                OutOfSight::Filmed => !self.is_asleep() && self.captures.watches_a_window(),
                OutOfSight::DrawnSmall => !self.miniatures.seen().is_empty(),
            };

        if !is_shown_at_all {
            return Vec::new();
        }

        let shown_so: Vec<SurfaceId> = self
            .surfaces
            .iter()
            .filter(|(id, surface)| {
                let is_waiting = match shown {
                    OutOfSight::Filmed => surface.waits_for_a_beat(),
                    OutOfSight::DrawnSmall => !surface.callbacks.is_empty(),
                };

                is_waiting
                    && self.window_of(**id).is_some_and(|window| match shown {
                        OutOfSight::Filmed => {
                            self.captures.watches(window)
                                && !self.lies_on_dark_screens_only(surface)
                        }

                        OutOfSight::DrawnSmall => {
                            self.miniatures.seen().contains(&window)
                                && !self.captures.watches(window)
                        }
                    })
            })
            .map(|(id, _)| *id)
            .collect();

        if shown_so.is_empty() {
            return shown_so;
        }

        let lit = self.lit_screens();

        shown_so
            .into_iter()
            .filter(|id| matches!(self.giver_of(*id, &lit), Giver::Nobody))
            .collect()
    }

    fn paces_next(&self, shown: OutOfSight) -> Option<Duration> {
        if self.waits_out_of_sight(shown).is_empty() {
            return None;
        }

        let paced = match shown {
            OutOfSight::Filmed => self.captures.paced,
            OutOfSight::DrawnSmall => self.miniatures.paced,
        };

        Some(paced.map_or(self.now, |paced| paced + shown.between_pictures()))
    }

    pub(super) fn paces_what_is_out_of_sight_next(&self) -> Option<Duration> {
        [OutOfSight::Filmed, OutOfSight::DrawnSmall]
            .into_iter()
            .filter_map(|shown| self.paces_next(shown))
            .min()
    }

    pub(super) fn pace_what_is_out_of_sight(&mut self) {
        for shown in [OutOfSight::Filmed, OutOfSight::DrawnSmall] {
            if self.paces_next(shown).is_none_or(|due| due > self.now) {
                continue;
            }

            let waiting = self.waits_out_of_sight(shown);
            let now = self.now.as_millis() as u32;

            match shown {
                OutOfSight::Filmed => self.captures.paced = Some(self.now),
                OutOfSight::DrawnSmall => self.miniatures.paced = Some(self.now),
            }

            for id in waiting {
                let Some(surface) = self.surfaces.get_mut(&id) else {
                    continue;
                };

                surface.awaits_a_beat = None;
                discard(surface.feedbacks.drain(..));

                for callback in surface.callbacks.drain(..) {
                    callback.raw.done(now);
                }
            }
        }
    }
}

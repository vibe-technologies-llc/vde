use std::{collections::HashMap, time::Duration};

use vde_wm::{Placement, Window, WindowId};

use super::{Placed, Shell, carried::Fade, frames::Piece};

#[derive(Debug, Default)]
pub struct Unused {
    are_darker: bool,
    fades: HashMap<WindowId, Fade>,
}

impl Shell {
    pub fn darkens_the_unused(&mut self, are_darker: bool) {
        if self.unused.are_darker != are_darker {
            self.unused.are_darker = are_darker;
            self.is_stale = true;
        }
    }

    pub(super) fn look_which_are_unused(&mut self) {
        const LASTS: u32 = 180;

        if !self.unused.are_darker && self.unused.fades.is_empty() {
            return;
        }

        let used = self
            .desktop
            .focused()
            .map(|focused| self.desktop.head_of(focused.id));
        let unused: Vec<WindowId> = self
            .desktop
            .lowest_first()
            .filter(|window| {
                self.unused.are_darker
                    && window.placement != Placement::Fullscreen
                    && used.is_some_and(|used| self.desktop.head_of(window.id) != used)
            })
            .map(|window| window.id)
            .collect();
        let lasts = self.moving.lasts(LASTS);
        let now = self.begins_now();
        let fades = &mut self.unused.fades;

        fades.retain(|window, fade| {
            self.toplevels.contains_key(window) && (fade.to > 0.0 || !fade.is_over(now))
        });

        for (window, fade) in fades.iter_mut() {
            if fade.to > 0.0 && !unused.contains(window) {
                *fade = fade.turned_to(0.0, now, lasts);
            }
        }

        for window in unused {
            let fade = fades.entry(window).or_insert(Fade {
                from: 0.0,
                to: 0.0,
                began: now,
                lasts,
            });

            if fade.to < 1.0 {
                *fade = fade.turned_to(1.0, now, lasts);
            }
        }
    }

    pub(super) fn is_an_unused_one_fading(&self) -> bool {
        self.unused
            .fades
            .values()
            .any(|fade| !fade.is_over(self.now))
    }

    pub(super) fn darken_if_unused(&self, window: &Window, placed: &mut Vec<Placed>) {
        const DARKEST: f32 = 0.28;

        let share = self
            .unused
            .fades
            .get(&window.id)
            .map_or(0.0, |fade| fade.at(self.seen_at()));
        let Some(round) = self
            .round_of_a_window(window)
            .filter(|_| share > 0.0 && window.placement != Placement::Fullscreen)
        else {
            return;
        };
        let Some(toplevel) = self.toplevels.get(&window.id) else {
            return;
        };
        let below_the_line = placed
            .iter()
            .rposition(|placed| placed.piece == Piece::Line)
            .unwrap_or(placed.len());
        let seen_through = placed
            .iter()
            .map(|placed| placed.opacity)
            .fold(1.0, f32::min);

        placed.insert(
            below_the_line,
            Placed {
                opacity: share * DARKEST * seen_through,
                ..Placed::of_a_frame(toplevel.frame, Piece::Shade, round.area, round)
            },
        );
    }
}

impl Fade {
    fn turned_to(self, to: f32, now: Duration, lasts: Duration) -> Self {
        Self {
            from: self.at(now),
            to,
            began: now,
            lasts,
        }
    }
}

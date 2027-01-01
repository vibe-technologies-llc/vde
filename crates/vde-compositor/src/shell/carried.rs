use std::time::Duration;

use vde_core::Point;
use vde_wm::WindowId;

use super::{Shell, surface::SurfaceId};

const SEEN_THROUGH_WHILE_TAKEN: f32 = 0.35;

#[derive(Clone, Copy, Debug)]
pub struct Fade {
    pub from: f32,
    pub to: f32,
    pub began: Duration,
    pub lasts: Duration,
}

#[derive(Clone, Copy, Debug)]
pub struct Fading {
    window: Option<WindowId>,
    fade: Fade,
}

#[derive(Clone, Copy, Debug)]
pub struct Lingering {
    pub picture: SurfaceId,
    pub at: Point,
    until: Duration,
}

impl Fade {
    pub fn at(self, now: Duration) -> f32 {
        let gone = now.saturating_sub(self.began);

        if gone >= self.lasts && now >= self.began {
            return self.to;
        }

        let share = gone.as_secs_f32() / self.lasts.as_secs_f32();

        self.from + (self.to - self.from) * share
    }

    pub fn is_over(self, now: Duration) -> bool {
        now >= self.began.saturating_add(self.lasts)
    }
}

impl Shell {
    pub(super) fn seen_through(&self, window: Option<WindowId>) -> f32 {
        self.dragging
            .fading
            .filter(|fading| fading.window == window)
            .map_or(1.0, |fading| fading.fade.at(self.seen_at()))
    }

    pub(super) fn is_what_is_carried_fading(&self) -> bool {
        self.dragging
            .fading
            .is_some_and(|fading| !fading.fade.is_over(self.now))
    }

    pub(super) fn fade_what_is_carried(&mut self) {
        let window = self.window_carried();
        let is_taken = self.is_a_tab_carried()
            && self
                .dragging
                .now
                .as_ref()
                .and_then(|drag| drag.over.as_ref())
                .filter(|over| over.is_accepted)
                .is_some_and(|over| window.is_some() && self.window_of(over.surface) != window);
        let to = if is_taken {
            SEEN_THROUGH_WHILE_TAKEN
        } else {
            1.0
        };

        self.fade_to(to, window, Duration::ZERO);
    }

    pub(super) fn is_whole_again_unless_it_goes(&mut self, window: WindowId) {
        const UNTIL_IT_IS_CLOSED: Duration = Duration::from_millis(500);

        self.fade_to(1.0, Some(window), UNTIL_IT_IS_CLOSED);
    }

    fn fade_to(&mut self, to: f32, window: Option<WindowId>, after: Duration) {
        const LASTS: u32 = 120;

        let known = self
            .dragging
            .fading
            .filter(|fading| fading.window == window);

        if known
            .map_or(1.0, |fading| fading.fade.to)
            .total_cmp(&to)
            .is_eq()
        {
            return;
        }

        self.dragging.fading = Some(Fading {
            window,
            fade: Fade {
                from: self.seen_through(window),
                to,
                began: self.now.saturating_add(after),
                lasts: self.moving.lasts(LASTS),
            },
        });
        self.is_stale = true;
    }

    pub(super) fn stays_until_its_window_is_there(&mut self, picture: SurfaceId, at: Point) {
        const AT_MOST: Duration = Duration::from_secs(1);

        self.dragging.lingering = Some(Lingering {
            picture,
            at,
            until: self.now.saturating_add(AT_MOST),
        });
    }

    pub(super) fn what_stays_goes_at(&self) -> Option<Duration> {
        self.dragging.lingering.map(|lingering| lingering.until)
    }

    pub(super) fn let_go_of_what_stays_too_long(&mut self) {
        let now = self.now;

        if self
            .dragging
            .lingering
            .take_if(|lingering| lingering.until <= now)
            .is_some()
        {
            self.is_stale = true;
        }
    }
}

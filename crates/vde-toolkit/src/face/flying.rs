use std::time::{Duration, Instant};

use vde_widgets::Rect;

use super::Face;
use crate::{
    app::App,
    page::{Flying, Hero},
};

#[derive(Clone, Debug)]
pub struct Flight {
    key: String,
    from: Rect,
    began: Instant,
    share: f32,
}

impl<A: App> Face<A> {
    pub(super) const fn is_flying(&self) -> bool {
        self.flight.is_some()
    }

    pub(super) fn flight(&self) -> Option<Flying<'_>> {
        self.flight.as_ref().map(|flight| Flying {
            key: &flight.key,
            from: flight.from,
            share: flight.share,
        })
    }

    pub(super) fn sets_off(&mut self, now: Instant) -> bool {
        let shown = self.page.heroes.clone();
        let before = std::mem::replace(&mut self.heroes, shown);
        let in_the_way = |heroes: &[Hero], key: Option<&str>, is_a_tile: bool| {
            heroes
                .iter()
                .find(|hero| hero.is_a_tile == is_a_tile && key.is_none_or(|key| hero.key == key))
                .cloned()
        };

        let from = match in_the_way(&self.heroes, None, false) {
            Some(shown) => in_the_way(&before, Some(&shown.key), true),

            None => in_the_way(&before, None, false)
                .filter(|before| in_the_way(&self.heroes, Some(&before.key), true).is_some()),
        };
        let Some(Hero { key, at, .. }) = from else {
            return false;
        };

        self.pressed = None;

        if self.is_still || self.settled.glides_in.is_zero() {
            return false;
        }

        self.nearing = None;
        self.flight = Some(Flight {
            key,
            from: at,
            began: now,
            share: 0.0,
        });
        self.fly(now);
        true
    }

    pub(super) fn fly(&mut self, now: Instant) {
        const LASTS: f32 = 4.5;
        const FIRST_STEP: Duration = Duration::from_millis(8);

        let whole = self.settled.glides_in.mul_f32(LASTS).as_secs_f32();
        let Some(flight) = &mut self.flight else {
            return;
        };

        let gone = now.saturating_duration_since(flight.began) + FIRST_STEP;
        let share = (gone.as_secs_f32() / whole.max(f32::EPSILON)).min(1.0);

        flight.share = share * share * 2.0_f32.mul_add(-share, 3.0);
        self.is_stale = true;

        if share >= 1.0 {
            self.flight = None;
        }
    }
}

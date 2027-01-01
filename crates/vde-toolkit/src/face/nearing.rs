use std::time::{Duration, Instant};

use super::Face;
use crate::{
    app::App,
    page::{Easel, Seeing},
};

#[derive(Clone, Debug)]
pub struct Nearing {
    key: String,
    goes: Seeing,
    last: Instant,
}

impl<A: App> Face<A> {
    pub(super) const fn is_nearing(&self) -> bool {
        self.nearing.is_some()
    }

    pub(super) fn sees_at_once(&mut self, easel: &Easel, seeing: Seeing) {
        self.nearing = None;
        self.canvases.insert(easel.key.clone(), seeing);
        self.is_stale = true;
    }

    pub(super) fn goes_to_see(&mut self, easel: &Easel, seeing: Seeing, now: Instant) {
        const FIRST_STEP: Duration = Duration::from_millis(8);

        if self.is_still || self.settled.glides_in.is_zero() {
            self.sees_at_once(easel, seeing);
            return;
        }

        let last = self
            .nearing
            .take()
            .filter(|nearing| nearing.key == easel.key)
            .map_or_else(
                || now.checked_sub(FIRST_STEP).unwrap_or(now),
                |nearing| nearing.last,
            );

        self.canvases.insert(easel.key.clone(), easel.seeing);
        self.nearing = Some(Nearing {
            key: easel.key.clone(),
            goes: seeing,
            last,
        });
        self.near(now);
    }

    pub(super) fn where_it_goes(&self, easel: &Easel) -> Easel {
        self.nearing
            .as_ref()
            .filter(|nearing| nearing.key == easel.key && nearing.goes.size == easel.seeing.size)
            .map_or_else(
                || easel.clone(),
                |nearing| Easel::laid(&easel.key, easel.view, nearing.goes),
            )
    }

    pub(super) fn near(&mut self, now: Instant) {
        let Some(nearing) = self.nearing.take() else {
            return;
        };

        let Some(seeing) = self
            .canvases
            .get_mut(&nearing.key)
            .filter(|seeing| seeing.size == nearing.goes.size)
        else {
            return;
        };

        let gone = now.saturating_duration_since(nearing.last).as_secs_f32();
        let share = 1.0 - (-gone / self.settled.glides_in.as_secs_f32().max(f32::EPSILON)).exp();

        *seeing = seeing.nearer_to(&nearing.goes, share);

        if *seeing != nearing.goes {
            self.nearing = Some(Nearing {
                last: now,
                ..nearing
            });
        }

        self.is_stale = true;
    }
}

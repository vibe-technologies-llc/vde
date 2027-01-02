use std::time::Instant;

use vde_core::Edge;
use vde_widgets::{Rect, Sketch, mixed};

use super::{Face, inner_side};
use crate::{
    app::{App, Place},
    page::round_of_a_bar,
};

#[derive(Clone, Copy, Debug)]
pub struct Afloat {
    share: f32,
    glide: Option<(f32, Instant)>,
    is_touched: bool,
    is_crowded: bool,
    has_floated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Strip {
    edge: Edge,
    thickness: f32,
    round: f32,
    floats: f32,
}

impl Default for Afloat {
    fn default() -> Self {
        Self {
            share: 1.0,
            glide: None,
            is_touched: false,
            is_crowded: false,
            has_floated: false,
        }
    }
}

impl Afloat {
    const fn goal(&self) -> f32 {
        if self.is_crowded { 0.0 } else { 1.0 }
    }

    pub const fn is_gliding(&self) -> bool {
        self.glide.is_some()
    }
}

impl Strip {
    fn lies_in(&self, whole: Rect, share: f32) -> Rect {
        let deep = match self.edge {
            Edge::Top | Edge::Bottom => whole.height,
            Edge::Left | Edge::Right => whole.width,
        };
        let off = (self.floats * share)
            .round()
            .min((deep - self.thickness).max(0.0));

        match self.edge {
            Edge::Top => Rect::new(off, off, whole.width - 2.0 * off, self.thickness),
            Edge::Bottom => Rect::new(
                off,
                whole.height - self.thickness - off,
                whole.width - 2.0 * off,
                self.thickness,
            ),
            Edge::Left => Rect::new(off, off, self.thickness, whole.height - 2.0 * off),
            Edge::Right => Rect::new(
                whole.width - self.thickness - off,
                off,
                self.thickness,
                whole.height - 2.0 * off,
            ),
        }
    }

    fn with_its_edge(&self, whole: Rect, strip: Rect) -> Rect {
        match self.edge {
            Edge::Top => Rect::new(0.0, 0.0, whole.width, strip.bottom()),
            Edge::Bottom => Rect::new(0.0, strip.y, whole.width, whole.height - strip.y),
            Edge::Left => Rect::new(0.0, 0.0, strip.right(), whole.height),
            Edge::Right => Rect::new(strip.x, 0.0, whole.width - strip.x, whole.height),
        }
    }

    fn open_at_its_edge(&self, strip: Rect, by: f32) -> Rect {
        let (across, along) = (
            Rect::new(
                strip.x - by,
                strip.y,
                strip.width + 2.0 * by,
                strip.height + by,
            ),
            Rect::new(
                strip.x,
                strip.y - by,
                strip.width + by,
                strip.height + 2.0 * by,
            ),
        );

        match self.edge {
            Edge::Bottom => across,
            Edge::Top => across.moved(0.0, -by),
            Edge::Right => along,
            Edge::Left => along.moved(-by, 0.0),
        }
    }
}

impl<A: App> Face<A> {
    fn strip(&self) -> Option<Strip> {
        let Place::Panel {
            edge,
            thickness,
            bearing,
            ..
        } = self.app.place()
        else {
            return None;
        };

        let window = self.extent.window();
        let deep = match edge {
            Edge::Top | Edge::Bottom => window.height,
            Edge::Left | Edge::Right => window.width,
        };
        let thick = self.extent.pixels(thickness) as f32;

        (bearing.floats > 0 || self.afloat.has_floated && deep > thick).then(|| Strip {
            edge,
            thickness: thick,
            round: round_of_a_bar(thickness as f32),
            floats: self.extent.pixels(bearing.floats) as f32,
        })
    }

    pub(super) fn is_afloat(&self) -> bool {
        self.strip().is_some()
    }

    pub(super) fn where_it_floats(&self, whole: Rect) -> Option<Rect> {
        Some(self.strip()?.lies_in(whole, self.afloat.share))
    }

    pub(super) fn where_its_strip_takes_input(&self) -> Option<Rect> {
        let extent = self.extent.window();
        let whole = Rect::new(0.0, 0.0, extent.width, extent.height);
        let strip = self.strip()?;

        Some(strip.with_its_edge(whole, strip.lies_in(whole, self.afloat.share)))
    }

    pub const fn is_crowded(&mut self, is_crowded: bool) {
        self.afloat.is_touched = is_crowded;
    }

    fn make_way_or_come_back(&mut self, now: Instant) {
        let Place::Panel { yields, .. } = self.app.place() else {
            return;
        };
        let is_crowded = self.afloat.is_touched && yields;

        if !self.is_afloat() {
            self.afloat = Afloat {
                is_touched: self.afloat.is_touched,
                is_crowded,
                ..Afloat::default()
            };
            self.afloat.share = self.afloat.goal();
            return;
        }

        self.afloat.has_floated = true;

        if self.afloat.is_crowded != is_crowded {
            self.afloat.is_crowded = is_crowded;
            self.afloat.glide = Some((self.afloat.share, now));
        }
    }

    pub(super) fn drift(&mut self, now: Instant) {
        self.make_way_or_come_back(now);

        let Some((from, since)) = self.afloat.glide else {
            return;
        };
        let lasts = self.settled.drifts_in;

        let gone = if lasts.is_zero() {
            1.0
        } else {
            (now.saturating_duration_since(since).as_secs_f32() / lasts.as_secs_f32()).min(1.0)
        };
        let eased = 1.0 - (1.0 - gone).powi(3);
        let goal = self.afloat.goal();

        self.afloat.share = from + (goal - from) * eased;
        self.is_stale = true;

        if gone >= 1.0 {
            self.afloat.share = goal;
            self.afloat.glide = None;
        }
    }

    pub(super) fn draw_the_strip(&self, on: &mut Sketch<'_>) {
        const SHADE: f32 = 0.35;
        const OF_THE_LINE: f32 = 0.09;

        let Some(strip) = self.strip() else {
            return;
        };
        let share = if strip.floats > 0.0 {
            self.afloat.share
        } else {
            0.0
        };
        let lies = self.room.window;
        let (ground, line) = (on.wear.ground, on.wear.line);
        let thin = on.thin();

        let radius = (on.of(strip.round) * share).round();

        if share > 0.0 {
            on.shade(lies, strip.floats * 1.5, SHADE * share);
        }

        on.fill(lies, ground, radius);

        if share > 0.0 {
            let rim = strip.open_at_its_edge(lies, thin * (1.0 - share));

            on.border(rim, line, radius, thin);
        } else {
            let quiet = mixed(ground, on.wear.text, OF_THE_LINE);

            on.fill(inner_side(strip.edge, lies, thin), quiet, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Edge;
    use vde_widgets::Rect;

    use super::Strip;

    const WHOLE: Rect = Rect::new(0.0, 0.0, 1000.0, 68.0);

    #[test]
    fn a_strip_glides_from_its_edge_and_its_input_always_reaches_it() {
        let strip = Strip {
            edge: Edge::Bottom,
            thickness: 48.0,
            round: 12.0,
            floats: 8.0,
        };

        assert_eq!(strip.lies_in(WHOLE, 1.0), Rect::new(8.0, 12.0, 984.0, 48.0));
        assert_eq!(
            strip.lies_in(WHOLE, 0.0),
            Rect::new(0.0, 20.0, 1000.0, 48.0)
        );

        for share in [0.0, 0.5, 1.0] {
            let lies = strip.lies_in(WHOLE, share);
            let takes = strip.with_its_edge(WHOLE, lies);

            assert_eq!(takes.y, lies.y);
            assert_eq!(takes.bottom(), WHOLE.bottom());
            assert_eq!(takes.width, WHOLE.width);
        }
    }

    #[test]
    fn a_strip_at_the_left_stands_off_the_left_the_top_and_the_bottom() {
        let whole = Rect::new(0.0, 0.0, 68.0, 800.0);
        let strip = Strip {
            edge: Edge::Left,
            thickness: 48.0,
            round: 12.0,
            floats: 8.0,
        };

        assert_eq!(strip.lies_in(whole, 1.0), Rect::new(8.0, 8.0, 48.0, 784.0));
        assert_eq!(
            strip.with_its_edge(whole, strip.lies_in(whole, 1.0)),
            Rect::new(0.0, 0.0, 56.0, 800.0)
        );
    }
}

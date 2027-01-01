use vde_widgets::{Rect, Sketch, mixed};

use super::{Element, Look, Page};

pub const LANE: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarOf {
    Page,
    Region(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bar {
    pub lane: Rect,
    pub thumb: Rect,
    most: f32,
    is_across: bool,
}

impl Bar {
    pub fn drawn(
        of: BarOf,
        view: Rect,
        lane: Rect,
        scrolled: (f32, f32),
        look: &Look<'_>,
        on: &mut Sketch<'_>,
    ) -> Option<Self> {
        Self::drawn_along(false, of, view, lane, scrolled, look, on)
    }

    pub fn drawn_across(
        of: BarOf,
        view: Rect,
        lane: Rect,
        scrolled: (f32, f32),
        look: &Look<'_>,
        on: &mut Sketch<'_>,
    ) -> Option<Self> {
        Self::drawn_along(true, of, view, lane, scrolled, look, on)
    }

    fn drawn_along(
        is_across: bool,
        of: BarOf,
        view: Rect,
        lane: Rect,
        (scrolled, most): (f32, f32),
        look: &Look<'_>,
        on: &mut Sketch<'_>,
    ) -> Option<Self> {
        const SHORTEST: f32 = 28.0;
        const THIN: f32 = 4.0;
        const WIDE: f32 = 7.0;
        const FAINT: f32 = 0.24;
        const CLEAR: f32 = 0.42;

        const FROM_THE_ENDS: f32 = 3.0;

        if most <= 0.0 {
            return None;
        }

        let away = on.of(FROM_THE_ENDS);
        let upright = turned(lane, is_across);

        let upright = Rect {
            y: upright.y + away,
            height: (upright.height - 2.0 * away).max(1.0),
            ..upright
        };

        let shown = turned(view, is_across).height;
        let height = (upright.height * shown / (shown + most))
            .max(on.of(SHORTEST))
            .min(upright.height)
            .round();
        let thumb = Rect {
            y: (upright.y + (upright.height - height) * scrolled / most).round(),
            height,
            ..upright
        };
        let lane = turned(upright, is_across);

        let is_held = look.bar_held == Some(of);
        let is_in = |rect: Rect| look.pointed.is_some_and(|(x, y)| rect.holds(x, y));

        let is_wide = is_held || look.bar_held.is_none() && is_in(lane);
        let width = on.of(if is_wide { WIDE } else { THIN });
        let share = if is_wide { CLEAR } else { FAINT };

        let drawn = turned(
            Rect {
                x: (upright.x + (upright.width - width) / 2.0).round(),
                width,
                ..thumb
            },
            is_across,
        );

        on.glow(
            ("scrolled", format!("{of:?}")),
            drawn,
            mixed(on.wear.ground, on.wear.text, share),
            width / 2.0,
            is_wide || look.bar_held.is_none() && is_in(view),
        );

        Some(Self {
            lane,
            thumb: turned(thumb, is_across),
            most,
            is_across,
        })
    }

    pub const fn along(&self, (x, y): (f32, f32)) -> f32 {
        if self.is_across { x } else { y }
    }

    pub fn length_of_the_thumb(&self) -> f32 {
        turned(self.thumb, self.is_across).height
    }

    pub fn scrolled_to(&self, start: f32) -> f32 {
        let lane = turned(self.lane, self.is_across);
        let room = (lane.height - self.length_of_the_thumb()).max(1.0);

        ((start - lane.y) / room).clamp(0.0, 1.0) * self.most
    }
}

impl<M> Page<M> {
    pub fn bar(&self, of: BarOf) -> Option<Bar> {
        match of {
            BarOf::Page => self.bar,
            BarOf::Region(place) => self.regions.get(place)?.bar,
        }
    }

    pub fn bar_at(&self, x: f32, y: f32) -> Option<BarOf> {
        (0..self.regions.len())
            .rev()
            .map(BarOf::Region)
            .chain([BarOf::Page])
            .find(|of| self.bar(*of).is_some_and(|bar| bar.lane.holds(x, y)))
    }
}

fn turned(rect: Rect, is_across: bool) -> Rect {
    if is_across {
        Rect::new(rect.y, rect.x, rect.height, rect.width)
    } else {
        rect
    }
}

pub fn room_left_for_a_bar<M>(inner: &Element<M>) -> Option<f32> {
    const LEAST: f32 = 8.0;

    match inner.bare() {
        Element::Around(room, _) if room.after >= LEAST => Some(room.after.min(LANE)),
        _ => None,
    }
}

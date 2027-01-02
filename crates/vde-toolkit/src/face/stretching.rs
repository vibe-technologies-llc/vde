use std::time::Instant;

use vde_core::Edge;
use vde_wayland::Sides;
use vde_widgets::Rect;

use super::{Face, Holding, Over, rising::Open};
use crate::app::{App, Place};

const NEAR: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Room {
    Asked,
    Given,
    Seen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretching {
    pub sides: Sides,
    aside: (f32, f32),
    size: (f32, f32),
    began: (f32, f32),
    room: Room,
}

#[derive(Clone, Copy, Debug)]
pub struct HoldsTo {
    pub is_its_end: bool,
    pub at: (f32, f32),
}

#[derive(Clone, Copy, Debug)]
struct Axis {
    from: f32,
    to: f32,
    middle: Option<f32>,
    is_held_at_the_end: bool,
}

impl Axis {
    fn length(&self) -> f32 {
        self.to - self.from
    }

    fn length_with_its_end_at(&self, end: f32) -> f32 {
        let length = end - self.from;

        match self.middle {
            Some(middle) if middle - length / 2.0 > self.from + 0.5 => 2.0 * (end - middle),
            _ => length,
        }
    }

    fn length_with_its_start_at(&self, start: f32) -> f32 {
        let length = self.to - start;

        match self.middle {
            Some(middle) if middle + length / 2.0 < self.to - 0.5 => 2.0 * (middle - start),
            _ => length,
        }
    }

    fn start_of(&self, length: f32) -> f32 {
        let last = (self.to - length).max(self.from);

        match self.middle {
            Some(middle) => (middle - length / 2.0).round().clamp(self.from, last),
            None if self.is_held_at_the_end => last,
            None => self.from,
        }
    }
}

impl<A: App> Face<A> {
    pub fn grip_of_the_leaf(&self) -> u32 {
        if self.leaf_that_stretches().is_some() {
            NEAR as u32
        } else {
            0
        }
    }

    pub(super) fn sides_of_the_leaf_at(&self, (x, y): (f32, f32)) -> Option<Sides> {
        const NEAR_A_CORNER: f32 = 18.0;

        let open = self.leaf_that_stretches()?;
        let card = self.put?;
        let (near, corner) = (self.measure.of(NEAR), self.measure.of(NEAR_A_CORNER));

        if !card.inset(-near).holds(x, y) {
            return None;
        }

        let free = self.free_sides(open, card);
        let within = |by: f32| Sides {
            left: free.left && x < card.x + by,
            right: free.right && x >= card.right() - by,
            top: free.top && y < card.y + by,
            bottom: free.bottom && y >= card.bottom() - by,
        };
        let (close, wide) = (within(near), within(corner));

        let across = close.left || close.right;
        let down = close.top || close.bottom;

        (across || down).then_some(Sides {
            left: close.left || down && wide.left,
            right: close.right || down && wide.right,
            top: close.top || across && wide.top,
            bottom: close.bottom || across && wide.bottom,
        })
    }

    pub(super) fn take_a_side_of_the_leaf(
        &mut self,
        sides: Sides,
        (x, y): (f32, f32),
        is_again: bool,
        now: Instant,
    ) {
        let Some(card) = self.put else {
            return;
        };
        let Some(stretches) = self
            .leaf_that_stretches()
            .and_then(|open| self.app.stretches(open.name))
        else {
            return;
        };

        if is_again {
            self.say((stretches.told)(None), now);
            return;
        }

        let most = self.measure_for_what_is_raised().of(stretches.most);
        let size = (card.width, card.height);

        self.holding = Some(Holding::Stretched(Stretching {
            sides,
            aside: (
                x - if sides.left { card.x } else { card.right() },
                y - if sides.top { card.y } else { card.bottom() },
            ),
            size,
            began: size,
            room: if size.0 + 1.0 >= most && size.1 + 1.0 >= most {
                Room::Seen
            } else {
                Room::Asked
            },
        }));
        self.is_stale = true;
    }

    pub(super) fn stretch_the_leaf(&mut self, (x, y): (f32, f32)) {
        let Some(Holding::Stretched(held)) = self.holding else {
            return;
        };
        let (Some(put), Some(open)) = (self.put, self.leaf_that_stretches()) else {
            return;
        };
        let Some(stretches) = self.app.stretches(open.name) else {
            return;
        };

        if held.room != Room::Seen {
            return;
        }

        let measure = self.measure_for_what_is_raised();
        let (least, most) = (measure.of(stretches.least), measure.of(stretches.most));
        let (across, down) = self.axes(open, put);
        let (x, y) = (x - held.aside.0, y - held.aside.1);

        let fitting = |length: f32, room: f32| {
            length
                .round()
                .clamp(least.min(room), most.min(room).max(least.min(room)))
        };

        let width = match held.sides {
            Sides { left: true, .. } => across.length_with_its_start_at(x),
            Sides { right: true, .. } => across.length_with_its_end_at(x),
            _ => held.size.0,
        };
        let height = match held.sides {
            Sides { top: true, .. } => down.length_with_its_start_at(y),
            Sides { bottom: true, .. } => down.length_with_its_end_at(y),
            _ => held.size.1,
        };

        self.holding = Some(Holding::Stretched(Stretching {
            size: (
                fitting(width, across.length()),
                fitting(height, down.length()),
            ),
            ..held
        }));
        self.is_risen_unseen = true;
    }

    pub(super) fn let_go_of_the_leaf(&mut self, held: Stretching, now: Instant) {
        let scale = self.measure_for_what_is_raised().scale;
        let told = self
            .leaf_that_stretches()
            .filter(|_| held.size != held.began)
            .and_then(|open| self.app.stretches(open.name))
            .map(|stretches| {
                (stretches.told)(Some((
                    (held.size.0 / scale).round(),
                    (held.size.1 / scale).round(),
                )))
            });

        if let Some(told) = told {
            self.say(told, now);
        }

        self.is_stale = true;
    }

    pub(super) const fn is_given_room(&mut self) {
        if let Some(Holding::Stretched(held)) = &mut self.holding
            && matches!(held.room, Room::Asked)
        {
            held.room = Room::Given;
        }
    }

    pub const fn is_seen_where_it_was_put(&mut self) {
        if let Some(Holding::Stretched(held)) = &mut self.holding
            && matches!(held.room, Room::Given)
        {
            held.room = Room::Seen;
        }
    }

    pub(super) const fn stretched(&self) -> Option<Stretching> {
        match self.holding {
            Some(Holding::Stretched(held)) => Some(held),
            _ => None,
        }
    }

    pub(super) fn largest_while_stretched(&self, open: &Open<A::Message>) -> Option<f32> {
        self.stretched()?;

        let most = self.app.stretches(open.name)?.most;

        Some(self.measure_for_what_is_raised().of(most).round())
    }

    pub(super) fn card_within(&self, open: &Open<A::Message>, put: Rect, card: Rect) -> Rect {
        const ROUNDED_BY: f32 = 2.0;

        if open.beside.is_none() {
            return put;
        }

        let (width, height) = match (open.windows(), self.stretched()) {
            (Some(arranged), _) => {
                let measure = self.measure_for_what_is_raised();
                let (wide, tall) = arranged.shown.size;

                (measure.of(wide).round(), measure.of(tall).ceil())
            }

            (None, Some(held)) => held.size,
            (None, None) => (card.width, card.height),
        };

        if put.width - width < ROUNDED_BY && put.height - height < ROUNDED_BY {
            return put;
        }

        let (across, down) = self.axes(open, put);

        let (width, height) = (width.min(across.length()), height.min(down.length()));

        Rect::new(across.start_of(width), down.start_of(height), width, height)
    }

    pub(super) fn holds_to(&self, open: &Open<A::Message>, card: Rect) -> HoldsTo {
        let (_, down) = self.axes(open, self.put.unwrap_or(card));

        HoldsTo {
            is_its_end: down.is_held_at_the_end,
            at: (
                card.x,
                match down.middle {
                    Some(middle) => middle.round(),
                    None if down.is_held_at_the_end => down.to,
                    None => down.from,
                },
            ),
        }
    }

    fn leaf_that_stretches(&self) -> Option<&Open<A::Message>> {
        match &self.over {
            Some(Over::Leaf(open)) if self.app.stretches(open.name).is_some() => Some(open),
            _ => None,
        }
    }

    fn axes(&self, open: &Open<A::Message>, put: Rect) -> (Axis, Axis) {
        let ratio = self.risen_factor() / self.extent.factor();
        let beside = open.beside.unwrap_or(put);
        let edge = match self.app.place() {
            Place::Panel { edge, .. } => Some(edge),
            _ => None,
        };
        let is_upright = matches!(edge, Some(Edge::Left | Edge::Right));

        (
            Axis {
                from: match edge {
                    Some(Edge::Left) => put.x.max(beside.right() * ratio),
                    _ => put.x,
                },
                to: match edge {
                    Some(Edge::Right) => put.right().min(beside.x * ratio),
                    _ => put.right(),
                },
                middle: (edge.is_some() && !is_upright)
                    .then_some((beside.x + beside.width / 2.0) * ratio),
                is_held_at_the_end: edge == Some(Edge::Right),
            },
            Axis {
                from: match edge {
                    Some(Edge::Top) => put.y.max(beside.bottom() * ratio),
                    _ => put.y,
                },
                to: match edge {
                    Some(Edge::Bottom) => put.bottom().min(beside.y * ratio),
                    _ => put.bottom(),
                },
                middle: is_upright.then_some((beside.y + beside.height / 2.0) * ratio),
                is_held_at_the_end: edge == Some(Edge::Bottom)
                    || edge.is_none() && lies_above(put, beside, ratio),
            },
        )
    }

    fn free_sides(&self, open: &Open<A::Message>, card: Rect) -> Sides {
        const PUSHED_BY: f32 = 1.5;

        let (across, down) = self.axes(open, card);
        let free = |axis: Axis| match axis.middle {
            None => (axis.is_held_at_the_end, !axis.is_held_at_the_end),

            Some(middle) => {
                let half = (axis.to - axis.from) / 2.0;

                (
                    middle - half > axis.from - PUSHED_BY,
                    middle + half < axis.to + PUSHED_BY,
                )
            }
        };

        let ((left, right), (top, bottom)) = (free(across), free(down));

        Sides {
            left,
            right,
            top,
            bottom,
        }
    }
}

fn lies_above(put: Rect, beside: Rect, ratio: f32) -> bool {
    put.y + put.height / 2.0 < (beside.y + beside.height / 2.0) * ratio
}

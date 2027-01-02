use vde_aloud::Role;
use vde_widgets::{Coming, Entrance, Icon, Ink, Measure, Rect, mixed, named};

use super::{BEFORE_THE_TEXT, CONTROL, Deed, Pen, RADIUS};
use crate::{
    element::{Tick, Ticked},
    heard::Label,
};

const CELL: f32 = 24.0;
const AFTER_THE_WORDS: f32 = 6.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_tick(&mut self, tick: &Tick<M>, rect: Rect, who: u64) {
        const POINTED: f32 = 0.07;
        const HELD: f32 = 0.13;

        let wear = *self.on.wear;
        let cell = Rect {
            width: self.on.of(CELL).min(rect.width),
            ..rect
        }
        .centered(self.on.of(CELL), self.on.of(CELL));
        let whole = if tick.text.is_empty() { cell } else { rect };

        let deed = self.deed_within(tick.means.as_ref());
        let can_be_pressed = !matches!(deed, Deed::Nothing);
        let is_pointed = can_be_pressed && self.is_pointed(whole);
        let is_held = is_pointed && self.look.held == Some(who);

        let radius = if tick.text.is_empty() {
            self.on.of(RADIUS + 1.0)
        } else {
            self.on.of(RADIUS)
        };
        let over = mixed(self.behind, wear.text, POINTED);
        let pushed = mixed(self.behind, wear.text, HELD);

        let behind = if is_held {
            pushed
        } else if is_pointed {
            over
        } else {
            self.behind
        };

        self.on.glow(("tick", who), whole, over, radius, is_pointed);
        self.on
            .glow(("held tick", who), whole, pushed, radius, is_held);
        self.draw_the_box(tick.ticked, cell, can_be_pressed, behind, who);

        if !tick.text.is_empty() {
            let left = cell.right() + self.on.of(BEFORE_THE_TEXT);
            let text = Rect {
                x: left,
                width: (rect.right() - left).max(0.0),
                ..rect
            };
            let ink = if can_be_pressed { wear.text } else { wear.dim };

            self.on.left(text, &tick.text, Ink::of(ink, behind));
        }

        self.ring(who, whole);
        self.call(who, || {
            let label = Label::of(Role::CheckBox, tick.text.as_str());

            if tick.ticked == Ticked::Partly {
                label.turned(false).partly()
            } else {
                label.turned(tick.ticked == Ticked::Yes)
            }
        });
        self.target(who, whole, deed, None);

        if self.picks.is_some()
            && let Some(target) = self.targets.last_mut()
        {
            target.is_passed_by_keys = true;
        }
    }

    pub(super) fn deed_within(&self, means: Option<&M>) -> Deed<M> {
        match (means, self.picks) {
            (Some(means), Some((list, at))) => Deed::Within {
                means: means.clone(),
                list,
                at,
            },

            (Some(means), None) => Deed::Say(means.clone()),
            (None, _) => Deed::Nothing,
        }
    }

    fn draw_the_box(
        &mut self,
        ticked: Ticked,
        cell: Rect,
        can_be_pressed: bool,
        behind: vde_core::Rgb,
        who: u64,
    ) {
        const SIDE: f32 = 16.0;
        const CORNER: f32 = 5.0;
        const OUTLINE: f32 = 1.5;
        const SIGN: f32 = 11.0;
        const SEEN_IN_SATIN: f32 = 0.6;

        let wear = *self.on.wear;
        let side = self.on.of(SIDE);
        let at = Rect::new(
            cell.x + (cell.width - side) * 0.5,
            cell.y + (cell.height - side) * 0.5,
            side,
            side,
        );

        let corner = self.on.of(CORNER);
        let fill = if can_be_pressed {
            wear.accent
        } else {
            wear.dim
        };
        let is_filled = ticked != Ticked::No;

        if !is_filled {
            let outline = if can_be_pressed { wear.faint } else { wear.dim };

            if wear.is_satin {
                let edge = mixed(behind, outline, SEEN_IN_SATIN);

                self.on.sunk(at, outline, corner);
                self.on.border(at, edge, corner, self.on.thin());
            } else {
                self.on.border(at, outline, corner, self.on.of(OUTLINE));
            }
        }

        self.on
            .glow(("filled tick", who), at, fill, corner, is_filled);

        let icon = match ticked {
            Ticked::No => return,
            Ticked::Partly => Icon::Minus,
            Ticked::Yes => Icon::Check,
        };
        let ink = if can_be_pressed {
            wear.on_accent
        } else {
            behind
        };

        self.on.come(Coming {
            is_there_with_what_holds_it: true,
            ..Coming::from(Entrance::Of(named(("ticked", who, icon))), (0.0, 0.0))
        });
        self.on.icon_within(at, SIGN, icon, ink, fill);
        self.on.entered();
    }
}

pub fn wide_of_a_tick<M>(tick: &Tick<M>, measure: &Measure) -> f32 {
    if tick.text.is_empty() {
        measure.of(CELL)
    } else {
        measure.of(CELL + BEFORE_THE_TEXT + AFTER_THE_WORDS) + measure.width_of(&tick.text).ceil()
    }
}

pub fn tall_of_a_tick<M>(tick: &Tick<M>, measure: &Measure) -> f32 {
    if tick.text.is_empty() {
        measure.of(CELL)
    } else {
        measure
            .of(CONTROL)
            .max(super::line_height(vde_widgets::Size::Plain, measure))
    }
}

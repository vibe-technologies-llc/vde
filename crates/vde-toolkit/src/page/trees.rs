use vde_core::Rgb;
use vde_widgets::{Coming, Entrance, Icon, Measure, Rect, mixed, named};

use super::{ASIDE, Deed, Pen, RADIUS, tall};
use crate::{
    element::{Branch, Element},
    heard::Label,
    words,
};

const WIDE: f32 = 12.0;
const STEP: f32 = 22.0;
const FIRST: f32 = 19.0;

#[derive(Clone)]
pub struct Leading<M> {
    pub depth: usize,
    unfolds: Option<(bool, M)>,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn indent_of(&self, depth: usize) -> f32 {
        self.on.of(FIRST + depth as f32 * STEP)
    }

    pub(super) fn draw_what_leads(
        &mut self,
        leads: &Leading<M>,
        (row, indent): (Rect, f32),
        behind: Rgb,
        who: u64,
    ) {
        let Some((is_unfolded, means)) = &leads.unfolds else {
            return;
        };
        let at = Rect {
            x: row.x + indent - self.on.of(ASIDE),
            width: self.on.of(WIDE),
            ..row
        };
        let outer = std::mem::replace(&mut self.behind, behind);

        self.draw_what_unfolds(*is_unfolded, means, at, named((who, "unfolds")));
        self.behind = outer;
    }

    pub(super) fn draw_a_branch(
        &mut self,
        branch: &Branch<M>,
        row: &Element<M>,
        rect: Rect,
        who: u64,
    ) {
        const POINTED: f32 = 0.07;

        if matches!(row.bare(), Element::Line(_)) {
            self.leads = Some(Leading {
                depth: branch.depth,
                unfolds: branch.unfolds.clone(),
            });
            self.draw(row, rect, named((who, "branch")));
            self.leads = None;
            return;
        }

        let room = Rect {
            y: rect.y + ((rect.height - tall(row, rect.width, self.on.measure)) / 2.0).round(),
            ..rect
        };

        let Some((list, at)) = self.picks else {
            self.draw(row, room, named((who, "branch")));
            return;
        };

        let (menu, is_chosen) = self
            .targets
            .iter()
            .find(|target| target.who == list)
            .map_or((None, false), |target| {
                let is_chosen = matches!(&target.deed, Deed::Picks(listed)
                    if listed.picks.chosen.holds(at));

                (target.menu.clone(), is_chosen)
            });
        let deed = self.deed_of(None, menu.as_ref());
        let rest = if is_chosen {
            self.chosen_colour()
        } else {
            self.behind
        };
        let over = mixed(rest, self.on.wear.text, POINTED);
        let radius = self.on.of(RADIUS);

        let behind = self.light(who, rect, (rest, over), radius, true);
        let outer = std::mem::replace(&mut self.behind, behind);

        self.target(who, rect, deed, menu);
        self.draw(row, room, named((who, "branch")));
        self.behind = outer;
    }

    pub(super) fn draw_what_unfolds(&mut self, is_unfolded: bool, means: &M, rect: Rect, who: u64) {
        const POINTED: f32 = 0.07;
        const HELD: f32 = 0.13;
        const SIGN: f32 = 12.0;
        const AROUND_THE_SIGN: f32 = 4.0;

        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS + 1.0);
        let around = self.on.of(AROUND_THE_SIGN);
        let at = rect;
        let rect = Rect {
            x: rect.x - around,
            width: rect.width + 2.0 * around,
            ..rect
        };
        let is_pointed = self.is_pointed(rect);
        let is_held = is_pointed && self.look.held == Some(who);

        let over = mixed(self.behind, wear.text, POINTED);
        let pushed = mixed(self.behind, wear.text, HELD);

        let behind = if is_held {
            pushed
        } else if is_pointed {
            over
        } else {
            self.behind
        };

        self.on
            .glow(("unfolds", who), rect, over, radius, is_pointed);
        self.on
            .glow(("held unfolds", who), rect, pushed, radius, is_held);

        let icon = if is_unfolded { Icon::Down } else { Icon::Right };

        self.on.come(Coming {
            is_there_with_what_holds_it: true,
            ..Coming::from(Entrance::Of(named(("unfolded", who, icon))), (0.0, 0.0))
        });
        self.on.icon_within(at, SIGN, icon, wear.faint, behind);
        self.on.entered();

        self.call(who, || {
            let name = if is_unfolded {
                words::hide_what_is_in_it()
            } else {
                words::show_what_is_in_it()
            };

            Label::named(name)
        });
        self.target(who, rect, self.deed_within(Some(means)), None);

        if self.picks.is_some()
            && let Some(target) = self.targets.last_mut()
        {
            target.is_passed_by_keys = true;
        }

        self.ring(who, rect);
    }
}

pub fn wide_of_what_unfolds(measure: &Measure) -> f32 {
    measure.of(WIDE)
}

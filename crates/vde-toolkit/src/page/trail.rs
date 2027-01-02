use vde_widgets::{Icon, Ink, Rect, Size, named};

use super::{Deed, Pen, RADIUS};
use crate::{
    element::{Crumb, Trail},
    heard::Label,
};

const AROUND: f32 = 5.0;
const APART: f32 = 14.0;
const BEFORE_WHAT_IS_TOLD: f32 = 12.0;
const KEPT_FOR_WHAT_IS_TOLD: f32 = 120.0;
const MOST_PARENTS: usize = 2;
const LOWER_THAN_THE_NAME: f32 = 2.0;
const LEFT_OUT: &str = "…";

struct Steps {
    first: usize,
    wides: Vec<f32>,
    is_cut: bool,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_trail(&mut self, trail: &Trail<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let around = self.on.of(AROUND);
        let wide_as = |size, is_bold, text: &str| {
            self.on.measure.width_as(size, is_bold, text).ceil() + 2.0 * around
        };

        let name_wide = wide_as(Size::Large, true, &trail.name);
        let told = if trail.about.is_empty() {
            0.0
        } else {
            wide_as(Size::Plain, false, &trail.about) - 2.0 * around
                + self.on.of(BEFORE_WHAT_IS_TOLD)
        };
        let kept = told.max(self.on.of(KEPT_FOR_WHAT_IS_TOLD));

        let steps = self.steps_shown(&trail.parents, rect.width - name_wide - kept);
        let mut left = rect.x - around;

        if steps.is_cut {
            let hidden = steps.first.saturating_sub(1);

            left = self.draw_a_parent(
                (LEFT_OUT, &trail.parents[hidden]),
                Rect {
                    x: left,
                    width: wide_of_what_is_left_out(self, around),
                    ..rect
                },
                named((who, "step", hidden)),
            );
        }

        for (place, parent) in trail.parents.iter().enumerate().skip(steps.first) {
            left = self.draw_a_parent(
                (&parent.text, parent),
                Rect {
                    x: left,
                    width: steps.wides[place],
                    ..rect
                },
                named((who, "step", place)),
            );
        }

        let most = (rect.right() - told - left).max(0.0);
        let name = Rect {
            x: left,
            width: name_wide.min(most),
            ..rect
        };
        let who = named((who, "name"));
        let deed = trail
            .means
            .as_ref()
            .map_or(Deed::Nothing, |means| Deed::Say(means.clone()));
        let can_be_pressed = !matches!(deed, Deed::Nothing);

        let behind = self.light(
            who,
            name,
            (self.behind, self.behind),
            self.on.of(RADIUS),
            can_be_pressed,
        );

        self.on.left(
            within(name, around),
            &trail.name,
            Ink::of(wear.text, behind).sized(Size::Large).bold(),
        );
        self.call(who, || {
            Label::named(trail.name.clone()).about(trail.about.clone())
        });
        self.target(who, name, deed, trail.menu.clone());
        self.ring(who, name);

        if told > 0.0 {
            let x = name.right() + self.on.of(BEFORE_WHAT_IS_TOLD) - around;

            self.on.left(
                self.lower(Rect {
                    x,
                    width: (rect.right() - x).max(0.0),
                    ..rect
                }),
                &trail.about,
                Ink::of(self.colour_of(trail.about_tone), self.behind),
            );
        }
    }

    fn lower(&self, rect: Rect) -> Rect {
        Rect {
            y: rect.y + self.on.of(LOWER_THAN_THE_NAME).round(),
            ..rect
        }
    }

    fn steps_shown(&self, parents: &[Crumb<M>], room: f32) -> Steps {
        let around = self.on.of(AROUND);
        let apart = self.on.of(APART);

        let wides: Vec<f32> = parents
            .iter()
            .map(|parent| {
                self.on
                    .measure
                    .width_as(Size::Plain, false, &parent.text)
                    .ceil()
                    + 2.0 * around
            })
            .collect();
        let whole: f32 = wides.iter().map(|wide| wide + apart).sum();

        if whole <= room && parents.len() <= MOST_PARENTS {
            return Steps {
                first: 0,
                wides,
                is_cut: false,
            };
        }

        let cut = wide_of_what_is_left_out(self, around) + apart;
        let mut left = room - cut;
        let mut first = parents.len();

        while first > 0 && parents.len() - first < MOST_PARENTS && wides[first - 1] + apart <= left
        {
            first -= 1;
            left -= wides[first] + apart;
        }

        Steps {
            is_cut: first > 0 && room >= cut,
            first,
            wides,
        }
    }

    fn draw_a_parent(&mut self, (text, step): (&str, &Crumb<M>), rect: Rect, who: u64) -> f32 {
        const SIGN: f32 = 9.0;

        let wear = *self.on.wear;
        let around = self.on.of(AROUND);
        let apart = self.on.of(APART);
        let lower = self.lower(rect);

        let pressed = lower.centered(rect.width, self.on.measure.plain.height + around);
        let behind = self.light(
            who,
            pressed,
            (self.behind, self.behind),
            self.on.of(RADIUS),
            true,
        );
        let ink = if self.is_pointed(pressed) {
            wear.text
        } else {
            wear.faint
        };

        self.on
            .left(within(lower, around), text, Ink::of(ink, behind));
        self.on.icon_within(
            Rect {
                x: rect.right(),
                width: apart,
                ..lower
            },
            SIGN,
            Icon::Right,
            wear.faint,
            self.behind,
        );
        self.call(who, || Label::named(step.text.clone()));
        self.target(
            who,
            pressed,
            Deed::Say(step.means.clone()),
            step.menu.clone(),
        );
        self.ring(who, pressed);
        rect.right() + apart
    }
}

fn wide_of_what_is_left_out<M: Clone + 'static>(pen: &Pen<'_, '_, M>, around: f32) -> f32 {
    pen.on.measure.width_as(Size::Plain, false, LEFT_OUT).ceil() + 2.0 * around
}

fn within(rect: Rect, around: f32) -> Rect {
    Rect {
        x: rect.x + around,
        width: (rect.width - 2.0 * around).max(0.0),
        ..rect
    }
}

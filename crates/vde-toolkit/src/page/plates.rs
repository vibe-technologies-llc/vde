use vde_aloud::Role;
use vde_core::Rgb;
use vde_widgets::{Icon, Ink, Measure, Rect, Size, mixed};

use super::{ASIDE, CONTROL, Deed, ICON, OVER_THE_MAIN_ONE, Pen, RADIUS, line_height, named};
use crate::{
    element::{End, Plate, SecretTyping},
    heard::Label,
    words,
};

pub const PILL: f32 = 42.0;
pub const PILL_WIDE: f32 = 300.0;

const PLATE: f32 = 44.0;
const SIGN: f32 = 18.0;
const PICTURE: f32 = 26.0;
const SWITCH: (f32, f32) = (42.0, 24.0);
const PRESS: f32 = 30.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_plate(&mut self, plate: &Plate<M>, rect: Rect, who: u64) {
        let deed = match &plate.end {
            End::Switch(_, means) | End::Turning(_, means) => Deed::Say(means.clone()),
            _ => self.deed_of(plate.means.as_ref(), plate.menu.as_ref()),
        };
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS + 1.0);
        let can_be_pressed = !matches!(deed, Deed::Nothing);
        let chosen = mixed(self.behind, wear.accent, 0.2);

        let rest = if plate.is_chosen { chosen } else { self.behind };
        let mut behind = rest;

        if self.is_seen(rect) {
            if plate.is_chosen {
                self.on.fill(rect, chosen, radius);
            }

            behind = self.light(who, rect, (rest, rest), radius, can_be_pressed);
            self.ring(who, rect);
        }

        self.call(who, || label_of_a_plate(plate));
        self.target(who, rect, deed, plate.menu.clone());

        let aside = self.on.of(ASIDE);
        let right = self.draw_the_end(plate, rect, behind, who);
        let side = self.on.of(if plate.picture.is_some() {
            PICTURE
        } else {
            SIGN
        });

        let sign = Rect {
            x: rect.x + aside,
            width: side,
            ..rect
        };

        if let Some(picture) = &plate.picture {
            self.on.picture_amid(sign, side, picture);
        } else {
            let ink = if plate.is_chosen {
                wear.accent_ink
            } else {
                mixed(wear.text, wear.faint, 0.3)
            };

            self.on.icon_within(sign, SIGN, plate.icon, ink, behind);
        }

        let left = sign.right() + aside;
        let row = Rect {
            x: left,
            width: (right - left).max(0.0),
            ..rect
        };
        let ink = Ink::of(self.colour_of(plate.tone), behind);

        if plate.about.is_empty() {
            self.on.left(row, &plate.text, ink);
            return;
        }

        let first = line_height(Size::Plain, self.on.measure);
        let second = line_height(Size::Small, self.on.measure);

        let top = (row.y + (row.height - first - second) / 2.0).round();

        self.on.left(
            Rect {
                y: top,
                height: first,
                ..row
            },
            &plate.text,
            ink,
        );
        self.on.left(
            Rect {
                y: top + first,
                height: second,
                ..row
            },
            &plate.about,
            Ink::of(wear.faint, behind).small(),
        );
    }

    fn draw_the_end(&mut self, plate: &Plate<M>, rect: Rect, behind: Rgb, who: u64) -> f32 {
        let wear = *self.on.wear;
        let aside = self.on.of(ASIDE);
        let edge = rect.right() - aside;

        match &plate.end {
            End::Nothing => edge,

            End::Told(text) => {
                let room = Rect {
                    x: rect.x + rect.width * 0.4,
                    width: rect.width * 0.6 - aside,
                    ..rect
                };

                edge - self
                    .on
                    .right(room, text, Ink::of(wear.faint, behind).small())
                    - aside
            }

            End::Icon(icon) => {
                let side = self.on.of(ICON);
                let at = Rect {
                    x: edge - side,
                    width: side,
                    ..rect
                };
                let ink = if plate.is_chosen {
                    wear.accent_ink
                } else {
                    wear.faint
                };

                self.on.icon_within(at, ICON, *icon, ink, behind);
                at.x - aside
            }

            End::Switch(is_on, _) | End::Turning(is_on, _) => {
                let (wide, tall) = (self.on.of(SWITCH.0), self.on.of(SWITCH.1));

                let at = Rect {
                    x: edge - wide,
                    width: wide,
                    ..rect
                }
                .centered(wide, tall);

                self.draw_the_switch(who, *is_on, at, rect);

                if matches!(plate.end, End::Turning(..)) {
                    return self.draw_what_works_before(at) - aside;
                }

                at.x - aside
            }

            End::Press(text, means) => {
                let who = named((who, "end"));
                let wide = self.on.measure.width_as(Size::Small, false, text) + 2.0 * aside;
                let at = Rect {
                    x: edge - wide,
                    width: wide,
                    ..rect
                }
                .centered(wide, self.on.of(PRESS));
                let radius = self.on.of(RADIUS);
                let over = mixed(wear.lifted, wear.text, 0.08);

                self.on.fill(at, wear.lifted, radius);

                let behind = self.light(who, at, (wear.lifted, over), radius, true);

                self.on.middle(at, text, Ink::of(wear.text, behind).small());
                self.call(who, || {
                    Label::named(text.as_str()).about(plate.text.as_str())
                });
                self.target(who, at, Deed::Say(means.clone()), None);
                self.ring(who, at);
                at.x - aside
            }
        }
    }

    pub(super) fn draw_a_link(&mut self, text: &str, means: &M, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let is_pointed = self.is_pointed(rect);

        let ink = if is_pointed {
            wear.text
        } else {
            wear.accent_ink
        };

        let written = self.on.left(rect, text, Ink::of(ink, self.behind));
        let tall = line_height(Size::Plain, self.on.measure);

        let line = Rect::new(
            rect.x,
            (rect.y + (rect.height + tall) / 2.0 - self.on.thin()).round(),
            written,
            self.on.thin(),
        );

        let address = self.link_address.take();

        self.on.glow(("link", who), line, ink, 0.0, is_pointed);
        self.call(who, || Label::of(Role::Link, text).at_address(address));
        self.target(who, rect, Deed::Say(means.clone()), None);

        if let Some(target) = self.targets.last_mut() {
            target.is_a_link = true;
        }

        self.ring(who, rect);
    }

    pub(super) fn draw_a_pill(&mut self, typing: &SecretTyping<M>, rect: Rect, who: u64) {
        const ASIDE: f32 = 18.0;
        const AROUND_THE_BUTTON: f32 = 6.0;
        const SIGN: f32 = 15.0;

        let wear = *self.on.wear;
        let thin = self.on.thin();
        let round = rect.height / 2.0;
        let field_of = named(("typing", &typing.key));
        let is_focused = self.look.focused == Some(field_of);

        let edge = if is_focused {
            mixed(wear.line, wear.accent, 0.5)
        } else {
            wear.line
        };
        let around = self.on.of(AROUND_THE_BUTTON);
        let side = rect.height - 2.0 * around;

        let button = Rect::new(rect.right() - around - side, rect.y + around, side, side);
        let aside = self.on.of(ASIDE);

        let field = Rect {
            x: rect.x + aside,
            width: (button.x - rect.x - 2.0 * aside).max(0.0),
            ..rect
        };

        self.on.fill(rect, wear.raised, round);
        self.light_a_field(field_of, rect, wear.raised, round);
        self.on.border(rect, edge, round, thin);
        self.write_secret_in(typing, field, is_focused);

        let press = named((who, "go"));
        let is_ready = typing.entered.is_some() && !typing.text.is_empty();
        let rest = if is_ready { wear.accent } else { wear.lifted };
        let over = mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE);
        let ink = if is_ready { wear.on_accent } else { wear.faint };

        self.on.fill(button, rest, side / 2.0);

        let behind = self.light(press, button, (rest, over), side / 2.0, is_ready);

        self.on.icon_within(button, SIGN, Icon::Arrow, ink, behind);
        self.take_what_is_secret(typing, rect, field);

        if let Some(entered) = typing.entered.clone().filter(|_| is_ready) {
            let is_reached = self.look.focused == Some(press);

            self.call(press, || {
                Label::named(words::unlock()).untold_unless(is_reached)
            });
            self.target(press, button, Deed::Say(entered), None);
        }
    }

    pub(super) fn draw_a_rule(&mut self, rect: Rect) {
        let (thin, line) = (self.on.thin(), self.on.wear.line);
        let across = Rect {
            x: self.view.x,
            width: self.view.width,
            ..rect
        };

        self.on.fill(across.centered(across.width, thin), line, 0.0);
    }

    pub(super) fn draw_a_fence(&mut self, share: f32, rect: Rect) {
        let (thin, line) = (self.on.thin(), self.on.wear.line);

        self.on.fill(
            rect.centered(thin, (rect.height * share).round()),
            line,
            0.0,
        );
    }
}

fn label_of_a_plate<M>(plate: &Plate<M>) -> Label {
    match &plate.end {
        End::Switch(is_on, _) | End::Turning(is_on, _) => {
            Label::of(Role::Switch, plate.text.as_str())
                .about(plate.about.as_str())
                .turned(*is_on)
        }

        End::Told(told) if !plate.about.is_empty() => {
            Label::named(plate.text.as_str()).about(words::named_and_told(&plate.about, told))
        }

        End::Told(told) => Label::named(plate.text.as_str()).about(told.as_str()),
        _ => Label::named(plate.text.as_str()).about(plate.about.as_str()),
    }
    .chosen(plate.is_chosen)
}

pub fn tall_of_a_plate(measure: &Measure) -> f32 {
    let lines = line_height(Size::Plain, measure) + line_height(Size::Small, measure);

    measure.of(PLATE).max(lines + measure.of(6.0))
}

pub fn wide_of_a_link(text: &str, measure: &Measure) -> f32 {
    measure.width_of(text).ceil()
}

pub fn tall_of_a_link(measure: &Measure) -> f32 {
    measure.of(CONTROL).max(line_height(Size::Plain, measure))
}

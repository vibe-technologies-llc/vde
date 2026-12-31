use vde_aloud::Role;
use vde_widgets::{Entrance, Ink, Measure, Rect, Size, mixed, named};

use super::{ASIDE, Deed, Pen, line_height, tall};
use crate::{
    element::{Element, Toggle, Typing},
    heard::Label,
};

const FACT: f32 = 36.0;
const BESIDE_A_FACT: f32 = 12.0;
const ROUND_THE_FACTS: f32 = 10.0;
const ROUND_A_CARD: f32 = 9.0;
pub const AROUND_A_CARD: f32 = 4.0;
pub const TOGGLED: f32 = 30.0;
const TOGGLE_TALL: f32 = 22.0;
const TOGGLE_WIDE: f32 = 24.0;
const AROUND_A_TOGGLE: f32 = 4.0;
const ROUND_A_TOGGLE: f32 = 5.0;
const AFTER_THE_TOGGLES: f32 = 4.0;
pub const STRIP: f32 = 44.0;
const BEFORE_THE_STRIP: f32 = 12.0;
const AFTER_THE_STRIP: f32 = 8.0;
pub const QUIET: f32 = 24.0;
pub const BARE: f32 = 30.0;
pub const BESIDE_QUIET: f32 = 8.0;
const ROUND_QUIET: f32 = 6.0;
const ROUND_BARE: f32 = 8.0;

impl<M: Clone> Pen<'_, '_, M> {
    pub(super) fn draw_a_strip(&mut self, inner: &Element<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let thin = self.on.thin();
        let behind = std::mem::replace(&mut self.behind, wear.bar);
        let edge = |y| Rect {
            y,
            height: thin,
            ..rect
        };

        self.on.fill(rect, wear.bar, 0.0);
        self.on.fill(edge(rect.y), wear.line, 0.0);
        self.on.fill(edge(rect.bottom() - thin), wear.line, 0.0);

        let before = self.on.of(BEFORE_THE_STRIP);
        let width = (rect.width - before - self.on.of(AFTER_THE_STRIP)).max(1.0);
        let height = tall(inner, width, self.on.measure).min(rect.height);

        let within = Rect {
            x: rect.x + before,
            y: (rect.y + (rect.height - height) / 2.0).round(),
            width,
            height,
        };

        self.draw(inner, within, named((who, "strip")));
        self.behind = behind;
    }

    pub(super) fn draw_quiet(
        &mut self,
        text: &str,
        means: Option<&M>,
        is_small: bool,
        rect: Rect,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let deed = self.deed_of(means, None);
        let can_be_pressed = !matches!(deed, Deed::Nothing);
        let is_pointed = can_be_pressed && self.is_pointed(rect);
        let is_held = is_pointed && self.look.held == Some(who);
        let radius = self.on.of(if is_small { ROUND_QUIET } else { ROUND_BARE });

        let over = if self.behind == wear.raised || is_held {
            wear.lifted
        } else {
            wear.raised
        };
        let behind = if is_pointed { over } else { self.behind };

        let ink = match (can_be_pressed, is_small && !is_pointed) {
            (false, _) => wear.dim,
            (true, true) => wear.faint,
            (true, false) => wear.text,
        };
        let size = if is_small { Size::Small } else { Size::Plain };

        self.on.glow(("quiet", who), rect, over, radius, is_pointed);
        self.on.middle(rect, text, Ink::of(ink, behind).sized(size));
        self.call(who, || Label::named(text));
        self.target(who, rect, deed, None);
        self.ring(who, rect);
    }

    pub(super) fn draw_the_facts(&mut self, facts: &[(String, String)], rect: Rect) {
        let wear = *self.on.wear;
        let radius = self.on.of(ROUND_THE_FACTS);
        let thin = self.on.thin();
        let beside = self.on.of(BESIDE_A_FACT);
        let tall = tall_of_a_fact(self.on.measure);

        self.on.fill(rect, wear.bar, radius);
        self.on.border(rect, wear.line, radius, thin);

        for (place, (name, value)) in facts.iter().enumerate() {
            let row = Rect {
                y: rect.y + place as f32 * tall,
                height: tall,
                ..rect
            };
            let within = Rect {
                x: row.x + beside,
                width: (row.width - 2.0 * beside).max(0.0),
                ..row
            };

            if place > 0 {
                self.on.fill(
                    Rect {
                        height: thin,
                        ..row
                    },
                    wear.line,
                    0.0,
                );
            }

            let taken = self.on.left(within, name, Ink::of(wear.text, wear.bar));
            let left = within.x + taken + beside;
            let room = (within.right() - left).max(0.0);
            let shown = self.on.measure.fitted_at_both_ends(value, room, false);

            self.on.right(
                Rect {
                    x: left,
                    width: room,
                    ..within
                },
                &shown,
                Ink::of(wear.faint, wear.bar),
            );
        }
    }

    pub(super) fn draw_a_floating_card(&mut self, inner: &Element<M>, rect: Rect, who: u64) {
        const FALLS_BY: f32 = 8.0;

        let wear = *self.on.wear;
        let radius = self.on.of(ROUND_A_CARD);
        let thin = self.on.thin();
        let behind = std::mem::replace(&mut self.behind, wear.raised);
        let falls = self.on.of(FALLS_BY);

        self.on
            .enter(Entrance::Of(named((who, "floating"))), (0.0, -falls));
        self.on.card(rect, wear.raised, radius);
        self.on.border(rect, wear.line, radius, thin);
        self.target(named((who, "floating")), rect, Deed::Nothing, None);
        self.draw(
            inner,
            rect.inset(self.on.of(AROUND_A_CARD)),
            named((who, "within")),
        );
        self.on.entered();
        self.behind = behind;
    }

    pub(super) fn draw_toggled(&mut self, typing: &Typing<M>, toggles: &[Toggle<M>], rect: Rect) {
        let who = named(("typing", &typing.key));
        let is_focused = self.look.focused == Some(who);
        let mut field = self.draw_field_frame(rect, typing.icon, is_focused);
        let mut right = rect.right() - self.on.of(AFTER_THE_TOGGLES);
        let ground = self.ground_of_a_field();
        let mut placed = Vec::new();

        for toggle in toggles.iter().rev() {
            let text = self
                .on
                .measure
                .width_as(Size::Small, true, &toggle.text)
                .ceil();
            let wide = (text + 2.0 * self.on.of(AROUND_A_TOGGLE)).max(self.on.of(TOGGLE_WIDE));
            let at = Rect {
                x: right - wide,
                width: wide,
                ..rect
            }
            .centered(wide, self.on.of(TOGGLE_TALL));

            placed.push((toggle, at, text));
            right = at.x - self.on.thin();
        }

        field.width = (right - field.x).max(0.0);

        let island = self.on.island_within(field);

        self.write_in(typing, field, is_focused);
        self.on.island_to(island);
        self.take_what_is_typed(typing, rect, field);

        for (toggle, at, text) in placed.into_iter().rev() {
            self.draw_a_toggle(toggle, (at, text), ground, named((who, &toggle.told)));
        }
    }

    fn draw_a_toggle(
        &mut self,
        toggle: &Toggle<M>,
        (at, text): (Rect, f32),
        ground: vde_core::Rgb,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let radius = self.on.of(ROUND_A_TOGGLE);
        let is_pointed = self.is_pointed(at);
        let chosen = mixed(ground, wear.accent, 0.28);

        let behind = match (toggle.is_on, is_pointed) {
            (true, _) => chosen,
            (false, true) => wear.lifted,
            (false, false) => ground,
        };
        let ink = if toggle.is_on || is_pointed {
            wear.text
        } else {
            wear.faint
        };

        if toggle.is_on {
            self.on.fill(at, chosen, radius);
        }

        self.on.glow(
            ("toggle", who),
            at,
            wear.lifted,
            radius,
            is_pointed && !toggle.is_on,
        );
        self.on
            .middle(at, &toggle.text, Ink::of(ink, behind).small().bold());

        if toggle.is_underlined {
            let tall = line_height(Size::Small, self.on.measure);
            let line = Rect::new(
                (at.x + (at.width - text) / 2.0).round(),
                (at.y + (at.height + tall) / 2.0 - self.on.thin()).round(),
                text,
                self.on.thin(),
            );

            self.on.fill(line, ink, 0.0);
        }

        self.call(who, || {
            Label::of(Role::CheckBox, toggle.told.as_str()).turned(toggle.is_on)
        });
        self.target(who, at, Deed::Say(toggle.means.clone()), None);

        if let Some(target) = self.targets.last_mut() {
            target.told = Some(toggle.told.clone());
        }

        self.ring(who, at);
    }
}

pub fn tall_of_a_fact(measure: &Measure) -> f32 {
    (measure.of(FACT))
        .max(measure.plain.height + measure.of(ASIDE))
        .round()
}
